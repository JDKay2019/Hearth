//! The home screen's side of the sleep timers (`power.rs`) and the Remote play page.

use super::*;

impl App {
    /// What the sleep timers decided: a warning, or time to sleep.
    pub(crate) fn power_events(&mut self) {
        let Some(rx) = &self.power_rx else { return };
        let outs: Vec<power::Out> = rx.try_iter().collect();
        for o in outs {
            match o {
                power::Out::None => {}
                power::Out::Warn { secs, countdown } => {
                    self.notify(if countdown {
                        format!("Going to sleep in {secs} seconds (Menu \u{203A} Power \u{203A} Sleep in changes it)")
                    } else {
                        format!("Going to sleep in {secs} seconds. Touch anything to stay awake")
                    });
                }
                power::Out::Sleep => {
                    if !self.dry_run && cloud::should_warn(cloud::syncing(), self.cloud_warned.map(|t| t.elapsed())) {
                        // An automatic sleep never asks: put off, the timer looks again in a minute.
                        self.cloud_warned = Some(Instant::now());
                        system::log("power: automatic sleep put off; Steam seems to be syncing");
                        self.notify("Steam seems to be syncing cloud saves: sleep put off".into());
                        continue;
                    }
                    system::log("power: sleeping (timer)");
                    power::perform(&power::Real, power::Act::Sleep, self.dry_run);
                }
            }
        }
    }

    /// The Remote play page's rows: the Sunshine host, the Moonlight client.
    pub(crate) fn remote_play_action(&mut self, a: Action) {
        let st = self.settings.rp.clone();
        match a {
            Action::RpSunshine => {
                let act = remoteplay::sunshine_act(&st);
                match (act, remoteplay::command(&st, act)) {
                    (remoteplay::SunAct::NotInstalled, _) => self.toast("Sunshine isn't installed".into()),
                    (remoteplay::SunAct::Service, _) => self.toast("Sunshine runs as a Windows service: start or stop it in Services (needs administrator)".into()),
                    (_, None) => self.toast("Couldn't find Sunshine".into()),
                    (act, Some(cmd)) => {
                        let start = act == remoteplay::SunAct::Start;
                        if self.dry_run {
                            self.toast(format!("Test run: would {} Sunshine", if start { "start" } else { "stop" }));
                        } else if remoteplay::run(&cmd) {
                            system::log(&format!("remote play: Sunshine {}", if start { "started" } else { "stopped" }));
                            self.settings.rp.sunshine_running = start;
                            self.toast(format!("Sunshine {}", if start { "is starting" } else { "stopped" }));
                        } else {
                            self.toast("That didn't work: Sunshine may be running as a service".into());
                        }
                    }
                }
                self.menu = Some(Menu::at(Page::RemotePlay, 0));
            }
            _ => match st.moonlight_exe {
                None => {
                    self.toast("Moonlight isn't installed".into());
                    self.menu = Some(Menu::at(Page::RemotePlay, 1));
                }
                Some(p) if self.dry_run => {
                    self.toast(format!("Test run: would open {}", p.display()));
                    self.menu = Some(Menu::at(Page::RemotePlay, 1));
                }
                Some(p) => {
                    remote::expect_app();
                    system::log("remote play: opening Moonlight");
                    if shell::open(&p.to_string_lossy(), None) {
                        system::watch_opened_app(vec!["Moonlight.exe".into()], true, true);
                    } else {
                        self.toast("Couldn't open Moonlight".into());
                    }
                }
            },
        }
    }
}
