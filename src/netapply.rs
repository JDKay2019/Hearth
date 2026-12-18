//! The network helper: `hearth.exe --apply-network`, run as SYSTEM by the
//! "Hearth Network" task, which any user may start. It applies one
//! request from `%ProgramData%\Hearth\network\request.txt` (written by the
//! home screen) with netsh, and writes the outcome to `network-result\result.txt`,
//! a folder only administrators and SYSTEM can write to.

use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::netreq;
use crate::util;

const TASK: &str = "Hearth Network";
const NO_WINDOW: u32 = 0x0800_0000;

fn request_dir() -> PathBuf {
    util::machine_dir().join("network")
}

fn result_dir() -> PathBuf {
    util::machine_dir().join("network-result")
}

pub(crate) fn system32(exe: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join("System32").join(exe)
}

/// A real folder, not a link or junction (SYSTEM must not follow one a user planted).
pub(crate) fn real_dir(dir: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}

/// Installer: the folders and who may write to them. Users may add request
/// files but not remove or replace the folder; results only by administrators
/// and SYSTEM (so nothing can be planted where SYSTEM writes).
fn secure_dirs() {
    secure(&request_dir(), &result_dir());
}

/// A request folder (users may add files) and its result folder (only
/// administrators and SYSTEM may write).
pub(crate) fn secure(request: &Path, result: &Path) {
    for dir in [request.to_path_buf(), result.to_path_buf()] {
        if fs::symlink_metadata(&dir).is_ok() && !real_dir(&dir) {
            // A link: remove the link itself (never what it points to).
            let _ = fs::remove_dir(&dir).or_else(|_| fs::remove_file(&dir));
        }
        let _ = fs::create_dir_all(&dir);
    }
    let icacls = |dir: &Path, users: &[&str]| {
        let _ = Command::new(system32("icacls.exe"))
            .arg(dir)
            .args(["/inheritance:r", "/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F"])
            .args(users.iter().map(|u| format!("*S-1-5-32-545:{u}")))
            .creation_flags(NO_WINDOW)
            .output();
    };
    icacls(request, &["(RX,WD)", "(OI)(IO)M"]);
    icacls(result, &["(OI)(CI)RX"]);
}

/// Installer (elevated): the task and its folders.
pub fn setup(exe: &Path) -> Result<(), String> {
    secure_dirs();
    create_task(TASK, "Applies network settings chosen in the Hearth home screen (IP address, DNS, saved Wi-Fi networks).", "--apply-network", exe)
}

/// A task SYSTEM runs and any signed-in user may start.
pub(crate) fn create_task(task: &str, what: &str, arg: &str, exe: &Path) -> Result<(), String> {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    // SYSTEM runs it; Authenticated Users may read and start it (GRGX).
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>{}</Description>
    <SecurityDescriptor>D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;AU)</SecurityDescriptor>
  </RegistrationInfo>
  <Principals><Principal id="System"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>Queue</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <ExecutionTimeLimit>PT2M</ExecutionTimeLimit>
    <Priority>4</Priority>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="System"><Exec><Command>{}</Command><Arguments>{}</Arguments></Exec></Actions>
</Task>
"#,
        esc(what),
        esc(&exe.display().to_string()),
        esc(arg)
    );
    let path = std::env::temp_dir().join(format!("hearth-task-{}.xml", std::process::id()));
    let mut bytes = vec![0xFF, 0xFE];
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let out = Command::new(system32("schtasks.exe"))
        .args(["/Create", "/TN", task, "/XML"])
        .arg(&path)
        .arg("/F")
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| e.to_string());
    let _ = fs::remove_file(&path);
    let out = out?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Uninstall: the task and its folders.
pub fn remove() {
    let _ = Command::new(system32("schtasks.exe")).args(["/Delete", "/TN", TASK, "/F"]).creation_flags(NO_WINDOW).output();
    let _ = fs::remove_dir_all(request_dir());
    let _ = fs::remove_dir_all(result_dir());
}

/// Read the request: a plain small file (no links), then delete it.
fn take_request() -> Result<String, &'static str> {
    let path = request_dir().join("request.txt");
    let meta = fs::symlink_metadata(&path).map_err(|_| "No request")?;
    let ok = meta.file_type().is_file() && meta.len() <= 4096;
    let text = if ok { fs::read_to_string(&path).ok() } else { None };
    let _ = fs::remove_file(&path);
    text.ok_or("The request wasn't understood")
}

fn write_result(id: u64, outcome: &Result<(), String>) {
    let path = result_dir().join("result.txt");
    let _ = fs::remove_file(&path);
    let body = match outcome {
        Ok(()) => format!("id={id}\nok\n"),
        Err(e) => format!("id={id}\nerror={}\n", e.replace(['\r', '\n'], " ")),
    };
    if let Ok(mut f) = fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        let _ = f.write_all(body.as_bytes());
    }
}

/// `--apply-network`.
pub fn run() -> i32 {
    if !real_dir(&request_dir()) || !real_dir(&result_dir()) {
        crate::log!("network: the request folders aren't set up (or were replaced); reinstall Hearth");
        return 1;
    }
    let text = match take_request() {
        Ok(t) => t,
        Err(e) => {
            crate::log!("network: {e}");
            return 1;
        }
    };
    let (id, req) = match netreq::parse(&text) {
        Ok(x) => x,
        Err(e) => {
            crate::log!("network: rejected a request: {e}");
            // The id, if readable, so the home screen hears back.
            let id = text.lines().find_map(|l| l.strip_prefix("id=")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
            write_result(id, &Err(e.to_string()));
            return 1;
        }
    };
    let mut outcome = Ok(());
    for line in netreq::netsh_lines(&req) {
        crate::log!("network: netsh {line}");
        let out = Command::new(system32("netsh.exe")).raw_arg(&line).creation_flags(NO_WINDOW).output();
        match out {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                let said = String::from_utf8_lossy(&o.stdout).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(160).collect::<String>();
                crate::log!("network: failed ({}): {said}", o.status);
                outcome = Err(if said.is_empty() { "Windows refused the change".to_string() } else { format!("Windows refused the change: {said}") });
                break;
            }
            Err(e) => {
                crate::log!("network: couldn't run netsh: {e}");
                outcome = Err("Couldn't run netsh".into());
                break;
            }
        }
    }
    write_result(id, &outcome);
    crate::log!("network: request {id}: {}", if outcome.is_ok() { "done" } else { "failed" });
    i32::from(outcome.is_err())
}
