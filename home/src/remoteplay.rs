//! Remote play: what is set up on this PC for streaming to or from it.
//!
//! Hearth does not install or configure anything. It finds Sunshine (the host
//! that Moonlight connects to) and the Moonlight client, shows whether the host
//! is running, and starts or stops it. The checks go through `Probe`, so the
//! tests use a fake PC and nothing real is started.

use std::path::PathBuf;

/// What the PC has (looked up on opening the page, and after an action).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Sunshine's exe, if installed.
    pub sunshine_exe: Option<PathBuf>,
    /// Running as a Windows service (can't be stopped without administrator rights).
    pub sunshine_service: bool,
    /// A sunshine.exe process exists.
    pub sunshine_running: bool,
    /// Moonlight's exe, if installed.
    pub moonlight_exe: Option<PathBuf>,
}

/// The questions asked of the system.
pub trait Probe {
    fn exists(&self, p: &str) -> bool;
    fn env(&self, name: &str) -> Option<String>;
    fn process_running(&self, exe: &str) -> bool;
    fn service_installed(&self, name: &str) -> bool;
}

/// Where each program normally is, per environment folder.
const SUNSHINE: &[(&str, &str)] = &[("ProgramFiles", "Sunshine\\sunshine.exe"), ("ProgramFiles(x86)", "Sunshine\\sunshine.exe")];
const MOONLIGHT: &[(&str, &str)] = &[
    ("LOCALAPPDATA", "Moonlight Game Streaming\\Moonlight.exe"),
    ("ProgramFiles", "Moonlight Game Streaming\\Moonlight.exe"),
    ("ProgramFiles(x86)", "Moonlight Game Streaming\\Moonlight.exe"),
];

fn find(p: &dyn Probe, places: &[(&str, &str)]) -> Option<PathBuf> {
    places.iter().find_map(|(var, rel)| {
        let full = format!("{}\\{}", p.env(var)?.trim_end_matches('\\'), rel);
        p.exists(&full).then(|| PathBuf::from(full))
    })
}

pub fn detect(p: &dyn Probe) -> Status {
    Status {
        sunshine_exe: find(p, SUNSHINE),
        sunshine_service: p.service_installed("SunshineService"),
        sunshine_running: p.process_running("sunshine.exe"),
        moonlight_exe: find(p, MOONLIGHT),
    }
}

/// What pressing the Sunshine row does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SunAct {
    Start,
    Stop,
    /// Runs as a Windows service: starting or stopping needs administrator rights.
    Service,
    NotInstalled,
}

pub fn sunshine_act(s: &Status) -> SunAct {
    if s.sunshine_exe.is_none() && !s.sunshine_service {
        SunAct::NotInstalled
    } else if s.sunshine_service {
        SunAct::Service
    } else if s.sunshine_running {
        SunAct::Stop
    } else {
        SunAct::Start
    }
}

/// The row's value.
pub fn sunshine_text(s: &Status) -> &'static str {
    match (sunshine_act(s), s.sunshine_running) {
        (SunAct::NotInstalled, _) => "Not installed",
        (SunAct::Service, true) => "Running (service)",
        (SunAct::Service, false) => "Stopped (service)",
        (_, true) => "Running",
        (_, false) => "Stopped",
    }
}

/// The row's label: the action it takes.
pub fn sunshine_label(s: &Status) -> &'static str {
    match sunshine_act(s) {
        SunAct::Start => "Start the Sunshine host",
        SunAct::Stop => "Stop the Sunshine host",
        SunAct::Service | SunAct::NotInstalled => "Sunshine host",
    }
}

/// A program to run and its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
}

/// The command that starts or stops the host (`None` when there is nothing to run).
pub fn command(s: &Status, act: SunAct) -> Option<Cmd> {
    match act {
        SunAct::Start => s.sunshine_exe.as_ref().map(|p| Cmd { program: p.to_string_lossy().into(), args: vec![] }),
        SunAct::Stop => Some(Cmd { program: "taskkill.exe".into(), args: vec!["/IM".into(), "sunshine.exe".into(), "/F".into()] }),
        SunAct::Service | SunAct::NotInstalled => None,
    }
}

/// The Moonlight row's value.
pub fn moonlight_text(s: &Status) -> &'static str {
    if s.moonlight_exe.is_some() {
        "Open"
    } else {
        "Not installed"
    }
}

/// The real PC.
pub struct Real;

impl Probe for Real {
    fn exists(&self, p: &str) -> bool {
        std::path::Path::new(p).is_file()
    }
    fn env(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }
    fn process_running(&self, exe: &str) -> bool {
        crate::system::process_running(exe)
    }
    fn service_installed(&self, name: &str) -> bool {
        crate::system::service_installed(name)
    }
}

/// Run the command, detached with no console window. False if it could not start.
pub fn run(c: &Cmd) -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(&c.program).args(&c.args).creation_flags(0x0800_0000).spawn().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    struct Fake {
        files: HashSet<&'static str>,
        procs: HashSet<&'static str>,
        service: bool,
    }
    impl Probe for Fake {
        fn exists(&self, p: &str) -> bool {
            self.files.contains(p)
        }
        fn env(&self, name: &str) -> Option<String> {
            match name {
                "ProgramFiles" => Some("C:\\Program Files".into()),
                "LOCALAPPDATA" => Some("C:\\Users\\x\\AppData\\Local\\".into()),
                _ => None,
            }
        }
        fn process_running(&self, exe: &str) -> bool {
            self.procs.contains(exe)
        }
        fn service_installed(&self, _: &str) -> bool {
            self.service
        }
    }

    fn pc(files: &[&'static str], procs: &[&'static str], service: bool) -> Fake {
        Fake { files: files.iter().copied().collect(), procs: procs.iter().copied().collect(), service }
    }

    #[test]
    fn nothing_installed() {
        let s = detect(&pc(&[], &[], false));
        assert_eq!(s, Status::default());
        assert_eq!(sunshine_act(&s), SunAct::NotInstalled);
        assert_eq!(sunshine_text(&s), "Not installed");
        assert_eq!(moonlight_text(&s), "Not installed");
        assert_eq!(command(&s, sunshine_act(&s)), None);
    }

    #[test]
    fn finds_both_and_starts_the_host() {
        let s = detect(&pc(&["C:\\Program Files\\Sunshine\\sunshine.exe", "C:\\Users\\x\\AppData\\Local\\Moonlight Game Streaming\\Moonlight.exe"], &[], false));
        assert_eq!(sunshine_act(&s), SunAct::Start);
        assert_eq!(sunshine_text(&s), "Stopped");
        assert_eq!(sunshine_label(&s), "Start the Sunshine host");
        assert_eq!(moonlight_text(&s), "Open");
        let c = command(&s, SunAct::Start).unwrap();
        assert_eq!(c.program, "C:\\Program Files\\Sunshine\\sunshine.exe");
        assert!(c.args.is_empty());
    }

    #[test]
    fn running_host_is_stopped_by_name() {
        let s = detect(&pc(&["C:\\Program Files\\Sunshine\\sunshine.exe"], &["sunshine.exe"], false));
        assert_eq!(sunshine_act(&s), SunAct::Stop);
        assert_eq!(sunshine_text(&s), "Running");
        let c = command(&s, SunAct::Stop).unwrap();
        assert_eq!((c.program.as_str(), c.args.join(" ").as_str()), ("taskkill.exe", "/IM sunshine.exe /F"));
    }

    #[test]
    fn a_service_is_left_alone() {
        let s = detect(&pc(&["C:\\Program Files\\Sunshine\\sunshine.exe"], &["sunshine.exe"], true));
        assert_eq!(sunshine_act(&s), SunAct::Service);
        assert_eq!(sunshine_text(&s), "Running (service)");
        assert_eq!(command(&s, SunAct::Service), None);
    }
}
