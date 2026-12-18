//! Hearth: boot Windows into Steam's Deck UI, switch to the desktop and back.

#![windows_subsystem = "windows"]

mod config;
mod control;
mod cover;
mod hdr;
mod hotkey;
mod log;
mod migrate;
mod cpuapply;
mod netapply;
mod netreq;
mod reg;
mod session;
mod splashgeo;
mod settings;
mod steam;
mod taskbar;
mod util;
mod vdesk;

use config::Mode;

const USAGE: &str = "hearth.exe [option]

  (none)              Run the session (normally started at login)
  --gamemode          Switch the running session to Game Mode
  --desktop           Switch the running session to the desktop
  --toggle            Toggle between the two
  --restore           Emergency: show the taskbar, stop the session, exit
  --probe             Log Steam's windows (to check the Big Picture title)

Installer / uninstaller (elevated):
  --apply-settings [--start-in gamemode|desktop] [--quiet-signin] [--early-start]
  --revert-settings   Revert machine and every user's settings
  --stop-all          Stop the session in every logged-in user session
  --migrate-legacy  Move a ConsoleMode install's settings and startup entries to Hearth
  --purge             Delete config, backups and logs";

fn main() {
    util::migrate_user_dir();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first().map(|s| s.to_ascii_lowercase());

    // Machine-wide commands log to ProgramData; everything else per user.
    let machine = matches!(
        first.as_deref(),
        Some("--apply-settings" | "--migrate-legacy" | "--revert-settings" | "--stop-all" | "--purge" | "--apply-network" | "--setup-network")
    );
    log::init(if machine {
        util::machine_dir().join(match first.as_deref() {
            Some("--apply-settings" | "--migrate-legacy") => "setup.log",
            Some("--apply-network" | "--setup-network") => "network.log",
            _ => "uninstall.log",
        })
    } else {
        util::user_dir().join("hearth.log")
    });

    // Restore the taskbar on any panic, before the process aborts.
    std::panic::set_hook(Box::new(|info| {
        log::write(&format!("PANIC: {info}"));
        taskbar::restore_from_state();
    }));

    let code = match first.as_deref() {
        None => session::run(None),
        Some("--gamemode") => forward_or_run("gamemode", Some(Mode::GameMode)),
        Some("--desktop") => forward_or_run("desktop", Some(Mode::Desktop)),
        Some("--toggle") => forward_or_run("toggle", None),
        // Sent by the home screen; never start a session for these.
        Some("--bigpicture") => {
            if !control::send("bigpicture") {
                steam::open_bigpicture();
            }
            0
        }
        Some("--game-ended") => {
            control::send("game-ended");
            0
        }
        // From the home screen: a game SteamCMD installed is ready; Steam reads it on restart.
        Some("--restart-steam") => {
            control::send("restart-steam");
            0
        }
        // From the home screen: the user asked to come back (View + Menu held).
        Some("--home") => {
            control::send("home");
            0
        }
        Some("--restore") => control::restore(),
        Some("--cover-test") => cover::test(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(2), args.get(2).and_then(|s| s.parse().ok())),
        Some("--splash-preview") => cover::preview(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10), args.get(2).and_then(|s| s.parse().ok())),
        Some("--probe") => {
            steam::probe(&config::load());
            if let Some(p) = log::path() {
                util::message_box(&format!("Steam's windows were written to:\n{}", p.display()), "Hearth probe");
            }
            0
        }
        Some("--apply-settings") => {
            let start_in = args
                .iter()
                .position(|a| a.eq_ignore_ascii_case("--start-in"))
                .and_then(|i| args.get(i + 1))
                .and_then(|v| Mode::parse(v));
            let quiet = args.iter().any(|a| a.eq_ignore_ascii_case("--quiet-signin"));
            let early = args.iter().any(|a| a.eq_ignore_ascii_case("--early-start"));
            match settings::apply_machine(start_in, quiet, early) {
                Ok(()) => {
                    log!("apply: done");
                    0
                }
                Err(e) => {
                    log!("apply: finished with errors: {e}");
                    1
                }
            }
        }
        Some("--revert-settings") => {
            log!("revert: starting");
            let m = settings::revert_machine();
            let u = settings::revert_all_users();
            for e in [&m, &u].into_iter().filter_map(|r| r.as_ref().err()) {
                log!("revert: error: {e}");
            }
            log!("revert: done; a reboot is needed for HAGS to revert");
            if m.is_ok() && u.is_ok() { 0 } else { 1 }
        }
        Some("--stop-all") => control::stop_all(),
        Some("--migrate-legacy") => migrate::run(),
        Some("--apply-network") => netapply::run(),
        Some("--apply-cpu") => cpuapply::run(),
        Some("--setup-cpu") => match cpuapply::setup(&util::exe_path()) {
            Ok(()) => {
                log!("cpu helper task created");
                0
            }
            Err(e) => {
                log!("cpu helper task: {e}");
                1
            }
        },
        // Only the network helper (the installer does this in --apply-settings).
        Some("--setup-network") => match netapply::setup(&util::exe_path()) {
            Ok(()) => {
                log!("network helper task created");
                0
            }
            Err(e) => {
                log!("network helper task: {e}");
                1
            }
        },
        Some("--purge") => {
            settings::purge();
            0
        }
        Some("--help" | "-h" | "/?") => {
            util::message_box(USAGE, "Hearth");
            0
        }
        Some(other) => {
            log!("unknown option {other}");
            util::message_box(USAGE, "Hearth");
            2
        }
    };
    std::process::exit(code);
}

/// Hand the command to the running session; if there is none, become it.
fn forward_or_run(cmd: &str, mode: Option<Mode>) -> i32 {
    if control::send(cmd) {
        return 0;
    }
    session::run(mode)
}
