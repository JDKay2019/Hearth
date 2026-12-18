//! Quick Settings' state and its worker thread: network link, Wi-Fi and
//! Bluetooth radios, Wi-Fi networks, and Bluetooth devices (paired ones, and
//! new ones found by a scan). Every Windows call blocks, so the UI only sends
//! jobs and reads a snapshot.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use windows::core::HSTRING;
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationCustomPairing, DevicePairingKinds, DevicePairingRequestedEventArgs, DevicePairingResultStatus, DeviceWatcher, DeviceInformationUpdate};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Foundation::TypedEventHandler;

use crate::net::{self, Link, Network};
use crate::system;

#[derive(Clone, Debug, PartialEq)]
pub struct BtDevice {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub link: Option<Link>,
    pub has_wifi: bool,
    /// None: no such radio.
    pub wifi_on: Option<bool>,
    pub bt_on: Option<bool>,
    pub networks: Vec<Network>,
    pub paired: Vec<BtDevice>,
    /// New devices found by the running Bluetooth scan.
    pub found: Vec<BtDevice>,
    pub bt_scanning: bool,
    /// Settings › Network: adapters, the Wi-Fi link, saved Wi-Fi networks,
    /// and whether the installed helper can apply changes.
    pub adapters: Vec<net::Adapter>,
    pub wifi_link: Option<net::WifiLink>,
    pub saved: Vec<net::Saved>,
    pub helper: bool,
    /// Something in progress ("Connecting to …"), shown on the page.
    pub busy: Option<String>,
    /// Results for a toast, taken by the UI.
    pub messages: Vec<String>,
}

enum Job {
    Refresh,
    WifiScan,
    SetRadio(RadioKind, bool),
    Connect(Network, Option<String>),
    BtScan(bool),
    Pair(String, String),
    Unpair(String, String),
    /// A network change and what it is, in words ("set a manual IP address").
    Net(crate::netreq::Request, String),
}

pub struct Quick {
    state: Arc<Mutex<State>>,
    tx: Sender<Job>,
}

impl Quick {
    pub fn start(ctx: egui::Context, test: bool) -> Quick {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = channel::<Job>();
        let st = state.clone();
        let _ = std::thread::Builder::new().name("quick".into()).spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            refresh(&st);
            ctx.request_repaint();
            let mut last_refresh = Instant::now();
            let mut scan: Option<Scan> = None;
            loop {
                let job = match rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(j) => Some(j),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                    Err(_) => return,
                };
                // A Bluetooth scan stops by itself after 30 s.
                if scan.as_ref().is_some_and(|s| s.started.elapsed() > Duration::from_secs(30)) {
                    scan = None;
                    set(&st, |s| s.bt_scanning = false);
                }
                if let Some(s) = &scan {
                    let found = s.found.lock().map(|v| v.clone()).unwrap_or_default();
                    set(&st, |s| s.found = found);
                    ctx.request_repaint();
                }
                // The network pill by the clock stays current.
                let resting = crate::system::RESTING.load(std::sync::atomic::Ordering::Relaxed);
                if job.is_none() && !resting && last_refresh.elapsed() > Duration::from_secs(30) {
                    refresh(&st);
                    last_refresh = Instant::now();
                    ctx.request_repaint();
                }
                let Some(job) = job else { continue };
                match job {
                    Job::Refresh => refresh(&st),
                    Job::WifiScan => {
                        net::scan();
                        std::thread::sleep(Duration::from_secs(3));
                        let nets = net::wifi_networks(false);
                        set(&st, |s| s.networks = nets);
                    }
                    Job::SetRadio(kind, on) => {
                        if test {
                            msg(&st, "Test run: radios left as they are".into());
                        } else if let Err(e) = set_radio(kind, on) {
                            msg(&st, format!("Couldn't change it ({e})"));
                        }
                        std::thread::sleep(Duration::from_millis(600));
                        refresh(&st);
                    }
                    Job::Connect(n, pw) => {
                        if test {
                            msg(&st, format!("Test run: would connect to {}", n.ssid));
                        } else {
                            set(&st, |s| s.busy = Some(format!("Connecting to {}\u{2026}", n.ssid)));
                            ctx.request_repaint();
                            match net::connect(&n, pw.as_deref()) {
                                Ok(()) => {
                                    // Connecting finishes in the background: wait for it.
                                    let t = Instant::now();
                                    let mut ok = false;
                                    while t.elapsed() < Duration::from_secs(15) {
                                        std::thread::sleep(Duration::from_millis(700));
                                        if net::wifi_networks(false).iter().any(|x| x.ssid == n.ssid && x.connected) {
                                            ok = true;
                                            break;
                                        }
                                    }
                                    msg(&st, if ok { format!("Connected to {}", n.ssid) } else { format!("Couldn't connect to {}", n.ssid) });
                                }
                                Err(e) => msg(&st, format!("{}: {e}", n.ssid)),
                            }
                            set(&st, |s| s.busy = None);
                        }
                        refresh(&st);
                    }
                    Job::BtScan(on) => {
                        scan = if on { Scan::start() } else { None };
                        set(&st, |s| {
                            s.bt_scanning = scan.is_some();
                            s.found.clear();
                        });
                    }
                    Job::Pair(id, name) => {
                        if test {
                            msg(&st, format!("Test run: would pair {name}"));
                        } else {
                            set(&st, |s| s.busy = Some(format!("Pairing {name}\u{2026}")));
                            ctx.request_repaint();
                            match pair(&id) {
                                Ok(pin) => msg(&st, match pin {
                                    Some(p) => format!("Paired {name} (code {p})"),
                                    None => format!("Paired {name}"),
                                }),
                                Err(e) => msg(&st, format!("Couldn't pair {name} ({e})")),
                            }
                            set(&st, |s| {
                                s.busy = None;
                                s.found.retain(|d| d.id != id);
                            });
                        }
                        refresh(&st);
                    }
                    Job::Net(req, what) => {
                        if test {
                            msg(&st, format!("Test run: would {what}"));
                        } else {
                            set(&st, |s| s.busy = Some("Applying\u{2026}".into()));
                            ctx.request_repaint();
                            let r = match &req {
                                crate::netreq::Request::Forget { ssid } => net::forget(ssid),
                                r => net::apply(r),
                            };
                            match r {
                                Ok(()) => msg(&st, format!("Done: {what}")),
                                Err(e) => msg(&st, format!("Couldn't {what} ({e})")),
                            }
                            // A new address takes a moment to show.
                            std::thread::sleep(Duration::from_millis(1500));
                            set(&st, |s| s.busy = None);
                        }
                        refresh(&st);
                    }
                    Job::Unpair(id, name) => {
                        if test {
                            msg(&st, format!("Test run: would remove {name}"));
                        } else {
                            match unpair(&id) {
                                Ok(()) => msg(&st, format!("Removed {name}")),
                                Err(e) => msg(&st, format!("Couldn't remove {name} ({e})")),
                            }
                        }
                        refresh(&st);
                    }
                }
                ctx.request_repaint();
            }
        });
        Quick { state, tx }
    }

    pub fn snapshot(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn take_messages(&self) -> Vec<String> {
        self.state.lock().map(|mut s| std::mem::take(&mut s.messages)).unwrap_or_default()
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(Job::Refresh);
    }
    pub fn wifi_scan(&self) {
        let _ = self.tx.send(Job::WifiScan);
    }
    pub fn set_wifi(&self, on: bool) {
        let _ = self.tx.send(Job::SetRadio(RadioKind::WiFi, on));
    }
    pub fn set_bluetooth(&self, on: bool) {
        let _ = self.tx.send(Job::SetRadio(RadioKind::Bluetooth, on));
    }
    pub fn connect(&self, n: Network, password: Option<String>) {
        let _ = self.tx.send(Job::Connect(n, password));
    }
    pub fn bt_scan(&self, on: bool) {
        let _ = self.tx.send(Job::BtScan(on));
    }
    pub fn pair(&self, d: &BtDevice) {
        let _ = self.tx.send(Job::Pair(d.id.clone(), d.name.clone()));
    }
    pub fn unpair(&self, d: &BtDevice) {
        let _ = self.tx.send(Job::Unpair(d.id.clone(), d.name.clone()));
    }
    pub fn network_change(&self, req: crate::netreq::Request, what: String) {
        let _ = self.tx.send(Job::Net(req, what));
    }
}

fn set(st: &Mutex<State>, f: impl FnOnce(&mut State)) {
    if let Ok(mut s) = st.lock() {
        f(&mut s);
    }
}

fn msg(st: &Mutex<State>, m: String) {
    system::log(&format!("quick: {m}"));
    set(st, |s| s.messages.push(m));
}

fn refresh(st: &Mutex<State>) {
    let link = net::link();
    let has_wifi = net::has_wifi();
    let networks = if has_wifi { net::wifi_networks(false) } else { Vec::new() };
    let (wifi_on, bt_on) = radios();
    let paired = paired_devices();
    let adapters = net::adapters();
    let wifi_link = if has_wifi { net::wifi_link() } else { None };
    let saved = if has_wifi { net::saved_networks() } else { Vec::new() };
    let helper = net::helper_ready();
    set(st, |s| {
        s.adapters = adapters;
        s.wifi_link = wifi_link;
        s.saved = saved;
        s.helper = helper;
        s.link = Some(link);
        s.has_wifi = has_wifi;
        s.networks = networks;
        s.wifi_on = wifi_on;
        s.bt_on = bt_on;
        s.paired = paired;
    });
}

fn radios() -> (Option<bool>, Option<bool>) {
    let r = (|| -> windows::core::Result<(Option<bool>, Option<bool>)> {
        let _ = Radio::RequestAccessAsync()?.join();
        let list = Radio::GetRadiosAsync()?.join()?;
        let (mut w, mut b) = (None, None);
        for r in &list {
            let on = r.State()? == RadioState::On;
            match r.Kind()? {
                RadioKind::WiFi => w = Some(w.unwrap_or(false) | on),
                RadioKind::Bluetooth => b = Some(b.unwrap_or(false) | on),
                _ => {}
            }
        }
        Ok((w, b))
    })();
    r.unwrap_or((None, None))
}

fn set_radio(kind: RadioKind, on: bool) -> windows::core::Result<()> {
    let _ = Radio::RequestAccessAsync()?.join();
    for r in &Radio::GetRadiosAsync()?.join()? {
        if r.Kind()? == kind {
            r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.join()?;
        }
    }
    Ok(())
}

/// Paired Bluetooth devices (classic and Low Energy, such as Xbox controllers).
fn paired_devices() -> Vec<BtDevice> {
    let mut out: Vec<BtDevice> = Vec::new();
    let classic = BluetoothDevice::GetDeviceSelectorFromPairingState(true);
    let le = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true);
    for (sel, is_le) in [(classic, false), (le, true)] {
        let Ok(sel) = sel else { continue };
        let Ok(list) = DeviceInformation::FindAllAsyncAqsFilter(&sel).and_then(|op| op.join()) else { continue };
        for d in &list {
            let (Ok(id), Ok(name)) = (d.Id(), d.Name()) else { continue };
            let connected = if is_le {
                BluetoothLEDevice::FromIdAsync(&id).and_then(|o| o.join()).and_then(|x| x.ConnectionStatus()).is_ok_and(|s| s == BluetoothConnectionStatus::Connected)
            } else {
                BluetoothDevice::FromIdAsync(&id).and_then(|o| o.join()).and_then(|x| x.ConnectionStatus()).is_ok_and(|s| s == BluetoothConnectionStatus::Connected)
            };
            let name = name.to_string();
            if name.is_empty() || out.iter().any(|o| o.name == name && o.connected >= connected) {
                continue;
            }
            out.retain(|o| o.name != name);
            out.push(BtDevice { id: id.to_string(), name, connected });
        }
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.cmp(&b.name)));
    out
}

/// A running search for new Bluetooth devices.
struct Scan {
    watchers: Vec<DeviceWatcher>,
    found: Arc<Mutex<Vec<BtDevice>>>,
    started: Instant,
}

impl Scan {
    fn start() -> Option<Scan> {
        let found: Arc<Mutex<Vec<BtDevice>>> = Arc::new(Mutex::new(Vec::new()));
        let mut watchers = Vec::new();
        for sel in [BluetoothDevice::GetDeviceSelectorFromPairingState(false), BluetoothLEDevice::GetDeviceSelectorFromPairingState(false)] {
            let Ok(sel) = sel else { continue };
            let Ok(w) = DeviceInformation::CreateWatcherAqsFilter(&sel) else { continue };
            let f = found.clone();
            let _ = w.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(move |_, d| {
                if let Some(d) = d.as_ref() {
                    let (id, name) = (d.Id()?.to_string(), d.Name()?.to_string());
                    if !name.is_empty() {
                        if let Ok(mut v) = f.lock() {
                            if !v.iter().any(|x| x.id == id || x.name == name) {
                                v.push(BtDevice { id, name, connected: false });
                            }
                        }
                    }
                }
                Ok(())
            }));
            let f = found.clone();
            let _ = w.Removed(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, u| {
                if let Some(u) = u.as_ref() {
                    let id = u.Id()?.to_string();
                    if let Ok(mut v) = f.lock() {
                        v.retain(|x| x.id != id);
                    }
                }
                Ok(())
            }));
            // Updated must be handled too, or Windows doesn't send Added for everything.
            let _ = w.Updated(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(|_, _| Ok(())));
            if w.Start().is_ok() {
                watchers.push(w);
            }
        }
        (!watchers.is_empty()).then(|| Scan { watchers, found, started: Instant::now() })
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        for w in &self.watchers {
            let _ = w.Stop();
        }
    }
}

/// Pair; accepts Windows' confirm requests (controllers and headsets need
/// none, some show a code to compare, which comes back for the toast).
fn pair(id: &str) -> Result<Option<String>, String> {
    let d = DeviceInformation::CreateFromIdAsync(&HSTRING::from(id)).and_then(|o| o.join()).map_err(|e| e.message())?;
    let custom: DeviceInformationCustomPairing = d.Pairing().and_then(|p| p.Custom()).map_err(|e| e.message())?;
    let pin: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let p = pin.clone();
    let token = custom
        .PairingRequested(&TypedEventHandler::<DeviceInformationCustomPairing, DevicePairingRequestedEventArgs>::new(move |_, a| {
            if let Some(a) = a.as_ref() {
                if let Ok(code) = a.Pin() {
                    if !code.is_empty() {
                        *p.lock().unwrap() = Some(code.to_string());
                    }
                }
                a.Accept()?;
            }
            Ok(())
        }))
        .map_err(|e| e.message())?;
    let kinds = DevicePairingKinds::ConfirmOnly | DevicePairingKinds::ConfirmPinMatch | DevicePairingKinds::DisplayPin;
    let r = custom.PairAsync(kinds).and_then(|o| o.join()).and_then(|r| r.Status());
    let _ = custom.RemovePairingRequested(token);
    match r {
        Ok(DevicePairingResultStatus::Paired) | Ok(DevicePairingResultStatus::AlreadyPaired) => Ok(pin.lock().unwrap().clone()),
        Ok(s) => Err(format!("status {}", s.0)),
        Err(e) => Err(e.message()),
    }
}

fn unpair(id: &str) -> Result<(), String> {
    let d = DeviceInformation::CreateFromIdAsync(&HSTRING::from(id)).and_then(|o| o.join()).map_err(|e| e.message())?;
    let r = d.Pairing().and_then(|p| p.UnpairAsync()).and_then(|o| o.join()).and_then(|r| r.Status()).map_err(|e| e.message())?;
    if r.0 == 0 || r.0 == 1 {
        Ok(())
    } else {
        Err(format!("status {}", r.0))
    }
}
