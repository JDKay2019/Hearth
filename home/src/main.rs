//! Hearth Home: a full-screen, controller-first library of installed Steam
//! games. Started by hearth.exe in Game Mode; games launch through Steam.

#![windows_subsystem = "windows"]

mod art;
mod find;
mod lists;
mod listui;
mod cpu;
mod launchfx;
mod launchwatch;
mod live;
mod front;
mod own;
mod profiles;
mod profsys;
mod browser;
mod audio;
mod display;
mod apps;
mod hdrcal;
mod files;
mod icons;
mod shell;
mod input;
mod amd;
mod achievements;
mod launchers;
mod overlay;
mod theme;
mod prompts;
mod sound;
mod osk;
mod remote;
mod library;
mod prefs;
mod splash;
#[path = "../../src/netreq.rs"]
mod netreq;
mod net;
mod netui;
mod friends;
mod steamchat;
mod gog;
mod steamcmd;
mod downloads;
mod notice;
mod notifs;
mod cloud;
mod power;
mod capture;
mod remoteplay;
mod captureui;
mod achwatch;
mod store;
mod media;
mod quick;
mod sections;
mod screenshot;
mod guide;
mod system;
mod padbat;
mod pick;
mod pickui;
mod viewer;
mod vdesk;
mod webview;

// The App, split by area: each of these holds an `impl App` block.
mod pages;
mod menu;
mod values;
mod nav;
mod ingame;
mod chat;
mod games;
mod launch;
mod web;
mod views;
mod home;
mod draw;
mod frame;
mod guideui;
mod powerui;
use pages::*;
use values::*;
use nav::*;
use ingame::*;
use games::*;
use home::*;
use draw::*;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Id, Key, Mesh, Painter, Pos2, Rect,
    Sense, Shape, Stroke, StrokeKind, TextureHandle, Vec2,
};

use art::{Art, Kind};
use input::{Nav, Pad};
use library::Game;

/// Steam's web chat (themed by webview.rs).

/// What fills the screen under the menus.
#[derive(Clone, Copy, PartialEq, Debug)]
enum View {
    Home,
    Files,
    Apps,
    Store,
}

/// A name being typed in the Files view.
enum PromptKind {
    Rename(std::path::PathBuf),
    NewFolder(std::path::PathBuf),
    /// An IP settings field (netui::F_*).
    Net(u8),
    StoreSearch,
    SteamKey,
    /// A Steam chat message to this account id.
    ChatMessage(u32),
    /// Find games: the search (results show behind it as you type).
    LibrarySearch,
    /// A new name for a game in Your games.
    GameName(u32),
    /// A new collection (the game it is made for goes in it; 0 = none).
    NewCollection(u32),
    /// A question for the AI guide.
    GuideAsk,
    /// The AI guide's API key (hidden as it is typed).
    GuideKey,
}

struct Prompt {
    kind: PromptKind,
    text: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum TopIcon {
    Network,
    Bluetooth,
    Volume,
    /// A wireless controller's battery (the lowest one).
    Pad(padbat::PadBat),
}

#[derive(Clone)]
struct Menu {
    page: Page,
    sel: usize,
    /// Item armed for confirmation, and when.
    confirm: Option<(usize, Instant)>,
}

/// How long the overlay takes to slide in, and out.
/// Games in the Recent games row.
const RECENT_MAX: usize = 15;
const OV_SLIDE_IN: Duration = Duration::from_millis(180);
const OV_SLIDE_OUT: Duration = Duration::from_millis(140);
const CONFIRM_DELAY: Duration = Duration::from_millis(500);
/// "Keep these settings?" reverts by itself after this long.
const KEEP_SECS: u64 = 15;
// Content is laid out around the screen centre; above 125% the game row would
// run into the button hints.
const UI_SCALES: &[f32] = &[0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

impl Menu {
    fn at(page: Page, sel: usize) -> Menu {
        Menu { page, sel, confirm: None }
    }

    /// `page` with the cursor on the row that opens `child` (coming back up).
    fn back_to(page: Page, child: Page) -> Menu {
        let sel = items(page).iter().position(|i| i.action == Action::Open(child)).unwrap_or(0);
        Menu::at(page, sel)
    }
}

/// A row of Open now: the running game, or an app window.
#[derive(Clone)]
struct OpenWin {
    label: String,
    hwnd: usize,
    game: bool,
    /// Shown on the right: "Playing", or the program's name.
    kind: String,
}

/// What the Audio and Video pages show (read when the page opens).
#[derive(Default)]
struct SettingsState {
    /// The GOG game whose install options are open (id, name).
    /// Downloads page: the rules for Hearth's own downloads, and the list (refreshed while it is open).
    dl: downloads::Policy,
    dl_rows: Vec<downloads::Row>,
    notif_rows: Vec<notifs::Entry>,
    /// Lists page: (name, games in it, is a smart list, its row id). Game collections page: (name, the game is in it). Play time page: (label, value, heading).
    list_rows: Vec<(String, usize, bool, lists::ListId)>,
    col_rows: Vec<(String, bool)>,
    stat_rows: Vec<(String, String, bool)>,
    /// Remote play page: what is installed and running (looked up when it opens).
    rp: remoteplay::Status,
    /// Captures page: the newest clips (read when it opens).
    clips: Vec<capture::Clip>,
    /// Power page: hibernation is turned on in Windows (read when it opens).
    hib_ok: bool,
    gog_pick: Option<(String, String)>,
    /// The GOG games folder picked in a test run (not saved).
    gog_dir_test: Option<String>,
    /// The Steam game whose SteamCMD download options are open; test-run Steam settings (not saved).
    steam_pick: Option<(u32, String)>,
    steam_dir_test: Option<String>,
    /// The game whose Options are open, and their rows.
    game_pick: u32,
    game_items: Vec<Item>,
    /// Performance offers "Settings for" (the overlay, over a game).
    perf_scope: bool,
    /// Settings › AI guide: the Local provider is chosen (no key rows, a server row).
    guide_local: bool,
    /// Find games: a search is on (it offers Clear search).
    lib_searching: bool,
    /// An AI guide provider is set up (Find games offers its pick).
    guide_ready: bool,
    /// Hidden games (key, name), as listed on their page.
    hidden_list: Vec<(u32, String)>,
    /// Open now's rows, and the one chosen.
    open_now: Vec<OpenWin>,
    open_pick: usize,
    /// The friend whose page is open.
    friend: Option<friends::Friend>,
    /// The Options page is for an app tile that is open now.
    tile_open: bool,
    volume: Option<(f32, bool)>,
    /// Game settings: the main display's modes and current mode, its HDR, the
    /// outputs, and whether a game's settings are waiting to be put back.
    prof_modes: Vec<display::Mode>,
    prof_cur: Option<display::Mode>,
    prof_hdr: Option<bool>,
    prof_outputs: Vec<audio::Device>,
    prof_waiting: bool,
    outputs: Vec<audio::Device>,
    /// The output's spatial sound (None: it has none).
    spatial: Option<audio::Spatial>,
    output: Option<usize>,
    modes: Vec<display::Mode>,
    current: Option<display::Mode>,
    /// Resolution and rate picked on the Video page, not yet applied.
    pending: Option<display::Mode>,
    hdr: Option<bool>,
    /// HDR calibration: what the sliders say, and what Windows reports now.
    cal: Option<hdrcal::Cal>,
    reported: Option<hdrcal::Cal>,
    /// A slider moved: applied once it rests for a moment (live calibration).
    cal_moved: Option<Instant>,
    /// A mode or projection on trial, and when it reverts by itself.
    trial: Option<(Trial, Instant)>,
    /// The screens that are on, which one the Video page is about, its
    /// scale (current, recommended, choices), and projection (Win+P).
    screens: Vec<display::Screen>,
    screen: usize,
    scale: Option<(u32, u32, Vec<u32>)>,
    project: Option<display::Project>,
    project_pending: Option<display::Project>,
    connected: usize,
}

/// What "Keep these settings?" is about.
#[derive(Clone, Debug)]
enum Trial {
    /// A screen (GDI name) in a new mode.
    Mode(String, display::Mode),
    /// A new projection, and the one to go back to.
    Project(display::Project, display::Project),
}

impl SettingsState {
    fn selected(&self) -> Option<&display::Screen> {
        self.screens.get(self.screen)
    }
    fn device(&self) -> String {
        self.selected().map(|s| s.device.clone()).unwrap_or_default()
    }
}

struct Card {
    appid: u32,
    info: Option<achievements::Info>,
    rx: std::sync::mpsc::Receiver<achievements::Info>,
    /// 0 = the Play button, else achievement `sel - 1`.
    sel: usize,
}

/// A home-screen row: (Recent, Favourites, a launcher, Not installed).
pub(crate) type Tab = (bool, bool, Option<launchers::Launcher>, bool, lists::ListId);

struct App {
    games: Vec<Game>,
    sel: usize,
    art: Art,
    pad: Pad,
    running: Arc<AtomicU32>,
    last_running: u32,
    /// The running game and when it started (for "Playing for").
    play_since: Option<(u32, Instant)>,
    /// The running game's live picture on the home screen.
    live: live::Live,
    live_rect: Option<Rect>,
    /// The launch animation playing, its style, and the selected tile (it grows from there).
    launch_fx: Option<launchfx::Fx>,
    /// A game being started: when it is up, and its window brought to the front (launchwatch.rs).
    launch_watch: Option<launchwatch::Watch>,
    /// The running game's folder (appid, folder): Steam games' comes from their manifest.
    run_dir: Option<(u32, Option<std::path::PathBuf>)>,
    launch_style: u8,
    /// The splash screen style (splash::STYLES), and when a preview of it started.
    splash_style: u8,
    splash_preview: Option<Instant>,
    /// The live picture on the Resume card (Settings › Interface).
    live_on: bool,
    sel_rect: Rect,
    /// A game started with its own settings (game, when, seen running): put back when it ends.
    profile_on: Option<(u32, Instant, bool)>,
    /// The running game whose overrides were looked at (games started outside Hearth).
    profile_checked: u32,
    /// Performance in the overlay shows this game's settings (else everyone's).
    perf_tab: u8,
    /// Settings a game changed that weren't put back yet (Hearth was closed): put back at start.
    restore_due: bool,
    /// The in-game overlay is open (its own window over the game).
    overlay: bool,
    /// Attempts left to bring the overlay window to the front.
    overlay_focus: u8,
    /// The menu page last shown, drawn while the side menu slides away.
    menu_last: Option<Menu>,
    /// A card just closed, drawn while it fades away.
    card_last: Option<Card>,
    /// Drawing something that is leaving: the mouse doesn't act on it.
    ghost: bool,
    /// Settings › Interface › Button prompts ("" follows the input).
    prompt_setting: String,
    /// The keyboard or mouse was used after the controller.
    keys_last: bool,
    /// Settings › Interface › Navigation sounds.
    sounds_on: bool,
    /// Achievement popups over a running Steam game (Settings › Interface).
    ach_popup: bool,
    high_contrast: bool,
    reduce_motion: bool,
    /// Newly unlocked achievements of the running game, from `achwatch`.
    ach_rx: Option<std::sync::mpsc::Receiver<String>>,
    /// A sleep / shut down / close was held back once because Steam seemed to be syncing.
    cloud_warned: Option<Instant>,
    /// What the sleep timers decided (real runs only; see `power.rs`).
    power_rx: Option<std::sync::mpsc::Receiver<power::Out>>,
    /// Settings › Interface › Accent colour: "" follows the game's art.
    accent_name: String,
    /// The accent now (eased towards the focused game's colour).
    accent_now: [f32; 3],
    /// AMD driver settings changed on the Performance pages, not applied yet.
    amd_pending: Vec<(amd::Knob, i32)>,
    /// Processor changes waiting for Apply changes.
    cpu_pending: Vec<(cpu::Setting, i32)>,
    /// The "games read this when they start" note was shown (once per run).
    hdr_noted: bool,
    /// The overlay is sliding out (since then), showing this page meanwhile.
    ov_closing: Option<Instant>,
    ov_last: Option<Menu>,
    /// When the overlay opened (it slides in).
    ov_opened: Instant,
    /// Frames the overlay has drawn since opening: it stays invisible (its window
    /// would show blank white) until it has drawn a few.
    ov_frames: u32,
    /// The mouse this frame (in the overlay's window while drawing that).
    m: Mouse,
    /// Moves from clicks and the overlay's keys, handled on the next frame.
    click_navs: Vec<Nav>,
    /// Mouse wheel not yet turned into a move.
    wheel: f32,
    /// When the game card opened (the click that opened it doesn't close it).
    card_since: Instant,
    /// The running game's achievements, for the overlay (loaded when it opens).
    ov_ach: Option<Card>,
    /// The selected row in the overlay's Achievements section.
    ov_ach_sel: usize,
    /// The AI guide: its settings and the conversation.
    guide: guideui::Guide,
    /// The game running, and since when (the overlay's "this session").
    ov_since: Option<(u32, Instant)>,
    menu: Option<Menu>,
    toast: Option<(String, Instant)>,
    /// GOG's sign-in page is open in the built-in browser; the sign-in after it.
    gog_login: bool,
    gog_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// SteamCMD's sign-in (set up, then its window); a Steam restart due (a SteamCMD install finished).
    steam_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    steam_restart_due: bool,
    /// A game Steam was asked to install, and when: if its download hasn't started
    /// after a while, SteamCMD is offered.
    steam_asked: Option<(u32, String, Instant)>,
    gog_started: bool,
    was_focused: bool,
    mouse_mode: bool,
    /// --dry-run or --windowed: never sleep, restart or shut down.
    dry_run: bool,
    /// --nav=Menu,Down,... (test only, with --windowed): moves fed in internally,
    /// one per frame, so tests never send keystrokes to other windows.
    /// Test moves (--nav); None waits two seconds ("wait").
    script: std::collections::VecDeque<Option<Nav>>,
    script_start: Instant,
    /// Library scan running in the background (first start, so the window shows at once).
    /// Game lists from the scan thread: the first scan, then again if artwork arrived.
    scan_rx: std::sync::mpsc::Receiver<Vec<Game>>,
    loaded: bool,
    /// Every game; `games` is the filtered view the UI shows.
    all_games: Vec<Game>,
    /// None = All.
    filter: Option<launchers::Launcher>,
    /// Installed launchers, in tab order.
    chips: Vec<launchers::Launcher>,
    /// The Favourites tab is showing (then `filter` is None).
    fav_tab: bool,
    /// The Recent games row (the home screen starts on it).
    recent_tab: bool,
    /// The "Not installed" row is showing.
    missing_tab: bool,
    /// The game last selected in each row, to come back to it.
    row_sel: HashMap<Tab, u32>,
    favs: std::collections::HashSet<u32>,
    /// A collection or smart list is the current row (0 = none).
    list_tab: lists::ListId,
    /// Your collections.
    collections: Vec<lists::Collection>,
    /// Find games (Y): the search, All games' contents, the order.
    find: find::State,
    /// Games hidden from the library.
    hidden: std::collections::HashSet<u32>,
    /// Columns in the library grid, as last drawn (for Up and Down).
    cols: usize,
    card: Option<Card>,
    ctx: egui::Context,
    /// Splash fully faded out.
    splash_done: bool,
    first_frame: bool,
    settings: SettingsState,
    ui_scale: f32,
    /// The built-in browser, while open; asked for from the menu (opened in ui(), which has the window).
    web: Option<webview::Web>,
    want_web: bool,
    /// The address being typed (Menu in the browser), and whether our keyboard was up for it.
    address: Option<String>,
    address_osk: bool,
    /// Quick Settings: its worker, and the latest state for drawing.
    quick: quick::Quick,
    qs: quick::State,
    /// The Wi-Fi password being typed, for this network.
    entry: Option<(net::Network, String)>,
    entry_osk: bool,
    view: View,
    files: Option<files::Files>,
    apps: Option<apps::Apps>,
    /// The store views, one per shop, made when first opened; `shop` is the one showing.
    stores: HashMap<store::Shop, store::Store>,
    shop: store::Shop,
    /// LT / RT: Games, Media, Apps.
    sections: sections::Sections,
    prompt: Option<Prompt>,
    /// Settings › Network: which adapter, and the IP settings being edited.
    netui: netui::NetUi,
    prompt_osk: bool,
    /// A picture open from Files, full screen.
    viewer: Option<viewer::Viewer>,
    /// The page the built-in view opens with (a file from Files), instead of the home page.
    web_url: Option<String>,
    /// Steam chat: the friend whose conversation opens once the chat has loaded.
    /// Steam chat: its hidden page, the conversation on screen (account id)
    /// or the sign-in code, how far back it's scrolled (messages).
    chat_engine: Option<steamchat::Engine>,
    want_chat_engine: bool,
    /// Since when a game has been in front of the home screen (rest_tick).
    away_since: Option<Instant>,
    chat_view: Option<u32>,
    chat_signin: bool,
    chat_scroll: usize,
    chat_focus_logged: bool,
    /// The file the built-in view is showing, for its bar.
    web_file: Option<String>,
    /// The status icon focused in the top bar (Up from the games), if any.
    top: Option<usize>,
    /// Volume and battery for the top bar, re-read every 2 s.
    status_at: Instant,
    battery: Option<(u8, bool)>,
    /// Wireless controller batteries: when last read, and a made-up pad for --pad-battery=.
    pad_at: Instant,
    pad_test: Option<String>,
    /// Surprise me / the guide's pick, shown as a card shortcut.
    pick: Option<pickui::Pick>,
    /// Installed web browsers, and the chosen one's id ("" = built in, "windows" = Windows default).
    browsers: Vec<browser::Browser>,
    browser_id: String,
    /// Frames left in a fullscreen off/on cycle that refits the window after a mode change.
    refit: u8,
    windowed: bool,
    amd: amd::Amd,
    /// The Performance page is open (live numbers wanted, repaint on each sample).
    perf_open: Arc<std::sync::atomic::AtomicBool>,
    overlay_level: u8,
    /// AMD changes the driver refused, as last seen.
    amd_failures: u32,
    power_mode: Option<usize>,
    vdesk_on: bool,
    vdesk: vdesk::Keeper,
}

const BOLD: &str = "bold";
const ICONS: &str = "icons";

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let load = |f: &str| std::fs::read(format!("{windir}\\Fonts\\{f}")).ok();
    if let Some(b) = load("segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), Arc::new(egui::FontData::from_owned(b)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    let bold = load("seguisb.ttf").or_else(|| load("segoeuib.ttf"));
    let mut bold_family = Vec::new();
    if let Some(b) = bold {
        fonts.font_data.insert("segoe-bold".into(), Arc::new(egui::FontData::from_owned(b)));
        bold_family.push("segoe-bold".to_string());
    }
    bold_family.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold_family);
    // Splash wordmark (same face as hearth.exe's cover).
    let mut light_family = Vec::new();
    if let Some(b) = load("segoeuil.ttf") {
        fonts.font_data.insert("segoe-light".into(), Arc::new(egui::FontData::from_owned(b)));
        light_family.push("segoe-light".to_string());
    }
    light_family.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name(splash::LIGHT.into()), light_family);
    // Icons for the overlay's rail (Windows 11: Segoe Fluent Icons; 10: MDL2 Assets).
    let mut icon_family = Vec::new();
    if let Some(b) = load("SegoeIcons.ttf").or_else(|| load("segmdl2.ttf")) {
        fonts.font_data.insert("icons".into(), Arc::new(egui::FontData::from_owned(b)));
        icon_family.push("icons".to_string());
    }
    icon_family.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name(ICONS.into()), icon_family);
    ctx.set_fonts(fonts);
}

impl App {
    fn new(cc: &eframe::CreationContext) -> App {
        // At sign-in "start" to "fonts loaded" once took 17 s: this line splits
        // the window and graphics set-up from reading the font files.
        system::log("window ready");
        install_fonts(&cc.egui_ctx);
        system::log("fonts loaded");
        let perf_open = Arc::new(std::sync::atomic::AtomicBool::new(false));
        // The processor's settings (Ryzen Master), so a game's overrides know the usual ones.
        {
            let c = cc.egui_ctx.clone();
            cpu::refresh(move || c.request_repaint());
        }
        let amd = {
            let (ctx, open) = (cc.egui_ctx.clone(), perf_open.clone());
            amd::Amd::start(move || {
                if open.load(Ordering::Relaxed) {
                    ctx.request_repaint();
                }
            })
        };
        let running = system::watch_running_game(&cc.egui_ctx);
        if std::env::args().any(|a| a == "--windowed") && std::env::args().any(|a| a == "--overlay") {
            remote::request_overlay();
        }
        if std::env::args().any(|a| a == "--windowed") {
            if let Some(id) = std::env::args().find_map(|a| a.strip_prefix("--running=").and_then(|v| v.parse().ok())) {
                running.store(id, Ordering::Relaxed);
            }
        }
        // The controller outside the home screen (View + Menu back, browser
        // control). It sends real input, so never in test runs.
        if !system::TEST_MODE.load(Ordering::Relaxed) {
            osk::start();
            remote::start(running.clone());
            remote::set_waker(cc.egui_ctx.clone());
        }
        let overlay_level = prefs::overlay();
        overlay::set_config(overlay::Config::parse(&prefs::overlay_style()));
        overlay::LEVEL.store(overlay_level, Ordering::Relaxed);
        if !system::TEST_MODE.load(Ordering::Relaxed) || std::env::args().any(|a| a == "--stats-preview") {
            overlay::start(amd.shared());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            let t = Instant::now();
            let games = launchers::scan_all();
            system::log(&format!("library: {} games in {} ms", games.len(), t.elapsed().as_millis()));
            let _ = tx.send(games.clone());
            repaint.request_repaint();
            if !system::TEST_MODE.load(Ordering::Relaxed) {
                launchers::preload(&games);
            }
            if launchers::art::fetch_missing(&games) {
                let _ = tx.send(launchers::scan_all());
                repaint.request_repaint();
            }
        });
        // The sleep timers: a real run only (never a dry run or a test).
        power::set_idle_limit(prefs::idle_sleep_secs());
        let power_rx = (!std::env::args().any(|a| a == "--dry-run" || a == "--windowed") && !system::TEST_MODE.load(Ordering::Relaxed)).then(|| power::start(cc.egui_ctx.clone(), running.clone()));
        App {
            games: Vec::new(),
            sel: 0,
            art: Art::new(&cc.egui_ctx),
            pad: Pad::start(&cc.egui_ctx),
            running,
            last_running: 0,
            play_since: None,
            live: live::Live::default(),
            live_rect: None,
            launch_fx: None,
            launch_watch: None,
            run_dir: None,
            launch_style: std::env::args().find_map(|a| a.strip_prefix("--launch-anim=").and_then(|v| v.parse().ok())).filter(|_| std::env::args().any(|a| a == "--windowed")).unwrap_or_else(prefs::launch_anim),
            splash_style: std::env::args().find_map(|a| a.strip_prefix("--splash=").and_then(|v| v.parse().ok())).filter(|_| std::env::args().any(|a| a == "--windowed")).unwrap_or_else(prefs::splash_style),
            splash_preview: None,
            live_on: prefs::live_picture(),
            sel_rect: Rect::NOTHING,
            profile_on: None,
            profile_checked: 0,
            perf_tab: 0,
            restore_due: true,
            overlay: false,
            overlay_focus: 0,
            ov_ach: None,
            m: Mouse::default(),
            click_navs: Vec::new(),
            wheel: 0.0,
            card_since: Instant::now(),
            amd_pending: Vec::new(),
            cpu_pending: Vec::new(),
            accent_name: prefs::accent(),
            menu_last: None,
            card_last: None,
            ghost: false,
            prompt_setting: prefs::prompts(),
            keys_last: false,
            settings: SettingsState { dl: { let p = downloads::load(); downloads::set_limit_kbps(downloads::LIMITS[p.limit as usize].1); p }, ..Default::default() },
            ach_popup: prefs::ach_popup(),
            high_contrast: { let on = prefs::high_contrast(); theme::set_high_contrast(on); on },
            reduce_motion: { let on = prefs::reduce_motion(); theme::set_reduce_motion(on); on },
            ach_rx: system::TEST_MODE.load(Ordering::Relaxed).then(|| std::env::args().any(|a| a == "--ach-sample")).filter(|b| *b).map(|_| { let (tx, rx) = std::sync::mpsc::channel(); let c = cc.egui_ctx.clone(); std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(2500)); let _ = tx.send("Sample achievement".to_string()); c.request_repaint(); }); rx }),
            cloud_warned: None,
            power_rx,
            sounds_on: { let on = prefs::sounds(); sound::set_on(on); on },
            accent_now: [255.0, 122.0, 61.0],
            hdr_noted: false,
            ov_closing: None,
            ov_last: None,
            ov_opened: Instant::now(),
            ov_frames: 0,
            ov_ach_sel: 0,
            guide: guideui::Guide::new(),
            ov_since: None,
            menu: None,
            toast: None,
            gog_login: false,
            gog_rx: None,
            steam_rx: None,
            steam_restart_due: false,
            steam_asked: None,
            gog_started: false,
            was_focused: true,
            mouse_mode: false,
            dry_run: std::env::args().any(|a| a == "--dry-run" || a == "--windowed"),
            script: parse_script(),
            script_start: Instant::now(),
            scan_rx: rx,
            loaded: false,
            all_games: Vec::new(),
            filter: None,
            chips: Vec::new(),
            fav_tab: false,
            recent_tab: true,
            missing_tab: false,
            row_sel: HashMap::new(),
            favs: prefs::favourites(),
            list_tab: 0,
            collections: lists::load(),
            find: find::State::load(),
            hidden: prefs::hidden(),
            cols: 6,
            card: None,
            ctx: cc.egui_ctx.clone(),
            splash_done: false,
            first_frame: false,
            ui_scale: prefs::load_ui_scale(),
            web: None,
            want_web: false,
            address: None,
            address_osk: false,
            quick: quick::Quick::start(cc.egui_ctx.clone(), system::TEST_MODE.load(Ordering::Relaxed)),
            qs: quick::State::default(),
            entry: None,
            entry_osk: false,
            view: View::Home,
            files: None,
            apps: None,
            stores: HashMap::new(),
            shop: store::Shop::Steam,
            sections: sections::Sections::new(&cc.egui_ctx),
            prompt: None,
            netui: netui::NetUi::default(),
            prompt_osk: false,
            viewer: None,
            web_url: None,
            chat_engine: None,
            want_chat_engine: steamchat::remembered(),
            away_since: None,
            chat_view: None,
            chat_signin: false,
            chat_scroll: 0,
            chat_focus_logged: false,
            web_file: None,
            top: None,
            status_at: Instant::now() - Duration::from_secs(10),
            battery: None,
            pad_at: Instant::now() - Duration::from_secs(60),
            pad_test: std::env::args().find_map(|a| a.strip_prefix("--pad-battery=").map(String::from)).filter(|_| std::env::args().any(|a| a == "--windowed")),
            pick: None,
            browsers: browser::installed(),
            browser_id: prefs::browser(),
            refit: 0,
            windowed: std::env::args().any(|a| a == "--windowed"),
            amd,
            perf_open,
            overlay_level,
            amd_failures: 0,
            power_mode: None,
            vdesk_on: prefs::virtual_desktop(),
            vdesk: vdesk::Keeper::new(),
        }
    }

    // ----- Files and Apps views -----

    // ----- settings -----

    /// Move the accent towards its colour: the fixed one, or the colour of the
    /// game in focus (the running one under the overlay, the open card, the
    /// selected cover). Takes about a third of a second.
    /// How button prompts are drawn now.
    fn prompt_style(&self) -> prompts::Style {
        // Windowed test runs: --prompts=Xbox or PlayStation (their moves count as keys).
        if self.dry_run {
            if let Some(v) = std::env::args().find_map(|a| a.strip_prefix("--prompts=").map(String::from)) {
                return prompts::resolve(&v, false);
            }
        }
        prompts::resolve(&self.prompt_setting, self.keys_last)
    }

    fn ease_accent(&mut self, ctx: &egui::Context) {
        let target = theme::named(&self.accent_name).unwrap_or_else(|| {
            let running = self.running.load(Ordering::Relaxed);
            let focus = if self.overlay && running != 0 {
                Some(running)
            } else if let Some(c) = &self.card {
                Some(c.appid)
            } else if self.view == View::Home {
                self.games.get(self.sel).map(|g| g.appid)
            } else {
                None
            };
            match focus {
                Some(id) => self.art.colour(id).unwrap_or(theme::EMBER),
                None => theme::accent(),
            }
        });
        let goal = [target.r() as f32, target.g() as f32, target.b() as f32];
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        let k = 1.0 - (-dt * 10.0).exp();
        let mut moving = false;
        for (now, want) in self.accent_now.iter_mut().zip(goal) {
            let d = want - *now;
            if d.abs() > 0.6 {
                *now += d * k;
                moving = true;
            } else {
                *now = want;
            }
        }
        theme::set_accent(Color32::from_rgb(self.accent_now[0].round() as u8, self.accent_now[1].round() as u8, self.accent_now[2].round() as u8));
        if moving {
            ctx.request_repaint();
        }
    }
}

/// --nav=Menu,Down,Accept (only together with --windowed).
fn parse_script() -> std::collections::VecDeque<Option<Nav>> {
    let args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == "--windowed") {
        return Default::default();
    }
    args.iter()
        .find_map(|a| a.strip_prefix("--nav="))
        .map(|s| {
            s.split(',')
                .filter_map(|t| Some(match t.trim().to_ascii_lowercase().as_str() {
                    "up" => Some(Nav::Up),
                    "down" => Some(Nav::Down),
                    "left" => Some(Nav::Left),
                    "right" => Some(Nav::Right),
                    "accept" | "a" => Some(Nav::Accept),
                    "back" | "b" => Some(Nav::Back),
                    "menu" => Some(Nav::Menu),
                    "quick" | "view" => Some(Nav::Quick),
                    "home" | "guide" => Some(Nav::Home),
                    "lb" => Some(Nav::PrevTab),
                    "rb" => Some(Nav::NextTab),
                    "lt" => Some(Nav::PrevSection),
                    "rt" => Some(Nav::NextSection),
                    "x" => Some(Nav::X),
                    "y" => Some(Nav::Y),
                    "wait" => None,
                    _ => return None,
                }))
                .collect()
        })
        .unwrap_or_default()
}

fn single_instance() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    // Test runs get their own lock, so they work beside the real home screen.
    let test = std::env::args().any(|a| a == "--windowed" || a == "--dry-run");
    let name = if test { "Local\\Hearth.Home.Test\0" } else { "Local\\Hearth.Home\0" };
    let name: Vec<u16> = name.encode_utf16().collect();
    let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    !h.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS
}

fn main() -> eframe::Result {
    hearth_migrate();
    let _ = system::START.set(Instant::now());
    std::panic::set_hook(Box::new(|info| system::log(&format!("PANIC: {info}"))));
    // With the owner's consent: apply a profile 10 nits under the current one, log, restore.
    if std::env::args().any(|a| a == "--hdr-test") {
        hdrcal::test_cycle();
        return Ok(());
    }
    // Read-only: Windows' HDR profile state, to the log.
    if std::env::args().any(|a| a == "--hdr-probe") {
        for l in hdrcal::probe() {
            system::log(&format!("hdr-probe: {l}"));
        }
        return Ok(());
    }
    // Installer only (elevated): set up the HDR calibration profiles.
    if std::env::args().any(|a| a == "--hdr-profile-setup") {
        hdrcal::setup();
        return Ok(());
    }
    // Read-only: what Quick Settings sees (network, radios, Bluetooth devices).
    if std::env::args().any(|a| a == "--quick-probe") {
        let q = quick::Quick::start(egui::Context::default(), true);
        q.refresh();
        std::thread::sleep(Duration::from_secs(6));
        let s = q.snapshot();
        system::log(&format!("quick-probe: link {:?}, wifi adapter {}, wifi radio {:?}, bluetooth {:?}", s.link, s.has_wifi, s.wifi_on, s.bt_on));
        system::log(&format!("quick-probe: {} networks, paired: {:?}", s.networks.len(), s.paired.iter().map(|d| (&d.name, d.connected)).collect::<Vec<_>>()));
        return Ok(());
    }
    // Show the controller keyboard for 6 s, for checking how it looks. Types nothing.
    // (--ps as well: with PlayStation symbols.)
    if std::env::args().any(|a| a == "--keyboard-preview") {
        if std::env::args().any(|a| a == "--ps") {
            osk::preview_sony();
        }
        osk::start();
        std::thread::sleep(Duration::from_millis(300));
        osk::show();
        osk::nav(1, 0);
        std::thread::sleep(Duration::from_secs(6));
        return Ok(());
    }
    // Read-only check of the AMD connection: logs what ADLX reports, changes nothing.
    // Show the overlay (Full) for 8 s, for checking how it looks. Changes nothing.
    if std::env::args().any(|a| a == "--overlay-preview") {
        let a = amd::Amd::start(|| {});
        a.set_monitoring(true);
        overlay::LEVEL.store(3, Ordering::Relaxed);
        overlay::start(a.shared());
        std::thread::sleep(Duration::from_secs(8));
        return Ok(());
    }
    if std::env::args().any(|a| a == "--amd-probe") {
        let a = amd::Amd::start(|| {});
        a.set_monitoring(true);
        std::thread::sleep(Duration::from_secs(4));
        system::log(&format!("amd probe: {:#?}", a.snapshot()));
        return Ok(());
    }
    if !single_instance() {
        return Ok(());
    }
    system::log("start");
    if system::portable() {
        system::log("portable version (no session manager)");
    }
    let windowed = std::env::args().any(|a| a == "--windowed");
    let test = windowed || std::env::args().any(|a| a == "--dry-run");
    system::TEST_MODE.store(test, std::sync::atomic::Ordering::Relaxed);
    // A test window gets another title so Hearth never takes it for the real one.
    let title = if test { "Hearth Home (test)" } else { "Hearth Home" };
    let mut viewport = egui::ViewportBuilder::default().with_title(title);
    viewport = if windowed {
        viewport.with_inner_size(std::env::args().find_map(|a| a.strip_prefix("--size=").and_then(|v| { let (w, h) = v.split_once('x')?; Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?]) })).unwrap_or([1280.0, 720.0]))
    } else {
        viewport.with_fullscreen(true).with_decorations(false)
    };
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let r = eframe::run_native("Hearth Home", options, Box::new(|cc| Ok(Box::new(App::new(cc)))));
    // Says whether a restart by the session manager followed an ordinary close.
    system::log(&format!("exit: the window closed (ok: {})", r.is_ok()));
    r
}

/// Settings, art and sign-ins under the old name (ConsoleMode) move to Hearth's
/// folder at the first start (the installer does the same for every user).
fn hearth_migrate() {
    let Some(base) = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from) else { return };
    let (old, new) = (base.join("ConsoleMode"), base.join("Hearth"));
    if !old.is_dir() {
        return;
    }
    if !new.exists() && std::fs::rename(&old, &new).is_ok() {
        return;
    }
    let _ = std::fs::create_dir_all(&new);
    if let Ok(rd) = std::fs::read_dir(&old) {
        for e in rd.flatten() {
            let to = new.join(e.file_name());
            if !to.exists() {
                let _ = std::fs::rename(e.path(), &to);
            }
        }
    }
    let _ = std::fs::remove_dir(&old);
}
