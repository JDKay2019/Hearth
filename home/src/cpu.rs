//! Ryzen Master settings: the all-core Curve Optimizer offset and the power
//! limit (PPT). AMD's SDK needs administrator rights, so the "Hearth CPU"
//! helper task (`hearth.exe --apply-cpu`, SYSTEM) does the work; this side
//! writes one request at a time and reads the answer, on a worker thread.
//! Changes last until the PC restarts. Test runs use sample values in memory.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Curve Optimizer offsets offered (the CPU's own range is checked by the SDK).
pub const CO_RANGE: (i32, i32) = (-50, 30);
/// Power limit (PPT), watts, in 5 W steps.
pub const PPT_RANGE: (i32, i32) = (35, 250);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setting {
    Co,
    Ppt,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    /// Read at least once.
    pub read: bool,
    /// All-core offset; None in per-core mode or if unknown.
    pub co: Option<i32>,
    pub per_core: bool,
    pub ppt: Option<i32>,
    /// The CPU's stock power limit.
    pub ppt_stock: Option<i32>,
    /// A request is being worked on.
    pub busy: bool,
    pub error: Option<String>,
}

impl State {
    pub fn get(&self, s: Setting) -> Option<i32> {
        match s {
            Setting::Co => self.co,
            Setting::Ppt => self.ppt,
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State { read: false, co: None, per_core: false, ppt: None, ppt_stock: None, busy: false, error: None });

fn test_run() -> bool {
    crate::system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

fn machine_dir() -> PathBuf {
    let base = std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into());
    PathBuf::from(base).join("Hearth")
}

fn sdk_installed() -> bool {
    let pf = std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into());
    PathBuf::from(pf).join("AMD\\RyzenMasterSDK\\AMDRyzenMasterCLI\\bin-prebuilt\\AMDRyzenMasterCLI.exe").is_file()
}

/// The helper and AMD's SDK are both there (test runs: always, with sample values).
pub fn available() -> bool {
    test_run() || (!crate::system::portable() && machine_dir().join("cpu").is_dir() && sdk_installed())
}

pub fn state() -> State {
    if test_run() {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if !s.read {
            *s = State { read: true, co: Some(-15), ppt: Some(88), ppt_stock: Some(88), ..State::default() };
        }
        return s.clone();
    }
    STATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

enum Job {
    Read,
    Set(Setting, i32),
}

fn worker(repaint: impl Fn() + Send + 'static) -> &'static Sender<Job> {
    static TX: OnceLock<Sender<Job>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        std::thread::spawn(move || {
            for job in rx {
                STATE.lock().unwrap_or_else(|e| e.into_inner()).busy = true;
                repaint();
                let line = match job {
                    Job::Read => "read".to_string(),
                    Job::Set(Setting::Co, v) => format!("co={v}"),
                    Job::Set(Setting::Ppt, v) => format!("ppt={v}"),
                };
                let answer = ask(&line);
                {
                    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
                    s.busy = false;
                    match answer {
                        Ok((err, fields)) => {
                            s.read = true;
                            s.error = err;
                            s.per_core = fields.iter().any(|(k, v)| k == "co" && v == "percore");
                            let num = |k: &str| fields.iter().find(|(x, _)| x == k).and_then(|(_, v)| v.parse().ok());
                            s.co = num("co");
                            s.ppt = num("ppt").or(s.ppt);
                            s.ppt_stock = num("pptfused").or(s.ppt_stock);
                        }
                        Err(e) => s.error = Some(e),
                    }
                    if let Some(e) = &s.error {
                        crate::system::log(&format!("cpu: {line}: {e}"));
                    }
                }
                repaint();
            }
        });
        tx
    })
}

/// Write a request, start the helper task and wait for its answer: the error
/// it reported (if any) and what the processor is set to now.
fn ask(line: &str) -> Result<(Option<String>, Vec<(String, String)>), String> {
    use std::os::windows::process::CommandExt;
    let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    std::fs::write(machine_dir().join("cpu").join("request.txt"), format!("id={id}\n{line}\n")).map_err(|e| format!("couldn't ask the helper ({e})"))?;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let ran = std::process::Command::new(PathBuf::from(root).join("System32").join("schtasks.exe"))
        .args(["/Run", "/TN", "Hearth CPU"])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if !ran.status.success() {
        return Err("the processor helper isn't installed (reinstall Hearth)".into());
    }
    let result = machine_dir().join("cpu-result").join("result.txt");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(300));
        let Ok(text) = std::fs::read_to_string(&result) else { continue };
        let mut lines = text.lines();
        if lines.next() != Some(&format!("id={id}")) {
            continue;
        }
        let Some(head) = lines.next() else { continue };
        let err = head.strip_prefix("error=").map(str::to_string);
        let fields = lines.filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
        return Ok((err, fields));
    }
    Err("the processor helper didn't answer".into())
}

/// Read the processor's settings in the background.
pub fn refresh(repaint: impl Fn() + Send + 'static) {
    if test_run() || !available() {
        return;
    }
    let _ = worker(repaint).send(Job::Read);
}

/// Change a setting in the background (shown at once, confirmed by the answer).
pub fn set(s: Setting, v: i32, repaint: impl Fn() + Send + 'static) {
    {
        let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
        match s {
            Setting::Co => st.co = Some(v),
            Setting::Ppt => st.ppt = Some(v),
        }
    }
    if test_run() || !available() {
        return;
    }
    crate::system::log(&format!("cpu: set {s:?} {v}"));
    let _ = worker(repaint).send(Job::Set(s, v));
}

/// One step of a setting (Curve Optimizer by 1, the power limit by 5 W).
pub fn step(s: Setting, v: i32, dir: i32) -> i32 {
    match s {
        Setting::Co => (v + dir).clamp(CO_RANGE.0, CO_RANGE.1),
        Setting::Ppt => ((v + 5 * dir) / 5 * 5).clamp(PPT_RANGE.0, PPT_RANGE.1),
    }
}

pub fn text(s: Setting, v: i32) -> String {
    match s {
        Setting::Co if v > 0 => format!("+{v}"),
        Setting::Co => v.to_string(),
        Setting::Ppt => format!("{v} W"),
    }
}
