//! AMD Radeon settings and monitoring through ADLX (amdadlx64.dll, installed
//! with the AMD driver, Minimal install included). Every GPU setting here is
//! AMD's own: the same values Adrenalin shows, changed the same way.
//!
//! ADLX runs on its own thread. The UI reads `Amd::snapshot()` and sends
//! changes with `Amd::set()`; metrics refresh once a second while wanted.
//!
//! Vtable slots below come from AMD's ADLX SDK C headers
//! (github.com/GPUOpen-LibrariesAndSDKs/ADLX, SDK/Include).

use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::system;

type Obj = *mut c_void;
type R = i32; // ADLX_RESULT
const OK: R = 0;
fn ok(r: R) -> bool {
    r == 0 || r == 1 || r == 2 // OK, ALREADY_ENABLED, ALREADY_INITIALIZED
}

/// Function pointer at vtable slot `i` of an ADLX object.
unsafe fn slot(o: Obj, i: usize) -> *const c_void {
    *(*(o as *const *const *const c_void)).add(i)
}

macro_rules! call {
    ($o:expr, $i:expr, fn($($t:ty),*) $(, $a:expr)*) => {{
        let f: unsafe extern "system" fn(Obj $(, $t)*) -> R = std::mem::transmute(slot($o, $i));
        f($o $(, $a)*)
    }};
}

unsafe fn release(o: Obj) {
    if !o.is_null() {
        let f: unsafe extern "system" fn(Obj) -> i64 = std::mem::transmute(slot(o, 1));
        f(o);
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
struct IntRange {
    min: i32,
    max: i32,
    step: i32,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

// ----- what the UI sees -----

/// One adjustable setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    /// Frame Rate Target Control: 0 = off, else the FPS cap.
    FpsLimit,
    Chill,
    ChillMin,
    ChillMax,
    Rsr,
    RsrSharpness,
    Sharpening,
    SharpeningAmount,
    AntiLag,
    EnhancedSync,
    /// 0 always off, 1 off unless the game asks, 2 on unless the game asks, 3 always on.
    VSync,
    /// Percent (e.g. -10..+10).
    PowerLimit,
    /// MHz.
    MaxClock,
    /// AMD FidelityFX Super Resolution, driver-wide (the FSR 4 upgrade on RDNA 4).
    Fsr,
    /// FidelityFX frame generation upgrade.
    FsrFrameGen,
    /// AMD Fluid Motion Frames (driver frame generation for any game).
    Afmf,
    /// AFMF 2: 0 auto, 1 enhanced, 2 standard.
    AfmfAlgorithm,
    /// 0 auto, 1 standard, 2 high.
    AfmfSearch,
    /// 0 auto, 1 quality, 2 performance.
    AfmfPerformance,
    /// 0 repeat frames, 1 blended frames.
    AfmfFastMotion,
    Boost,
    /// Lowest resolution Boost may drop to, percent.
    BoostRes,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct KnobState {
    pub supported: bool,
    pub value: i32,
    pub min: i32,
    pub max: i32,
    pub step: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Metrics {
    pub usage: Option<f64>,
    pub clock: Option<i32>,
    pub temp: Option<f64>,
    pub hotspot: Option<f64>,
    pub power: Option<f64>,
    pub vram_mb: Option<i32>,
    pub fan: Option<i32>,
    pub fps: Option<i32>,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// ADLX loaded and an AMD GPU found.
    pub available: bool,
    pub gpu: String,
    pub knobs: Vec<(Knob, KnobState)>,
    pub tuning_at_factory: bool,
    /// Changes the driver refused so far (the UI says so when this grows).
    pub failures: u32,
    pub metrics: Metrics,
}

impl Snapshot {
    /// The setting a row depends on, if any: it can only change while that is on.
    pub fn master(k: Knob) -> Option<Knob> {
        match k {
            Knob::ChillMin | Knob::ChillMax => Some(Knob::Chill),
            Knob::SharpeningAmount => Some(Knob::Sharpening),
            Knob::RsrSharpness => Some(Knob::Rsr),
            Knob::AfmfAlgorithm | Knob::AfmfSearch | Knob::AfmfPerformance | Knob::AfmfFastMotion => Some(Knob::Afmf),
            Knob::BoostRes => Some(Knob::Boost),
            _ => None,
        }
    }

    /// Can this setting be changed now?
    pub fn usable(&self, k: Knob) -> bool {
        self.available && self.knob(k).supported && Self::master(k).is_none_or(|m| self.knob(m).value != 0)
    }

    pub fn knob(&self, k: Knob) -> KnobState {
        self.knobs.iter().find(|(x, _)| *x == k).map(|(_, s)| *s).unwrap_or_default()
    }
}

enum Cmd {
    Set(Knob, i32),
    ResetTuning,
    Reread,
}

pub struct Amd {
    tx: Sender<Cmd>,
    state: Arc<Mutex<Snapshot>>,
    monitor: Arc<AtomicBool>,
}

impl Amd {
    /// Start the ADLX thread. `on_change` runs (on that thread) after each update.
    pub fn start(on_change: impl Fn() + Send + 'static) -> Amd {
        let (tx, rx) = channel();
        let state = Arc::new(Mutex::new(Snapshot::default()));
        let monitor = Arc::new(AtomicBool::new(false));
        let (s, m) = (state.clone(), monitor.clone());
        let _ = std::thread::Builder::new().name("amd".into()).spawn(move || worker(rx, s, m, on_change));
        Amd { tx, state, monitor }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Change a setting. The shared state shows the new value at once; the
    /// ADLX thread applies it and then re-reads what the driver accepted.
    pub fn set(&self, k: Knob, v: i32) {
        if let Ok(mut s) = self.state.lock() {
            if let Some((_, st)) = s.knobs.iter_mut().find(|(x, _)| *x == k) {
                st.value = v;
            }
        }
        let _ = self.tx.send(Cmd::Set(k, v));
    }

    /// The live state, for the overlay thread.
    pub fn shared(&self) -> Arc<Mutex<Snapshot>> {
        self.state.clone()
    }

    pub fn reset_tuning(&self) {
        let _ = self.tx.send(Cmd::ResetTuning);
    }

    pub fn reread(&self) {
        let _ = self.tx.send(Cmd::Reread);
    }

    /// Sample metrics once a second while on.
    pub fn set_monitoring(&self, on: bool) {
        if self.monitor.swap(on, Ordering::Relaxed) != on && on {
            let _ = self.tx.send(Cmd::Reread);
        }
    }
}

// ----- the ADLX thread -----

struct Adlx {
    gpu: Obj,
    perf: Obj,
    s3d: Obj,
    /// IADLX3DSettingsServices1 (AFMF) and 3 (FSR, frame generation upgrade), if the driver has them.
    s3d1: Obj,
    s3d3: Obj,
    tuning: Obj,
}

unsafe fn init() -> Result<(Adlx, String), String> {
    let lib = LoadLibraryW(wide("amdadlx64.dll").as_ptr());
    if lib.is_null() {
        return Err("amdadlx64.dll not found (AMD driver not installed?)".into());
    }
    let sym = |n: &[u8]| GetProcAddress(lib, n.as_ptr());
    let (Some(qv), Some(initf)) = (sym(b"ADLXQueryFullVersion\0"), sym(b"ADLXInitialize\0")) else {
        return Err("ADLX entry points missing".into());
    };
    let qv: unsafe extern "C" fn(*mut u64) -> R = std::mem::transmute(qv);
    let initf: unsafe extern "C" fn(u64, *mut Obj) -> R = std::mem::transmute(initf);
    let mut ver = 0u64;
    if !ok(qv(&mut ver)) {
        return Err("ADLXQueryFullVersion failed".into());
    }
    let mut sys: Obj = std::ptr::null_mut();
    let r = initf(ver, &mut sys);
    if !ok(r) || sys.is_null() {
        return Err(format!("ADLXInitialize failed ({r})"));
    }
    // IADLXSystem: 1 GetGPUs, 7 Get3DSettingsServices, 8 GetGPUTuningServices, 9 GetPerformanceMonitoringServices.
    let mut list: Obj = std::ptr::null_mut();
    if !ok(call!(sys, 1, fn(*mut Obj), &mut list)) || list.is_null() {
        return Err("no GPUs".into());
    }
    // IADLXGPUList: 3 Size, 11 At_GPUList. Prefer the discrete GPU.
    let size: unsafe extern "system" fn(Obj) -> u32 = std::mem::transmute(slot(list, 3));
    let n = size(list);
    let mut chosen: Obj = std::ptr::null_mut();
    for i in 0..n {
        let mut g: Obj = std::ptr::null_mut();
        if !ok(call!(list, 11, fn(u32, *mut Obj), i, &mut g)) || g.is_null() {
            continue;
        }
        let mut ty = 0i32; // IADLXGPU 5 Type: 1 integrated, 2 discrete
        call!(g, 5, fn(*mut i32), &mut ty);
        if chosen.is_null() || ty == 2 {
            release(chosen);
            chosen = g;
            if ty == 2 {
                break;
            }
        } else {
            release(g);
        }
    }
    release(list);
    if chosen.is_null() {
        return Err("no AMD GPU".into());
    }
    let mut name: *const c_char = std::ptr::null();
    call!(chosen, 7, fn(*mut *const c_char), &mut name);
    let name = if name.is_null() { "AMD GPU".to_string() } else { CStr::from_ptr(name).to_string_lossy().to_string() };
    let mut a = Adlx {
        gpu: chosen,
        perf: std::ptr::null_mut(),
        s3d: std::ptr::null_mut(),
        s3d1: std::ptr::null_mut(),
        s3d3: std::ptr::null_mut(),
        tuning: std::ptr::null_mut(),
    };
    call!(sys, 9, fn(*mut Obj), &mut a.perf);
    call!(sys, 7, fn(*mut Obj), &mut a.s3d);
    call!(sys, 8, fn(*mut Obj), &mut a.tuning);
    if !a.s3d.is_null() {
        for (iid, out) in [("IADLX3DSettingsServices1", &mut a.s3d1), ("IADLX3DSettingsServices3", &mut a.s3d3)] {
            let w = wide(iid);
            let mut o: Obj = std::ptr::null_mut();
            if ok(call!(a.s3d, 2, fn(*const u16, *mut Obj), w.as_ptr(), &mut o)) && !o.is_null() {
                *out = o;
            }
        }
    }
    Ok((a, name))
}

/// A 3D setting object for the GPU (slot in IADLX3DSettingsServices).
unsafe fn feature(a: &Adlx, svc_slot: usize) -> Option<Obj> {
    if a.s3d.is_null() {
        return None;
    }
    let mut o: Obj = std::ptr::null_mut();
    let r = if svc_slot == 14 {
        call!(a.s3d, 14, fn(*mut Obj), &mut o) // RSR is global, no GPU argument
    } else {
        call!(a.s3d, svc_slot, fn(Obj, *mut Obj), a.gpu, &mut o)
    };
    (ok(r) && !o.is_null()).then_some(o)
}

/// A newer 3D setting object: AFMF (services 1, slot 17, no GPU argument),
/// FSR (services 3, slot 19) or the frame generation upgrade (services 3, slot 20).
unsafe fn feature_new(a: &Adlx, svc_slot: usize) -> Option<Obj> {
    let mut o: Obj = std::ptr::null_mut();
    let r = match svc_slot {
        17 if !a.s3d1.is_null() => call!(a.s3d1, 17, fn(*mut Obj), &mut o),
        19 | 20 if !a.s3d3.is_null() => call!(a.s3d3, svc_slot, fn(Obj, *mut Obj), a.gpu, &mut o),
        _ => return None,
    };
    (ok(r) && !o.is_null()).then_some(o)
}

/// The AFMF 2 options interface (IADLX3DAMDFluidMotionFrames1), from the AFMF object.
unsafe fn afmf1(o: Obj) -> Option<Obj> {
    let w = wide("IADLX3DAMDFluidMotionFrames1");
    let mut out: Obj = std::ptr::null_mut();
    (ok(call!(o, 2, fn(*const u16, *mut Obj), w.as_ptr(), &mut out)) && !out.is_null()).then_some(out)
}

unsafe fn get_bool(o: Obj, i: usize) -> bool {
    let mut b = 0u8;
    ok(call!(o, i, fn(*mut u8), &mut b)) && b != 0
}

unsafe fn get_int(o: Obj, i: usize) -> Option<i32> {
    let mut v = 0i32;
    ok(call!(o, i, fn(*mut i32), &mut v)).then_some(v)
}

unsafe fn get_range(o: Obj, i: usize) -> IntRange {
    let mut r = IntRange::default();
    call!(o, i, fn(*mut IntRange), &mut r);
    r
}

fn ks(supported: bool, value: i32, r: IntRange) -> KnobState {
    KnobState { supported, value, min: r.min, max: r.max, step: r.step.max(1) }
}

fn toggle(supported: bool, on: bool) -> KnobState {
    KnobState { supported, value: on as i32, min: 0, max: 1, step: 1 }
}

/// A manual tuning interface (power or graphics), via QueryInterface.
unsafe fn tuning_iface(a: &Adlx, get_slot: usize, supported_slot: usize, iid: &str) -> Option<Obj> {
    if a.tuning.is_null() {
        return None;
    }
    let mut sup = 0u8;
    if !ok(call!(a.tuning, supported_slot, fn(Obj, *mut u8), a.gpu, &mut sup)) || sup == 0 {
        return None;
    }
    let mut base: Obj = std::ptr::null_mut();
    if !ok(call!(a.tuning, get_slot, fn(Obj, *mut Obj), a.gpu, &mut base)) || base.is_null() {
        return None;
    }
    let mut out: Obj = std::ptr::null_mut();
    let w = wide(iid);
    let r = call!(base, 2, fn(*const u16, *mut Obj), w.as_ptr(), &mut out);
    release(base);
    (ok(r) && !out.is_null()).then_some(out)
}

unsafe fn read_knobs(a: &Adlx) -> (Vec<(Knob, KnobState)>, bool) {
    let mut v = Vec::new();
    // Frame Rate Target Control: 3 IsSupported 4 IsEnabled 5 GetFPSRange 6 GetFPS.
    if let Some(o) = feature(a, 9) {
        let sup = get_bool(o, 3);
        let fps = if get_bool(o, 4) { get_int(o, 6).unwrap_or(0) } else { 0 };
        v.push((Knob::FpsLimit, ks(sup, fps, get_range(o, 5))));
        release(o);
    }
    // Chill: 3 IsSupported 4 IsEnabled 5 GetFPSRange 6 GetMinFPS 7 GetMaxFPS.
    if let Some(o) = feature(a, 4) {
        let sup = get_bool(o, 3);
        let r = get_range(o, 5);
        v.push((Knob::Chill, toggle(sup, get_bool(o, 4))));
        v.push((Knob::ChillMin, ks(sup, get_int(o, 6).unwrap_or(r.min), r)));
        v.push((Knob::ChillMax, ks(sup, get_int(o, 7).unwrap_or(r.max), r)));
        release(o);
    }
    // RSR: 3 IsSupported 4 IsEnabled 6 GetSharpnessRange 7 GetSharpness.
    if let Some(o) = feature(a, 14) {
        let sup = get_bool(o, 3);
        v.push((Knob::Rsr, toggle(sup, get_bool(o, 4))));
        v.push((Knob::RsrSharpness, ks(sup, get_int(o, 7).unwrap_or(0), get_range(o, 6))));
        release(o);
    }
    // Image Sharpening: 3 IsSupported 4 IsEnabled 5 GetSharpnessRange 6 GetSharpness.
    if let Some(o) = feature(a, 6) {
        let sup = get_bool(o, 3);
        v.push((Knob::Sharpening, toggle(sup, get_bool(o, 4))));
        v.push((Knob::SharpeningAmount, ks(sup, get_int(o, 6).unwrap_or(0), get_range(o, 5))));
        release(o);
    }
    // Anti-Lag / Enhanced Sync: 3 IsSupported 4 IsEnabled.
    for (k, s) in [(Knob::AntiLag, 3), (Knob::EnhancedSync, 7)] {
        if let Some(o) = feature(a, s) {
            v.push((k, toggle(get_bool(o, 3), get_bool(o, 4))));
            release(o);
        }
    }
    // Wait for Vertical Refresh: 3 IsSupported 5 GetMode.
    if let Some(o) = feature(a, 8) {
        let sup = get_bool(o, 3);
        v.push((Knob::VSync, KnobState { supported: sup, value: get_int(o, 5).unwrap_or(1), min: 0, max: 3, step: 1 }));
        release(o);
    }
    // AMD FSR upscaling: 3 IsSupported 4 IsEnabled.
    if let Some(o) = feature_new(a, 19) {
        v.push((Knob::Fsr, toggle(get_bool(o, 3), get_bool(o, 4))));
        release(o);
    }
    // Frame generation upgrade: 5 IsSupported 6 IsEnabled.
    if let Some(o) = feature_new(a, 20) {
        v.push((Knob::FsrFrameGen, toggle(get_bool(o, 5), get_bool(o, 6))));
        release(o);
    }
    // AFMF: 3 IsSupported 4 IsEnabled; AFMF 2 options: 6 IsSupportedAlgorithm,
    // 7 GetAlgorithm, 9 GetSearchMode, 11 GetPerformanceMode, 13 GetFastMotionResponse.
    if let Some(o) = feature_new(a, 17) {
        // Some drivers report AFMF as supported but refuse to turn it on globally.
        let sup = get_bool(o, 3) && !crate::prefs::afmf_refused();
        v.push((Knob::Afmf, toggle(sup, get_bool(o, 4))));
        if let Some(o1) = afmf1(o) {
            // The driver may only report these while AFMF is on; they are
            // greyed until then (Snapshot::master), not hidden.
            let alg = sup;
            let opt = |i: usize, max: i32| KnobState { supported: alg, value: get_int(o1, i).unwrap_or(0).clamp(0, max), min: 0, max, step: 1 };
            v.push((Knob::AfmfAlgorithm, opt(7, 2)));
            v.push((Knob::AfmfSearch, opt(9, 2)));
            v.push((Knob::AfmfPerformance, opt(11, 2)));
            v.push((Knob::AfmfFastMotion, opt(13, 1)));
            release(o1);
        }
        release(o);
    }
    // Radeon Boost: 3 IsSupported 4 IsEnabled 5 GetResolutionRange 6 GetResolution.
    if let Some(o) = feature(a, 5) {
        let sup = get_bool(o, 3);
        let r = get_range(o, 5);
        v.push((Knob::Boost, toggle(sup, get_bool(o, 4))));
        v.push((Knob::BoostRes, ks(sup, get_int(o, 6).unwrap_or(r.min), r)));
        release(o);
    }
    // Manual power tuning (IADLXManualPowerTuning): 3 GetPowerLimitRange 4 GetPowerLimit.
    // GPU tuning services: 11 IsSupportedManualPowerTuning, 17 GetManualPowerTuning.
    if let Some(o) = tuning_iface(a, 17, 11, "IADLXManualPowerTuning") {
        v.push((Knob::PowerLimit, ks(true, get_int(o, 4).unwrap_or(0), get_range(o, 3))));
        release(o);
    }
    // Manual graphics tuning (IADLXManualGraphicsTuning2, RDNA 3 and later):
    // 6 GetGPUMaxFrequencyRange 7 GetGPUMaxFrequency. Services: 8 IsSupported, 14 Get.
    if let Some(o) = tuning_iface(a, 14, 8, "IADLXManualGraphicsTuning2") {
        v.push((Knob::MaxClock, ks(true, get_int(o, 7).unwrap_or(0), get_range(o, 6))));
        release(o);
    }
    // 4 IsAtFactory
    let mut fac = 1u8;
    if !a.tuning.is_null() {
        call!(a.tuning, 4, fn(Obj, *mut u8), a.gpu, &mut fac);
    }
    (v, fac != 0)
}

unsafe fn read_metrics(a: &Adlx) -> Metrics {
    let mut m = Metrics::default();
    if a.perf.is_null() {
        return m;
    }
    // Perf services: 18 GetCurrentGPUMetrics, 20 GetCurrentFPS.
    let mut g: Obj = std::ptr::null_mut();
    if ok(call!(a.perf, 18, fn(Obj, *mut Obj), a.gpu, &mut g)) && !g.is_null() {
        let d = |i: usize| {
            let mut x = 0f64;
            ok(call!(g, i, fn(*mut f64), &mut x)).then_some(x)
        };
        let n = |i: usize| get_int(g, i);
        // IADLXGPUMetrics: 4 usage 5 clock 7 temp 8 hotspot 10 board power 11 fan 12 VRAM.
        m.usage = d(4);
        m.clock = n(5);
        m.temp = d(7);
        m.hotspot = d(8);
        m.power = d(10).filter(|p| *p > 0.0).or_else(|| d(9));
        m.fan = n(11);
        m.vram_mb = n(12);
        release(g);
    }
    let mut f: Obj = std::ptr::null_mut();
    if ok(call!(a.perf, 20, fn(*mut Obj), &mut f)) && !f.is_null() {
        m.fps = get_int(f, 4).filter(|v| *v > 0); // IADLXFPS 4 FPS
        release(f);
    }
    m
}

unsafe fn apply(a: &Adlx, k: Knob, v: i32) -> R {
    let with = |slot: usize, f: &dyn Fn(Obj) -> R| match feature(a, slot) {
        Some(o) => {
            let r = f(o);
            release(o);
            r
        }
        None => -1,
    };
    let set_bool = |o: Obj, i: usize, on: bool| call!(o, i, fn(u8), on as u8);
    let set_int = |o: Obj, i: usize, x: i32| call!(o, i, fn(i32), x);
    match k {
        // FRTC: 7 SetEnabled 8 SetFPS
        Knob::FpsLimit => with(9, &|o| {
            if v <= 0 {
                set_bool(o, 7, false)
            } else {
                // The driver only takes a target while the limit is on.
                let r = set_bool(o, 7, true);
                if ok(r) { set_int(o, 8, v) } else { r }
            }
        }),
        // Chill: 8 SetEnabled 9 SetMinFPS 10 SetMaxFPS
        Knob::Chill => with(4, &|o| set_bool(o, 8, v != 0)),
        Knob::ChillMin => with(4, &|o| set_int(o, 9, v)),
        Knob::ChillMax => with(4, &|o| set_int(o, 10, v)),
        // RSR: 5 SetEnabled 8 SetSharpness
        Knob::Rsr => with(14, &|o| set_bool(o, 5, v != 0)),
        Knob::RsrSharpness => with(14, &|o| set_int(o, 8, v)),
        // Image Sharpening: 7 SetEnabled 8 SetSharpness
        Knob::Sharpening => with(6, &|o| set_bool(o, 7, v != 0)),
        Knob::SharpeningAmount => with(6, &|o| set_int(o, 8, v)),
        // Anti-Lag / Enhanced Sync: 5 SetEnabled
        Knob::AntiLag => with(3, &|o| set_bool(o, 5, v != 0)),
        Knob::EnhancedSync => with(7, &|o| set_bool(o, 5, v != 0)),
        // VSync: 6 SetMode
        Knob::VSync => with(8, &|o| set_int(o, 6, v)),
        // FSR: 5 SetEnabled. Frame generation upgrade: 7 SetEnabled.
        Knob::Fsr | Knob::FsrFrameGen => {
            let (slot, set) = if k == Knob::Fsr { (19, 5) } else { (20, 7) };
            match feature_new(a, slot) {
                Some(o) => {
                    let r = set_bool(o, set, v != 0);
                    release(o);
                    r
                }
                None => -1,
            }
        }
        // AFMF: 5 SetEnabled; AFMF 2: 8 SetAlgorithm 10 SetSearchMode 12 SetPerformanceMode 14 SetFastMotionResponse.
        Knob::Afmf | Knob::AfmfAlgorithm | Knob::AfmfSearch | Knob::AfmfPerformance | Knob::AfmfFastMotion => match feature_new(a, 17) {
            Some(o) => {
                let r = match k {
                    Knob::Afmf => set_bool(o, 5, v != 0),
                    _ => match afmf1(o) {
                        Some(o1) => {
                            let i = match k {
                                Knob::AfmfAlgorithm => 8,
                                Knob::AfmfSearch => 10,
                                Knob::AfmfPerformance => 12,
                                _ => 14,
                            };
                            let r = set_int(o1, i, v);
                            release(o1);
                            r
                        }
                        None => -1,
                    },
                };
                release(o);
                r
            }
            None => -1,
        },
        // Boost: 7 SetEnabled 8 SetResolution.
        Knob::Boost => with(5, &|o| set_bool(o, 7, v != 0)),
        Knob::BoostRes => with(5, &|o| set_int(o, 8, v)),
        // Power: 5 SetPowerLimit
        Knob::PowerLimit => match tuning_iface(a, 17, 11, "IADLXManualPowerTuning") {
            Some(o) => {
                let r = set_int(o, 5, v);
                release(o);
                r
            }
            None => -1,
        },
        // Graphics: 8 SetGPUMaxFrequency
        Knob::MaxClock => match tuning_iface(a, 14, 8, "IADLXManualGraphicsTuning2") {
            Some(o) => {
                let r = set_int(o, 8, v);
                release(o);
                r
            }
            None => -1,
        },
    }
}

fn worker(rx: Receiver<Cmd>, state: Arc<Mutex<Snapshot>>, monitor: Arc<AtomicBool>, on_change: impl Fn()) {
    let t = std::time::Instant::now();
    let (a, name) = match unsafe { init() } {
        Ok(x) => x,
        Err(e) => {
            system::log(&format!("amd: unavailable: {e}"));
            return;
        }
    };
    let publish = |knobs: bool, metrics: bool| {
        let (k, fac) = if knobs { unsafe { read_knobs(&a) } } else { (Vec::new(), false) };
        let m = if metrics { Some(unsafe { read_metrics(&a) }) } else { None };
        if let Ok(mut s) = state.lock() {
            s.available = true;
            s.gpu = name.clone();
            if knobs {
                s.knobs = k;
                s.tuning_at_factory = fac;
            }
            if let Some(m) = m {
                s.metrics = m;
            }
        }
        on_change();
    };
    publish(true, true);
    system::log(&format!("amd: {name} ready in {} ms", t.elapsed().as_millis()));
    loop {
        let wait = if monitor.load(Ordering::Relaxed) { Duration::from_secs(1) } else { Duration::from_secs(3600) };
        match rx.recv_timeout(wait) {
            Ok(Cmd::Set(k, v)) => {
                let r = unsafe { apply(&a, k, v) };
                if !ok(r) {
                    if k == Knob::Afmf && v != 0 {
                        crate::prefs::set_afmf_refused();
                        system::log("amd: AFMF refused; shown as not available from now on");
                    }
                    if let Ok(mut s) = state.lock() {
                        s.failures += 1;
                    }
                }
                system::log(&format!("amd: set {k:?} = {v} -> {}", if r == OK { "ok".to_string() } else { format!("result {r}") }));
                publish(true, false);
            }
            Ok(Cmd::ResetTuning) => {
                let r = unsafe { if a.tuning.is_null() { -1 } else { call!(a.tuning, 5, fn(Obj), a.gpu) } };
                system::log(&format!("amd: reset tuning to factory -> {r}"));
                publish(true, false);
            }
            Ok(Cmd::Reread) => publish(true, true),
            Err(RecvTimeoutError::Timeout) => publish(false, true),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
