//! Steam games installed with SteamCMD, Valve's own command-line client, so
//! no Steam window opens: the download runs hidden with exact progress, can be
//! paused, resumed and cancelled, and the game is handed to the Steam client
//! (its install record moved into the library) when it's done. Steam itself
//! still runs the game.
//!
//! SteamCMD is downloaded once from Valve into `%LOCALAPPDATA%\Hearth\
//! steamcmd`. Signing in happens in SteamCMD's own window (the player types
//! the password and Steam Guard there); SteamCMD keeps its own saved login,
//! so Hearth never sees the password.

use std::collections::HashMap;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::system;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
const ZIP_URL: &str = "https://steamcdn-a.akamaihd.net/client/installer/steamcmd.zip";

fn dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Hearth").join("steamcmd"))
}

// ----- setup and sign-in -----

/// SteamCMD has a saved login for this account.
pub fn signed_in() -> bool {
    let (Some(d), Some(acct)) = (dir(), crate::library::steam_account()) else { return false };
    let Ok(text) = std::fs::read_to_string(d.join("config").join("config.vdf")) else { return false };
    text.contains("\"ConnectCache\"") && text.to_lowercase().contains(&format!("\"{}\"", acct.to_lowercase()))
}

/// Download and unpack SteamCMD, then let it update itself (blocking: a minute or two).
fn ensure() -> Result<PathBuf, String> {
    let d = dir().ok_or("no LOCALAPPDATA")?;
    let exe = d.join("steamcmd.exe");
    if !exe.is_file() {
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let zip = d.join("steamcmd.zip");
        system::log("steamcmd: downloading SteamCMD from Valve");
        let ok = Command::new("curl.exe")
            .args(["-sfL", "--max-time", "300", "-o"])
            .arg(&zip)
            .arg(ZIP_URL)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err("couldn't download SteamCMD".into());
        }
        let ok = Command::new("tar.exe").arg("-xf").arg(&zip).arg("-C").arg(&d).creation_flags(CREATE_NO_WINDOW).status().is_ok_and(|s| s.success());
        let _ = std::fs::remove_file(&zip);
        if !ok || !exe.is_file() {
            return Err("couldn't unpack SteamCMD".into());
        }
    }
    if !d.join("steamerrorreporter.exe").is_file() {
        // First run: SteamCMD fetches the rest of itself.
        system::log("steamcmd: first run (updating itself)");
        let _ = Command::new(&exe).args(["+quit"]).creation_flags(CREATE_NO_WINDOW).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    Ok(exe)
}

/// Set SteamCMD up if needed, then open its window to sign in (blocking until
/// the window closes). Ok: the account name.
pub fn sign_in() -> Result<String, String> {
    let acct = crate::library::steam_account().ok_or("sign in to Steam first")?;
    if !acct.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Steam's account name looks unusual; sign in with SteamCMD yourself".into());
    }
    let exe = ensure()?;
    system::log("steamcmd: sign-in window opened");
    // Through cmd, so the window stays open to show why when the sign-in fails.
    let d = dir().ok_or("no LOCALAPPDATA")?;
    let script = window_script(&exe, &acct, &d.join("config").join("config.vdf"), true);
    Command::new("cmd.exe").arg("/c").raw_arg(format!("\"{script}\"")).creation_flags(CREATE_NEW_CONSOLE).status().map_err(|e| e.to_string())?;
    if signed_in() {
        system::log("steamcmd: signed in");
        Ok(acct)
    } else {
        Err("Steam didn't accept it; try again from Settings \u{203A} Launchers \u{203A} Steam sign-in".into())
    }
}

/// The sign-in window's command line for `cmd /c`: a hint, SteamCMD's sign-in, and,
/// when no login was saved, a pause so its message can be read.
fn window_script(exe: &Path, acct: &str, cfg: &Path, pause: bool) -> String {
    format!(
        "title Steam sign-in for Hearth & echo Type your Steam password, then Enter (it doesn't show as you type). & echo. & \"{}\" +login {} +quit & findstr /c:\"ConnectCache\" \"{}\" >nul 2>nul || (echo. & echo The sign-in didn't work: see the message above. Press any key to go back.{})",
        exe.display(),
        acct,
        cfg.display(),
        if pause { " & pause >nul" } else { "" }
    )
}

/// Forget SteamCMD's saved login.
pub fn sign_out() {
    if let Some(d) = dir() {
        let _ = std::fs::remove_file(d.join("config").join("config.vdf"));
    }
}

// ----- where games go -----

/// Where new Steam games go: the setting (a Steam library folder), else the
/// library on the drive with the most free space.
pub fn library_root() -> Option<PathBuf> {
    let libs = crate::library::steam_libraries();
    let set = crate::prefs::steam_dir();
    if let Some(l) = libs.iter().find(|l| !set.is_empty() && l.to_string_lossy().eq_ignore_ascii_case(&set)) {
        return Some(l.clone());
    }
    libs.into_iter().max_by_key(|l| crate::gog::free_space(l).unwrap_or(0))
}

// ----- downloads -----

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Waiting,
    Preparing,
    Downloading,
    Verifying,
    Finishing,
    Paused,
    Done,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub appid: u32,
    pub name: String,
    pub state: State,
    pub done: u64,
    pub total: u64,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.total == 0 { 0.0 } else { (self.done as f64 / self.total as f64).clamp(0.0, 1.0) as f32 }
    }

    pub fn active(&self) -> bool {
        matches!(self.state, State::Waiting | State::Preparing | State::Downloading | State::Verifying | State::Finishing)
    }
}

static JOBS: Mutex<Vec<Progress>> = Mutex::new(Vec::new());
static WORKER: AtomicBool = AtomicBool::new(false);
/// appid → 1 pause, 2 cancel.
static STOP: Mutex<Option<HashMap<u32, u8>>> = Mutex::new(None);
static FINISHED: Mutex<Vec<Progress>> = Mutex::new(Vec::new());

fn set(appid: u32, f: impl FnOnce(&mut Progress)) {
    if let Some(p) = JOBS.lock().unwrap().iter_mut().find(|p| p.appid == appid) {
        f(p);
    }
}

fn stop_of(appid: u32) -> u8 {
    STOP.lock().unwrap().as_ref().and_then(|m| m.get(&appid).copied()).unwrap_or(0)
}

/// A download's state: running or queued here, or left unfinished earlier (paused).
pub fn status(appid: u32) -> Option<Progress> {
    if let Some(p) = JOBS.lock().unwrap().iter().find(|p| p.appid == appid) {
        return Some(p.clone());
    }
    partials().remove(&appid).map(|(name, _, _)| Progress { appid, name, state: State::Paused, done: 0, total: 0 })
}

pub fn any_active() -> bool {
    JOBS.lock().unwrap().iter().any(|p| p.active())
}

/// Every download here, and those left unfinished earlier (paused).
pub fn all() -> Vec<Progress> {
    let mut v = JOBS.lock().unwrap().clone();
    for (appid, (name, _, _)) in partials() {
        if !v.iter().any(|p| p.appid == appid) {
            v.push(Progress { appid, name, state: State::Paused, done: 0, total: 0 });
        }
    }
    v
}

/// Downloads that ended (done or failed) since last asked.
pub fn take_finished() -> Vec<Progress> {
    std::mem::take(&mut *FINISHED.lock().unwrap())
}

/// Queue a game (or resume it).
pub fn install(appid: u32, name: &str) {
    let mut jobs = JOBS.lock().unwrap();
    STOP.lock().unwrap().get_or_insert_with(HashMap::new).remove(&appid);
    match jobs.iter_mut().find(|p| p.appid == appid) {
        Some(p) if p.active() => return,
        Some(p) => p.state = State::Waiting,
        None => jobs.push(Progress { appid, name: name.into(), state: State::Waiting, done: 0, total: 0 }),
    }
    drop(jobs);
    if !WORKER.swap(true, Ordering::SeqCst) {
        std::thread::spawn(worker);
    }
}

pub fn pause(appid: u32) {
    STOP.lock().unwrap().get_or_insert_with(HashMap::new).insert(appid, 1);
    set(appid, |p| {
        if p.state == State::Waiting {
            p.state = State::Paused;
        }
    });
}

/// Stop and delete what was downloaded (only a folder this download made).
pub fn cancel(appid: u32) {
    let running = JOBS.lock().unwrap().iter().any(|p| p.appid == appid && p.active() && p.state != State::Waiting);
    if running {
        STOP.lock().unwrap().get_or_insert_with(HashMap::new).insert(appid, 2);
    } else {
        JOBS.lock().unwrap().retain(|p| p.appid != appid);
        remove_partial(appid);
    }
}

fn worker() {
    loop {
        let next = JOBS.lock().unwrap().iter().find(|p| p.state == State::Waiting).map(|p| (p.appid, p.name.clone()));
        let Some((appid, name)) = next else {
            WORKER.store(false, Ordering::SeqCst);
            // A job queued just as this one finished.
            if JOBS.lock().unwrap().iter().any(|p| p.state == State::Waiting) && !WORKER.swap(true, Ordering::SeqCst) {
                continue;
            }
            return;
        };
        set(appid, |p| p.state = State::Preparing);
        let r = run(appid, &name);
        let stop = stop_of(appid);
        STOP.lock().unwrap().get_or_insert_with(HashMap::new).remove(&appid);
        let mut jobs = JOBS.lock().unwrap();
        let Some(i) = jobs.iter().position(|p| p.appid == appid) else { continue };
        match (r, stop) {
            (_, 2) => {
                jobs.remove(i);
                drop(jobs);
                remove_partial(appid);
            }
            (_, 1) => jobs[i].state = State::Paused,
            (Ok(()), _) => {
                jobs[i].state = State::Done;
                let p = jobs.remove(i);
                FINISHED.lock().unwrap().push(p);
            }
            (Err(e), _) => {
                system::log(&format!("steamcmd: {name}: {e}"));
                jobs[i].state = State::Failed(e);
                let p = jobs[i].clone();
                FINISHED.lock().unwrap().push(p);
            }
        }
    }
}

/// One download: SteamCMD into `<library>\steamapps\common\<installdir>`, then
/// the install record moved where the Steam client reads it.
fn run(appid: u32, name: &str) -> Result<(), String> {
    // Not started while a game runs or outside the night window.
    if !crate::downloads::wait_while_held(|| stop_of(appid) != 0) {
        return Err("stopped".into());
    }
    let exe = ensure()?;
    let acct = crate::library::steam_account().ok_or("sign in to Steam first")?;
    let (lib, game_dir, made) = match partials().remove(&appid) {
        Some((_, dir, made)) => (lib_of(&dir).ok_or("its folder isn't in a Steam library")?, dir, made),
        None => {
            let lib = library_root().ok_or("no Steam library folder")?;
            if crate::library::steam_libraries().iter().any(|l| l.join("steamapps").join(format!("appmanifest_{appid}.acf")).is_file()) {
                return Err("Steam already has it (installed or downloading)".into());
            }
            let folder = crate::library::steam_installdir(appid).unwrap_or_else(|| folder_name(name));
            let dir = lib.join("steamapps").join("common").join(folder);
            let made = !dir.exists();
            (lib, dir, made)
        }
    };
    std::fs::create_dir_all(&game_dir).map_err(|e| e.to_string())?;
    save_partial(appid, name, &game_dir, made);
    system::log(&format!("steamcmd: installing {name} ({appid}) to {}", game_dir.display()));
    let mut child = Command::new(&exe)
        .args(["+@ShutdownOnFailedCommand", "1", "+@NoPromptForPassword", "1", "+@sSteamCmdForcePlatformType", "windows", "+force_install_dir"])
        .arg(&game_dir)
        .args(["+login", &acct, "+app_update", &appid.to_string(), "+quit"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    end_with_us(&child);
    let mut out = child.stdout.take().ok_or("no output")?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let tx_log = tx.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut line = Vec::new();
        while let Ok(n) = out.read(&mut buf) {
            if n == 0 {
                break;
            }
            for &b in &buf[..n] {
                if b == b'\n' || b == b'\r' {
                    if !line.is_empty() {
                        let _ = tx.send(String::from_utf8_lossy(&line).into_owned());
                        line.clear();
                    }
                } else {
                    line.push(b);
                }
            }
        }
        if !line.is_empty() {
            let _ = tx.send(String::from_utf8_lossy(&line).into_owned());
        }
    });
    let mut result: Option<Result<(), String>> = None;
    let mut suspended = false;
    // Piped output arrives in large blocks; SteamCMD's console log has the same
    // lines every couple of seconds. Read what it adds from here on.
    let console = dir().map(|d| d.join("logs").join("console_log.txt"));
    let mut at = console.as_ref().and_then(|c| std::fs::metadata(c).ok()).map_or(0, |m| m.len());
    loop {
        for l in console.as_deref().map(|c| new_lines(c, &mut at)).unwrap_or_default() {
            let tx2 = l.split_once("] ").map_or(l.as_str(), |(_, r)| r).to_string();
            let _ = tx_log.send(tx2);
        }
        while let Ok(l) = rx.try_recv() {
            match parse(&l) {
                Some(Line::Progress(st, done, total)) => set(appid, |p| {
                    p.state = st;
                    p.done = done;
                    p.total = total;
                }),
                Some(Line::Success) => result = Some(Ok(())),
                Some(Line::Error(e)) => result = Some(Err(e)),
                None => {}
            }
        }
        // Frozen while downloads are held (a game runs, or outside the night window).
        let want = crate::downloads::held();
        if want != suspended {
            suspended = suspend(&child, want);
        }
        if stop_of(appid) != 0 {
            let _ = child.kill();
            let _ = child.wait();
            return Err("stopped".into());
        }
        if let Ok(Some(_)) = child.try_wait() {
            // The rest of the output.
            std::thread::sleep(std::time::Duration::from_millis(200));
            while let Ok(l) = rx.try_recv() {
                match parse(&l) {
                    Some(Line::Success) => result = Some(Ok(())),
                    Some(Line::Error(e)) => result = Some(Err(e)),
                    _ => {}
                }
            }
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    match result {
        Some(Ok(())) => {
            set(appid, |p| p.state = State::Finishing);
            hand_over(appid, &lib, &game_dir, made)?;
            forget_partial(appid);
            system::log(&format!("steamcmd: {name} installed"));
            Ok(())
        }
        Some(Err(e)) => Err(e),
        None => Err("SteamCMD stopped without finishing; A tries again".into()),
    }
}

#[link(name = "ntdll")]
extern "system" {
    fn NtSuspendProcess(h: isize) -> i32;
    fn NtResumeProcess(h: isize) -> i32;
}

/// Freeze or thaw SteamCMD (it stops downloading while frozen). Returns the state now.
fn suspend(child: &std::process::Child, on: bool) -> bool {
    use std::os::windows::io::AsRawHandle;
    let h = child.as_raw_handle() as isize;
    let r = unsafe { if on { NtSuspendProcess(h) } else { NtResumeProcess(h) } };
    system::log(&format!("steamcmd: download {} ({r})", if on { "held" } else { "continues" }));
    if r < 0 { !on } else { on }
}

/// Lines added to a log file since `at` (moved on past them).
fn new_lines(p: &Path, at: &mut u64) -> Vec<String> {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(p) else { return Vec::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if len < *at {
        *at = 0;
    }
    if len == *at || f.seek(SeekFrom::Start(*at)).is_err() {
        return Vec::new();
    }
    let mut b = Vec::new();
    let _ = f.read_to_end(&mut b);
    // Only whole lines; the rest next time.
    let end = b.iter().rposition(|&c| c == b'\n').map_or(0, |i| i + 1);
    *at += end as u64;
    String::from_utf8_lossy(&b[..end]).lines().map(str::to_string).collect()
}

/// Put SteamCMD in a job that Windows closes when the home screen ends, however it
/// ends, so a download never runs on unseen (resuming would then clash with it).
fn end_with_us(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::*;
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let job = *JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const _, std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
        job as usize
    });
    if job != 0 && unsafe { AssignProcessToJobObject(job as _, child.as_raw_handle() as _) } == 0 {
        system::log("steamcmd: couldn't tie SteamCMD to the home screen");
    }
}

enum Line {
    Progress(State, u64, u64),
    Success,
    Error(String),
}

/// Read one line of SteamCMD's output.
fn parse(l: &str) -> Option<Line> {
    let l = l.trim();
    if l.starts_with("Success! App") && l.contains("fully installed") {
        return Some(Line::Success);
    }
    if let Some(rest) = l.strip_prefix("ERROR! ") {
        let why = rest.rsplit_once('(').map(|(_, r)| r.trim_end_matches(')').trim()).filter(|r| !r.is_empty()).unwrap_or(rest);
        return Some(Line::Error(match why {
            "No subscription" => "you don't own it on this account".to_string(),
            "Disk write failure" => "the drive is full or can't be written".to_string(),
            w => w.to_string(),
        }));
    }
    // "Error! App '714010' state is 0x602 after update job." (seen when a second
    // SteamCMD worked on the same game): the files so far stay, so A carries on.
    if l.starts_with("Error! App") && l.contains("after update job") {
        return Some(Line::Error("the download stopped partway; A carries on from there".into()));
    }
    if l.contains("Login Failure") || l.contains("password:") || l.contains("Cached credentials not found") || l.contains("Invalid Password") {
        return Some(Line::Error("sign in to Steam for Hearth again (Settings \u{203A} Launchers)".into()));
    }
    // " Update state (0x61) downloading, progress: 12.34 (1234 / 10000)"
    let rest = l.strip_prefix("Update state (")?;
    let (_, rest) = rest.split_once(") ")?;
    let (what, rest) = rest.split_once(',')?;
    let nums = rest.split_once('(')?.1.trim_end_matches(')');
    let (a, b) = nums.split_once('/')?;
    let (done, total) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    let st = match what.trim() {
        w if w.starts_with("download") => State::Downloading,
        w if w.starts_with("verif") => State::Verifying,
        w if w.starts_with("commit") => State::Finishing,
        _ => State::Preparing,
    };
    Some(Line::Progress(st, done, total))
}

/// Give the game to the Steam client: its install record into the library's
/// steamapps, naming the folder SteamCMD filled.
fn hand_over(appid: u32, lib: &Path, game_dir: &Path, made: bool) -> Result<(), String> {
    let inner = game_dir.join("steamapps");
    let src = inner.join(format!("appmanifest_{appid}.acf"));
    let text = std::fs::read_to_string(&src).map_err(|_| "SteamCMD didn't leave an install record".to_string())?;
    let folder = game_dir.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let text = fix_manifest(&text, &folder);
    std::fs::write(lib.join("steamapps").join(format!("appmanifest_{appid}.acf")), text).map_err(|e| e.to_string())?;
    // SteamCMD's own bookkeeping inside the game folder (only a folder it made).
    if made || inner.join("downloading").exists() || inner.join("temp").exists() {
        let _ = std::fs::remove_dir_all(&inner);
    } else {
        let _ = std::fs::remove_file(&src);
    }
    Ok(())
}

/// The install record with `installdir` set to the folder name.
fn fix_manifest(text: &str, folder: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let t = line.trim_start();
        if t.to_ascii_lowercase().starts_with("\"installdir\"") {
            let indent = &line[..line.len() - t.len()];
            out.push_str(&format!("{indent}\"installdir\"\t\t\"{}\"", folder.replace('"', "")));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn folder_name(name: &str) -> String {
    let s: String = name.chars().filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')).collect();
    let s = s.trim().trim_end_matches('.').to_string();
    if s.is_empty() { "Game".into() } else { s }
}

/// The Steam library a game folder is in (`<lib>\steamapps\common\<game>`).
fn lib_of(game_dir: &Path) -> Option<PathBuf> {
    let common = game_dir.parent()?;
    let steamapps = common.parent()?;
    (common.file_name()?.eq_ignore_ascii_case("common") && steamapps.file_name()?.eq_ignore_ascii_case("steamapps")).then(|| steamapps.parent().map(Path::to_path_buf))?
}

// ----- unfinished downloads (survive a restart; cancel deletes them) -----

fn partial_file() -> Option<PathBuf> {
    dir().map(|d| d.join("..").join("steamcmd-partial.json"))
}

static PARTIALS: Mutex<Option<HashMap<u32, (String, PathBuf, bool)>>> = Mutex::new(None);

/// appid → (name, game folder, whether this download made the folder); read once,
/// then kept (asked for every Steam cover, every frame).
fn partials() -> HashMap<u32, (String, PathBuf, bool)> {
    PARTIALS.lock().unwrap().get_or_insert_with(read_partials).clone()
}

fn read_partials() -> HashMap<u32, (String, PathBuf, bool)> {
    let Some(v) = partial_file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return HashMap::new() };
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| Some((e["appid"].as_u64()? as u32, (e["name"].as_str()?.to_string(), PathBuf::from(e["dir"].as_str()?), e["made"].as_bool().unwrap_or(false)))))
        .collect()
}

fn write_partials(m: &HashMap<u32, (String, PathBuf, bool)>) {
    *PARTIALS.lock().unwrap() = Some(m.clone());
    let v: Vec<serde_json::Value> = m.iter().map(|(id, (n, d, made))| serde_json::json!({ "appid": id, "name": n, "dir": d, "made": made })).collect();
    if let Some(f) = partial_file() {
        if let Some(p) = f.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let _ = std::fs::write(f, serde_json::Value::Array(v).to_string());
    }
}

fn save_partial(appid: u32, name: &str, dir: &Path, made: bool) {
    let mut m = partials();
    m.insert(appid, (name.to_string(), dir.to_path_buf(), made));
    write_partials(&m);
}

fn forget_partial(appid: u32) {
    let mut m = partials();
    m.remove(&appid);
    write_partials(&m);
}

/// Delete an unfinished download's folder: only one this download made, inside
/// a Steam library's `steamapps\common`, that Steam has no install record for.
fn remove_partial(appid: u32) {
    if let Some((name, d, made)) = partials().remove(&appid) {
        if made && removable(&d, appid) {
            system::log(&format!("steamcmd: deleting cancelled download of {name}: {}", d.display()));
            let _ = std::fs::remove_dir_all(&d);
        }
    }
    forget_partial(appid);
}

fn removable(d: &Path, appid: u32) -> bool {
    lib_of(d).is_some_and(|lib| !lib.join("steamapps").join(format!("appmanifest_{appid}.acf")).is_file()) && d.components().count() >= 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_output() {
        match parse(" Update state (0x61) downloading, progress: 12.34 (1234 / 10000)") {
            Some(Line::Progress(State::Downloading, 1234, 10000)) => {}
            _ => panic!("progress"),
        }
        match parse(" Update state (0x5) verifying install, progress: 50.00 (5 / 10)") {
            Some(Line::Progress(State::Verifying, 5, 10)) => {}
            _ => panic!("verify"),
        }
        assert!(matches!(parse("Success! App '730' fully installed."), Some(Line::Success)));
        match parse("ERROR! Failed to install app '123' (No subscription)") {
            Some(Line::Error(e)) => assert!(e.contains("don't own")),
            _ => panic!("error"),
        }
        assert!(matches!(parse("Logging in user 'x' to Steam Public...FAILED (Login Failure)"), Some(Line::Error(_))));
        assert!(matches!(parse("Error! App '714010' state is 0x602 after update job."), Some(Line::Error(_))));
        assert!(parse("Loading Steam API...OK").is_none());
    }

    #[test]
    fn sign_in_window_runs() {
        // whoami stands in for SteamCMD (it ignores the extra words and prints a line).
        let script = window_script(Path::new("C:\\Windows\\System32\\whoami.exe"), "someone", Path::new("C:\\nonexistent\\config.vdf"), false);
        let out = Command::new("cmd.exe").arg("/c").raw_arg(format!("\"{script}\"")).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("Type your Steam password"), "{text}");
        assert!(text.contains("The sign-in didn't work"), "{text}");
    }

    #[test]
    fn manifests_and_folders() {
        let m = "\"AppState\"\n{\n\t\"appid\"\t\t\"7\"\n\t\"installdir\"\t\t\"Wrong\"\n}\n";
        assert!(fix_manifest(m, "Right Game").contains("\t\"installdir\"\t\t\"Right Game\""));
        assert_eq!(folder_name("Half-Life: Alyx?"), "Half-Life Alyx");
        assert_eq!(lib_of(Path::new("D:\\Games\\steamapps\\common\\Foo")), Some(PathBuf::from("D:\\Games")));
        assert_eq!(lib_of(Path::new("D:\\Games\\Foo")), None);
        assert!(!removable(Path::new("D:\\Games\\Foo"), 7));
    }
}

// ----- the setting, cached (read every frame) -----

/// 0: not read yet, 1: Hearth installs Steam games, 2: Steam's window does.
static HERE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn installs_here() -> bool {
    match HERE.load(Ordering::Relaxed) {
        0 => {
            let on = crate::prefs::steam_installs_here();
            HERE.store(if on { 1 } else { 2 }, Ordering::Relaxed);
            on
        }
        v => v == 1,
    }
}

/// Change it; `save` false in test runs (this run only).
pub fn set_installs_here(on: bool, save: bool) {
    HERE.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    if save {
        crate::prefs::set_steam_installs_here(on);
    }
}
