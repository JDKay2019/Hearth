//! Machine-wide and per-user settings, with backup and exact revert (§8, §9).

use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use serde::{Deserialize, Serialize};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, LUID};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::System::Power::{
    PowerDeleteScheme, PowerDuplicateScheme, PowerGetActiveScheme, PowerSetActiveScheme,
};
use windows_sys::Win32::System::Registry::{
    RegLoadKeyW, RegUnLoadKeyW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HKEY_USERS,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::config::{self, Mode};
use crate::reg::{self, Key, Value};
use crate::util::{self, from_wide, wide};

// ---------- registry locations ----------

const HAGS_KEY: &str = "SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers";
const HAGS_VALUE: &str = "HwSchMode";
// Quieter sign-in: no "Welcome"/"Preparing Windows" text, plain sign-in background.
const SYSPOL_KEY: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System";
const STATUS_VALUE: &str = "DisableStatusMessages";
const WINPOL_KEY: &str = "SOFTWARE\\Policies\\Microsoft\\Windows\\System";
const LOGONBG_VALUE: &str = "DisableLogonBackgroundImage";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Hearth";
const DX_KEY: &str = "Software\\Microsoft\\DirectX\\UserGpuPreferences";
const DX_VALUE: &str = "DirectXUserGlobalSettings";
const SWAP_TOKEN: &str = "SwapEffectUpgradeEnable=1";
const SWAP_PREFIX: &str = "SwapEffectUpgradeEnable=";
const GAMEBAR_KEY: &str = "Software\\Microsoft\\GameBar";
const GAMEMODE_VALUE: &str = "AutoGameModeEnabled";
const XBOX_BUTTON_VALUE: &str = "UseNexusForGameBarEnabled";
const MARKER_KEY: &str = "Software\\Hearth";
/// The marker key under the product's old name, ConsoleMode.
const LEGACY_MARKER_KEY: &str = "Software\\ConsoleMode";
const MARKER_VALUE: &str = "UserSettingsApplied";
const PROFILE_LIST: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList";

const HIGH_PERFORMANCE: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);
const BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);

// ---------- backup formats ----------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum RegBackup {
    Absent,
    Dword(u32),
    String(String),
    /// A value of another type existed; we leave it alone on revert.
    Other,
}

impl RegBackup {
    fn read(k: Option<&Key>, name: &str) -> RegBackup {
        match k.and_then(|k| k.get(name)) {
            None => RegBackup::Absent,
            Some(Value::Dword(v)) => RegBackup::Dword(v),
            Some(Value::Str(s)) => RegBackup::String(s),
            Some(Value::Other) => RegBackup::Other,
        }
    }

    fn restore(&self, root: HKEY, path: &str, name: &str) -> Result<String, String> {
        let ok = match self {
            RegBackup::Absent => match Key::open(root, path, true) {
                Some(k) => k.delete_value(name),
                None => true,
            },
            RegBackup::Dword(v) => Key::create(root, path).is_some_and(|k| k.set_dword(name, *v)),
            RegBackup::String(s) => Key::create(root, path).is_some_and(|k| k.set_string(name, s)),
            RegBackup::Other => return Ok(format!("{name}: left as is (non-DWORD/string original)")),
        };
        if ok {
            Ok(format!("{name}: restored to {self:?}"))
        } else {
            Err(format!("{name}: could not restore {self:?}"))
        }
    }
}

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct MachineBackup {
    pub version: u32,
    pub hags: Option<RegBackup>,
    pub power_scheme: Option<String>,
    /// Set if we had to duplicate the High performance scheme ourselves.
    pub power_created_scheme: Option<String>,
    pub run_key: Option<RegBackup>,
    /// Quieter sign-in (installer option): originals of the two policy values.
    #[serde(default)]
    pub status_messages: Option<RegBackup>,
    #[serde(default)]
    pub logon_background: Option<RegBackup>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SwapBackup {
    /// Did `DirectXUserGlobalSettings` exist before?
    pub value_existed: bool,
    /// The `SwapEffectUpgradeEnable=...` token that was there before, if any.
    pub prior_token: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct UserBackup {
    pub version: u32,
    pub swap_effect: Option<SwapBackup>,
    pub auto_game_mode: Option<RegBackup>,
    /// Game Bar on the controller's Xbox button (Hearth uses it for Home).
    #[serde(default)]
    pub xbox_button: Option<RegBackup>,
}

fn machine_backup_path() -> PathBuf {
    util::machine_dir().join("backup.json")
}

fn user_backup_path() -> PathBuf {
    util::user_dir().join("backup.json")
}

enum Loaded<T> {
    Ok(T),
    Missing,
    Corrupt(String),
}

fn load_json<T: for<'de> Deserialize<'de>>(p: &Path) -> Loaded<T> {
    match fs::read_to_string(p) {
        Err(_) => Loaded::Missing,
        Ok(s) => match serde_json::from_str(&s) {
            Ok(v) => Loaded::Ok(v),
            Err(e) => Loaded::Corrupt(e.to_string()),
        },
    }
}

fn save_json<T: Serialize>(p: &Path, v: &T) -> Result<(), String> {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let s = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    fs::write(p, s).map_err(|e| format!("write {}: {e}", p.display()))
}

/// After a successful revert the backup no longer describes the system; keep
/// it as a record but out of the way, so a reinstall starts a fresh backup.
fn retire(p: &Path) {
    let to = p.with_file_name("backup.reverted.json");
    let _ = fs::remove_file(&to);
    let _ = fs::rename(p, &to);
}

// ---------- GUID helpers ----------

fn guid_to_string(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4],
        g.data4[5], g.data4[6], g.data4[7]
    )
}

fn guid_from_string(s: &str) -> Option<GUID> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok().map(GUID::from_u128)
}

fn active_scheme() -> Option<GUID> {
    unsafe {
        let mut p: *mut GUID = null_mut();
        if PowerGetActiveScheme(null_mut(), &mut p) != 0 || p.is_null() {
            return None;
        }
        let g = *p;
        LocalFree(p as _);
        Some(g)
    }
}

fn set_scheme(g: &GUID) -> bool {
    unsafe { PowerSetActiveScheme(null_mut(), g) == 0 }
}

// ---------- machine-wide ----------

/// `--apply-settings`: back up, then apply HAGS, High performance and the Run key.
pub fn apply_machine(start_in: Option<Mode>, quiet_signin: bool, early_start: bool) -> Result<(), String> {
    let path = machine_backup_path();
    let mut b: MachineBackup = match load_json(&path) {
        Loaded::Ok(b) => b,
        Loaded::Missing => MachineBackup::default(),
        Loaded::Corrupt(e) => {
            crate::log!("apply: existing backup.json is corrupt ({e}); starting a new one");
            let _ = fs::rename(&path, path.with_file_name("backup.corrupt.json"));
            MachineBackup::default()
        }
    };
    b.version = 1;

    // Record originals first. A reinstall keeps the first-ever originals.
    if b.hags.is_none() {
        let k = Key::open(HKEY_LOCAL_MACHINE, HAGS_KEY, false);
        b.hags = Some(RegBackup::read(k.as_ref(), HAGS_VALUE));
    }
    if b.power_scheme.is_none() {
        b.power_scheme = active_scheme().map(|g| guid_to_string(&g));
    }
    if b.run_key.is_none() {
        let k = Key::open(HKEY_LOCAL_MACHINE, RUN_KEY, false);
        b.run_key = Some(RegBackup::read(k.as_ref(), RUN_VALUE));
    }
    if quiet_signin && b.status_messages.is_none() {
        let k = Key::open(HKEY_LOCAL_MACHINE, SYSPOL_KEY, false);
        b.status_messages = Some(RegBackup::read(k.as_ref(), STATUS_VALUE));
    }
    if quiet_signin && b.logon_background.is_none() {
        let k = Key::open(HKEY_LOCAL_MACHINE, WINPOL_KEY, false);
        b.logon_background = Some(RegBackup::read(k.as_ref(), LOGONBG_VALUE));
    }
    save_json(&path, &b)?;
    crate::log!("apply: backup saved: {b:?}");

    let mut errors = Vec::new();

    // HAGS
    match Key::create(HKEY_LOCAL_MACHINE, HAGS_KEY) {
        Some(k) if k.set_dword(HAGS_VALUE, 2) => crate::log!("apply: HwSchMode = 2 (reboot needed)"),
        _ => errors.push("could not set HwSchMode".to_string()),
    }

    // Quieter sign-in
    if quiet_signin {
        for (path, name) in [(SYSPOL_KEY, STATUS_VALUE), (WINPOL_KEY, LOGONBG_VALUE)] {
            match Key::create(HKEY_LOCAL_MACHINE, path) {
                Some(k) if k.set_dword(name, 1) => crate::log!("apply: {name} = 1"),
                _ => errors.push(format!("could not set {name}")),
            }
        }
    } else {
        // Option left off on a reinstall: put back what it changed before.
        for (bk, key, name) in [(b.status_messages.take(), SYSPOL_KEY, STATUS_VALUE), (b.logon_background.take(), WINPOL_KEY, LOGONBG_VALUE)] {
            if let Some(h) = bk {
                match h.restore(HKEY_LOCAL_MACHINE, key, name) {
                    Ok(m) => crate::log!("apply: quieter sign-in off: {m}"),
                    Err(e) => errors.push(e),
                }
                let _ = save_json(&machine_backup_path(), &b);
            }
        }
    }

    // Early start (Userinit): on with the option, our entry removed without it.
    match set_early_start(early_start) {
        Ok(m) => crate::log!("apply: {m}"),
        Err(e) => errors.push(e),
    }

    // Power plan
    if set_scheme(&HIGH_PERFORMANCE) {
        crate::log!("apply: power plan = High performance");
    } else {
        // Hidden on some systems (Modern Standby): make a copy we can activate.
        let existing = b.power_created_scheme.as_deref().and_then(guid_from_string);
        let created = existing.filter(set_scheme).or_else(|| unsafe {
            let mut p: *mut GUID = null_mut();
            if PowerDuplicateScheme(null_mut(), &HIGH_PERFORMANCE, &mut p) == 0 && !p.is_null() {
                let g = *p;
                LocalFree(p as _);
                set_scheme(&g).then_some(g)
            } else {
                None
            }
        });
        match created {
            Some(g) => {
                b.power_created_scheme = Some(guid_to_string(&g));
                save_json(&path, &b)?;
                crate::log!("apply: power plan = High performance (created copy {})", guid_to_string(&g));
            }
            None => errors.push("could not activate the High performance power plan".into()),
        }
    }

    // Autostart. A logon task starts right at sign-in; Explorer holds Run-key
    // programs back for several seconds, which shows the desktop first.
    // The network helper task (IP, DNS and saved Wi-Fi changes from the home screen).
    match crate::netapply::setup(&util::exe_path()) {
        Ok(()) => crate::log!("apply: network helper task created"),
        Err(e) => errors.push(format!("network helper task: {e}")),
    }
    // The processor helper (Ryzen Master settings, which need administrator rights).
    match crate::cpuapply::setup(&util::exe_path()) {
        Ok(()) => crate::log!("apply: cpu helper task created"),
        Err(e) => errors.push(format!("cpu helper task: {e}")),
    }

    let exe = util::exe_path();
    match create_logon_task(&exe) {
        Ok(()) => {
            crate::log!("apply: logon task \\{TASK_NAME} created for all users");
            // Don't start twice: drop a Run value an earlier version wrote.
            if let Some(k) = Key::open(HKEY_LOCAL_MACHINE, RUN_KEY, true) {
                if k.get_string(RUN_VALUE).is_some() {
                    k.delete_value(RUN_VALUE);
                    crate::log!("apply: removed the old Run key value");
                }
            }
        }
        Err(e) => {
            crate::log!("apply: logon task failed ({e}); using the Run key instead");
            let cmd = format!("\"{}\"", exe.display());
            match Key::create(HKEY_LOCAL_MACHINE, RUN_KEY) {
                Some(k) if k.set_string(RUN_VALUE, &cmd) => crate::log!("apply: Run key = {cmd}"),
                _ => errors.push("could not set up autostart".into()),
            }
        }
    }

    if let Some(m) = start_in {
        match config::set_top_level_string(&config::machine_path(), "start_in", m.as_str()) {
            Ok(()) => crate::log!("apply: machine start_in = {}", m.as_str()),
            Err(e) => errors.push(format!("could not write start_in: {e}")),
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

const TASK_NAME: &str = "Hearth";

pub(crate) fn schtasks(args: &[&str]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Logon task for every user (BUILTIN\Users, S-1-5-32-545), as the user,
/// not elevated, normal priority (task default 7 is below normal), no time limit.
fn create_logon_task(exe: &Path) -> Result<(), String> {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Starts Hearth (Steam Game Mode) at sign-in.</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>
  <Principals><Principal id="Users"><GroupId>S-1-5-32-545</GroupId><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Users"><Exec><Command>{}</Command></Exec></Actions>
</Task>
"#,
        esc(&exe.display().to_string())
    );
    let path = std::env::temp_dir().join("hearth-task.xml");
    let mut bytes = vec![0xFF, 0xFE]; // UTF-16 LE BOM, as schtasks expects
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let p = path.display().to_string();
    let r = schtasks(&["/Create", "/TN", TASK_NAME, "/XML", &p, "/F"]);
    let _ = fs::remove_file(&path);
    r
}

fn delete_logon_task() {
    match schtasks(&["/Delete", "/TN", TASK_NAME, "/F"]) {
        Ok(()) => crate::log!("revert: logon task \\{TASK_NAME} deleted"),
        Err(_) => crate::log!("revert: no logon task to delete"),
    }
}

/// `--revert-settings` (machine part).
pub fn revert_machine() -> Result<(), String> {
    let path = machine_backup_path();
    let mut errors = Vec::new();
    // Our own task name: remove it whatever the backup says.
    delete_logon_task();
    crate::netapply::remove();
    crate::cpuapply::remove();
    match set_early_start(false) {
        Ok(m) => crate::log!("revert: {m}"),
        Err(e) => errors.push(e),
    }
    match load_json::<MachineBackup>(&path) {
        Loaded::Ok(b) => {
            crate::log!("revert: machine backup found: {b:?}");
            if let Some(h) = &b.hags {
                match h.restore(HKEY_LOCAL_MACHINE, HAGS_KEY, HAGS_VALUE) {
                    Ok(m) => crate::log!("revert: {m} (reboot needed)"),
                    Err(e) => errors.push(e),
                }
            }
            for (bk, path, name) in [(&b.status_messages, SYSPOL_KEY, STATUS_VALUE), (&b.logon_background, WINPOL_KEY, LOGONBG_VALUE)] {
                if let Some(h) = bk {
                    match h.restore(HKEY_LOCAL_MACHINE, path, name) {
                        Ok(m) => crate::log!("revert: {m}"),
                        Err(e) => errors.push(e),
                    }
                }
            }
            if let Some(g) = b.power_scheme.as_deref().and_then(guid_from_string) {
                if set_scheme(&g) {
                    crate::log!("revert: power plan restored to {}", guid_to_string(&g));
                } else {
                    crate::log!("revert: previous power plan {} unavailable, using Balanced", guid_to_string(&g));
                    if !set_scheme(&BALANCED) {
                        errors.push("could not restore any power plan".into());
                    }
                }
            }
            if let Some(g) = b.power_created_scheme.as_deref().and_then(guid_from_string) {
                let r = unsafe { PowerDeleteScheme(null_mut(), &g) };
                crate::log!("revert: deleted copied High performance plan ({})", if r == 0 { "ok" } else { "failed" });
            }
            if let Some(r) = &b.run_key {
                match r.restore(HKEY_LOCAL_MACHINE, RUN_KEY, RUN_VALUE) {
                    Ok(m) => crate::log!("revert: {m}"),
                    Err(e) => errors.push(e),
                }
            }
            if errors.is_empty() {
                retire(&path);
            }
        }
        other => {
            let why = match other {
                Loaded::Corrupt(e) => format!("corrupt ({e})"),
                _ => "missing".into(),
            };
            crate::log!("revert: machine backup.json is {why}; falling back to Windows defaults:");
            crate::log!("revert:   HwSchMode: left as is (no record of the original)");
            if set_scheme(&BALANCED) {
                crate::log!("revert:   power plan: set to Balanced");
            } else {
                errors.push("could not set Balanced power plan".into());
            }
            let gone = Key::open(HKEY_LOCAL_MACHINE, RUN_KEY, true).map_or(true, |k| k.delete_value(RUN_VALUE));
            if gone {
                crate::log!("revert:   Run key: Hearth value removed");
            } else {
                errors.push("could not remove the Run key".into());
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

// ---------- per-user ----------

fn split_tokens(s: &str) -> Vec<String> {
    s.split(';').map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect()
}

fn join_tokens(t: &[String]) -> String {
    let mut s = t.join(";");
    if !s.is_empty() {
        s.push(';');
    }
    s
}

fn is_swap_token(t: &str) -> bool {
    t.len() >= SWAP_PREFIX.len() && t[..SWAP_PREFIX.len()].eq_ignore_ascii_case(SWAP_PREFIX)
}

fn marker_set(root: HKEY) -> bool {
    [MARKER_KEY, LEGACY_MARKER_KEY].iter().any(|key| {
        Key::open(root, key, false)
            .and_then(|k| k.get(MARKER_VALUE))
            .is_some_and(|v| v == Value::Dword(1))
    })
}

/// Applied by the session at login, once per user, no admin needed.
pub fn apply_user_if_needed() {
    let root = HKEY_CURRENT_USER;
    if marker_set(root) {
        return;
    }
    let path = user_backup_path();
    let mut b: UserBackup = match load_json(&path) {
        Loaded::Ok(b) => b,
        _ => UserBackup::default(),
    };
    b.version = 1;

    let dx = Key::open(root, DX_KEY, false);
    let current = dx.as_ref().and_then(|k| k.get_string(DX_VALUE));
    drop(dx);
    if b.swap_effect.is_none() {
        b.swap_effect = Some(SwapBackup {
            value_existed: current.is_some(),
            prior_token: current.as_deref().map(split_tokens).unwrap_or_default().into_iter().find(|t| is_swap_token(t)),
        });
    }
    if b.auto_game_mode.is_none() {
        let k = Key::open(root, GAMEBAR_KEY, false);
        b.auto_game_mode = Some(RegBackup::read(k.as_ref(), GAMEMODE_VALUE));
    }
    if let Err(e) = save_json(&path, &b) {
        crate::log!("user settings: cannot save backup ({e}); not applying");
        return;
    }

    // Windowed-game optimizations: edit the string, keep other entries.
    let mut tokens: Vec<String> = current.as_deref().map(split_tokens).unwrap_or_default();
    tokens.retain(|t| !is_swap_token(t));
    tokens.push(SWAP_TOKEN.into());
    let new = join_tokens(&tokens);
    let ok1 = Key::create(root, DX_KEY).is_some_and(|k| k.set_string(DX_VALUE, &new));
    let ok2 = Key::create(root, GAMEBAR_KEY).is_some_and(|k| k.set_dword(GAMEMODE_VALUE, 1));
    crate::log!("user settings: {DX_VALUE} = {new:?} ({}), {GAMEMODE_VALUE} = 1 ({})",
        if ok1 { "ok" } else { "FAILED" }, if ok2 { "ok" } else { "FAILED" });
    if ok1 && ok2 {
        if let Some(k) = Key::create(root, MARKER_KEY) {
            k.set_dword(MARKER_VALUE, 1);
        }
    }
}

/// The controller's Xbox button goes to the home screen, so Game Bar must
/// not open on it too (Win+G still opens it). Done once per user, backed up,
/// and put back on uninstall; if the user turns it on again it stays on.
pub fn apply_xbox_button_if_needed() {
    let root = HKEY_CURRENT_USER;
    let path = user_backup_path();
    let mut b: UserBackup = match load_json(&path) {
        Loaded::Ok(b) => b,
        Loaded::Missing => UserBackup { version: 1, ..Default::default() },
        Loaded::Corrupt(_) => return,
    };
    if b.xbox_button.is_some() {
        return;
    }
    let k = Key::open(root, GAMEBAR_KEY, false);
    b.xbox_button = Some(RegBackup::read(k.as_ref(), XBOX_BUTTON_VALUE));
    drop(k);
    if let Err(e) = save_json(&path, &b) {
        crate::log!("user settings: cannot save backup ({e}); Xbox button left alone");
        return;
    }
    let ok = Key::create(root, GAMEBAR_KEY).is_some_and(|k| k.set_dword(XBOX_BUTTON_VALUE, 0));
    crate::log!("user settings: {XBOX_BUTTON_VALUE} = 0 ({})", if ok { "ok" } else { "FAILED" });
}

/// Revert one user's settings in the hive at `root`, from `backup`.
fn revert_user(root: HKEY, backup: &Path, who: &str) -> Result<(), String> {
    let applied = marker_set(root);
    let mut errors = Vec::new();
    match load_json::<UserBackup>(backup) {
        Loaded::Ok(b) => {
            crate::log!("revert[{who}]: backup found: {b:?}");
            if let Some(sb) = &b.swap_effect {
                let cur = Key::open(root, DX_KEY, false).and_then(|k| k.get_string(DX_VALUE));
                let mut tokens: Vec<String> = cur.as_deref().map(split_tokens).unwrap_or_default();
                tokens.retain(|t| !is_swap_token(t));
                if let Some(p) = &sb.prior_token {
                    tokens.push(p.clone());
                }
                let ok = if tokens.is_empty() && !sb.value_existed {
                    Key::open(root, DX_KEY, true).map_or(true, |k| k.delete_value(DX_VALUE))
                } else {
                    Key::create(root, DX_KEY).is_some_and(|k| k.set_string(DX_VALUE, &join_tokens(&tokens)))
                };
                if ok {
                    crate::log!("revert[{who}]: {DX_VALUE} restored (SwapEffectUpgradeEnable -> {:?})", sb.prior_token);
                } else {
                    errors.push(format!("{who}: could not restore {DX_VALUE}"));
                }
            }
            if let Some(g) = &b.auto_game_mode {
                match g.restore(root, GAMEBAR_KEY, GAMEMODE_VALUE) {
                    Ok(m) => crate::log!("revert[{who}]: {m}"),
                    Err(e) => errors.push(format!("{who}: {e}")),
                }
            }
            if let Some(g) = &b.xbox_button {
                match g.restore(root, GAMEBAR_KEY, XBOX_BUTTON_VALUE) {
                    Ok(m) => crate::log!("revert[{who}]: {m}"),
                    Err(e) => errors.push(format!("{who}: {e}")),
                }
            }
            if errors.is_empty() {
                retire(backup);
            }
        }
        other if applied => {
            let why = match other {
                Loaded::Corrupt(e) => format!("corrupt ({e})"),
                _ => "missing".into(),
            };
            crate::log!("revert[{who}]: backup.json is {why}; falling back to Windows defaults:");
            let cur = Key::open(root, DX_KEY, false).and_then(|k| k.get_string(DX_VALUE));
            if let Some(cur) = cur {
                let mut tokens = split_tokens(&cur);
                tokens.retain(|t| !t.eq_ignore_ascii_case(SWAP_TOKEN));
                let ok = if tokens.is_empty() {
                    Key::open(root, DX_KEY, true).is_some_and(|k| k.delete_value(DX_VALUE))
                } else {
                    Key::create(root, DX_KEY).is_some_and(|k| k.set_string(DX_VALUE, &join_tokens(&tokens)))
                };
                if ok {
                    crate::log!("revert[{who}]:   removed {SWAP_TOKEN}; from {DX_VALUE}");
                } else {
                    errors.push(format!("{who}: could not edit {DX_VALUE}"));
                }
            }
            crate::log!("revert[{who}]:   {GAMEMODE_VALUE}: left on (Windows default)");
        }
        _ => {
            crate::log!("revert[{who}]: Hearth never applied settings here; nothing to do");
        }
    }
    if errors.is_empty() {
        reg::delete_tree(root, MARKER_KEY);
        reg::delete_tree(root, LEGACY_MARKER_KEY);
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn enable_privilege(name: &str) -> bool {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let n = wide(name);
        let mut luid = LUID { LowPart: 0, HighPart: 0 };
        let mut ok = LookupPrivilegeValueW(null(), n.as_ptr(), &mut luid) != 0;
        if ok {
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
            };
            ok = AdjustTokenPrivileges(token, 0, &tp, 0, null_mut(), null_mut()) != 0
                && windows_sys::Win32::Foundation::GetLastError() == 0;
        }
        CloseHandle(token);
        ok
    }
}

fn expand_env(s: &str) -> String {
    let src = wide(s);
    let mut buf = vec![0u16; 1024];
    let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if n == 0 || n as usize > buf.len() {
        return s.to_string();
    }
    from_wide(&buf)
}

/// Real user profiles: (SID, profile directory).
pub fn user_profiles() -> Vec<(String, PathBuf)> {
    let Some(list) = Key::open(HKEY_LOCAL_MACHINE, PROFILE_LIST, false) else { return Vec::new() };
    list.subkeys()
        .into_iter()
        .filter(|sid| (sid.starts_with("S-1-5-21-") || sid.starts_with("S-1-12-1-")) && !sid.ends_with(".bak"))
        .filter_map(|sid| {
            let k = Key::open(HKEY_LOCAL_MACHINE, &format!("{PROFILE_LIST}\\{sid}"), false)?;
            let dir = expand_env(&k.get_string("ProfileImagePath")?);
            Some((sid, PathBuf::from(dir)))
        })
        .collect()
}

/// Revert per-user settings for every user on the PC (elevated).
pub fn revert_all_users() -> Result<(), String> {
    let restore = enable_privilege("SeRestorePrivilege");
    let backup = enable_privilege("SeBackupPrivilege");
    if !(restore && backup) {
        crate::log!("revert: could not enable backup/restore privileges; offline hives will be skipped");
    }
    let mut errors = Vec::new();
    for (sid, dir) in user_profiles() {
        let mut backup_file = dir.join("AppData\\Local\\Hearth\\backup.json");
        let legacy_backup = dir.join("AppData\\Local\\ConsoleMode\\backup.json");
        if !backup_file.is_file() && legacy_backup.is_file() {
            backup_file = legacy_backup;
        }
        let who = format!("{sid} {}", dir.display());
        if let Some(hive) = Key::open(HKEY_USERS, &sid, true) {
            // Logged in: hive already mounted under HKEY_USERS\<SID>.
            if let Err(e) = revert_user(hive.0, &backup_file, &who) {
                errors.push(e);
            }
            continue;
        }
        let ntuser = dir.join("NTUSER.DAT");
        if !ntuser.is_file() {
            continue;
        }
        let mount = wide("HearthTmp");
        let file = util::wide_os(ntuser.as_os_str());
        let r = unsafe { RegLoadKeyW(HKEY_USERS, mount.as_ptr(), file.as_ptr()) };
        if r != 0 {
            crate::log!("revert[{who}]: could not load hive (error {r}); skipped");
            if backup_file.is_file() {
                errors.push(format!("{who}: hive not loadable"));
            }
            continue;
        }
        let result = match Key::open(HKEY_USERS, "HearthTmp", true) {
            Some(hive) => revert_user(hive.0, &backup_file, &who),
            None => Err(format!("{who}: could not open loaded hive")),
        }; // `hive` is dropped (closed) here, before unloading.
        let u = unsafe { RegUnLoadKeyW(HKEY_USERS, mount.as_ptr()) };
        if u != 0 {
            crate::log!("revert[{who}]: warning: RegUnLoadKey failed ({u})");
        }
        if let Err(e) = result {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// `--purge`: delete config, backups and logs, machine-wide and for every user.
pub fn purge() {
    for (_, dir) in user_profiles() {
        for name in ["Hearth", "ConsoleMode"] {
            let d = dir.join("AppData\\Local").join(name);
            if d.is_dir() {
                let _ = fs::remove_dir_all(&d);
            }
        }
    }
    let _ = fs::remove_dir_all(util::machine_dir());
    let _ = fs::remove_dir_all(util::legacy_machine_dir());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tokens_roundtrip() {
        let t = split_tokens("AutoHDREnable=1;SwapEffectUpgradeEnable=0;");
        assert_eq!(t, vec!["AutoHDREnable=1", "SwapEffectUpgradeEnable=0"]);
        assert_eq!(join_tokens(&t), "AutoHDREnable=1;SwapEffectUpgradeEnable=0;");
        assert!(is_swap_token("swapeffectupgradeenable=1"));
        assert_eq!(join_tokens(&[]), "");
    }
    #[test]
    fn guid_roundtrip() {
        let s = guid_to_string(&HIGH_PERFORMANCE);
        assert_eq!(s, "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c");
        let g = guid_from_string(&s).unwrap();
        assert_eq!(guid_to_string(&g), s);
    }
}

// ----- early start (Winlogon Userinit) -----
//
// Winlogon starts every program in the Userinit list before Explorer, so the
// splash is up before the desktop can show. This value is critical for
// signing in, so: only our own entry is ever added or removed, the rest of
// the value is kept exactly, and nothing is written unless the value looks
// normal (it starts with userinit.exe).

const WINLOGON_KEY: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon";
const USERINIT_VALUE: &str = "Userinit";

/// `value` with our entry added (None if it's already there or the value isn't normal).
pub fn userinit_with(value: &str, exe: &str) -> Option<String> {
    let entries: Vec<&str> = value.split(',').map(str::trim).filter(|e| !e.is_empty()).collect();
    let first = entries.first()?.trim_matches('"').to_ascii_lowercase();
    if !first.ends_with("userinit.exe") {
        return None;
    }
    // An entry under the old name (ConsoleMode) is swapped for ours in this one write.
    let has_new = entries.iter().any(|e| is_current(e));
    let has_old = entries.iter().any(|e| is_legacy(e));
    if has_new && !has_old {
        return None;
    }
    let mut v: Vec<String> = entries.iter().filter(|e| !is_legacy(e)).map(|e| e.to_string()).collect();
    if !has_new {
        v.push(format!("\"{exe}\""));
    }
    Some(v.join(",") + ",")
}

/// `value` with our entry removed (None if it isn't there or the result isn't normal).
pub fn userinit_without(value: &str) -> Option<String> {
    let entries: Vec<&str> = value.split(',').map(str::trim).filter(|e| !e.is_empty()).collect();
    if !entries.iter().any(|e| is_ours(e)) {
        return None;
    }
    let kept: Vec<&str> = entries.into_iter().filter(|e| !is_ours(e)).collect();
    let first = kept.first()?.trim_matches('"').to_ascii_lowercase();
    first.ends_with("userinit.exe").then(|| kept.join(",") + ",")
}

fn is_current(entry: &str) -> bool {
    entry.trim_matches('"').to_ascii_lowercase().ends_with("\\hearth.exe")
}

/// The entry under the product's old name, ConsoleMode.
fn is_legacy(entry: &str) -> bool {
    entry.trim_matches('"').to_ascii_lowercase().ends_with("\\consolemode.exe")
}

fn is_ours(entry: &str) -> bool {
    is_current(entry) || is_legacy(entry)
}

/// `--migrate-legacy`: Userinit starts hearth.exe instead of consolemode.exe, in one write.
pub fn migrate_userinit() -> Result<String, String> {
    let k = Key::open(HKEY_LOCAL_MACHINE, WINLOGON_KEY, true).ok_or("could not open the Winlogon key")?;
    let cur = k.get_string(USERINIT_VALUE).ok_or("Userinit value missing; left alone")?;
    if !cur.split(',').any(|e| is_legacy(e.trim())) {
        return Ok("Userinit has no old entry".into());
    }
    let exe = util::exe_path().display().to_string();
    match userinit_with(&cur, &exe) {
        Some(v) if k.set_string(USERINIT_VALUE, &v) => Ok(format!("Userinit = {v:?} (was {cur:?})")),
        Some(_) => Err("could not write Userinit".into()),
        None => Err(format!("Userinit is unusual ({cur:?}); left alone")),
    }
}

/// Add or remove our Userinit entry.
pub fn set_early_start(on: bool) -> Result<String, String> {
    let k = Key::open(HKEY_LOCAL_MACHINE, WINLOGON_KEY, true).ok_or("could not open the Winlogon key")?;
    let cur = k.get_string(USERINIT_VALUE).ok_or("Userinit value missing; left alone")?;
    let exe = util::exe_path().display().to_string();
    let new = if on { userinit_with(&cur, &exe) } else { userinit_without(&cur) };
    match new {
        None if on && cur.to_ascii_lowercase().contains("hearth.exe") => Ok("early start already on".into()),
        None if on => Err(format!("Userinit is unusual ({cur:?}); early start not added")),
        None => Ok("early start was off".into()),
        Some(v) => {
            if k.set_string(USERINIT_VALUE, &v) {
                Ok(format!("Userinit = {v:?} (was {cur:?})"))
            } else {
                Err("could not write Userinit".into())
            }
        }
    }
}

#[cfg(test)]
mod userinit_tests {
    use super::*;
    const EXE: &str = "C:\\Program Files\\Hearth\\hearth.exe";

    #[test]
    fn adds_and_removes_only_ours() {
        let orig = "C:\\Windows\\system32\\userinit.exe,";
        let with = userinit_with(orig, EXE).unwrap();
        assert_eq!(with, "C:\\Windows\\system32\\userinit.exe,\"C:\\Program Files\\Hearth\\hearth.exe\",");
        assert_eq!(userinit_with(&with, EXE), None); // already there
        assert_eq!(userinit_without(&with).unwrap(), orig);
        assert_eq!(userinit_without(orig), None);
        // Someone else's entry is kept either way.
        let other = "C:\\Windows\\system32\\userinit.exe,C:\\tool\\x.exe,";
        let w = userinit_with(other, EXE).unwrap();
        assert_eq!(userinit_without(&w).unwrap(), other);
    }

    #[test]
    fn leaves_unusual_values_alone() {
        assert_eq!(userinit_with("", EXE), None);
        assert_eq!(userinit_with("C:\\evil.exe,", EXE), None);
        assert_eq!(userinit_without("\"C:\\Program Files\\Hearth\\hearth.exe\","), None);
    }

    #[test]
    fn replaces_the_old_name_in_one_step() {
        let old = "C:\\Windows\\system32\\userinit.exe,\"C:\\Program Files\\ConsoleMode\\consolemode.exe\",";
        let new = userinit_with(old, EXE).unwrap();
        assert_eq!(new, "C:\\Windows\\system32\\userinit.exe,\"C:\\Program Files\\Hearth\\hearth.exe\",");
        assert_eq!(userinit_without(old).unwrap(), "C:\\Windows\\system32\\userinit.exe,");
        let both = format!("{old}\"{EXE}\",");
        assert_eq!(userinit_with(&both, EXE).unwrap(), new);
    }
}
