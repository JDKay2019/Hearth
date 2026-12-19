//! GOG without GOG Galaxy: sign-in (GOG's own sign-in page in the built-in
//! browser), the games you own, and downloads from GOG's content system
//! (generation 2 builds, as Galaxy itself installs them).
//!
//! The account's tokens are kept in %LOCALAPPDATA%\Hearth\gog-auth.bin,
//! encrypted for this Windows user (DPAPI). Games installed here are listed in
//! gog-installed.json beside it; a download in progress keeps its place in a
//! `.hearth-download` file in the game's folder, so it can resume.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::os::windows::fs::FileExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::system;

/// GOG Galaxy's public client id and secret: the ones open-source GOG clients
/// use too. GOG's sign-in page only hands its code to this client.
const CLIENT_ID: &str = "46899977096215655";
const CLIENT_SECRET: &str = "9d85c43b1482497dbbce61f6e4aa173a433796eeae2ca8c5f6129f2dc4de46d9";
const REDIRECT: &str = "https://embed.gog.com/on_login_success?origin=client";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Chunks downloaded at once.
const WORKERS: usize = 6;
/// Marks a game folder as ours while it downloads (and where it got to).
const STATE_FILE: &str = ".hearth-download";
/// The marker file under the product's old name.
const LEGACY_STATE_FILE: &str = ".consolemode-download";

fn dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Hearth"))
}

// ----- sign-in -----

/// GOG's sign-in page, opened in the built-in browser.
pub fn login_url() -> String {
    format!("https://auth.gog.com/auth?client_id={CLIENT_ID}&redirect_uri={}&response_type=code&layout=galaxy", enc(REDIRECT))
}

/// The code from the page GOG's sign-in ends on, once it gets there.
pub fn login_code(url: &str) -> Option<String> {
    if !url.starts_with("https://embed.gog.com/on_login_success") {
        return None;
    }
    let q = url.split_once('?')?.1;
    q.split('&').find_map(|kv| kv.strip_prefix("code=")).map(|c| c.split('#').next().unwrap_or(c).to_string()).filter(|c| !c.is_empty())
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Clone, Default)]
struct Tokens {
    access: String,
    refresh: String,
    /// Unix time the access token stops working.
    expires: u64,
    user: String,
}

static TOKENS: Mutex<Option<Tokens>> = Mutex::new(None);

fn auth_file() -> Option<PathBuf> {
    dir().map(|d| d.join("gog-auth.bin"))
}

fn load_tokens() -> Option<Tokens> {
    let mut t = TOKENS.lock().unwrap();
    if t.is_none() {
        let raw = std::fs::read(auth_file()?).ok()?;
        let v: Value = serde_json::from_slice(&unprotect(&raw)?).ok()?;
        *t = Some(Tokens {
            access: v["access"].as_str()?.into(),
            refresh: v["refresh"].as_str()?.into(),
            expires: v["expires"].as_u64().unwrap_or(0),
            user: v["user"].as_str().unwrap_or("").into(),
        });
    }
    t.clone()
}

fn save_tokens(t: &Tokens) -> bool {
    let Some(path) = auth_file() else { return false };
    let v = serde_json::json!({ "access": t.access, "refresh": t.refresh, "expires": t.expires, "user": t.user });
    let Some(blob) = protect(v.to_string().as_bytes()) else { return false };
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let ok = std::fs::write(&path, blob).is_ok();
    *TOKENS.lock().unwrap() = Some(t.clone());
    ok
}

/// Signed in to GOG here (not GOG Galaxy's own sign-in).
pub fn signed_in() -> bool {
    load_tokens().is_some()
}

/// The GOG user name signed in.
pub fn user() -> Option<String> {
    load_tokens().map(|t| t.user).filter(|u| !u.is_empty())
}

pub fn sign_out() {
    *TOKENS.lock().unwrap() = None;
    if let Some(f) = auth_file() {
        let _ = std::fs::remove_file(f);
    }
    if let Some(d) = dir() {
        let _ = std::fs::remove_file(d.join("gog-owned.json"));
    }
}

fn token_from(v: &Value, user: String) -> Option<Tokens> {
    Some(Tokens {
        access: v["access_token"].as_str()?.into(),
        refresh: v["refresh_token"].as_str()?.into(),
        expires: system::unix_now() + v["expires_in"].as_u64().unwrap_or(3600),
        user,
    })
}

/// Swap the sign-in page's code for tokens; then the user name. Blocking.
pub fn sign_in(code: &str) -> Result<String, String> {
    let url = format!(
        "https://auth.gog.com/token?client_id={CLIENT_ID}&client_secret={CLIENT_SECRET}&grant_type=authorization_code&code={}&redirect_uri={}",
        enc(code),
        enc(REDIRECT)
    );
    let body = http(&url, None).ok_or("GOG didn't answer")?;
    let v: Value = serde_json::from_slice(&body).map_err(|_| "GOG's answer wasn't readable")?;
    let mut t = token_from(&v, String::new()).ok_or("GOG didn't accept the sign-in")?;
    if let Some(u) = http("https://embed.gog.com/userData.json", Some(&t.access)).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        t.user = u["username"].as_str().unwrap_or("").to_string();
    }
    if !save_tokens(&t) {
        return Err("Couldn't save the sign-in".into());
    }
    system::log(&format!("gog: signed in as {}", t.user));
    refresh_owned();
    Ok(t.user)
}

/// A working access token, refreshed when it is about to run out.
fn access() -> Option<String> {
    let t = load_tokens()?;
    if t.expires > system::unix_now() + 120 {
        return Some(t.access);
    }
    let url = format!("https://auth.gog.com/token?client_id={CLIENT_ID}&client_secret={CLIENT_SECRET}&grant_type=refresh_token&refresh_token={}", enc(&t.refresh));
    let v: Value = serde_json::from_slice(&http(&url, None)?).ok()?;
    let n = token_from(&v, t.user.clone())?;
    save_tokens(&n);
    Some(n.access)
}

// ----- owned games -----

fn owned_file() -> Option<PathBuf> {
    dir().map(|d| d.join("gog-owned.json"))
}

/// Games you own on GOG (id, title), as last read from your account; DLC left out.
pub fn owned() -> Vec<(String, String)> {
    let Some(v) = owned_file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return Vec::new() };
    v["games"].as_array().map(|a| a.iter().filter_map(|g| Some((g[0].as_str()?.to_string(), g[1].as_str()?.to_string()))).collect()).unwrap_or_default()
}

/// Every product id you own (games and DLC), to pick a build's DLC depots.
fn owned_ids() -> HashSet<String> {
    owned_file()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()))
        .unwrap_or_default()
}

static OWNED_CHANGED: AtomicBool = AtomicBool::new(false);

/// The owned list changed since last asked (the library should be read again).
pub fn take_owned_changed() -> bool {
    OWNED_CHANGED.swap(false, Ordering::SeqCst)
}

/// Read the owned list from your account again. Blocking.
pub fn refresh_owned() {
    let Some(tok) = access() else { return };
    let Some(v) = http("https://embed.gog.com/user/data/games", Some(&tok)).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return };
    let ids: Vec<String> = v["owned"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n.to_string()).or_else(|| x.as_str().map(str::to_string))).collect()).unwrap_or_default();
    let mut games = Vec::new();
    for part in ids.chunks(50) {
        let url = format!("https://api.gog.com/products?ids={}", part.join(","));
        let Some(list) = http(&url, None).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
        for p in list.as_array().into_iter().flatten() {
            if p["game_type"].as_str() != Some("game") {
                continue;
            }
            let (Some(id), Some(title)) = (p["id"].as_u64(), p["title"].as_str()) else { continue };
            games.push(serde_json::json!([id.to_string(), title]));
        }
    }
    let before = owned();
    let out = serde_json::json!({ "ids": ids, "games": games });
    if let Some(f) = owned_file() {
        let _ = std::fs::write(f, out.to_string());
    }
    system::log(&format!("gog: {} products owned, {} games", ids.len(), games.len()));
    if owned().len() != before.len() {
        OWNED_CHANGED.store(true, Ordering::SeqCst);
    }
}

// ----- installed here -----

#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub args: String,
    pub work_dir: PathBuf,
}

fn installed_file() -> Option<PathBuf> {
    dir().map(|d| d.join("gog-installed.json"))
}

/// GOG games installed by Hearth (their folders still there).
pub fn installed() -> Vec<Installed> {
    let Some(v) = installed_file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return Vec::new() };
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| {
            Some(Installed {
                id: g["id"].as_str()?.into(),
                name: g["name"].as_str()?.into(),
                dir: g["dir"].as_str()?.into(),
                exe: g["exe"].as_str()?.into(),
                args: g["args"].as_str().unwrap_or("").into(),
                work_dir: g["work_dir"].as_str().unwrap_or("").into(),
            })
        })
        .filter(|g| g.exe.is_file())
        .collect()
}

pub fn installed_one(id: &str) -> Option<Installed> {
    installed().into_iter().find(|g| g.id == id)
}

fn save_installed(g: &Installed) {
    let mut all: Vec<Installed> = installed().into_iter().filter(|x| x.id != g.id).collect();
    all.push(g.clone());
    write_installed(&all);
}

fn write_installed(all: &[Installed]) {
    let v: Vec<Value> = all
        .iter()
        .map(|g| serde_json::json!({ "id": g.id, "name": g.name, "dir": g.dir, "exe": g.exe, "args": g.args, "work_dir": g.work_dir }))
        .collect();
    if let Some(f) = installed_file() {
        let _ = std::fs::write(f, Value::Array(v).to_string());
    }
}

/// Where new GOG games go: the setting, else `Games\GOG` on the fixed drive
/// with the most free space.
pub fn library_root() -> PathBuf {
    let set = crate::prefs::gog_dir();
    if !set.is_empty() {
        return PathBuf::from(set);
    }
    crate::shell::drives()
        .into_iter()
        .filter(|(_, label, _, _)| label != "USB drive")
        .max_by_key(|(_, _, free, _)| *free)
        .map(|(root, _, _, _)| root.join("Games").join("GOG"))
        .unwrap_or_else(|| PathBuf::from("C:\\Games\\GOG"))
}

/// Free space on the drive of `p`.
pub fn free_space(p: &Path) -> Option<u64> {
    let mut root = p;
    while let Some(up) = root.parent() {
        root = up;
    }
    let w = crate::shell::wide(&root.to_string_lossy());
    let mut free = 0u64;
    (unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(free)
}

// ----- downloads -----

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Waiting,
    Preparing,
    Downloading,
    Finishing,
    Paused,
    Done,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub id: String,
    pub name: String,
    pub state: State,
    /// Compressed bytes: got so far, and in all.
    pub done: u64,
    pub total: u64,
    /// Bytes a second, lately.
    pub speed: u64,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.total == 0 { 0.0 } else { (self.done as f64 / self.total as f64) as f32 }
    }

    /// "Installing 42%", "Waiting", "Paused 42%"…
    pub fn label(&self) -> String {
        let pct = (self.fraction() * 100.0).floor() as u32;
        match &self.state {
            State::Waiting => "Waiting to install".into(),
            State::Preparing => "Getting ready\u{2026}".into(),
            State::Downloading => format!("Installing {pct}%"),
            State::Finishing => "Finishing\u{2026}".into(),
            State::Paused => format!("Paused at {pct}%"),
            State::Done => "Installed".into(),
            State::Failed(e) => format!("Install failed: {e}"),
        }
    }

    pub fn active(&self) -> bool {
        matches!(self.state, State::Waiting | State::Preparing | State::Downloading | State::Finishing)
    }
}

static QUEUE: Mutex<Vec<Progress>> = Mutex::new(Vec::new());
static WORKER: AtomicBool = AtomicBool::new(false);
/// 1: pause the current download, 2: cancel it (and delete what it wrote).
static STOP: AtomicU8 = AtomicU8::new(0);
/// Finished (or failed) since last asked, for a toast and a library refresh.
static FINISHED: Mutex<Vec<Progress>> = Mutex::new(Vec::new());

/// Downloads in progress, waiting, paused or failed.
pub fn status(id: &str) -> Option<Progress> {
    QUEUE.lock().unwrap().iter().find(|p| p.id == id).cloned()
}

pub fn any_active() -> bool {
    QUEUE.lock().unwrap().iter().any(Progress::active)
}

/// Every download here: running, waiting, paused or failed.
pub fn all() -> Vec<Progress> {
    QUEUE.lock().unwrap().clone()
}

pub fn take_finished() -> Vec<Progress> {
    std::mem::take(&mut *FINISHED.lock().unwrap())
}

fn set(id: &str, f: impl FnOnce(&mut Progress)) {
    if let Some(p) = QUEUE.lock().unwrap().iter_mut().find(|p| p.id == id) {
        f(p);
    }
}

/// Install (or resume) a game; it waits its turn behind others.
pub fn install(id: &str, name: &str) {
    {
        let mut q = QUEUE.lock().unwrap();
        match q.iter_mut().find(|p| p.id == id) {
            Some(p) if p.active() => return,
            Some(p) => p.state = State::Waiting,
            None => q.push(Progress { id: id.into(), name: name.into(), state: State::Waiting, done: 0, total: 0, speed: 0 }),
        }
    }
    if !WORKER.swap(true, Ordering::SeqCst) {
        std::thread::spawn(worker);
    }
}

/// Pause the game's download (Install again resumes it), or take it off the queue.
pub fn pause(id: &str) {
    let mut q = QUEUE.lock().unwrap();
    let current = q.iter().position(|p| matches!(p.state, State::Preparing | State::Downloading));
    match q.iter_mut().position(|p| p.id == id) {
        Some(i) if Some(i) == current => STOP.store(1, Ordering::SeqCst),
        Some(i) => q[i].state = State::Paused,
        None => {}
    }
}

/// Stop the game's download and delete what it wrote.
pub fn cancel(id: &str) {
    let mut q = QUEUE.lock().unwrap();
    let current = q.iter().position(|p| matches!(p.state, State::Preparing | State::Downloading));
    match q.iter().position(|p| p.id == id) {
        Some(i) if Some(i) == current => STOP.store(2, Ordering::SeqCst),
        Some(i) => {
            let p = q.remove(i);
            drop(q);
            remove_partial(&p.id);
        }
        None => {}
    }
}

/// A cancelled download's folder: deleted only if Hearth's marker is in it.
fn remove_partial(id: &str) {
    let Some(d) = partial_dirs().remove(id) else { return };
    if (d.join(STATE_FILE).is_file() || d.join(LEGACY_STATE_FILE).is_file()) && d.starts_with(library_root()) {
        system::log(&format!("gog: deleting cancelled download {}", d.display()));
        let _ = std::fs::remove_dir_all(&d);
    }
    write_partials(&partial_dirs().into_iter().filter(|(k, _)| k != id).collect());
}

/// Folders of downloads not finished (id → folder), so a cancel can find them.
fn partial_dirs() -> HashMap<String, PathBuf> {
    dir()
        .and_then(|d| std::fs::read(d.join("gog-partial.json")).ok())
        .and_then(|b| serde_json::from_slice::<HashMap<String, PathBuf>>(&b).ok())
        .unwrap_or_default()
}

fn write_partials(m: &HashMap<String, PathBuf>) {
    if let Some(d) = dir() {
        let _ = std::fs::write(d.join("gog-partial.json"), serde_json::to_string(m).unwrap_or_default());
    }
}

fn worker() {
    loop {
        let next = QUEUE.lock().unwrap().iter().find(|p| p.state == State::Waiting).map(|p| (p.id.clone(), p.name.clone()));
        let Some((id, name)) = next else {
            WORKER.store(false, Ordering::SeqCst);
            // Something added between the look and the flag: go on.
            if QUEUE.lock().unwrap().iter().any(|p| p.state == State::Waiting) && !WORKER.swap(true, Ordering::SeqCst) {
                continue;
            }
            return;
        };
        STOP.store(0, Ordering::SeqCst);
        set(&id, |p| p.state = State::Preparing);
        system::log(&format!("gog: installing {name} ({id})"));
        let r = run_install(&id, &name);
        let stop = STOP.swap(0, Ordering::SeqCst);
        let state = match r {
            Ok(()) => State::Done,
            Err(_) if stop == 1 => State::Paused,
            Err(_) if stop == 2 => {
                QUEUE.lock().unwrap().retain(|p| p.id != id);
                remove_partial(&id);
                system::log(&format!("gog: {name} cancelled"));
                continue;
            }
            Err(e) => State::Failed(e),
        };
        system::log(&format!("gog: {name}: {state:?}"));
        set(&id, |p| {
            p.state = state.clone();
            p.speed = 0;
        });
        if matches!(state, State::Done | State::Failed(_)) {
            let p = status(&id);
            if state == State::Done {
                QUEUE.lock().unwrap().retain(|p| p.id != id);
            }
            FINISHED.lock().unwrap().extend(p);
        }
    }
}

/// One file of the game, and where its chunks go.
struct FileJob {
    path: PathBuf,
    size: u64,
    chunks: Vec<Chunk>,
    product: String,
}

#[derive(Clone)]
struct Chunk {
    md5: String,
    zmd5: String,
    size: u64,
    zsize: u64,
}

/// A small file kept inside the depot's container file (newer builds).
struct Small {
    path: PathBuf,
    container: usize,
    offset: u64,
    size: u64,
}

fn run_install(id: &str, name: &str) -> Result<(), String> {
    let tok = access().ok_or("not signed in to GOG")?;
    // The newest public generation-2 build for Windows.
    let builds = json(&http(&format!("https://content-system.gog.com/products/{id}/os/windows/builds?generation=2"), Some(&tok)).ok_or("GOG didn't list the game's builds")?)?;
    let build = builds["items"]
        .as_array()
        .and_then(|a| a.iter().find(|b| b["generation"].as_u64() == Some(2) && b["branch"].is_null()))
        .ok_or("only GOG Galaxy can install this game")?;
    let build_id = build["build_id"].as_str().map(str::to_string).or_else(|| build["build_id"].as_u64().map(|n| n.to_string())).unwrap_or_default();
    let meta = zjson(&http(build["link"].as_str().ok_or("no build link")?, None).ok_or("couldn't read the build")?)?;
    let folder = meta["installDirectory"].as_str().filter(|s| !s.is_empty()).unwrap_or(name);
    let folder: String = folder.chars().filter(|c| !"<>:\"/\\|?*".contains(*c)).collect();
    let root = library_root().join(folder.trim());

    // Depots: the game's and owned DLC's, English or any language, 64-bit or any.
    let owned = owned_ids();
    let mut manifests = Vec::new();
    for d in meta["depots"].as_array().into_iter().flatten() {
        let product = d["productId"].as_str().unwrap_or(id).to_string();
        let langs: Vec<&str> = d["languages"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let lang_ok = langs.is_empty() || langs.iter().any(|l| *l == "*" || l.starts_with("en") || l.eq_ignore_ascii_case("english"));
        let bits_ok = d["osBitness"].as_array().is_none_or(|a| a.iter().any(|b| b.as_str() == Some("64")));
        if lang_ok && bits_ok && (product == id || owned.contains(&product)) {
            if let Some(m) = d["manifest"].as_str() {
                manifests.push((m.to_string(), product));
            }
        }
    }
    if let Some(m) = meta["offlineDepot"]["manifest"].as_str() {
        manifests.push((m.to_string(), meta["offlineDepot"]["productId"].as_str().unwrap_or(id).to_string()));
    }
    if manifests.is_empty() {
        return Err("the build has no files for Windows".into());
    }

    let mut files: Vec<FileJob> = Vec::new();
    let mut smalls: Vec<Small> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for (hash, product) in &manifests {
        if STOP.load(Ordering::SeqCst) != 0 {
            return Err("stopped".into());
        }
        let m = zjson(&http(&meta_url(hash), None).ok_or("couldn't read the file list")?)?;
        let depot = &m["depot"];
        // The container of small files: needed only for a file without chunks of its own.
        let sfc: Vec<Chunk> = depot["smallFilesContainer"]["chunks"].as_array().into_iter().flatten().filter_map(chunk).collect();
        let mut container: Option<usize> = None;
        for item in depot["items"].as_array().into_iter().flatten() {
            let Some(rel) = item["path"].as_str().and_then(safe_path) else { continue };
            match item["type"].as_str() {
                Some("DepotDirectory") => dirs.push(root.join(rel)),
                Some("DepotFile") => {
                    // Support files (installers of redistributables) aren't needed to play.
                    if item["flags"].as_array().is_some_and(|f| f.iter().any(|x| x.as_str() == Some("support"))) {
                        continue;
                    }
                    let chunks: Vec<Chunk> = item["chunks"].as_array().into_iter().flatten().filter_map(chunk).collect();
                    match &item["sfcRef"] {
                        r if chunks.is_empty() && r.is_object() && !sfc.is_empty() => smalls.push(Small {
                            path: root.join(rel),
                            container: *container.get_or_insert_with(|| {
                                files.push(FileJob {
                                    path: root.join(format!(".hearth-sfc-{}", files.len())),
                                    size: sfc.iter().map(|c| c.size).sum(),
                                    chunks: sfc.clone(),
                                    product: product.clone(),
                                });
                                files.len() - 1
                            }),
                            offset: r["offset"].as_u64().unwrap_or(0),
                            size: r["size"].as_u64().unwrap_or(0),
                        }),
                        _ => files.push(FileJob { path: root.join(rel), size: chunks.iter().map(|c| c.size).sum(), chunks, product: product.clone() }),
                    }
                }
                _ => {}
            }
        }
    }

    let total: u64 = files.iter().flat_map(|f| f.chunks.iter()).map(|c| c.zsize).sum();
    let disk: u64 = files.iter().map(|f| f.size).sum::<u64>() + smalls.iter().map(|s| s.size).sum::<u64>();
    std::fs::create_dir_all(&root).map_err(|e| format!("couldn't make {}: {e}", root.display()))?;
    let mut partial = partial_dirs();
    partial.insert(id.to_string(), root.clone());
    write_partials(&partial);

    // Resume: chunks already written for this build.
    // A download begun under the old name (ConsoleMode) resumes.
    let _ = std::fs::rename(root.join(LEGACY_STATE_FILE), root.join(STATE_FILE));
    let state_path = root.join(STATE_FILE);
    let header = format!("build {build_id}");
    let mut done_chunks: HashSet<usize> = HashSet::new();
    let old = std::fs::read_to_string(&state_path).unwrap_or_default();
    let resuming = old.lines().next() == Some(header.as_str());
    if resuming {
        done_chunks = old.lines().skip(1).filter_map(|l| l.parse().ok()).collect();
    } else {
        std::fs::write(&state_path, format!("{header}\n")).map_err(|e| e.to_string())?;
    }
    let need = if resuming { 0 } else { disk };
    if let Some(free) = free_space(&root) {
        if free < need + 512 * 1024 * 1024 {
            return Err(format!("needs {} free on {}", size_text(need), root.components().next().map(|c| c.as_os_str().to_string_lossy().to_string()).unwrap_or_default()));
        }
    }

    for d in &dirs {
        let _ = std::fs::create_dir_all(d);
    }
    // Every file at its full size, so chunks can land anywhere in it.
    let mut jobs: Vec<(usize, u64, Chunk)> = Vec::new();
    for (fi, f) in files.iter().enumerate() {
        if let Some(p) = f.path.parent() {
            std::fs::create_dir_all(p).map_err(|e| format!("couldn't make {}: {e}", p.display()))?;
        }
        let fresh = !resuming || std::fs::metadata(&f.path).map_or(true, |m| m.len() != f.size);
        if fresh {
            let file = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&f.path).map_err(|e| format!("couldn't write {}: {e}", f.path.display()))?;
            file.set_len(f.size).map_err(|e| e.to_string())?;
        }
        let mut at = 0;
        for c in &f.chunks {
            jobs.push((fi, at, c.clone()));
            at += c.size;
        }
        // A re-made file loses what it had: its chunks are needed again.
        if fresh && resuming {
            let first = jobs.len() - f.chunks.len();
            for j in first..jobs.len() {
                done_chunks.remove(&j);
            }
        }
    }
    let already: u64 = done_chunks.iter().filter_map(|j| jobs.get(*j)).map(|(_, _, c)| c.zsize).sum();
    set(id, |p| {
        p.state = State::Downloading;
        p.total = total;
        p.done = already;
    });

    // Download links, per product (DLC have their own).
    let products: HashSet<String> = files.iter().map(|f| f.product.clone()).collect();
    let mut links = HashMap::new();
    for p in &products {
        links.insert(p.clone(), secure_link(p, &tok)?);
    }
    let links = Mutex::new(links);
    let state = Mutex::new(std::fs::OpenOptions::new().append(true).open(&state_path).map_err(|e| e.to_string())?);
    let next = AtomicUsize::new(0);
    let got = AtomicU64::new(already);
    let failed: Mutex<Option<String>> = Mutex::new(None);
    let started = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..WORKERS {
            s.spawn(|| loop {
                if STOP.load(Ordering::SeqCst) != 0 || failed.lock().unwrap().is_some() {
                    return;
                }
                let j = next.fetch_add(1, Ordering::SeqCst);
                let Some((fi, at, c)) = jobs.get(j) else { return };
                if done_chunks.contains(&j) {
                    continue;
                }
                let f = &files[*fi];
                // Held while a game runs or outside the night window; paced by the speed limit.
                let stopped = || STOP.load(Ordering::SeqCst) != 0 || failed.lock().unwrap().is_some();
                if !crate::downloads::wait_while_held(stopped) {
                    return;
                }
                crate::downloads::pace(c.zsize, stopped);
                if stopped() {
                    return;
                }
                match fetch_chunk(&links, &f.product, &tok, c) {
                    Ok(data) => {
                        let w = std::fs::OpenOptions::new().write(true).open(&f.path).and_then(|file| file.seek_write(&data, *at).map(|_| ()));
                        if let Err(e) = w {
                            *failed.lock().unwrap() = Some(format!("couldn't write {}: {e}", f.path.display()));
                            return;
                        }
                        let _ = writeln!(state.lock().unwrap(), "{j}");
                        let n = got.fetch_add(c.zsize, Ordering::SeqCst) + c.zsize;
                        let secs = started.elapsed().as_secs_f64().max(0.5);
                        set(id, |p| {
                            p.done = n;
                            p.speed = ((n - already) as f64 / secs) as u64;
                        });
                    }
                    Err(e) => {
                        *failed.lock().unwrap() = Some(e);
                        return;
                    }
                }
            });
        }
    });
    if STOP.load(Ordering::SeqCst) != 0 {
        return Err("stopped".into());
    }
    if let Some(e) = failed.into_inner().unwrap() {
        return Err(e);
    }

    // Small files out of their container; then the containers go.
    set(id, |p| p.state = State::Finishing);
    for sm in &smalls {
        let src = std::fs::File::open(&files[sm.container].path).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; sm.size as usize];
        src.seek_read(&mut buf, sm.offset).map_err(|e| e.to_string())?;
        if let Some(p) = sm.path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        std::fs::write(&sm.path, &buf).map_err(|e| format!("couldn't write {}: {e}", sm.path.display()))?;
    }
    for f in &files {
        if f.path.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".hearth-sfc-") || n.to_string_lossy().starts_with(".consolemode-sfc-")) {
            let _ = std::fs::remove_file(&f.path);
        }
    }

    // How to start it: the primary play task in goggame-<id>.info.
    let (exe, args, work) = play_task(&root, id).ok_or("the game has no program to start")?;
    save_installed(&Installed { id: id.into(), name: name.into(), dir: root.clone(), exe, args, work_dir: work });
    let _ = std::fs::remove_file(&state_path);
    let mut partial = partial_dirs();
    partial.remove(id);
    write_partials(&partial);
    Ok(())
}

fn chunk(c: &Value) -> Option<Chunk> {
    Some(Chunk {
        md5: c["md5"].as_str()?.into(),
        zmd5: c["compressedMd5"].as_str()?.into(),
        size: c["size"].as_u64()?,
        zsize: c["compressedSize"].as_u64()?,
    })
}

/// A depot path made safe to join under the game's folder ("bin\\x64\\a.exe").
fn safe_path(p: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in p.split(['\\', '/']) {
        match part {
            "" | "." => {}
            ".." => return None,
            x if x.contains(':') => return None,
            x => out.push(x),
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Where GOG keeps a manifest or chunk: "ab/cd/abcd…".
fn galaxy_path(hash: &str) -> String {
    if hash.len() < 4 {
        return hash.to_string();
    }
    format!("{}/{}/{hash}", &hash[..2], &hash[2..4])
}

fn meta_url(hash: &str) -> String {
    format!("https://cdn.gog.com/content-system/v2/meta/{}", galaxy_path(hash))
}

/// A download address for a product's chunks: (url format, parameters).
fn secure_link(product: &str, tok: &str) -> Result<(String, serde_json::Map<String, Value>), String> {
    let v = json(&http(&format!("https://content-system.gog.com/products/{product}/secure_link?generation=2&path=/&_version=2"), Some(tok)).ok_or("GOG didn't give a download link")?)?;
    let best = v["urls"]
        .as_array()
        .and_then(|a| a.iter().filter(|u| !u["fallback_only"].as_bool().unwrap_or(false)).max_by_key(|u| u["priority"].as_i64().unwrap_or(0)).or_else(|| a.first()))
        .ok_or("GOG gave no download link")?;
    let format = best["url_format"].as_str().ok_or("download link without a format")?.to_string();
    let params = best["parameters"].as_object().cloned().unwrap_or_default();
    Ok((format, params))
}

fn chunk_url(link: &(String, serde_json::Map<String, Value>), zmd5: &str) -> String {
    let (format, params) = link;
    let mut url = format.clone();
    for (k, v) in params {
        let mut val = match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if k == "path" {
            val = format!("{val}/{}", galaxy_path(zmd5));
        }
        url = url.replace(&format!("{{{k}}}"), &val);
    }
    url
}

/// One chunk, checked and unpacked; tried again (with a new link) when it fails.
fn fetch_chunk(links: &Mutex<HashMap<String, (String, serde_json::Map<String, Value>)>>, product: &str, tok: &str, c: &Chunk) -> Result<Vec<u8>, String> {
    let mut last = String::new();
    for attempt in 0..4 {
        if STOP.load(Ordering::SeqCst) != 0 {
            return Err("stopped".into());
        }
        if attempt == 2 {
            // Links run out after a while: ask for a new one.
            let t = access().unwrap_or_else(|| tok.to_string());
            if let Ok(l) = secure_link(product, &t) {
                links.lock().unwrap().insert(product.to_string(), l);
            }
        }
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(500 * attempt as u64));
        }
        let url = match links.lock().unwrap().get(product) {
            Some(l) => chunk_url(l, &c.zmd5),
            None => return Err("no download link".into()),
        };
        let Some(z) = http_long(&url) else {
            last = "a download failed".into();
            continue;
        };
        if z.len() as u64 != c.zsize || md5_hex(&z) != c.zmd5 {
            last = "a download arrived damaged".into();
            continue;
        }
        let mut out = Vec::with_capacity(c.size as usize);
        if flate2::read::ZlibDecoder::new(&z[..]).read_to_end(&mut out).is_err() || out.len() as u64 != c.size || md5_hex(&out) != c.md5 {
            last = "a download didn't unpack".into();
            continue;
        }
        return Ok(out);
    }
    Err(last)
}

/// The primary play task of goggame-<id>.info: program, arguments, folder.
fn play_task(root: &Path, id: &str) -> Option<(PathBuf, String, PathBuf)> {
    let info = std::fs::read(root.join(format!("goggame-{id}.info"))).ok().or_else(|| {
        std::fs::read_dir(root).ok()?.flatten().find(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.starts_with("goggame-") && n.ends_with(".info")
        }).and_then(|e| std::fs::read(e.path()).ok())
    })?;
    let v: Value = serde_json::from_slice(&info).ok()?;
    let tasks = v["playTasks"].as_array()?;
    let t = tasks
        .iter()
        .find(|t| t["isPrimary"].as_bool() == Some(true) && t["type"].as_str() == Some("FileTask"))
        .or_else(|| tasks.iter().find(|t| t["type"].as_str() == Some("FileTask")))?;
    let exe = root.join(safe_path(t["path"].as_str()?)?);
    let work = t["workingDir"].as_str().and_then(safe_path).map(|w| root.join(w)).unwrap_or_else(|| exe.parent().unwrap_or(root).to_path_buf());
    Some((exe, t["arguments"].as_str().unwrap_or("").to_string(), work))
}

pub fn size_text(b: u64) -> String {
    let gb = b as f64 / 1_073_741_824.0;
    if gb >= 1.0 { format!("{gb:.1} GB") } else { format!("{:.0} MB", b as f64 / 1_048_576.0) }
}

// ----- plumbing -----

fn json(b: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(b).map_err(|_| "GOG's answer wasn't readable".to_string())
}

/// GOG's manifests are zlib-compressed JSON (some older ones plain).
fn zjson(b: &[u8]) -> Result<Value, String> {
    let mut out = Vec::new();
    if flate2::read::ZlibDecoder::new(b).read_to_end(&mut out).is_ok() {
        return json(&out);
    }
    json(b)
}

/// GET with curl; the token goes through curl's stdin, not its command line.
fn http(url: &str, token: Option<&str>) -> Option<Vec<u8>> {
    curl(url, token, 30)
}

fn http_long(url: &str) -> Option<Vec<u8>> {
    curl(url, None, 300)
}

fn curl(url: &str, token: Option<&str>, secs: u32) -> Option<Vec<u8>> {
    let mut c = Command::new("curl.exe");
    c.args(["-sfL", "--max-time", &secs.to_string(), "-K", "-"]).creation_flags(CREATE_NO_WINDOW).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = c.spawn().ok()?;
    let mut cfg = format!("url = \"{}\"\n", url.replace('\\', "\\\\").replace('"', "\\\""));
    if let Some(t) = token {
        cfg.push_str(&format!("header = \"Authorization: Bearer {t}\"\n"));
    }
    child.stdin.take()?.write_all(cfg.as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    out.status.success().then_some(out.stdout)
}

fn md5_hex(data: &[u8]) -> String {
    use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_MD5_ALG_HANDLE};
    let mut out = [0u8; 16];
    // BCryptHash takes at most 4 GB at once; chunks are far smaller.
    let st = unsafe { BCryptHash(BCRYPT_MD5_ALG_HANDLE, std::ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 16) };
    if st != 0 {
        return String::new();
    }
    out.iter().map(|b| format!("{b:02x}")).collect()
}

/// Encrypt for this Windows user (DPAPI).
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let inp = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let ok = unsafe { CryptProtectData(&inp, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) } != 0;
    take_blob(ok, out)
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let inp = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let ok = unsafe { CryptUnprotectData(&inp, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) } != 0;
    take_blob(ok, out)
}

fn take_blob(ok: bool, b: windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB) -> Option<Vec<u8>> {
    if !ok || b.pbData.is_null() {
        return None;
    }
    let v = unsafe { std::slice::from_raw_parts(b.pbData, b.cbData as usize) }.to_vec();
    unsafe { windows_sys::Win32::Foundation::LocalFree(b.pbData as _) };
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_page() {
        assert!(login_url().contains("redirect_uri=https%3A%2F%2Fembed.gog.com%2Fon_login_success%3Forigin%3Dclient"));
        assert_eq!(login_code("https://embed.gog.com/on_login_success?origin=client&code=AbC-123").as_deref(), Some("AbC-123"));
        assert_eq!(login_code("https://login.gog.com/login?code=x"), None);
        assert_eq!(login_code("https://embed.gog.com/on_login_success?origin=client"), None);
    }

    #[test]
    fn paths_and_links() {
        assert_eq!(galaxy_path("abcdef0123"), "ab/cd/abcdef0123");
        assert_eq!(safe_path("bin\\x64\\Game.exe"), Some(PathBuf::from("bin").join("x64").join("Game.exe")));
        assert_eq!(safe_path("..\\evil.exe"), None);
        assert_eq!(safe_path("C:\\evil.exe"), None);
        let params = serde_json::json!({ "base_url": "https://cdn.example", "path": "/content-system/v2/store/123", "token": "t", "dirs": 2 });
        let link = ("{base_url}/token=dirs={dirs}~token={token}{path}".to_string(), params.as_object().unwrap().clone());
        assert_eq!(chunk_url(&link, "aabbccdd"), "https://cdn.example/token=dirs=2~token=t/content-system/v2/store/123/aa/bb/aabbccdd");
    }

    #[test]
    fn hashes_and_secrets() {
        assert_eq!(md5_hex(b"hello"), "5d41402abc4b2a76b9719d911017c592");
        let secret = protect(b"token").unwrap();
        assert_ne!(secret, b"token");
        assert_eq!(unprotect(&secret).unwrap(), b"token");
    }

    #[test]
    fn manifests_unpack() {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(br#"{"depot":{"items":[]}}"#).unwrap();
        let v = zjson(&z.finish().unwrap()).unwrap();
        assert!(v["depot"]["items"].is_array());
        assert!(zjson(br#"{"plain":1}"#).unwrap()["plain"] == 1);
    }
}

/// Whether a folder is safe to delete as a GOG game's: it holds the game's
/// `goggame-<id>.info` and isn't a drive root or the GOG folder itself.
fn removable(dir: &std::path::Path, id: &str) -> bool {
    dir.components().count() >= 3 && dir.join(format!("goggame-{id}.info")).is_file() && dir != library_root()
}

/// Uninstall a GOG game Hearth installed: delete its folder (on a worker;
/// the library refreshes when done, through the owned-changed flag).
pub fn uninstall(id: &str) -> Result<(), String> {
    let Some(g) = installed_one(id) else { return Err("Hearth didn't install it".into()) };
    if !removable(&g.dir, id) {
        return Err("its folder doesn't look like a GOG game's".into());
    }
    write_installed(&installed().into_iter().filter(|x| x.id != id).collect::<Vec<_>>());
    std::thread::spawn(move || {
        system::log(&format!("gog: uninstalling {} from {}", g.name, g.dir.display()));
        if let Err(e) = std::fs::remove_dir_all(&g.dir) {
            system::log(&format!("gog: couldn't delete all of {}: {e}", g.dir.display()));
        }
        OWNED_CHANGED.store(true, Ordering::SeqCst);
    });
    Ok(())
}

#[cfg(test)]
mod uninstall_tests {
    #[test]
    fn only_game_folders_are_removable() {
        let base = std::env::temp_dir().join(format!("cm-gog-test-{}", std::process::id()));
        let game = base.join("Games").join("Some Game");
        std::fs::create_dir_all(&game).unwrap();
        assert!(!super::removable(&game, "123"));
        std::fs::write(game.join("goggame-123.info"), "{}").unwrap();
        assert!(super::removable(&game, "123"));
        assert!(!super::removable(&game, "456"));
        assert!(!super::removable(std::path::Path::new("C:\\"), "123"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
