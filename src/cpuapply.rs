//! The processor helper: `hearth.exe --apply-cpu`, run as SYSTEM by the
//! "Hearth CPU" task, which any user may start. AMD's Ryzen Master SDK
//! only works with administrator rights, so the home screen asks this helper:
//! it reads one request from `%ProgramData%\Hearth\cpu\request.txt`, runs
//! the SDK's own command-line tool (AMDRyzenMasterCLI, installed with the SDK
//! under Program Files) and writes what the processor is set to now into
//! `cpu-result\result.txt`, a folder only administrators and SYSTEM can write to.
//!
//! Anything on the PC can write a request, so it is checked strictly: only a
//! read, an all-core Curve Optimizer offset or a power limit (PPT), as plain
//! numbers in a fixed range. Changes last until the PC restarts (they are
//! not written to the BIOS).

use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::netapply::{create_task, real_dir, secure, system32};
use crate::util;

const TASK: &str = "Hearth CPU";
const NO_WINDOW: u32 = 0x0800_0000;

/// Curve Optimizer: all-core offset the helper accepts (the SDK checks the CPU's own range too).
pub const CO_RANGE: (i32, i32) = (-50, 30);
/// Power limit (PPT), watts.
pub const PPT_RANGE: (i32, i32) = (35, 400);

fn request_dir() -> PathBuf {
    util::machine_dir().join("cpu")
}

fn result_dir() -> PathBuf {
    util::machine_dir().join("cpu-result")
}

fn cli() -> PathBuf {
    let pf = std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into());
    PathBuf::from(pf).join("AMD").join("RyzenMasterSDK").join("AMDRyzenMasterCLI").join("bin-prebuilt").join("AMDRyzenMasterCLI.exe")
}

/// Installer: the folders and the task.
pub fn setup(exe: &Path) -> Result<(), String> {
    secure(&request_dir(), &result_dir());
    create_task(TASK, "Reads and applies AMD Ryzen Master settings chosen in the Hearth home screen (Curve Optimizer, power limit).", "--apply-cpu", exe)
}

/// Uninstall: the task and its folders.
pub fn remove() {
    let _ = Command::new(system32("schtasks.exe")).args(["/Delete", "/TN", TASK, "/F"]).creation_flags(NO_WINDOW).output();
    let _ = fs::remove_dir_all(request_dir());
    let _ = fs::remove_dir_all(result_dir());
}

#[derive(Debug, PartialEq)]
enum Req {
    Read,
    Co(i32),
    Ppt(i32),
}

fn parse(text: &str) -> Result<(u64, Req), String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let id = lines.next().and_then(|l| l.strip_prefix("id=")).and_then(|v| v.parse().ok()).ok_or("no request id")?;
    let req = match lines.next().ok_or("empty request")? {
        "read" => Req::Read,
        l => {
            let (k, v) = l.split_once('=').ok_or("unknown request")?;
            let v: i32 = v.parse().map_err(|_| "not a number")?;
            match k {
                "co" if (CO_RANGE.0..=CO_RANGE.1).contains(&v) => Req::Co(v),
                "ppt" if (PPT_RANGE.0..=PPT_RANGE.1).contains(&v) => Req::Ppt(v),
                _ => return Err("value out of range".into()),
            }
        }
    };
    if lines.next().is_some() {
        return Err("one change at a time".into());
    }
    Ok((id, req))
}

/// Run the SDK tool and return what it printed.
fn run_cli(args: &[&str]) -> Result<String, String> {
    let exe = cli();
    if !exe.is_file() {
        return Err("AMD's Ryzen Master SDK isn't installed".into());
    }
    let out = Command::new(&exe)
        .args(args)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| format!("couldn't run Ryzen Master ({e})"))?;
    Ok(String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr))
}

/// The tool's answer without its dotted leader ("SetPPTLimit ...... Success" → "Success").
fn said(text: &str) -> String {
    let l = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let after = l.rsplit_once("..").map_or(l, |(_, r)| r);
    after.trim_start_matches('.').trim().chars().take(160).collect()
}

fn refused(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    ["error", "fail", "invalid", "unsupported", "not supported", "not admin", "restart the machine"].iter().any(|w| t.contains(w))
}

/// "All Core Mode, PSM Offset Value : -15" → -15 (per-core mode has no single value).
fn parse_co(text: &str) -> Option<i32> {
    if !text.contains("All Core") {
        return None;
    }
    text.split("Offset Value").nth(1)?.trim_start_matches([' ', ':']).split_whitespace().next()?.parse().ok()
}

/// "PPT Current Limit : 88.000000 W"
fn parse_watts(text: &str, label: &str) -> Option<f32> {
    let l = text.lines().find(|l| l.contains(label))?;
    l.rsplit_once(':')?.1.trim().trim_end_matches('W').trim().parse().ok()
}

fn read_now() -> String {
    let mut out = String::new();
    if let Ok(t) = run_cli(&["--api", "GetCurveOptimizerStatus"]) {
        match parse_co(&t) {
            Some(v) => out += &format!("co={v}\n"),
            None if t.contains("Per Core") || t.contains("Per-Core") => out += "co=percore\n",
            None => {}
        }
    }
    if let Ok(t) = run_cli(&["--api", "GetPMTableData"]) {
        if let Some(w) = parse_watts(&t, "PPT Current Limit") {
            out += &format!("ppt={w:.0}\n");
        }
        if let Some(w) = parse_watts(&t, "PPT Fused Value") {
            out += &format!("pptfused={w:.0}\n");
        }
    }
    out
}

fn take_request() -> Result<String, &'static str> {
    let path = request_dir().join("request.txt");
    let meta = fs::symlink_metadata(&path).map_err(|_| "No request")?;
    let ok = meta.file_type().is_file() && meta.len() <= 1024;
    let text = if ok { fs::read_to_string(&path).ok() } else { None };
    let _ = fs::remove_file(&path);
    text.ok_or("The request wasn't understood")
}

fn write_result(id: u64, outcome: &Result<(), String>, state: &str) {
    let path = result_dir().join("result.txt");
    let _ = fs::remove_file(&path);
    let head = match outcome {
        Ok(()) => "ok".to_string(),
        Err(e) => format!("error={}", e.replace(['\r', '\n'], " ")),
    };
    if let Ok(mut f) = fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        let _ = f.write_all(format!("id={id}\n{head}\n{state}").as_bytes());
    }
}

/// `--apply-cpu`.
pub fn run() -> i32 {
    if !real_dir(&request_dir()) || !real_dir(&result_dir()) {
        crate::log!("cpu: the request folders aren't set up (or were replaced); reinstall Hearth");
        return 1;
    }
    let text = match take_request() {
        Ok(t) => t,
        Err(e) => {
            crate::log!("cpu: {e}");
            return 1;
        }
    };
    let (id, req) = match parse(&text) {
        Ok(x) => x,
        Err(e) => {
            crate::log!("cpu: rejected a request: {e}");
            let id = text.lines().find_map(|l| l.strip_prefix("id=")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
            write_result(id, &Err(e), "");
            return 1;
        }
    };
    let set = match req {
        Req::Read => None,
        Req::Co(v) => Some(("SetCurveOptimizerForAllCores", v)),
        Req::Ppt(v) => Some(("SetPPTLimit", v)),
    };
    let mut outcome = Ok(());
    if let Some((api, v)) = set {
        crate::log!("cpu: {api} {v}");
        outcome = run_cli(&["--api", api, &v.to_string()]).and_then(|t| if refused(&t) { Err(said(&t)) } else { Ok(()) });
        if let Err(e) = &outcome {
            crate::log!("cpu: refused: {e}");
        }
    }
    let state = read_now();
    if state.is_empty() && outcome.is_ok() {
        outcome = Err("Ryzen Master couldn't read the processor".into());
    }
    write_result(id, &outcome, &state);
    i32::from(outcome.is_err())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_requests_checked() {
        assert_eq!(parse("id=5\nread\n"), Ok((5, Req::Read)));
        assert_eq!(parse("id=5\nco=-15"), Ok((5, Req::Co(-15))));
        assert_eq!(parse("id=5\nppt=88"), Ok((5, Req::Ppt(88))));
        assert!(parse("id=5\nco=-90").is_err());
        assert!(parse("id=5\nppt=88 & calc").is_err());
        assert!(parse("id=5\nco=1\nppt=88").is_err());
        assert!(parse("co=1").is_err());
        assert_eq!(parse_co("GetCurveOptimizerStatus ....... All Core Mode, PSM Offset Value : -15"), Some(-15));
        assert_eq!(parse_watts(" PPT Current Limit : 88.000000 W\n PPT Fused Value : 88.0 W", "PPT Current Limit"), Some(88.0));
        assert_eq!(said("SetPPTLimit ............. Invalid Input"), "Invalid Input");
    }
}
