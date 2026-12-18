//! HDR calibration without pictures: three numbers (darkest black, peak and
//! full-frame brightness, in nits) written as a Windows HDR colour profile,
//! the same kind the Windows HDR Calibration app makes, and set as the
//! display's HDR default for this user. Games and Windows read these as the
//! display's capabilities (DXGI's MinLuminance / MaxLuminance /
//! MaxFullFrameLuminance), and use them for tone mapping.
//!
//! The profile is ICC v4 plus Microsoft's MHC2 tag (min and peak luminance;
//! no colour transform), with the full-frame value in the `lumi` tag and the
//! display's own primaries as colorants. Writing into Windows' colour folder
//! needs admin, so the installer creates the two profile files and lets users
//! rewrite them (`--hdr-profile-setup`); calibrating alternates between the
//! two names so Windows always sees a new default and reloads it. Reset
//! removes our association, and Windows goes back to its previous default.

use std::path::PathBuf;

use windows_sys::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows_sys::Win32::Foundation::LUID;
use windows_sys::Win32::UI::ColorSystem::{
    CloseColorProfile, ColorProfileAddDisplayAssociation, ColorProfileGetDisplayUserScope, ColorProfileRemoveDisplayAssociation,
    GetColorDirectoryW, InstallColorProfileW, IsColorProfileValid, OpenColorProfileW, WcsSetUsePerUserProfiles, PROFILE,
    PROFILE_MEMBUFFER, WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
};

/// The monitor device class, 'mntr'.
const CLASS_MONITOR: u32 = 0x6D6E_7472;

/// The two profile files (alternated, so each calibration is a new default).
pub const NAMES: [&str; 2] = ["Hearth HDR A.icm", "Hearth HDR B.icm"];

/// Brightness the display can show, in nits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cal {
    pub min: f32,
    pub peak: f32,
    pub full: f32,
}

/// Slider ranges and steps.
pub const MIN_STEPS: &[f32] = &[0.0, 0.0001, 0.0005, 0.001, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.3, 0.4, 0.5];
pub const PEAK_RANGE: (f32, f32) = (100.0, 4000.0);
pub const STEP: f32 = 10.0;

impl Cal {
    /// Step one slider: 0 black, 1 peak, 2 full frame. Full frame stays at or under peak.
    pub fn step(mut self, which: u8, dir: i32) -> Cal {
        match which {
            0 => {
                let i = MIN_STEPS.iter().position(|v| *v >= self.min - 1e-6).unwrap_or(MIN_STEPS.len() - 1) as i32;
                self.min = MIN_STEPS[(i + dir).clamp(0, MIN_STEPS.len() as i32 - 1) as usize];
            }
            1 => {
                self.peak = ((self.peak / STEP).round() * STEP + dir as f32 * STEP).clamp(PEAK_RANGE.0, PEAK_RANGE.1);
                self.full = self.full.min(self.peak);
            }
            _ => self.full = ((self.full / STEP).round() * STEP + dir as f32 * STEP).clamp(PEAK_RANGE.0, self.peak),
        }
        self
    }

    /// Where a slider sits, 0..1.
    pub fn fraction(&self, which: u8) -> f32 {
        let span = |v: f32| ((v - PEAK_RANGE.0) / (PEAK_RANGE.1 - PEAK_RANGE.0)).clamp(0.0, 1.0);
        match which {
            0 => MIN_STEPS.iter().position(|v| *v >= self.min - 1e-6).unwrap_or(0) as f32 / (MIN_STEPS.len() - 1) as f32,
            1 => span(self.peak),
            _ => span(self.full),
        }
    }
}

/// "0.005 nits", "1015 nits".
pub fn nits(v: f32) -> String {
    if v >= 10.0 {
        format!("{v:.0} nits")
    } else if v == 0.0 {
        "0 nits".into()
    } else {
        let s = format!("{v:.4}");
        format!("{} nits", s.trim_end_matches('0'))
    }
}

/// One active display: where Windows keeps its colour profiles.
struct Display {
    adapter: LUID,
    source: u32,
    /// GDI name, e.g. \\.\DISPLAY1 (matches DXGI's DeviceName).
    gdi: String,
    /// The monitor's device path (for per-user profiles).
    device: Vec<u16>,
}

fn displays() -> Vec<Display> {
    let mut out = Vec::new();
    unsafe {
        let (mut np, mut nm) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != 0 {
            return out;
        }
        let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![std::mem::zeroed(); np as usize];
        let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![std::mem::zeroed(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), std::ptr::null_mut()) != 0 {
            return out;
        }
        for p in &paths[..np as usize] {
            let mut sn: DISPLAYCONFIG_SOURCE_DEVICE_NAME = std::mem::zeroed();
            sn.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: p.sourceInfo.adapterId,
                id: p.sourceInfo.id,
            };
            let mut tn: DISPLAYCONFIG_TARGET_DEVICE_NAME = std::mem::zeroed();
            tn.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: p.targetInfo.adapterId,
                id: p.targetInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut sn.header) != 0 || DisplayConfigGetDeviceInfo(&mut tn.header) != 0 {
                continue;
            }
            let z = |s: &[u16]| s.iter().position(|c| *c == 0).unwrap_or(s.len());
            let gdi = String::from_utf16_lossy(&sn.viewGdiDeviceName[..z(&sn.viewGdiDeviceName)]);
            let mut device = tn.monitorDevicePath[..z(&tn.monitorDevicePath)].to_vec();
            device.push(0);
            out.push(Display { adapter: p.sourceInfo.adapterId, source: p.sourceInfo.id, gdi, device });
        }
    }
    out
}

/// What Windows reports for an HDR display now: (calibration, primaries
/// [r, g, b, white] as xy, GDI name). None when no display is in HDR.
pub fn reported() -> Option<(Cal, [[f32; 2]; 4], String)> {
    use windows::Win32::Graphics::Dxgi::{Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
    use windows::core::Interface;
    unsafe {
        // A new factory each time: an old one keeps the values it first read.
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for a in 0.. {
            let Ok(adapter) = f.EnumAdapters1(a) else { break };
            for o in 0.. {
                let Ok(out) = adapter.EnumOutputs(o) else { break };
                let Ok(d) = out.cast::<IDXGIOutput6>().and_then(|o6| o6.GetDesc1()) else { continue };
                if d.ColorSpace != DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 {
                    continue;
                }
                let name = String::from_utf16_lossy(&d.DeviceName[..d.DeviceName.iter().position(|c| *c == 0).unwrap_or(32)]);
                let cal = Cal { min: d.MinLuminance, peak: d.MaxLuminance, full: d.MaxFullFrameLuminance };
                return Some((cal, [d.RedPrimary, d.GreenPrimary, d.BluePrimary, d.WhitePoint], name));
            }
        }
    }
    None
}

/// Whether the profiles the installer sets up are there (calibration needs them).
pub fn ready() -> bool {
    color_dir().is_some_and(|d| NAMES.iter().all(|n| d.join(n).is_file()))
}

fn color_dir() -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    let mut size = (buf.len() * 2) as u32;
    (unsafe { GetColorDirectoryW(std::ptr::null(), buf.as_mut_ptr(), &mut size) } != 0)
        .then(|| PathBuf::from(String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)])))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Write `cal` as a new profile and make it the HDR display's default.
pub fn apply(cal: Cal) -> Result<(), String> {
    let (_, prim, gdi) = reported().ok_or("Turn on HDR first")?;
    let disp = displays().into_iter().find(|d| d.gdi == gdi).ok_or("Couldn't find the HDR display")?;
    let dir = color_dir().ok_or("Couldn't find Windows' colour folder")?;
    let bytes = profile(cal, prim);
    if !valid(&bytes) {
        return Err("Windows rejected the profile; nothing was changed".into());
    }
    // The name not in use now, so Windows sees a different default.
    let current = crate::prefs::hdr_profile();
    let name = if current == NAMES[0] { NAMES[1] } else { NAMES[0] };
    std::fs::write(dir.join(name), &bytes).map_err(|e| {
        crate::system::log(&format!("hdrcal: writing {name}: {e}"));
        "Couldn't write the profile (reinstall Hearth to set it up)".to_string()
    })?;
    unsafe {
        // Already installed by the installer; harmless if so.
        InstallColorProfileW(std::ptr::null(), wide(&dir.join(name).to_string_lossy()).as_ptr());
        // This user's own profiles must be in use for a per-user default.
        let mut scope = 0;
        if ColorProfileGetDisplayUserScope(disp.adapter, disp.source, &mut scope) >= 0 && scope != WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER {
            WcsSetUsePerUserProfiles(disp.device.as_ptr(), CLASS_MONITOR, 1);
        }
        let hr = ColorProfileAddDisplayAssociation(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, wide(name).as_ptr(), disp.adapter, disp.source, 1, 1);
        if hr < 0 {
            crate::system::log(&format!("hdrcal: associating {name} failed, {hr:#x}"));
            return Err(format!("Windows didn't accept the profile ({hr:#x})"));
        }
        windows_sys::Win32::UI::ColorSystem::ColorProfileSetDisplayDefaultAssociation(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            wide(name).as_ptr(),
            windows_sys::Win32::UI::ColorSystem::CPT_ICC,
            windows_sys::Win32::UI::ColorSystem::CPST_EXTENDED_DISPLAY_COLOR_MODE,
            disp.adapter,
            disp.source,
        );
        let other = if name == NAMES[0] { NAMES[1] } else { NAMES[0] };
        ColorProfileRemoveDisplayAssociation(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, wide(other).as_ptr(), disp.adapter, disp.source, 1);
    }
    crate::prefs::set_hdr_profile(name);
    crate::system::log(&format!("hdrcal: applied {name}: {cal:?} on {gdi}"));
    std::thread::sleep(std::time::Duration::from_millis(300));
    crate::system::log(&format!("hdrcal: Windows now reports {:?}", reported().map(|r| r.0)));
    Ok(())
}

/// Stop using our profile: Windows goes back to its previous HDR default.
pub fn reset() -> Result<(), String> {
    let (_, _, gdi) = reported().ok_or("Turn on HDR first")?;
    let disp = displays().into_iter().find(|d| d.gdi == gdi).ok_or("Couldn't find the HDR display")?;
    for name in NAMES {
        unsafe { ColorProfileRemoveDisplayAssociation(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, wide(name).as_ptr(), disp.adapter, disp.source, 1) };
    }
    crate::prefs::set_hdr_profile("");
    crate::system::log(&format!("hdrcal: reset on {gdi}"));
    Ok(())
}

/// Installer (elevated): create both profile files, install them, and let
/// users rewrite them.
pub fn setup() {
    let Some(dir) = color_dir() else { return };
    let (cal, prim) = reported().map(|(c, p, _)| (c, p)).unwrap_or((Cal { min: 0.0, peak: 1000.0, full: 600.0 }, REC709));
    for name in NAMES {
        let path = dir.join(name);
        if !path.exists() {
            let _ = std::fs::write(&path, profile(cal, prim));
        }
        unsafe { InstallColorProfileW(std::ptr::null(), wide(&path.to_string_lossy()).as_ptr()) };
        // BUILTIN\Users: modify.
        let _ = std::process::Command::new("icacls").arg(&path).args(["/grant", "*S-1-5-32-545:M"]).output();
    }
}

/// Whether Windows' own profile reader accepts these bytes.
pub fn valid(bytes: &[u8]) -> bool {
    unsafe {
        let p = PROFILE { dwType: PROFILE_MEMBUFFER, pProfileData: bytes.as_ptr() as *mut _, cbDataSize: bytes.len() as u32 };
        let h = OpenColorProfileW(&p, 1 /* PROFILE_READ */, 1 /* FILE_SHARE_READ */, 3 /* OPEN_EXISTING */);
        if h == 0 {
            return false;
        }
        let mut ok = 0;
        let r = IsColorProfileValid(h, &mut ok);
        CloseColorProfile(h);
        r != 0 && ok != 0
    }
}

pub const REC709: [[f32; 2]; 4] = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06], [0.3127, 0.3290]];

// ---- ICC profile ----

/// [year, month, day, hour, minute, second], UTC.
fn now_utc() -> [u16; 6] {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTime(&mut t) };
    [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond]
}

/// MD5 (RFC 1321), for the ICC profile ID.
pub fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32).collect();
    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend(((data.len() as u64) * 8).to_le_bytes());
    for chunk in msg.chunks(64) {
        let m: Vec<u32> = chunk.chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (i, v) in [a0, b0, c0, d0].iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

fn s15(v: f64) -> [u8; 4] {
    ((v * 65536.0).round() as i32).to_be_bytes()
}

fn xyz_tag(x: f64, y: f64, z: f64) -> Vec<u8> {
    let mut t = b"XYZ \0\0\0\0".to_vec();
    t.extend(s15(x));
    t.extend(s15(y));
    t.extend(s15(z));
    t
}

fn text_tag(s: &str) -> Vec<u8> {
    let mut t = b"text\0\0\0\0".to_vec();
    t.extend(s.as_bytes());
    t.push(0);
    t
}

fn mluc(text: &str) -> Vec<u8> {
    let s: Vec<u8> = text.encode_utf16().flat_map(|c| c.to_be_bytes()).collect();
    let mut t = b"mluc\0\0\0\0".to_vec();
    t.extend(1u32.to_be_bytes()); // records
    t.extend(12u32.to_be_bytes()); // record size
    t.extend(b"enUS");
    t.extend((s.len() as u32).to_be_bytes());
    t.extend(28u32.to_be_bytes()); // offset from the tag's start
    t.extend(s);
    t
}

type M3 = [[f64; 3]; 3];

fn inv(m: &M3) -> M3 {
    let [[a, b, c], [d, e, f], [g, h, i]] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    [
        [(e * i - f * h) / det, (c * h - b * i) / det, (b * f - c * e) / det],
        [(f * g - d * i) / det, (a * i - c * g) / det, (c * d - a * f) / det],
        [(d * h - e * g) / det, (b * g - a * h) / det, (a * e - b * d) / det],
    ]
}

fn xy_to_xyz(xy: [f32; 2]) -> [f64; 3] {
    let (x, y) = (xy[0] as f64, xy[1] as f64);
    [x / y, 1.0, (1.0 - x - y) / y]
}

fn apply3(m: &M3, v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

// The PCS illuminant in the header (ICC requires D50 there).
const D50: [f64; 3] = [0.9642, 1.0, 0.8249];

fn mul(a: &M3, b: &M3) -> M3 {
    let mut m = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

/// Bradford adaptation from `white` to D50.
fn bradford(white: [f64; 3]) -> M3 {
    let b: M3 = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];
    let (s, d) = (apply3(&b, white), apply3(&b, D50));
    let scale: M3 = [[d[0] / s[0], 0.0, 0.0], [0.0, d[1] / s[1], 0.0], [0.0, 0.0, d[2] / s[2]]];
    mul(&inv(&b), &mul(&scale, &b))
}

/// RGB to XYZ columns, at the display's own white (not adapted to D50, as
/// the Windows HDR Calibration app writes them: Windows reads the primaries
/// and white point straight from these).
fn colorants(prim: [[f32; 2]; 4]) -> M3 {
    let p: [[f64; 3]; 3] = [xy_to_xyz(prim[0]), xy_to_xyz(prim[1]), xy_to_xyz(prim[2])];
    let m: M3 = [[p[0][0], p[1][0], p[2][0]], [p[0][1], p[1][1], p[2][1]], [p[0][2], p[1][2], p[2][2]]];
    let w = xy_to_xyz(prim[3]);
    let sc = apply3(&inv(&m), w);
    let rgb_xyz: M3 = [0, 1, 2].map(|i| [0, 1, 2].map(|j| m[i][j] * sc[j]));
    rgb_xyz
}

/// The whole profile.
pub fn profile(cal: Cal, prim: [[f32; 2]; 4]) -> Vec<u8> {
    // As Windows HDR Calibration 1.1.2 writes them: colorants adapted to D50
    // with the adaptation in chad, white point D50, and MSCA saying the
    // display's white was D65.
    let chad = bradford(xy_to_xyz(prim[3]));
    let rgb = mul(&chad, &colorants(prim));
    let col = |j: usize| xyz_tag(rgb[0][j], rgb[1][j], rgb[2][j]);
    let mut chad_tag = b"sf32\0\0\0\0".to_vec();
    for row in chad {
        for v in row {
            chad_tag.extend(s15(v));
        }
    }
    // Gamma 2.2 (u8Fixed8), as the calibration app writes.
    let curve = b"curv\0\0\0\0\0\0\0\x01\x02\x33\0\0".to_vec();
    // MHC2: luminance only; identity matrix and two-entry identity LUTs.
    let mut mhc = b"MHC2\0\0\0\0".to_vec();
    mhc.extend(2u32.to_be_bytes());
    mhc.extend(s15(cal.min as f64));
    mhc.extend(s15(cal.peak as f64));
    let lut = |o: u32| o.to_be_bytes();
    let lut_len = 8 + 4 * 2;
    mhc.extend(lut(36));
    mhc.extend(lut(84));
    mhc.extend(lut(84 + lut_len));
    mhc.extend(lut(84 + 2 * lut_len));
    for i in 0..3 {
        for j in 0..4 {
            mhc.extend(s15(if i == j { 1.0 } else { 0.0 }));
        }
    }
    for _ in 0..3 {
        mhc.extend(b"sf32\0\0\0\0");
        mhc.extend(s15(0.0));
        mhc.extend(s15(1.0));
    }
    let tags: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"cprt", mluc("Made by Hearth")),
        (b"rTRC", curve.clone()),
        (b"gTRC", curve.clone()),
        (b"bTRC", curve),
        (b"chad", chad_tag),
        (b"rXYZ", col(0)),
        (b"gXYZ", col(1)),
        (b"bXYZ", col(2)),
        (b"wtpt", xyz_tag(D50[0], D50[1], D50[2])),
        (b"MSCA", text_tag("{'Appversion':'1.1.2.0','D65Adapted':True}")),
        // Full-screen brightness (what Windows reports as MaxFullFrameLuminance).
        (b"lumi", xyz_tag(cal.full as f64, cal.full as f64, cal.full as f64)),
        (b"MHC2", mhc),
        (b"desc", mluc("Hearth HDR")),
    ];
    let table = 4 + 12 * tags.len();
    let mut data = Vec::new();
    let mut entries = Vec::new();
    for (sig, t) in &tags {
        let off = 128 + table + data.len();
        entries.push((*sig, off as u32, t.len() as u32));
        data.extend(t);
        while data.len() % 4 != 0 {
            data.push(0);
        }
    }
    let size = 128 + table + data.len();
    let mut h = vec![0u8; 128];
    h[0..4].copy_from_slice(&(size as u32).to_be_bytes());
    h[8..12].copy_from_slice(&0x0440_0000u32.to_be_bytes());
    h[64..68].copy_from_slice(&1u32.to_be_bytes()); // relative colorimetric
    h[12..16].copy_from_slice(b"mntr");
    h[16..20].copy_from_slice(b"RGB ");
    h[20..24].copy_from_slice(b"XYZ ");
    for (i, v) in now_utc().iter().enumerate() {
        h[24 + 2 * i..26 + 2 * i].copy_from_slice(&v.to_be_bytes());
    }
    h[36..40].copy_from_slice(b"acsp");
    h[40..44].copy_from_slice(b"MSFT");
    h[68..72].copy_from_slice(&s15(D50[0]));
    h[72..76].copy_from_slice(&s15(D50[1]));
    h[76..80].copy_from_slice(&s15(D50[2]));
    h[80..84].copy_from_slice(b"MSFT");
    let mut out = h;
    out.extend((tags.len() as u32).to_be_bytes());
    for (sig, off, len) in entries {
        out.extend(sig);
        out.extend(off.to_be_bytes());
        out.extend(len.to_be_bytes());
    }
    out.extend(data);
    // Profile ID: MD5 of the profile with flags, intent and the ID zeroed (ICC v4).
    let mut z = out.clone();
    z[44..48].fill(0);
    z[64..68].fill(0);
    z[84..100].fill(0);
    let id = md5(&z);
    out[84..100].copy_from_slice(&id);
    out
}

/// Read-only report of Windows' HDR profile state, for the log
/// (`hearth-home.exe --hdr-probe`).
pub fn probe() -> Vec<String> {
    use windows_sys::Win32::UI::ColorSystem::{
        ColorProfileGetDisplayDefault, ColorProfileGetDisplayList, CPST_EXTENDED_DISPLAY_COLOR_MODE, CPT_ICC,
        WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE,
    };
    let mut out = vec![format!("reported: {:?}", reported().map(|r| r.0))];
    let read = |p: *const u16| -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0;
        while unsafe { *p.add(n) } != 0 {
            n += 1;
        }
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
    };
    for d in displays() {
        let mut scope = -1;
        let hr = unsafe { ColorProfileGetDisplayUserScope(d.adapter, d.source, &mut scope) };
        out.push(format!("{} source {}: user scope {scope} (0 system, 1 user), hr {hr:#x}", d.gdi, d.source));
        for (sname, s) in [("user", WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER), ("system", WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE)] {
            let mut name: *mut u16 = std::ptr::null_mut();
            let hr = unsafe { ColorProfileGetDisplayDefault(s, d.adapter, d.source, CPT_ICC, CPST_EXTENDED_DISPLAY_COLOR_MODE, &mut name) };
            out.push(format!("  {sname} HDR default: {:?} (hr {hr:#x})", read(name)));
            let mut list: *mut *mut u16 = std::ptr::null_mut();
            let mut count = 0u32;
            let hr = unsafe { ColorProfileGetDisplayList(s, d.adapter, d.source, &mut list, &mut count) };
            let names: Vec<String> = (0..count as usize).map(|i| read(unsafe { *list.add(i) })).collect();
            out.push(format!("  {sname} list: {names:?} (hr {hr:#x})"));
        }
    }
    out
}

/// The current HDR default profile name for this user ("" = none).
fn user_default(d: &Display) -> String {
    use windows_sys::Win32::UI::ColorSystem::{ColorProfileGetDisplayDefault, CPST_EXTENDED_DISPLAY_COLOR_MODE, CPT_ICC};
    let mut name: *mut u16 = std::ptr::null_mut();
    let hr = unsafe {
        ColorProfileGetDisplayDefault(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, d.adapter, d.source, CPT_ICC, CPST_EXTENDED_DISPLAY_COLOR_MODE, &mut name)
    };
    if hr < 0 || name.is_null() {
        return String::new();
    }
    let mut n = 0;
    while unsafe { *name.add(n) } != 0 {
        n += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, n) })
}

/// Test with the owner's consent (`--hdr-test`): apply a profile 10 nits under
/// the current values, log whether Windows takes it, then restore the
/// previous HDR default.
pub fn test_cycle() {
    use crate::system::log;
    let Some((before, _, gdi)) = reported() else {
        log("hdr-test: no display in HDR");
        return;
    };
    let Some(disp) = displays().into_iter().find(|d| d.gdi == gdi) else { return };
    let prev = user_default(&disp);
    log(&format!("hdr-test: before {before:?}, default {prev:?}"));
    let cal = Cal { min: before.min, peak: before.peak - 10.0, full: (before.full - 10.0).max(100.0) };
    log(&format!("hdr-test: apply {cal:?}: {:?}", apply(cal)));
    log(&format!("hdr-test: default now {:?}", user_default(&disp)));
    std::thread::sleep(std::time::Duration::from_secs(2));
    log(&format!("hdr-test: after 2 s Windows reports {:?}", reported().map(|r| r.0)));
    let _ = reset();
    if !prev.is_empty() {
        unsafe {
            windows_sys::Win32::UI::ColorSystem::ColorProfileSetDisplayDefaultAssociation(
                WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                wide(&prev).as_ptr(),
                windows_sys::Win32::UI::ColorSystem::CPT_ICC,
                windows_sys::Win32::UI::ColorSystem::CPST_EXTENDED_DISPLAY_COLOR_MODE,
                disp.adapter,
                disp.source,
            );
        }
    }
    std::thread::sleep(std::time::Duration::from_secs(1));
    log(&format!("hdr-test: restored: default {:?}, Windows reports {:?}", user_default(&disp), reported().map(|r| r.0)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_colorants_match_the_published_matrix() {
        let m = colorants(REC709);
        // IEC 61966-2-1 sRGB to XYZ (D65).
        let want = [[0.4124, 0.3576, 0.1805], [0.2126, 0.7152, 0.0722], [0.0193, 0.1192, 0.9505]];
        for i in 0..3 {
            for j in 0..3 {
                assert!((m[i][j] - want[i][j]).abs() < 0.002, "{i},{j}: {} vs {}", m[i][j], want[i][j]);
            }
        }
    }

    #[test]
    fn profile_layout() {
        let p = profile(Cal { min: 0.005, peak: 1015.0, full: 280.0 }, REC709);
        assert_eq!(u32::from_be_bytes(p[0..4].try_into().unwrap()) as usize, p.len());
        assert_eq!(&p[36..40], b"acsp");
        // Find the MHC2 tag and read the luminance back.
        let n = u32::from_be_bytes(p[128..132].try_into().unwrap()) as usize;
        let e = (0..n).map(|i| 132 + 12 * i).find(|&e| &p[e..e + 4] == b"MHC2").unwrap();
        let off = u32::from_be_bytes(p[e + 4..e + 8].try_into().unwrap()) as usize;
        let rd = |o: usize| i32::from_be_bytes(p[off + o..off + o + 4].try_into().unwrap()) as f64 / 65536.0;
        assert_eq!(&p[off..off + 4], b"MHC2");
        assert!((rd(12) - 0.005).abs() < 1e-4);
        assert!((rd(16) - 1015.0).abs() < 1e-3);
        assert_eq!(off % 4, 0);
    }

    #[test]
    fn windows_accepts_the_profile() {
        assert!(valid(&profile(Cal { min: 0.0, peak: 800.0, full: 400.0 }, [[0.68, 0.32], [0.265, 0.69], [0.15, 0.06], [0.3127, 0.329]])));
    }

    #[test]
    fn md5_vectors() {
        let hex = |b: [u8; 16]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(hex(md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(md5(b"The quick brown fox jumps over the lazy dog")), "9e107d9d372bb6826bd81d3542a419d6");
    }

    #[test]
    fn bradford_matches_the_calibration_app() {
        // Samsung.icc (Windows HDR Calibration 1.1.2): chad row 1 = 1.0479 0.0229 -0.0502.
        let c = bradford(xy_to_xyz(REC709[3]));
        assert!((c[0][0] - 1.0479).abs() < 0.001 && (c[0][1] - 0.0229).abs() < 0.001 && (c[0][2] + 0.0502).abs() < 0.001, "{c:?}");
    }

    #[test]
    fn sliders() {
        let c = Cal { min: 0.0, peak: 1000.0, full: 1000.0 };
        assert_eq!(c.step(1, -1).full, 990.0);
        assert_eq!(c.step(0, 1).min, 0.0001);
        assert_eq!(c.step(2, 1).full, 1000.0);
        assert_eq!(nits(0.005), "0.005 nits");
        assert_eq!(nits(1015.0), "1015 nits");
    }
}

#[cfg(test)]
mod probe {
    /// Read-only: what Windows reports for the HDR display on this PC.
    #[test]
    #[ignore]
    fn probe_reported() {
        println!("reported: {:?}", super::reported());
        println!("colour dir: {:?}", super::color_dir());
        if let Ok(p) = std::fs::read(r"C:\Windows\System32\spool\drivers\color\Samsung.icc") {
            let mut z = p.clone();
            z[44..48].fill(0);
            z[64..68].fill(0);
            z[84..100].fill(0);
            println!("samsung id matches: {}", super::md5(&z)[..] == p[84..100]);
        }
        if let Ok(p) = std::env::var("CM_DUMP") {
            let c = super::Cal { min: 0.0, peak: 1660.0, full: 1660.0 };
            std::fs::write(p, super::profile(c, [[0.6797, 0.3105], [0.2764, 0.6504], [0.1504, 0.0693], [0.3127, 0.3290]])).unwrap();
        }
        for d in super::displays() {
            println!("display {} source {}", d.gdi, d.source);
        }
    }
}
