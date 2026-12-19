//! Game launchers: which are installed, their games (besides Steam's, which
//! library.rs reads), how to start a game or open a launcher, and starting a
//! launcher hidden when Game Mode starts so the first game launch is quick.

use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    RRF_RT_REG_SZ,
};

use crate::library::{self, Game, Launch, Source};
use crate::{prefs, system};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Launcher {
    Steam,
    Gog,
    Epic,
    Ubisoft,
    Ea,
    BattleNet,
    Xbox,
    /// Your games (own.rs): no launcher of its own.
    Own,
}

impl Launcher {
    pub const ALL: [Launcher; 8] =
        [Launcher::Steam, Launcher::Gog, Launcher::Epic, Launcher::Ubisoft, Launcher::Ea, Launcher::BattleNet, Launcher::Xbox, Launcher::Own];

    pub fn name(self) -> &'static str {
        match self {
            Launcher::Steam => "Steam",
            Launcher::Gog => "GOG",
            Launcher::Epic => "Epic",
            Launcher::Ubisoft => "Ubisoft",
            Launcher::Ea => "EA",
            Launcher::BattleNet => "Battle.net",
            Launcher::Xbox => "Xbox",
            Launcher::Own => "Your games",
        }
    }

    /// Name of the launcher's own app, for "Open …".
    pub fn app_name(self) -> &'static str {
        match self {
            Launcher::Steam => "Steam",
            Launcher::Gog => "GOG Galaxy",
            Launcher::Epic => "the Epic Games Launcher",
            Launcher::Ubisoft => "Ubisoft Connect",
            Launcher::Ea => "the EA app",
            Launcher::BattleNet => "Battle.net",
            Launcher::Xbox => "the Xbox app",
            Launcher::Own => "Hearth",
        }
    }

    pub fn source(self) -> Option<Source> {
        match self {
            Launcher::Steam => Some(Source::Steam),
            Launcher::Gog => Some(Source::Gog),
            Launcher::Epic => Some(Source::Epic),
            Launcher::Ubisoft => Some(Source::Ubisoft),
            Launcher::Ea => Some(Source::Ea),
            Launcher::BattleNet => Some(Source::BattleNet),
            Launcher::Xbox => Some(Source::Xbox),
            Launcher::Own => Some(Source::Own),
        }
    }

    pub fn of(source: Source) -> Launcher {
        match source {
            Source::Steam => Launcher::Steam,
            Source::Gog => Launcher::Gog,
            Source::Epic => Launcher::Epic,
            Source::Ubisoft => Launcher::Ubisoft,
            Source::Ea => Launcher::Ea,
            Source::BattleNet => Launcher::BattleNet,
            Source::Xbox => Launcher::Xbox,
            Source::Own => Launcher::Own,
        }
    }

    /// Can Hearth list this launcher's games?
    pub fn lists_games(self) -> bool {
        self.source().is_some()
    }

    /// The launcher's program, if installed.
    pub fn exe(self) -> Option<PathBuf> {
        let lm = |path: &str, name: &str| reg_str(HKEY_LOCAL_MACHINE, path, name);
        let p = match self {
            Launcher::Steam => library::steam_root().map(|r| r.join("steam.exe")),
            Launcher::Gog => lm("SOFTWARE\\WOW6432Node\\GOG.com\\GalaxyClient\\paths", "client")
                .map(|d| PathBuf::from(d).join("GalaxyClient.exe")),
            Launcher::Epic => Some(PathBuf::from(
                "C:\\Program Files (x86)\\Epic Games\\Launcher\\Portal\\Binaries\\Win64\\EpicGamesLauncher.exe",
            )),
            Launcher::Ubisoft => lm("SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher", "InstallDir")
                .map(|d| PathBuf::from(d).join("UbisoftConnect.exe")),
            Launcher::Ea => lm("SOFTWARE\\Electronic Arts\\EA Desktop", "DesktopAppPath").map(PathBuf::from),
            Launcher::BattleNet => Some(PathBuf::from("C:\\Program Files (x86)\\Battle.net\\Battle.net Launcher.exe")),
            // A Store app: no exe to check; see installed().
            Launcher::Xbox => return xbox_app_installed().then(|| PathBuf::from("explorer.exe")),
            Launcher::Own => None,
        };
        p.filter(|p| p.is_file())
    }

    pub fn installed(self) -> bool {
        self.exe().is_some()
    }

    /// Open the launcher's own window.
    pub fn open(self) -> bool {
        if system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        // Bring the home screen back when the launcher closes, or on View + Menu held.
        match self {
            Launcher::Xbox => {
                let ok = shell_open("shell:AppsFolder\\Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App");
                if ok {
                    system::watch_opened_app(vec!["XboxPcAppCE.exe".into(), "XboxPcApp.exe".into()], false, true);
                }
                ok
            }
            Launcher::Steam => system::open_big_picture(),
            l => {
                let Some(e) = l.exe() else { return false };
                let name = e.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let ok = Command::new(&e).spawn().is_ok();
                if ok {
                    system::watch_opened_app(vec![name], true, true);
                }
                ok
            }
        }
    }

    /// Launchers that can be started without showing a window.
    pub fn can_preload(self) -> bool {
        matches!(self, Launcher::Gog | Launcher::Epic)
    }

    fn preload_args(self) -> &'static [&'static str] {
        match self {
            Launcher::Gog => &["/launchViaAutostart"],
            Launcher::Epic => &["-silent"],
            _ => &[],
        }
    }

    /// Start it hidden, unless it is already running.
    pub fn preload(self) {
        let Some(exe) = self.exe() else { return };
        let name = exe.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if system::process_running(&name) {
            return;
        }
        match Command::new(&exe).args(self.preload_args()).spawn() {
            Ok(_) => system::log(&format!("launchers: started {} in the background", self.name())),
            Err(e) => system::log(&format!("launchers: couldn't start {}: {e}", self.name())),
        }
    }
}

/// Folders the installed launchers run from (Steam, GOG Galaxy, Epic, ...).
pub fn launcher_dirs() -> Vec<PathBuf> {
    Launcher::ALL
        .iter()
        .filter(|l| !matches!(l, Launcher::Xbox | Launcher::Own))
        .filter_map(|l| l.exe()?.parent().map(Path::to_path_buf))
        .collect()
}

/// Is this folder a launcher's own, or one that holds a launcher? A game
/// "running from" it would be the launcher, which stays open after the game.
pub fn is_launcher_dir(dir: &Path, launcher_dirs: &[PathBuf]) -> bool {
    let norm = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\").trim_end_matches('\\').to_string() + "\\";
    let d = norm(dir);
    launcher_dirs.iter().any(|l| norm(l).starts_with(&d))
}

fn shell_open(target: &str) -> bool {
    Command::new("explorer.exe").arg(target).spawn().is_ok()
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub(crate) fn reg_str(root: HKEY, path: &str, name: &str) -> Option<String> {
    let (p, n) = (w(path), w(name));
    let mut buf = [0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(root, p.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut len)
    };
    if r != 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(0);
    Some(String::from_utf16_lossy(&buf[..end])).filter(|s| !s.is_empty())
}

pub(crate) fn reg_subkeys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let mut k: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(root, w(path).as_ptr(), 0, KEY_READ, &mut k) != 0 {
            return out;
        }
        let mut i = 0;
        loop {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            let r = RegEnumKeyExW(k, i, buf.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            if r != 0 {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
            i += 1;
        }
        RegCloseKey(k);
    }
    out
}

fn xbox_app_installed() -> bool {
    reg_subkeys(
        HKEY_CURRENT_USER,
        "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages",
    )
    .iter()
    .any(|p| p.starts_with("Microsoft.GamingApp_"))
}

/// Stable key for a non-Steam game (high bit set, so it never clashes with a Steam app id).
pub fn key_for(source: Source, id: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in format!("{source:?}:{id}").bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h | 0x8000_0000
}

pub fn played_key(g: &Game) -> String {
    format!("{:?}:{}", g.source, g.appid)
}

// ----- game lists -----

fn gog_games() -> Vec<Game> {
    let base = "SOFTWARE\\WOW6432Node\\GOG.com\\Games";
    let mut v = Vec::new();
    for id in reg_subkeys(HKEY_LOCAL_MACHINE, base) {
        let path = format!("{base}\\{id}");
        let get = |n: &str| reg_str(HKEY_LOCAL_MACHINE, &path, n);
        // DLC has no exe of its own (and names the game it belongs to).
        let (Some(name), Some(exe)) = (get("gameName"), get("exe")) else { continue };
        if get("dependsOn").is_some() {
            continue;
        }
        let exe = PathBuf::from(exe);
        if !exe.is_file() {
            continue;
        }
        let dir = get("path").map(PathBuf::from).or_else(|| exe.parent().map(Path::to_path_buf)).unwrap_or_default();
        let (header, hero) = art::cached(Source::Gog, &id);
        v.push(Game {
            appid: key_for(Source::Gog, &id),
            source: Source::Gog,
            launch: Launch::Gog { id: id.clone(), dir: dir.clone(), exe, args: get("launchParam").unwrap_or_default() },
            dir: Some(dir),
            name,
            last_played: 0,
            needs_update: false,
            header,
            hero,
            cover: art::cover(Source::Gog, &id),
            logo: None,
            installed: true,
        });
    }
    // Installed by Hearth itself (without GOG Galaxy).
    for g in crate::gog::installed() {
        if v.iter().any(|x| matches!(&x.launch, Launch::Gog { id, .. } if *id == g.id)) {
            continue;
        }
        let (header, hero) = art::cached(Source::Gog, &g.id);
        v.push(Game {
            appid: key_for(Source::Gog, &g.id),
            source: Source::Gog,
            launch: Launch::Gog { id: g.id.clone(), dir: g.dir.clone(), exe: g.exe.clone(), args: g.args.clone() },
            dir: Some(g.dir.clone()),
            name: g.name.clone(),
            last_played: 0,
            needs_update: false,
            header,
            hero,
            cover: art::cover(Source::Gog, &g.id),
            logo: None,
            installed: true,
        });
    }
    v
}


fn epic_games() -> Vec<Game> {
    let dir = Path::new("C:\\ProgramData\\Epic\\EpicGamesLauncher\\Data\\Manifests");
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v = Vec::new();
    for e in entries.flatten() {
        if e.path().extension().is_none_or(|x| x != "item") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
        let Ok(j) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let s = |k: &str| j.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        if j.get("bIsIncompleteInstall").and_then(|x| x.as_bool()).unwrap_or(false) {
            continue;
        }
        let is_game = j
            .get("AppCategories")
            .and_then(|c| c.as_array())
            .is_none_or(|c| c.iter().any(|x| x.as_str() == Some("games")));
        let (name, app) = (s("DisplayName"), s("AppName"));
        if !is_game || name.is_empty() || app.is_empty() {
            continue;
        }
        let uri_id = format!("{}%3A{}%3A{}", s("CatalogNamespace"), s("CatalogItemId"), app);
        let install = PathBuf::from(s("InstallLocation"));
        v.push(Game {
            appid: key_for(Source::Epic, &app),
            source: Source::Epic,
            launch: Launch::Epic { uri_id },
            dir: Some(install).filter(|d| d.is_dir()),
            name,
            last_played: 0,
            needs_update: false,
            header: None,
            hero: None,
            cover: None,
            logo: None,
            installed: true,
        });
    }
    v
}

fn ubisoft_games() -> Vec<Game> {
    let base = "SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher\\Installs";
    let mut v = Vec::new();
    for id in reg_subkeys(HKEY_LOCAL_MACHINE, base) {
        let Some(dir) = reg_str(HKEY_LOCAL_MACHINE, &format!("{base}\\{id}"), "InstallDir") else { continue };
        let dir = PathBuf::from(dir.trim_end_matches(['/', '\\']).replace('/', "\\"));
        if !dir.is_dir() {
            continue;
        }
        let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| format!("Ubisoft game {id}"));
        v.push(Game {
            appid: key_for(Source::Ubisoft, &id),
            source: Source::Ubisoft,
            launch: Launch::Ubisoft { id },
            dir: Some(dir),
            name,
            last_played: 0,
            needs_update: false,
            header: None,
            hero: None,
            cover: None,
            logo: None,
            installed: true,
        });
    }
    v
}

/// Xbox app (Microsoft Store) PC games: packages with a MicrosoftGame.config.
fn xbox_games() -> Vec<Game> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::PackageManager;
    let mut v = Vec::new();
    let Ok(pm) = PackageManager::new() else { return v };
    let Ok(pkgs) = pm.FindPackagesByUserSecurityId(&HSTRING::new()) else { return v };
    for p in pkgs {
        if p.IsFramework().unwrap_or(true) || p.IsResourcePackage().unwrap_or(true) {
            continue;
        }
        let Ok(dir) = p.InstalledPath().map(|s| PathBuf::from(s.to_string())) else { continue };
        if !dir.join("MicrosoftGame.config").is_file() {
            continue;
        }
        let Some(aumid) = p.GetAppListEntries().ok().and_then(|l| l.into_iter().next()).and_then(|e| e.AppUserModelId().ok()).map(|s| s.to_string()) else {
            continue;
        };
        let name = p.DisplayName().map(|s| s.to_string()).unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        v.push(Game {
            appid: key_for(Source::Xbox, &aumid),
            source: Source::Xbox,
            launch: Launch::App { aumid },
            dir: Some(dir),
            name,
            last_played: 0,
            needs_update: false,
            header: None,
            hero: None,
            cover: None,
            logo: None,
            installed: true,
        });
    }
    v
}

/// EA app and Battle.net games, from Windows' list of installed programs:
/// started through their own exe, which hands over to the launcher.
fn ea_and_battlenet_games() -> Vec<Game> {
    let mut v: Vec<Game> = Vec::new();
    for base in ["SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"] {
        for k in reg_subkeys(HKEY_LOCAL_MACHINE, base) {
            let path = format!("{base}\\{k}");
            let get = |n: &str| reg_str(HKEY_LOCAL_MACHINE, &path, n).unwrap_or_default();
            let (name, un, publisher) = (get("DisplayName"), get("UninstallString"), get("Publisher"));
            let lower = un.to_lowercase();
            let source = if lower.contains("blizzard uninstaller") && !lower.contains("--uid=battle.net") {
                Source::BattleNet
            } else if (lower.contains("eainstaller") || publisher.contains("Electronic Arts")) && !name.starts_with("EA app") && !lower.contains("ea desktop") && !lower.contains("msiexec") {
                Source::Ea
            } else {
                continue;
            };
            // DisplayIcon is the game's exe ("C:\...\Game.exe,0").
            let icon = get("DisplayIcon");
            let exe = PathBuf::from(icon.trim_matches('"').rsplit_once(',').map_or(icon.trim_matches('"'), |(a, _)| a).trim_matches('"'));
            if name.is_empty() || exe.extension().is_none_or(|e| !e.eq_ignore_ascii_case("exe")) || !exe.is_file() {
                continue;
            }
            let loc = get("InstallLocation");
            let dir = if loc.is_empty() { exe.parent().map(Path::to_path_buf).unwrap_or_default() } else { PathBuf::from(loc.trim_matches('"')) };
            if v.iter().any(|g| g.name == name) {
                continue;
            }
            v.push(exe_game(source, &k, name, exe, dir));
        }
    }
    // The EA app also writes HKLM\SOFTWARE\EA Games\<game> ("Install Dir"),
    // for games whose Uninstall entry has no usable icon or publisher.
    for base in ["SOFTWARE\\WOW6432Node\\EA Games", "SOFTWARE\\EA Games"] {
        for k in reg_subkeys(HKEY_LOCAL_MACHINE, base) {
            let path = format!("{base}\\{k}");
            let dir = PathBuf::from(reg_str(HKEY_LOCAL_MACHINE, &path, "Install Dir").unwrap_or_default().trim_matches('"'));
            let name = reg_str(HKEY_LOCAL_MACHINE, &path, "DisplayName").filter(|n| !n.is_empty()).unwrap_or(k.clone());
            if !dir.is_dir() || v.iter().any(|g| g.name == name || g.dir.as_deref() == Some(dir.as_path())) {
                continue;
            }
            let Some(exe) = ea_installer_exe(&dir) else { continue };
            v.push(exe_game(Source::Ea, &k, name, exe, dir));
        }
    }
    v
}

fn exe_game(source: Source, key: &str, name: String, exe: PathBuf, dir: PathBuf) -> Game {
    Game {
        appid: key_for(source, key),
        source,
        launch: Launch::Exe { exe, dir: dir.clone() },
        dir: Some(dir).filter(|d| d.is_dir()),
        name,
        last_played: 0,
        needs_update: false,
        header: None,
        hero: None,
        cover: None,
        logo: None,
        installed: true,
    }
}

/// The game's exe from the EA app's `__Installer\installerdata.xml`
/// (`<filePath>[HKEY_LOCAL_MACHINE\...\Install Dir]game.exe</filePath>`).
fn ea_installer_exe(dir: &Path) -> Option<PathBuf> {
    let xml = std::fs::read(dir.join("__Installer").join("installerdata.xml")).ok()?;
    ea_exe_from_xml(&String::from_utf8_lossy(&xml), dir)
}

fn ea_exe_from_xml(xml: &str, dir: &Path) -> Option<PathBuf> {
    let mut rest = xml;
    while let Some(i) = rest.find("<filePath>") {
        rest = &rest[i + 10..];
        let end = rest.find("</filePath>")?;
        let raw = rest[..end].trim();
        rest = &rest[end..];
        // A leading "[registry value]" stands for the install folder.
        let file = match raw.strip_prefix('[').and_then(|r| r.split_once(']')) {
            Some((_, tail)) => tail.trim_start_matches('\\').to_string(),
            None => raw.to_string(),
        };
        let low = file.to_lowercase();
        if !low.ends_with(".exe") || low.contains("cleanup") || low.contains("touchup") {
            continue;
        }
        let p = if Path::new(&file).is_absolute() { PathBuf::from(&file) } else { dir.join(&file) };
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Every game Hearth can read: installed ones, most recently played
/// first (non-Steam "last played" is when it was last started from the home
/// screen), then the ones you own that aren't installed, by name.
pub fn scan_all() -> Vec<Game> {
    let mut games = library::scan_steam();
    let others = gog_games().into_iter().chain(epic_games()).chain(ubisoft_games()).chain(xbox_games()).chain(ea_and_battlenet_games());
    for mut g in others {
        g.last_played = prefs::last_played(&played_key(&g));
        games.push(g);
    }
    for mut g in crate::own::games() {
        // Steam keeps its non-Steam games' last play; Hearth keeps the rest.
        g.last_played = g.last_played.max(prefs::last_played(&played_key(&g)));
        games.push(g);
    }
    drop_duplicate_shortcuts(&mut games);
    let steam_in: HashSet<u32> = games.iter().filter(|g| g.source == Source::Steam).map(|g| g.appid).collect();
    games.extend(library::steam_owned(&steam_in));
    if Launcher::Gog.installed() || crate::gog::signed_in() {
        let gog_in: HashSet<String> = games.iter().filter_map(|g| if let Launch::Gog { id, .. } = &g.launch { Some(id.clone()) } else { None }).collect();
        let mut owned = if Launcher::Gog.installed() { library::gog_owned() } else { Vec::new() };
        owned.extend(crate::gog::owned());
        let mut seen = HashSet::new();
        owned.retain(|(id, _)| seen.insert(id.clone()));
        for (id, name) in owned {
            if gog_in.contains(&id) {
                continue;
            }
            let (header, hero) = art::cached(Source::Gog, &id);
            games.push(Game {
                appid: key_for(Source::Gog, &id),
                source: Source::Gog,
                launch: Launch::Gog { id: id.clone(), dir: PathBuf::new(), exe: PathBuf::new(), args: String::new() },
                dir: None,
                name,
                last_played: 0,
                needs_update: false,
                header,
                hero,
                cover: art::cover(Source::Gog, &id),
                logo: None,
                installed: false,
            });
        }
    }
    // Your games with no art of their own borrow it from a game of the same name.
    let art: Vec<(String, Game)> = games.iter().filter(|g| g.source != Source::Own && (g.cover.is_some() || g.header.is_some())).map(|g| (crate::find::norm(&g.name), g.clone())).collect();
    for g in games.iter_mut().filter(|g| g.source == Source::Own && g.cover.is_none() && g.header.is_none()) {
        let n = crate::find::norm(&g.name);
        if let Some((_, o)) = art.iter().find(|(k, _)| *k == n) {
            (g.header, g.cover, g.hero, g.logo) = (o.header.clone(), o.cover.clone(), o.hero.clone(), o.logo.clone());
        }
    }
    games.sort_by(|a, b| b.installed.cmp(&a.installed).then_with(|| b.last_played.cmp(&a.last_played)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    games
}

/// A Steam non-Steam shortcut to a game a launcher already lists (GOG Galaxy
/// adds its games to Steam that way) is listed once: the launcher's entry stays
/// and takes the shortcut's last-played time.
fn drop_duplicate_shortcuts(games: &mut Vec<Game>) {
    let launcher_names: HashSet<String> = games.iter().filter(|g| g.source != Source::Own && g.installed).map(|g| crate::find::norm(&g.name)).collect();
    let mut played: Vec<(String, u64)> = Vec::new();
    games.retain(|g| {
        let n = crate::find::norm(&g.name);
        if g.source == Source::Own && matches!(g.launch, Launch::SteamShortcut { .. }) && launcher_names.contains(&n) {
            played.push((n, g.last_played));
            false
        } else {
            true
        }
    });
    for (n, t) in played {
        if let Some(g) = games.iter_mut().find(|g| g.source != Source::Own && g.installed && crate::find::norm(&g.name) == n) {
            g.last_played = g.last_played.max(t);
        }
    }
}

/// Ask a game's launcher to install it (its own install window opens).
pub fn install(g: &Game) -> bool {
    if system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    match &g.launch {
        Launch::Steam(id) => shell_open(&format!("steam://install/{id}")),
        // Signed in to GOG here: Hearth downloads it (see gog.rs).
        Launch::Gog { id, .. } if crate::gog::signed_in() => {
            crate::gog::install(id, &g.name);
            true
        }
        Launch::Gog { id, .. } => shell_open(&format!("goggalaxy://openGameView/{id}")),
        _ => false,

    }
}

/// Start a game through its launcher.
pub fn launch(g: &Game) -> bool {
    if system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    let ok = match &g.launch {
        Launch::Steam(id) => system::launch_game(*id),
        // Installed by Hearth: Galaxy doesn't know it; start its program.
        Launch::Gog { id, .. } if crate::gog::installed_one(id).is_some() => match crate::gog::installed_one(id) {
            Some(g) => Command::new(&g.exe).current_dir(&g.work_dir).raw_arg(&g.args).spawn().is_ok(),
            None => false,
        },
        Launch::Gog { id, dir, exe, args } => match Launcher::Gog.exe() {
            // Through Galaxy, so it tracks play time and cloud saves.
            Some(galaxy) => Command::new(galaxy)
                .arg("/command=runGame")
                .arg(format!("/gameId={id}"))
                .raw_arg(format!("/path=\"{}\"", dir.display()))
                .spawn()
                .is_ok(),
            None => Command::new(exe).current_dir(dir).raw_arg(args).spawn().is_ok(),
        },
        Launch::Epic { uri_id } => {
            shell_open(&format!("com.epicgames.launcher://apps/{uri_id}?action=launch&silent=true"))
        }
        Launch::Ubisoft { id } => shell_open(&format!("uplay://launch/{id}/0")),
        Launch::App { aumid } => shell_open(&format!("shell:AppsFolder\\{aumid}")),
        Launch::Exe { exe, dir } => Command::new(exe).current_dir(dir).spawn().is_ok(),
        Launch::SteamShortcut { game_id } => system::launch_steam_url(&format!("steam://rungameid/{game_id}")),
    };
    if ok && g.source != Source::Steam {
        prefs::record_played(&played_key(g), system::unix_now());
    }
    ok
}

/// Launchers to start with Game Mode: those that can start hidden and that
/// have games installed, unless turned off in Settings.
pub fn preload(games: &[Game]) {
    for l in Launcher::ALL {
        if l.can_preload() && prefs::preload(l.name(), games.iter().any(|g| g.installed && Launcher::of(g.source) == l)) && l.installed() {
            l.preload();
        }
    }
}

// ----- artwork for non-Steam games -----

pub mod art {
    use super::*;

    fn dir() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Hearth").join("art"))
    }

    fn file(source: Source, id: &str, kind: &str) -> Option<PathBuf> {
        dir().map(|d| d.join(format!("{}-{id}-{kind}.jpg", format!("{source:?}").to_lowercase())))
    }

    /// (tile, background) if downloaded before.
    pub fn cached(source: Source, id: &str) -> (Option<PathBuf>, Option<PathBuf>) {
        let f = |k| file(source, id, k).filter(|p| p.is_file());
        (f("header"), f("hero"))
    }

    fn curl(url: &str, out: Option<&Path>) -> Option<Vec<u8>> {
        let mut c = Command::new("curl.exe");
        c.args(["-sfL", "--max-time", "20"]).creation_flags(CREATE_NO_WINDOW);
        if let Some(o) = out {
            c.arg("-o").arg(o);
        }
        let r = c.arg(url).output().ok()?;
        r.status.success().then_some(r.stdout)
    }

    /// The body of a page (public, no account).
    pub fn get(url: &str) -> Option<Vec<u8>> {
        curl(url, None)
    }

    /// Download `url` to `out` (through a temporary file, so a broken download leaves nothing).
    pub fn download(url: &str, out: &Path) -> bool {
        let tmp = out.with_extension("part");
        let ok = curl(url, Some(&tmp)).is_some() && tmp.metadata().is_ok_and(|m| m.len() > 0) && std::fs::rename(&tmp, out).is_ok();
        if !ok {
            let _ = std::fs::remove_file(&tmp);
        }
        ok
    }

    /// The portrait cover, if downloaded before.
    pub fn cover(source: Source, id: &str) -> Option<PathBuf> {
        file(source, id, "cover").filter(|p| p.is_file())
    }

    fn https(u: &str) -> String {
        if u.starts_with("//") { format!("https:{u}") } else { u.to_string() }
    }

    /// Download missing GOG artwork (GOG's public product API, no account).
    /// Returns true if anything new arrived.
    pub fn fetch_missing(games: &[Game]) -> bool {
        let Some(d) = dir() else { return false };
        let _ = std::fs::create_dir_all(&d);
        let mut got = false;
        for g in games {
            let Launch::Gog { id, .. } = &g.launch else { continue };
            if g.cover.is_none() {
                if let (Some(url), Some(out)) = (crate::library::gog_cover_url(id), file(Source::Gog, id, "cover")) {
                    if !out.is_file() && download(&url, &out) {
                        got = true;
                    }
                }
            }
            if g.header.is_some() && g.hero.is_some() {
                continue;
            }
            let Some(json) = curl(&format!("https://api.gog.com/products/{id}"), None) else { continue };
            let Ok(j) = serde_json::from_slice::<serde_json::Value>(&json) else { continue };
            let img = |k: &str| j.pointer(&format!("/images/{k}")).and_then(|x| x.as_str()).map(https);
            for (kind, key) in [("hero", "background"), ("header", "logo2x")] {
                let (Some(url), Some(out)) = (img(key), file(Source::Gog, id, kind)) else { continue };
                if !out.is_file() && curl(&url, Some(&out)).is_some() && out.is_file() {
                    got = true;
                }
            }
            system::log(&format!("art: GOG {id} fetched"));
        }
        got
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_folders_are_not_game_folders() {
        let l = [PathBuf::from("C:\\Program Files (x86)\\GOG Galaxy"), PathBuf::from("C:\\Program Files (x86)\\Epic Games\\Launcher\\Portal\\Binaries\\Win64")];
        assert!(is_launcher_dir(Path::new("C:\\Program Files (x86)\\GOG Galaxy\\"), &l));
        assert!(is_launcher_dir(Path::new("c:\\program files (x86)\\gog galaxy"), &l));
        assert!(is_launcher_dir(Path::new("C:\\Program Files (x86)\\Epic Games\\Launcher"), &l));
        assert!(!is_launcher_dir(Path::new("D:\\Games\\Cyberpunk 2077"), &l));
        assert!(!is_launcher_dir(Path::new("C:\\Program Files (x86)\\GOG Galaxy\\Games\\Witcher"), &l));
        assert!(!is_launcher_dir(Path::new("C:\\Program Files (x86)\\GOG"), &l));
    }

    #[test]
    fn ea_exe_is_read_from_installer_data() {
        let t = std::env::temp_dir().join("hearth-ea-test");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("Game.exe"), b"x").unwrap();
        let xml = "<a><touchup><filePath>[HKEY_LOCAL_MACHINE\\SOFTWARE\\EA Games\\G\\Install Dir]__Installer\\Touchup.exe</filePath></touchup>\
                   <launcher><filePath>[HKEY_LOCAL_MACHINE\\SOFTWARE\\EA Games\\G\\Install Dir]Game.exe</filePath></launcher></a>";
        assert_eq!(ea_exe_from_xml(xml, &t), Some(t.join("Game.exe")));
        assert_eq!(ea_exe_from_xml("<a/>", &t), None);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn keys_are_stable_and_marked() {
        let a = key_for(Source::Gog, "1423049311");
        assert_eq!(a, key_for(Source::Gog, "1423049311"));
        assert_ne!(a, key_for(Source::Epic, "1423049311"));
        assert!(a & 0x8000_0000 != 0);
    }
}

/// Uninstall a game: Steam asks to confirm in its own window; a GOG game
/// Hearth installed is deleted here; other launchers open, to uninstall
/// there. Ok: what to tell the player, and whether a launcher window opens.
pub fn uninstall(g: &Game) -> Result<(String, bool), String> {
    if system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("test run".into());
    }
    match &g.launch {
        Launch::Steam(id) if shell_open(&format!("steam://uninstall/{id}")) => Ok((format!("Steam asks before uninstalling {}", g.name), true)),
        Launch::Gog { id, .. } if crate::gog::installed_one(id).is_some() => crate::gog::uninstall(id).map(|_| (format!("Uninstalling {}\u{2026}", g.name), false)),
        _ => {
            let l = Launcher::of(g.source);
            if l.open() {
                Ok((format!("Uninstall {} in {}", g.name, l.app_name()), true))
            } else {
                Err(format!("couldn't open {}", l.app_name()))
            }
        }
    }
}

/// Whether Hearth or the launcher's own link uninstalls the game (else its launcher opens).
pub fn uninstalls_here(g: &Game) -> bool {
    match &g.launch {
        Launch::Steam(_) => true,
        Launch::Gog { id, .. } => crate::gog::installed_one(id).is_some(),
        _ => false,
    }
}
