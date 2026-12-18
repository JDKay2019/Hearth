//! `--migrate-legacy` (elevated, run by the installer after the new files are
//! in place and before `--apply-settings`): moves a ConsoleMode install's
//! settings, backups and startup entries over to Hearth. Nothing here deletes
//! a program: the installer removes the old folder only when this succeeds.
//!
//! The one entry that matters for signing in, Winlogon's Userinit, is swapped
//! from consolemode.exe to hearth.exe in a single write, first.

use std::fs;
use std::path::Path;

use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;

use crate::reg::Key;
use crate::{settings, util};

const OLD_RUN_VALUE: &str = "ConsoleMode";
const OLD_TASKS: [&str; 3] = ["ConsoleMode", "ConsoleMode CPU", "ConsoleMode Network"];
const ICM: [(&str, &str); 2] = [("ConsoleMode HDR A.icm", "Hearth HDR A.icm"), ("ConsoleMode HDR B.icm", "Hearth HDR B.icm")];

pub fn run() -> i32 {
    let mut errors: Vec<String> = Vec::new();

    // 1. Sign-in first: Userinit starts this exe, not the old one.
    match settings::migrate_userinit() {
        Ok(m) => crate::log!("migrate: {m}"),
        Err(e) => {
            crate::log!("migrate: Userinit: {e}");
            errors.push(e);
        }
    }

    // 2. Machine folder: config (the user's edits win over the default just
    //    installed), backup.json, logs. The helper folders are made again by
    //    --apply-settings with their own permissions, so they stay behind.
    let old = util::legacy_machine_dir();
    let new = util::machine_dir();
    if old.is_dir() {
        let _ = fs::create_dir_all(&new);
        let cfg = old.join("config.toml");
        if cfg.is_file() {
            match fs::copy(&cfg, new.join("config.toml")) {
                Ok(_) => crate::log!("migrate: config.toml carried over"),
                Err(e) => crate::log!("migrate: config.toml: {e}"),
            }
        }
        if let Ok(rd) = fs::read_dir(&old) {
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name();
                if p.is_dir() || name == "config.toml" {
                    continue;
                }
                let to = new.join(&name);
                if !to.exists() {
                    if let Err(err) = fs::rename(&p, &to) {
                        crate::log!("migrate: {}: {err}", name.to_string_lossy());
                        errors.push(format!("{}: {err}", name.to_string_lossy()));
                    }
                }
            }
        }
        if fs::remove_dir_all(&old).is_err() {
            crate::log!("migrate: {} could not be removed (left for the uninstaller)", old.display());
        }
        crate::log!("migrate: machine folder moved to {}", new.display());
    }

    // 3. Old scheduled tasks and the old Run value.
    for t in OLD_TASKS {
        if settings::schtasks(&["/Delete", "/TN", t, "/F"]).is_ok() {
            crate::log!("migrate: task \\{t} deleted");
        }
    }
    if let Some(k) = Key::open(HKEY_LOCAL_MACHINE, "Software\\Microsoft\\Windows\\CurrentVersion\\Run", true) {
        if k.get_string(OLD_RUN_VALUE).is_some() && k.delete_value(OLD_RUN_VALUE) {
            crate::log!("migrate: Run value {OLD_RUN_VALUE} removed");
        }
    }

    // 4. Every user: settings folder (settings, backup.json, art, sign-ins) and screenshots.
    for (sid, dir) in settings::user_profiles() {
        let local = dir.join("AppData").join("Local");
        let (from, to) = (local.join("ConsoleMode"), local.join("Hearth"));
        if from.is_dir() {
            util::merge_dir(&from, &to);
            crate::log!("migrate: {sid}: {} -> {}", from.display(), to.display());
            if from.exists() {
                errors.push(format!("{}: not fully moved", from.display()));
            }
        }
        let pics = dir.join("Pictures");
        let (from, to) = (pics.join("ConsoleMode"), pics.join("Hearth"));
        if from.is_dir() {
            util::merge_dir(&from, &to);
            crate::log!("migrate: {} -> {}", from.display(), to.display());
        }
    }

    // 5. HDR colour profiles keep their contents under the new names.
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let color = Path::new(&root).join("System32\\spool\\drivers\\color");
    for (o, n) in ICM {
        let (o, n) = (color.join(o), color.join(n));
        if o.is_file() {
            if !n.exists() {
                let _ = fs::copy(&o, &n);
            }
            let _ = fs::remove_file(&o);
        }
    }

    if errors.is_empty() {
        crate::log!("migrate: done");
        0
    } else {
        crate::log!("migrate: finished with errors: {}", errors.join("; "));
        1
    }
}
