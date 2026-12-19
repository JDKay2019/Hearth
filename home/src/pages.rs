//! Menu model: pages, actions, the item lists of each page, titles and parents.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Page {
    Main,
    Settings,
    Audio,
    Video,
    Interface,
    Launchers,
    Performance,
    GpuTuning,
    Power,
    /// "Keep these display settings?" after a resolution/refresh change.
    KeepVideo,
    /// Quick Settings (View, or the network pill by the clock) and its pages.
    Quick,
    Wifi,
    Bluetooth,
    BtPair,
    /// What can be done with the file or open app chosen in the Files / Apps views.
    FileActions,
    AppActions,
    /// Performance: upscaling and frame generation (FSR, AFMF, RSR, Boost).
    Scaling,
    /// HDR calibration (Settings, Video): three brightness sliders.
    HdrCal,
    /// The in-game overlay's first page (the Xbox button during a game).
    InGame,
    /// The in-game overlay: the running game's achievements.
    Achievements,
    /// The in-game overlay: the AI guide; Settings › AI guide.
    Guide,
    GuideSetup,
    /// An app tile's Options (Media / Apps sections), and Move to category.
    TileOptions,
    TileMove,
    /// Open now: the running game and open app windows; then one of them.
    OpenNow,
    OpenOne,
    /// Steam friends (the owner's Web API key), then one friend.
    Friends,
    Friend,
    /// Settings › Launchers › GOG account; a GOG download's options.
    GogAccount,
    GogDownload,
    /// Settings › Launchers › Steam sign-in; a SteamCMD download's options.
    SteamAccount,
    SteamDownload,
    /// Menu › Downloads: what is downloading, and when Hearth's downloads may run.
    Downloads,
    /// Menu › Notifications: what was shown over the game or as a toast, newest first.
    Notifications,
    /// Menu › Remote play: the Sunshine host and the Moonlight client.
    RemotePlay,
    Captures,
    /// Find games › Lists: the smart lists and your collections; deleting a collection.
    Lists,
    ListDelete,
    /// A game's Options › Collections: which collections it is in.
    GameCollections,
    /// Menu › Play time: this week and month, most played, the latest sessions.
    PlayTime,
    /// A game's Options (Menu on its card); Settings › Launchers › Hidden games;
    /// music playing in other apps (Quick settings, the overlay).
    GameOptions,
    Hidden,
    Music,
    /// Y on the home screen: search, what All games shows, and the order.
    Library,
    /// A game's own settings (profiles.rs).
    GameSettings,
    /// Ryzen Master: Curve Optimizer and the power limit (cpu.rs).
    Cpu,
    /// What the stats overlay shows, how and where.
    StatsOverlay,
    /// Quick settings › Network: adapters, one adapter's details, its IP
    /// settings, saved Wi-Fi networks and one of them.
    Network,
    NetAdapter,
    NetIp,
    NetSaved,
    NetSavedOne,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    /// Friends: one friend's row; what can be done with them; the key.
    FriendItem(u8),
    FriendMessage,
    /// Sign in to Steam chat (shows the QR code).
    FriendSignIn,
    FriendJoin,
    FriendProfile,
    FriendKey,
    FriendKeyRemove,
    FriendRefresh,
    Desktop,
    /// Performance pages: apply the driver settings changed on them.
    AmdApply,
    /// Settings › Interface: the accent colour.
    Accent,
    /// Portable version: close Hearth.
    Quit,
    /// Settings › Interface: button prompts (automatic or fixed).
    Prompts,
    /// Settings › Interface: navigation sounds on / off.
    Sounds,
    LaunchAnim,
    SplashStyle,
    LivePicture,
    /// A section heading between rows (never selected).
    Caption,
    /// In-game overlay: back to the game, or to the home screen.
    Resume,
    Screenshot,
    GoHome,
    /// HDR calibration sliders, and writing / removing the profile.
    HdrMin,
    HdrPeak,
    HdrFull,
    HdrReset,
    Refresh,
    Close,
    /// A game's Options: hide it, uninstall it; show a hidden game again.
    GameHide,
    GameUninstall,
    GameSteamCmd,
    Unhide(u8),
    /// Music: play / pause, next, previous.
    MusicPlay,
    MusicNext,
    MusicPrev,
    Open(Page),
    /// Up one level.
    Back,
    Sleep,
    Hibernate,
    /// Power page: sleep when idle, sleep in N minutes. Remote play page: Sunshine host, Moonlight.
    IdleSleep,
    SleepIn,
    HighContrast,
    ReduceMotion,
    /// Captures page: save the last moments / start-stop recording / open the folder / a clip.
    CapSave,
    CapToggle,
    CapFolder,
    CapClip(u8),
    /// A Steam game's controller layout (Steam's own configurator).
    GameLayout,
    RpSunshine,
    RpMoonlight,
    Restart,
    ShutDown,
    // Settings values: Left/Right change them, A toggles or steps forward.
    Volume,
    Mute,
    Output,
    /// Spatial sound for the output (Off, Windows Sonic, Dolby Atmos, DTS).
    Spatial,
    Resolution,
    RefreshRate,
    Hdr,
    ApplyVideo,
    UiScale,
    /// Which installed web browser "Web browser" opens.
    DefaultBrowser,
    /// Desktop switching: minimize, or slide between virtual desktops (prototype).
    VirtualDesktop,
    /// Start this launcher hidden with Game Mode.
    Preload(launchers::Launcher),
    Browser,
    /// Performance overlay level.
    Overlay,
    /// Windows power mode (CPU).
    PowerMode,
    /// An AMD (ADLX) setting.
    Amd(amd::Knob),
    /// Put GPU tuning back to AMD's defaults.
    ResetTuning,
    KeepVideo,
    RevertVideo,
    /// A row that only shows a value (Network).
    Info,
    /// A line of text with no value ("Wi-Fi is off").
    Note,
    /// Wi-Fi / Bluetooth radio on or off.
    Wifi,
    Bluetooth,
    /// A Wi-Fi network, paired Bluetooth device, or newly found one (index into quick::State).
    WifiNet(u8),
    WifiRescan,
    BtDevice(u8),
    BtFound(u8),
    /// The Files and Apps views, and what their Options pages do.
    Files,
    Apps,
    FileOpen,
    FileRename,
    FileCopy,
    FileCut,
    FilePaste,
    FileNewFolder,
    FileDelete,
    FileHidden,
    AppSwitch,
    AppClose,
    /// Video: which screen the page is about, its scale, making it the main
    /// display, and projection (Win+P) with its Apply.
    Screen,
    Scale,
    MakePrimary,
    Project,
    ApplyProject,
    /// An app tile's Options: open it, pin it, a category to move it to.
    TileOpen,
    TilePin,
    TileCat(u8),
    /// An open app tile: close its window.
    TileClose,
    /// Open now: a row, then switch to it or close it.
    OpenItem(u8),
    OpenSwitch,
    OpenClose,
    /// The in-game overlay: close the game.
    CloseGame,
    /// GOG without Galaxy: the account (sign in / out), the install folder,
    /// and a download's pause, resume and cancel.
    GogAccount,
    GogDir,
    GogSignOut,
    /// Steam: who installs (Hearth or Steam's window), sign-in, folder; a download's options.
    SteamVia,
    SteamAccount,
    SteamDir,
    SteamSignOut,
    SteamPause,
    SteamResume,
    SteamCancel,
    GogPause,
    GogResume,
    GogCancel,
    /// Downloads: a row, hold while playing, the night window, the speed limit, pause / resume all.
    DlItem(u8),
    /// Notifications: a row (informational), clear the list; Settings › Interface: achievement popups.
    NotifItem(u8),
    NotifClear,
    /// Lists: open a row (index in `list_rows`), make a collection, delete one; a game's collections: put in / take out, a new one; Play time: a row; a game's screenshots.
    ListOpen(u8),
    ListNew,
    ListDel(u8),
    ColToggle(u8),
    ColNew,
    StatRow(u8),
    GameShots,
    AchPopup,
    DlPausePlay,
    DlWindow,
    DlLimit,
    DlPauseAll,
    DlResumeAll,
    /// Settings › Network: an adapter in the list, a details row, an IP
    /// settings field (netui::F_*), Apply, a saved Wi-Fi network, and its
    /// "Connect automatically" and "Forget".
    NetAdapter(u8),
    NetRow(u8),
    NetField(u8),
    NetApply,
    NetSaved(u8),
    NetAuto,
    NetForget,
    /// Your games: a game added here renamed or taken off; a program (Files) or app (Apps) added.
    GameRename,
    GameRemove,
    /// Game settings: the power mode, an AMD setting (index into profiles::KNOBS), clearing them.
    ProfPower,
    ProfKnob(u8),
    /// Game settings: screen mode, HDR, audio output and volume; putting back what a game changed.
    ProfRes,
    ProfHz,
    ProfHdr,
    ProfAudio,
    ProfVol,
    ProfRevert,
    /// Processor rows: 0 Curve Optimizer, 1 power limit (on Processor and Game overrides).
    CpuSet(u8),
    ProfCpu(u8),
    CpuApply,
    ProfClear,
    /// Performance in the overlay: this game's settings or everyone's.
    PerfScope,
    /// Stats overlay: layout, position, size, opacity, a metric (index into overlay::METRICS).
    OvLayout,
    OvPos,
    OvSize,
    OvOpacity,
    OvMetric(u8),
    OvTint,
    OvColor(u8),
    FileAddGame,
    TileAddGame,
    /// Find games: the search box, All games' contents, the order, clearing the search.
    LibSearch,
    /// Find games: a random installed game, and the AI guide's pick.
    Surprise,
    GuidePick,
    LibShow,
    LibSort,
    LibClear,
    /// Settings › AI guide: who answers, the API key, and how.
    GuideProvider,
    GuideModel,
    GuideServer,
    GuideSize,
    GuideKeyState,
    GuideKeyPaste,
    GuideKeyType,
    GuideKeyRemove,
    GuideWeb,
    GuideSpoilers,
}

impl Action {
    /// A row with a value shown on the right that Left/Right changes.
    pub(crate) fn adjustable(self) -> bool {
        matches!(
            self,
            Action::PerfScope
                | Action::GuideProvider
                | Action::GuideModel
                | Action::GuideServer
                | Action::GuideWeb
                | Action::GuideSpoilers
                | Action::DlPausePlay
                | Action::AchPopup
                | Action::HighContrast
                | Action::ReduceMotion
                | Action::DlWindow
                | Action::DlLimit
                | Action::IdleSleep
                | Action::SleepIn
                | Action::OvLayout
                | Action::OvPos
                | Action::OvSize
                | Action::OvOpacity
                | Action::OvMetric(_)
                | Action::OvTint
                | Action::OvColor(_)
                |             Action::ProfPower
                | Action::ProfKnob(_)
                | Action::ProfRes
                | Action::ProfHz
                | Action::ProfHdr
                | Action::ProfAudio
                | Action::ProfVol
                | Action::CpuSet(_)
                | Action::ProfCpu(_)
                | Action::LibShow
                | Action::LibSort
                | Action::Volume
                | Action::Mute
                | Action::Output
                | Action::Spatial
                | Action::Resolution
                | Action::RefreshRate
                | Action::Hdr
                | Action::HdrMin
                | Action::HdrPeak
                | Action::HdrFull
                | Action::UiScale
                | Action::DefaultBrowser
                | Action::VirtualDesktop
                | Action::Accent
                | Action::Prompts
                | Action::Sounds
                | Action::LaunchAnim
                | Action::SplashStyle
                | Action::LivePicture
                | Action::Preload(_)
                | Action::Overlay
                | Action::PowerMode
                | Action::Amd(_)
                | Action::Wifi
                | Action::Bluetooth
                | Action::FileHidden
                | Action::NetField(netui::F_MODE | netui::F_DNS_MODE)
                | Action::NetAuto
                | Action::Screen
                | Action::Scale
                | Action::Project
                | Action::TilePin
                | Action::GogDir
                | Action::SteamVia
                | Action::SteamDir
        )
    }

    /// Rows that show a value on the right (adjustable ones, and status rows).
    pub(crate) fn shows_value(self) -> bool {
        self.adjustable() || matches!(self, Action::Info | Action::WifiNet(_) | Action::BtDevice(_) | Action::BtFound(_) | Action::NetAdapter(_) | Action::NetRow(_) | Action::NetField(_) | Action::NetSaved(_) | Action::TileCat(_) | Action::FriendItem(_) | Action::OpenItem(_) | Action::GogAccount | Action::SteamAccount | Action::DlItem(_) | Action::NotifItem(_) | Action::ListOpen(_) | Action::ColToggle(_) | Action::StatRow(_) | Action::Hibernate | Action::RpSunshine | Action::RpMoonlight | Action::CapClip(_) | Action::LibSearch | Action::GuideKeyState | Action::GuideSize)
    }
}

#[derive(Clone)]
pub(crate) struct Item {
    pub(crate) label: std::borrow::Cow<'static, str>,
    pub(crate) action: Action,
    /// Needs a second press (Restart, Shut down).
    pub(crate) confirm: bool,
}

pub(crate) const fn it(label: &'static str, action: Action) -> Item {
    Item { label: std::borrow::Cow::Borrowed(label), action, confirm: false }
}

/// A section heading on a long page.
pub(crate) const fn sec(label: &'static str) -> Item {
    it(label, Action::Caption)
}

pub(crate) const INGAME_ITEMS: &[Item] = &[
    it("Resume", Action::Resume),
    it("Screenshot", Action::Screenshot),
    Item { label: std::borrow::Cow::Borrowed("Close game"), action: Action::CloseGame, confirm: true },
    it("Home screen", Action::GoHome),
    it("Switch to desktop", Action::Desktop),
];

/// Not shown as rows: the overlay draws the achievements itself.
pub(crate) const ACH_ITEMS: &[Item] = &[it("Back", Action::Back)];

/// The in-game overlay's sections, on its icon rail (LB / RB): page, icon
/// (Segoe Fluent Icons; empty: a drawn star) and name.
pub(crate) const OV_SECTIONS: &[(Page, &str, &str)] = &[
    (Page::InGame, "\u{E7FC}", "Game"),
    (Page::OpenNow, "\u{E7C4}", "Open now"),
    (Page::Friends, "\u{E716}", "Friends"),
    (Page::Music, "\u{EC4F}", "Music"),
    (Page::Achievements, "", "Achievements"),
    (Page::Guide, "\u{E897}", "Guide"),
    (Page::Performance, "\u{EC4A}", "Performance"),
    (Page::Video, "\u{E7F4}", "Display"),
    (Page::Audio, "\u{E767}", "Audio"),
    (Page::Quick, "\u{E701}", "Quick settings"),
];

/// The overlay section a page belongs to (Wi-Fi: Quick settings, and so on).
pub(crate) fn ov_section(mut page: Page) -> usize {
    // This game's settings are Performance's other half.
    if page == Page::GameSettings {
        page = Page::Performance;
    }
    loop {
        if let Some(i) = OV_SECTIONS.iter().position(|(p, _, _)| *p == page) {
            return i;
        }
        match parent(page) {
            Some(up) => page = up,
            None => return 0,
        }
    }
}

pub(crate) const MAIN_ITEMS: &[Item] = &[
    it("Switch to desktop", Action::Desktop),
    it("Web browser", Action::Browser),
    it("Files", Action::Files),
    it("Apps", Action::Apps),
    it("Open now  \u{203A}", Action::Open(Page::OpenNow)),
    it("Friends  \u{203A}", Action::Open(Page::Friends)),
    it("Refresh library", Action::Refresh),
    it("Downloads  \u{203A}", Action::Open(Page::Downloads)),
    it("Notifications  \u{203A}", Action::Open(Page::Notifications)),
    it("Play time  \u{203A}", Action::Open(Page::PlayTime)),
    it("Performance  \u{203A}", Action::Open(Page::Performance)),
    it("Settings  \u{203A}", Action::Open(Page::Settings)),
    it("Remote play  \u{203A}", Action::Open(Page::RemotePlay)),
    it("Captures  \u{203A}", Action::Open(Page::Captures)),
    it("Power  \u{203A}", Action::Open(Page::Power)),
    it("Close menu", Action::Close),
];

pub(crate) const SETTINGS_ITEMS: &[Item] = &[
    it("Audio  \u{203A}", Action::Open(Page::Audio)),
    it("Video  \u{203A}", Action::Open(Page::Video)),
    it("Interface  \u{203A}", Action::Open(Page::Interface)),
    it("Launchers  \u{203A}", Action::Open(Page::Launchers)),
    it("AI guide  \u{203A}", Action::Open(Page::GuideSetup)),
    it("Back", Action::Back),
];

/// Not shown as rows: the overlay draws the guide itself.
pub(crate) const GUIDE_ITEMS: &[Item] = &[it("Back", Action::Back)];

pub(crate) const GUIDE_SETUP_ITEMS: &[Item] = &[
    sec("Who answers"),
    it("Provider", Action::GuideProvider),
    it("Model", Action::GuideModel),
    it("Server", Action::GuideServer),
    it("Size: game / idle", Action::GuideSize),
    sec("API key"),
    it("Key", Action::GuideKeyState),
    it("Paste key", Action::GuideKeyPaste),
    it("Type key", Action::GuideKeyType),
    Item { label: std::borrow::Cow::Borrowed("Remove key"), action: Action::GuideKeyRemove, confirm: true },
    sec("Answers"),
    it("Web search", Action::GuideWeb),
    it("Avoid spoilers", Action::GuideSpoilers),
    it("Back", Action::Back),
];

pub(crate) const AUDIO_ITEMS: &[Item] = &[
    it("Volume", Action::Volume),
    it("Mute", Action::Mute),
    it("Output", Action::Output),
    it("Spatial", Action::Spatial),
    it("Back", Action::Back),
];

pub(crate) const VIDEO_ITEMS: &[Item] = &[
    sec("Display"),
    it("Screen", Action::Screen),
    it("Resolution", Action::Resolution),
    it("Refresh rate", Action::RefreshRate),
    it("Apply resolution", Action::ApplyVideo),
    it("Scale", Action::Scale),
    it("Make this the main display", Action::MakePrimary),
    sec("Multiple displays"),
    it("Project", Action::Project),
    it("Apply projection", Action::ApplyProject),
    sec("HDR"),
    it("HDR", Action::Hdr),
    it("HDR calibration  \u{203A}", Action::Open(Page::HdrCal)),
    it("Back", Action::Back),
];

pub(crate) const SCALING_ITEMS: &[Item] = &[
    it("Apply changes", Action::AmdApply),
    sec("FidelityFX Super Resolution"),
    it("AMD FSR upscaling", Action::Amd(amd::Knob::Fsr)),
    it("FSR frame generation", Action::Amd(amd::Knob::FsrFrameGen)),
    sec("Fluid Motion Frames"),
    it("Fluid Motion Frames", Action::Amd(amd::Knob::Afmf)),
    it("AFMF quality", Action::Amd(amd::Knob::AfmfAlgorithm)),
    it("AFMF search", Action::Amd(amd::Knob::AfmfSearch)),
    it("AFMF priority", Action::Amd(amd::Knob::AfmfPerformance)),
    it("AFMF fast motion", Action::Amd(amd::Knob::AfmfFastMotion)),
    sec("Driver scaling"),
    it("Super Resolution", Action::Amd(amd::Knob::Rsr)),
    it("RSR sharpness", Action::Amd(amd::Knob::RsrSharpness)),
    it("Radeon Boost", Action::Amd(amd::Knob::Boost)),
    it("Boost min. resolution", Action::Amd(amd::Knob::BoostRes)),
    it("Back", Action::Back),
];

pub(crate) const HDRCAL_ITEMS: &[Item] = &[
    it("Darkest black", Action::HdrMin),
    it("Peak brightness", Action::HdrPeak),
    it("Full-screen brightness", Action::HdrFull),
    it("Reset to Windows' default", Action::HdrReset),
    it("Back", Action::Back),
];

pub(crate) const INTERFACE_ITEMS: &[Item] = &[it("UI scale", Action::UiScale), it("Web browser", Action::DefaultBrowser), it("Desktop switching", Action::VirtualDesktop), it("Accent colour", Action::Accent), it("Button prompts", Action::Prompts), it("Navigation sounds", Action::Sounds), it("Achievement popups", Action::AchPopup), it("High contrast", Action::HighContrast), it("Reduce motion", Action::ReduceMotion), it("Launch animation", Action::LaunchAnim), it("Splash screen", Action::SplashStyle), it("Live picture of the game", Action::LivePicture), it("Back", Action::Back)];

pub(crate) const GOG_ACCOUNT_ITEMS: &[Item] = &[
    Item { label: std::borrow::Cow::Borrowed("Sign out of GOG"), action: Action::GogSignOut, confirm: true },
    it("Back", Action::Back),
];

pub(crate) const LAUNCHER_ITEMS: &[Item] = &[
    it("Hidden games  \u{203A}", Action::Open(Page::Hidden)),
    sec("Steam"),
    it("Steam installs with", Action::SteamVia),
    it("SteamCMD sign-in", Action::SteamAccount),
    it("SteamCMD folder", Action::SteamDir),
    sec("GOG"),
    it("GOG account", Action::GogAccount),
    it("GOG folder", Action::GogDir),
    sec("Start hidden, for quicker game starts"),
    it("GOG Galaxy", Action::Preload(launchers::Launcher::Gog)),
    it("Epic Games", Action::Preload(launchers::Launcher::Epic)),
    it("Back", Action::Back),
];

pub(crate) const STEAM_ACCOUNT_ITEMS: &[Item] = &[
    Item { label: std::borrow::Cow::Borrowed("Sign out of SteamCMD"), action: Action::SteamSignOut, confirm: true },
    it("Back", Action::Back),
];

// All GPU settings are AMD's own (through ADLX): the same values Adrenalin shows.
pub(crate) const PERFORMANCE_ITEMS: &[Item] = &[
    it("Apply changes", Action::AmdApply),
    it("Stats overlay  \u{203A}", Action::Open(Page::StatsOverlay)),
    it("Windows power mode", Action::PowerMode),
    sec("Frame rate"),
    it("Frame rate limit", Action::Amd(amd::Knob::FpsLimit)),
    it("Radeon Chill", Action::Amd(amd::Knob::Chill)),
    it("Chill min FPS", Action::Amd(amd::Knob::ChillMin)),
    it("Chill max FPS", Action::Amd(amd::Knob::ChillMax)),
    sec("Latency & sync"),
    it("Radeon Anti-Lag", Action::Amd(amd::Knob::AntiLag)),
    it("Enhanced Sync", Action::Amd(amd::Knob::EnhancedSync)),
    it("Vertical sync", Action::Amd(amd::Knob::VSync)),
    sec("Image"),
    it("Image Sharpening", Action::Amd(amd::Knob::Sharpening)),
    it("Sharpness", Action::Amd(amd::Knob::SharpeningAmount)),
    sec("More"),
    it("Upscaling & frame generation  \u{203A}", Action::Open(Page::Scaling)),
    it("GPU tuning  \u{203A}", Action::Open(Page::GpuTuning)),
    it("Processor (Ryzen Master)  \u{203A}", Action::Open(Page::Cpu)),
    it("Back", Action::Back),
];

pub(crate) const CPU_ITEMS: &[Item] = &[
    it("Apply changes", Action::CpuApply),
    it("Curve Optimizer (all cores)", Action::CpuSet(0)),
    it("Power limit (PPT)", Action::CpuSet(1)),
    it("Back", Action::Back),
];

pub(crate) const GPU_TUNING_ITEMS: &[Item] = &[
    it("Apply changes", Action::AmdApply),
    it("Power limit", Action::Amd(amd::Knob::PowerLimit)),
    it("Max clock offset", Action::Amd(amd::Knob::MaxClock)),
    Item { label: std::borrow::Cow::Borrowed("Reset to AMD defaults"), action: Action::ResetTuning, confirm: true },
    it("Back", Action::Back),
];

pub(crate) const FILE_ITEMS: &[Item] = &[
    it("Open", Action::FileOpen),
    it("Add to Your games", Action::FileAddGame),
    it("Rename", Action::FileRename),
    it("Copy", Action::FileCopy),
    it("Move", Action::FileCut),
    it("Paste here", Action::FilePaste),
    it("New folder", Action::FileNewFolder),
    Item { label: std::borrow::Cow::Borrowed("Move to Recycle Bin"), action: Action::FileDelete, confirm: true },
    it("Show hidden files", Action::FileHidden),
    it("Close", Action::Close),
];

pub(crate) const APP_ITEMS: &[Item] = &[
    it("Switch to", Action::AppSwitch),
    Item { label: std::borrow::Cow::Borrowed("Close app"), action: Action::AppClose, confirm: true },
    it("Back", Action::Close),
];

// Cursor starts on Revert, as in Windows: doing nothing is always safe.
/// Options for an app tile whose app is open now.
pub(crate) const TILE_OPEN_ITEMS: &[Item] = &[
    it("Switch to", Action::TileOpen),
    Item { label: std::borrow::Cow::Borrowed("Close app"), action: Action::TileClose, confirm: true },
    it("Favourite", Action::TilePin),
    it("Move to category  \u{203A}", Action::Open(Page::TileMove)),
    it("Menu  \u{203A}", Action::Open(Page::Main)),
    it("Close", Action::Close),
];

pub(crate) const TILE_ITEMS: &[Item] = &[
    it("Open", Action::TileOpen),
    it("Favourite", Action::TilePin),
    it("Move to category  \u{203A}", Action::Open(Page::TileMove)),
    it("Add to Your games", Action::TileAddGame),
    it("Menu  \u{203A}", Action::Open(Page::Main)),
    it("Close", Action::Close),
];

pub(crate) const KEEP_ITEMS: &[Item] = &[it("Revert", Action::RevertVideo), it("Keep changes", Action::KeepVideo)];

pub(crate) const QUICK_ITEMS: &[Item] = &[
    it("Network  \u{203A}", Action::Info),
    it("Wi-Fi", Action::Wifi),
    it("Wi-Fi networks  \u{203A}", Action::Open(Page::Wifi)),
    it("Bluetooth", Action::Bluetooth),
    it("Bluetooth devices  \u{203A}", Action::Open(Page::Bluetooth)),
    it("Music  \u{203A}", Action::Open(Page::Music)),
    it("Volume", Action::Volume),
    it("Mute", Action::Mute),
    it("Close", Action::Close),
];

/// A page's rows; Quick Settings' lists come from its current state.
pub(crate) fn page_items(page: Page, q: &quick::State, n: &netui::NetUi, vs: &SettingsState) -> Vec<Item> {
    let row = |label: String, action: Action| Item { label: label.into(), action, confirm: false };
    let mut v: Vec<Item> = match page {
        Page::Quick => QUICK_ITEMS
            .iter()
            .filter(|i| match i.action {
                Action::Wifi | Action::Open(Page::Wifi) => q.has_wifi,
                Action::Bluetooth | Action::Open(Page::Bluetooth) => q.bt_on.is_some(),
                _ => true,
            })
            .cloned()
            .fold(Vec::new(), |mut v, i| {
                if i.action == Action::Open(Page::Music) {
                    let pads = padbat::cached();
                    let many = pads.len() > 1;
                    v.extend(pads.iter().map(|p| row(if many { format!("Controller {}  \u{00B7}  {}", p.slot, p.text()) } else { format!("Controller  \u{00B7}  {}", p.text()) }, Action::Note)));
                }
                v.push(i);
                v
            }),
        Page::Wifi if q.wifi_on == Some(false) => vec![it("Wi-Fi is off", Action::Note)],
        Page::Wifi => q.networks.iter().take(40).enumerate().map(|(i, n)| row(n.ssid.clone(), Action::WifiNet(i as u8))).chain([it("Search again", Action::WifiRescan)]).collect(),
        Page::Bluetooth => {
            let mut v = vec![it("Pair a new device  \u{203A}", Action::Open(Page::BtPair))];
            v.extend(q.paired.iter().take(40).enumerate().map(|(i, d)| Item { label: d.name.clone().into(), action: Action::BtDevice(i as u8), confirm: true }));
            v
        }
        Page::BtPair if q.bt_on == Some(false) => vec![it("Bluetooth is off", Action::Note)],
        Page::BtPair if q.found.is_empty() => vec![it(if q.bt_scanning { "Searching\u{2026}" } else { "Nothing found" }, Action::Note)],
        Page::BtPair => q.found.iter().take(40).enumerate().map(|(i, d)| row(d.name.clone(), Action::BtFound(i as u8))).collect(),
        Page::Network => {
            let mut v: Vec<Item> = q.adapters.iter().take(20).enumerate().map(|(i, a)| {
                // The adapter's own name when there are two of a kind.
                let twin = q.adapters.iter().filter(|b| b.wifi == a.wifi).count() > 1;
                row(if twin { format!("{} ({})", netui::kind(a), a.name) } else { netui::kind(a).to_string() }, Action::NetAdapter(i as u8))
            }).collect();
            if v.is_empty() {
                v.push(it("No network adapters found", Action::Note));
            }
            if q.has_wifi {
                v.push(it("Saved Wi-Fi networks  \u{203A}", Action::Open(Page::NetSaved)));
            }
            v
        }
        Page::NetAdapter => match netui::adapter(q, n.adapter) {
            Some(a) => {
                let mut v: Vec<Item> = netui::details(a, q).into_iter().enumerate().map(|(i, (label, _))| row(label.to_string(), Action::NetRow(i as u8))).collect();
                v.push(it("IP settings  \u{203A}", Action::Open(Page::NetIp)));
                v
            }
            None => vec![it("This adapter is gone", Action::Note)],
        },
        Page::NetIp => match &n.draft {
            Some(d) => {
                let mut v = vec![it("IP address", Action::NetField(netui::F_MODE))];
                if !d.dhcp {
                    v.extend([it("Address", Action::NetField(netui::F_IP)), it("Subnet mask", Action::NetField(netui::F_MASK)), it("Gateway", Action::NetField(netui::F_GATEWAY))]);
                }
                v.push(it("DNS servers", Action::NetField(netui::F_DNS_MODE)));
                if !d.dns_auto {
                    v.extend([it("Preferred DNS", Action::NetField(netui::F_DNS1)), it("Alternate DNS", Action::NetField(netui::F_DNS2))]);
                }
                v.push(Item { label: "Apply".into(), action: Action::NetApply, confirm: true });
                v
            }
            None => vec![it("This adapter is gone", Action::Note)],
        },
        Page::NetSaved if q.saved.is_empty() => vec![it("No saved networks", Action::Note)],
        Page::NetSaved => q.saved.iter().take(60).enumerate().map(|(i, s)| row(s.name.clone(), Action::NetSaved(i as u8))).collect(),
        Page::TileOptions if vs.tile_open => TILE_OPEN_ITEMS.to_vec(),
        Page::Downloads => {
            let mut v = Vec::new();
            if vs.dl_rows.is_empty() {
                v.push(it("Nothing is downloading", Action::Note));
            }
            v.extend(vs.dl_rows.iter().take(30).enumerate().map(|(i, r)| row(r.name.clone(), Action::DlItem(i as u8))));
            v.push(sec("Rules for Hearth's downloads"));
            v.extend([it("Hold while I play", Action::DlPausePlay), it("Only download between", Action::DlWindow), it("Speed limit", Action::DlLimit)]);
            if vs.dl_rows.iter().any(|r| r.active && r.source != downloads::Source::Steam) {
                v.push(it("Pause all", Action::DlPauseAll));
            }
            if vs.dl_rows.iter().any(|r| !r.active && r.source != downloads::Source::Steam) {
                v.push(it("Resume all", Action::DlResumeAll));
            }
            v.push(it("Back", Action::Back));
            v
        }
        Page::Power => {
            let mut v = vec![it("Sleep", Action::Sleep), Item { label: "Hibernate".into(), action: Action::Hibernate, confirm: true }];
            v.extend([Item { label: "Restart".into(), action: Action::Restart, confirm: true }, Item { label: "Shut down".into(), action: Action::ShutDown, confirm: true }]);
            v.push(sec("Sleep timers"));
            v.extend([it("Sleep when idle", Action::IdleSleep), it("Sleep in", Action::SleepIn)]);
            v.push(it("A controller can't wake the PC", Action::Note));
            v.push(it("Back", Action::Back));
            v
        }
        Page::RemotePlay => {
            let mut v = vec![it(remoteplay::sunshine_label(&vs.rp), Action::RpSunshine), it("Moonlight", Action::RpMoonlight)];
            v.push(it("Steam Remote Play is set in Steam Settings", Action::Note));
            v.push(it("Back", Action::Back));
            v
        }
        Page::Captures => {
            let mut v = vec![it("Save the last moments", Action::CapSave), it("Start or stop recording", Action::CapToggle), it("Open the captures folder", Action::CapFolder)];
            v.push(sec("Clips"));
            if vs.clips.is_empty() {
                v.push(it("No clips yet", Action::Note));
            }
            v.extend(vs.clips.iter().enumerate().map(|(i, c)| row(capture_label(c), Action::CapClip(i as u8))));
            v.push(it("Uses the Xbox Game Bar (Win+G)", Action::Note));
            v.push(it("Back", Action::Back));
            v
        }
        Page::Notifications => {
            let mut v = Vec::new();
            if vs.notif_rows.is_empty() {
                v.push(it("Nothing yet this session", Action::Note));
            }
            v.extend(vs.notif_rows.iter().take(notifs::CAP).enumerate().map(|(i, e)| row(if e.text.chars().count() > 22 { e.text.chars().take(21).collect::<String>() + "\u{2026}" } else { e.text.clone() }, Action::NotifItem(i as u8))));
            if !vs.notif_rows.is_empty() {
                v.push(it("Clear the list", Action::NotifClear));
            }
            v.push(it("Back", Action::Back));
            v
        }
        Page::Lists => {
            let mut v: Vec<Item> = vec![sec("Smart lists")];
            v.extend(vs.list_rows.iter().enumerate().filter(|(_, r)| r.2).map(|(i, r)| row(r.0.clone(), Action::ListOpen(i as u8))));
            v.push(sec("Your collections"));
            v.extend(vs.list_rows.iter().enumerate().filter(|(_, r)| !r.2).map(|(i, r)| row(r.0.clone(), Action::ListOpen(i as u8))));
            v.push(it("New collection", Action::ListNew));
            if vs.list_rows.iter().any(|r| !r.2) {
                v.push(it("Delete a collection  \u{203A}", Action::Open(Page::ListDelete)));
            }
            v.push(it("Back", Action::Back));
            v
        }
        Page::ListDelete => {
            let mut v: Vec<Item> = vs.list_rows.iter().enumerate().filter(|(_, r)| !r.2).map(|(i, r)| Item { label: r.0.clone().into(), action: Action::ListDel(i as u8), confirm: true }).collect();
            v.push(it("Back", Action::Back));
            v
        }
        Page::GameCollections => {
            let mut v: Vec<Item> = vs.col_rows.iter().enumerate().map(|(i, r)| row(r.0.clone(), Action::ColToggle(i as u8))).collect();
            v.push(it("New collection", Action::ColNew));
            v.push(it("Back", Action::Back));
            v
        }
        Page::PlayTime => {
            let mut v: Vec<Item> = Vec::new();
            for (i, r) in vs.stat_rows.iter().enumerate() {
                v.push(if r.2 { row(r.0.clone(), Action::Caption) } else { row(r.0.clone(), Action::StatRow(i as u8)) });
            }
            v.push(it("Back", Action::Back));
            v
        }
        Page::GogDownload => {
            let active = vs.gog_pick.as_ref().and_then(|(id, _)| gog::status(id)).is_some_and(|p| p.active());
            vec![
                if active { it("Pause", Action::GogPause) } else { it("Resume install", Action::GogResume) },
                Item { label: std::borrow::Cow::Borrowed("Cancel install"), action: Action::GogCancel, confirm: true },
                it("Back", Action::Close),
            ]
        }
        Page::SteamDownload => {
            let active = vs.steam_pick.as_ref().and_then(|(id, _)| steamcmd::status(*id)).is_some_and(|p| p.active());
            vec![
                if active { it("Pause", Action::SteamPause) } else { it("Resume install", Action::SteamResume) },
                Item { label: std::borrow::Cow::Borrowed("Cancel install"), action: Action::SteamCancel, confirm: true },
                it("Back", Action::Close),
            ]
        }
        Page::GameOptions => vs.game_items.clone(),
        Page::GameSettings if vs.game_pick == 0 => vec![],
        Page::GameSettings => {
            let mut v = vec![it("Power mode", Action::ProfPower)];
            v.push(sec("Screen and sound"));
            v.push(it("Resolution", Action::ProfRes));
            v.push(it("Refresh rate", Action::ProfHz));
            v.push(it("HDR", Action::ProfHdr));
            v.push(it("Audio output", Action::ProfAudio));
            v.push(it("Volume", Action::ProfVol));
            v.push(sec("Graphics (AMD Software)"));
            for (i, (k, label)) in profiles::KNOBS.iter().enumerate() {
                if *k == amd::Knob::PowerLimit {
                    v.push(sec("GPU tuning (AMD Software)"));
                }
                v.push(it(label, Action::ProfKnob(i as u8)));
            }
            if cpu::available() {
                v.push(sec("Processor (Ryzen Master)"));
                v.push(it("Curve Optimizer", Action::ProfCpu(0)));
                v.push(it("Power limit", Action::ProfCpu(1)));
            }
            v.push(sec("Overrides"));
            if vs.prof_waiting {
                v.push(it("Put usual settings back now", Action::ProfRevert));
            }
            v.push(it("Clear all overrides", Action::ProfClear));
            v.push(it("Back", Action::Back));
            v
        }
        Page::Library => {
            let mut v = vec![it("Search", Action::LibSearch), it("Surprise me", Action::Surprise), it("Lists  \u{203A}", Action::Open(Page::Lists)), it("All games shows", Action::LibShow), it("Sort by", Action::LibSort)];
            if vs.guide_ready {
                v.insert(2, it("Ask the guide to pick", Action::GuidePick));
            }
            if vs.lib_searching {
                v.push(it("Clear search", Action::LibClear));
            }
            v.push(it("Close", Action::Close));
            v
        }
        Page::Hidden if vs.hidden_list.is_empty() => vec![it("No hidden games", Action::Note), it("Back", Action::Back)],
        Page::Hidden => vs.hidden_list.iter().take(60).enumerate().map(|(i, (_, n))| row(n.clone(), Action::Unhide(i as u8))).chain([it("Back", Action::Back)]).collect(),
        Page::Music => match media::current() {
            Some(m) => vec![it(if m.playing { "Pause" } else { "Play" }, Action::MusicPlay), it("Next", Action::MusicNext), it("Previous", Action::MusicPrev), it("Back", Action::Back)],
            None => vec![it("Nothing is playing", Action::Note), it("Back", Action::Back)],
        },
        Page::Friends => friend_rows(),
        Page::Friend => {
            let mut v = vec![Item { label: vs.friend.as_ref().map(|f| f.status(system::unix_now())).unwrap_or_default().into(), action: Action::Caption, confirm: false }, it("Message", Action::FriendMessage)];
            if vs.friend.as_ref().is_some_and(|f| f.join_link().is_some()) {
                v.push(it("Join game", Action::FriendJoin));
            }
            v.extend([it("Steam profile", Action::FriendProfile), it("Back", Action::Back)]);
            v
        }
        Page::OpenNow if vs.open_now.is_empty() => vec![it("Nothing is open", Action::Note)],
        Page::OpenNow => vs.open_now.iter().take(30).enumerate().map(|(i, o)| row(o.label.clone(), Action::OpenItem(i as u8))).collect(),
        Page::OpenOne => {
            let game = vs.open_now.get(vs.open_pick).is_some_and(|o| o.game);
            vec![
                it("Switch to", Action::OpenSwitch),
                Item { label: std::borrow::Cow::Borrowed(if game { "Close game" } else { "Close app" }), action: Action::OpenClose, confirm: true },
                it("Back", Action::Back),
            ]
        }
        Page::TileMove => sections::CATEGORIES.iter().enumerate().map(|(i, c)| it(c, Action::TileCat(i as u8))).chain([it("Back", Action::Back)]).collect(),
        Page::NetSavedOne => vec![it("Connect automatically", Action::NetAuto), Item { label: "Forget this network".into(), action: Action::NetForget, confirm: true }],
        Page::StatsOverlay => {
            let mut v = vec![
                it("Show", Action::Overlay),
                it("Layout", Action::OvLayout),
                it("Position", Action::OvPos),
                it("Size", Action::OvSize),
                it("Opacity", Action::OvOpacity),
                sec("Metrics (changing one makes it Custom)"),
            ];
            v.extend(overlay::METRICS.iter().enumerate().map(|(i, (_, name))| it(name, Action::OvMetric(i as u8))));
            // Colours, for the readings shown.
            v.push(sec("Colours"));
            v.push(it("Colour the", Action::OvTint));
            let (level, c) = (overlay::LEVEL.load(Ordering::Relaxed), overlay::config());
            let level = if level == 0 { 3 } else { level };
            v.extend(overlay::METRICS.iter().enumerate().filter(|(_, (m, _))| c.shows(level, *m)).map(|(i, (_, name))| it(name, Action::OvColor(i as u8))));
            v.push(it("Back", Action::Back));
            v
        }
        _ => items(page).to_vec(),
    };
    // In the overlay over a game: which settings Performance changes.
    if vs.perf_scope && matches!(page, Page::Performance | Page::GameSettings | Page::StatsOverlay) {
        // The overlay's Performance tabs (drawn as tabs, not a row).
        v.insert(0, it("", Action::PerfScope));
        v.retain(|i| !(page == Page::StatsOverlay && i.action == Action::Back));
    }
    if matches!(page, Page::Wifi | Page::Bluetooth | Page::BtPair | Page::Network | Page::NetAdapter | Page::NetIp | Page::NetSaved | Page::NetSavedOne) {
        v.push(it("Back", Action::Back));
    }
    if system::portable() {
        // No session manager: Slide is unavailable, "desktop" minimises, and
        // there is a way to close Hearth.
        v.retain(|i| i.action != Action::VirtualDesktop);
        if page == Page::Main {
            for i in v.iter_mut().filter(|i| i.action == Action::Desktop) {
                i.label = "Minimize to desktop".into();
            }
            if let Some(at) = v.iter().position(|i| i.action == Action::Close) {
                v.insert(at, Item { label: "Quit Hearth".into(), action: Action::Quit, confirm: true });
            }
        }
        if page == Page::Video && !hdrcal::ready() {
            v.retain(|i| i.action != Action::Open(Page::HdrCal));
        }
    }
    if page == Page::GuideSetup {
        v.retain(|i| {
            match i.action {
                Action::GuideServer | Action::GuideSize => vs.guide_local,
                Action::GuideKeyState | Action::GuideKeyPaste | Action::GuideKeyType | Action::GuideKeyRemove => !vs.guide_local,
                Action::Caption if i.label == "API key" => !vs.guide_local,
                Action::GuideWeb => !vs.guide_local,
                _ => true,
            }
        });
    }
    if page == Page::Video {
        // One screen: no screen picker or main display; one plugged in: no projection.
        let many = vs.screens.len() > 1;
        let main = vs.selected().is_none_or(|s| s.primary);
        v.retain(|i| match i.action {
            Action::Screen => many,
            Action::MakePrimary => many && !main,
            Action::Project | Action::ApplyProject => vs.connected > 1,
            Action::Caption => i.label != "Multiple displays" || vs.connected > 1,
            Action::Scale => vs.scale.is_some(),
            _ => true,
        });
        // A game changed the screen or sound and they haven't come back yet.
        // (Also the way out if the screen was ever left in a wrong mode.)
        let at = v.len() - 1;
        v.insert(at, it(if vs.prof_waiting { "Put usual game settings back" } else { "Back to the saved mode" }, Action::ProfRevert));
    }
    v
}

/// The friends to show: from Steam chat when signed in there (no key needed),
/// joined with the Web API's game and lobby details when there is a key.
pub(crate) fn friend_list() -> Vec<friends::Friend> {
    let chat = steamchat::friends();
    if chat.is_empty() {
        return friends::list();
    }
    let web = friends::list();
    chat.iter()
        .map(|c| {
            let id = c.steam_id64().to_string();
            let w = web.iter().find(|w| w.id == id);
            friends::Friend {
                id,
                name: c.name.clone(),
                state: c.state.min(6) as u8,
                game: (!c.game.is_empty()).then(|| c.game.clone()),
                appid: (c.appid != 0).then_some(c.appid),
                server: w.and_then(|w| w.server.clone()),
                lobby: w.and_then(|w| w.lobby.clone()),
                last_off: w.map_or(0, |w| w.last_off),
                unread: c.unread,
            }
        })
        .collect()
}

/// The Friends page: Steam chat's friends (or the Web API's), and signing in.
pub(crate) fn friend_rows() -> Vec<Item> {
    let row = |label: String, action: Action| Item { label: label.into(), action, confirm: false };
    let sample = std::env::args().any(|a| a == "--friends-sample");
    let list = friend_list();
    let mut v: Vec<Item> = Vec::new();
    let chat_ready = !steamchat::friends().is_empty();
    if !chat_ready {
        match steamchat::status() {
            steamchat::Status::SignIn(_) => v.push(it("Sign in to Steam chat  \u{203A}", Action::FriendSignIn)),
            steamchat::Status::Offline => v.push(it("Steam chat is reconnecting\u{2026}", Action::Caption)),
            _ => v.push(it("Connecting to Steam chat\u{2026}", Action::Caption)),
        }
    }
    if list.is_empty() && !chat_ready && (friends::has_key() || sample) {
        match friends::error() {
            // "What's wrong: what to do" on two rows.
            Some(e) => v.extend(e.splitn(2, ": ").map(|t| row(t.to_string(), Action::Caption))),
            None if friends::loading() => v.push(it("Loading\u{2026}", Action::Note)),
            None => {}
        }
    }
    v.extend(list.iter().take(150).enumerate().map(|(i, f)| row(f.name.clone(), Action::FriendItem(i as u8))));
    if friends::has_key() {
        v.extend([it("Refresh", Action::FriendRefresh), it("Change key", Action::FriendKey), Item { label: "Remove key".into(), action: Action::FriendKeyRemove, confirm: true }]);
    }
    v
}

pub(crate) fn items(page: Page)
 -> &'static [Item] {
    match page {
        Page::Quick => QUICK_ITEMS,
        Page::Wifi | Page::Bluetooth | Page::BtPair | Page::Network | Page::NetAdapter | Page::NetIp | Page::NetSaved | Page::NetSavedOne | Page::TileMove => &[],
        Page::TileOptions => TILE_ITEMS,
        Page::Friends | Page::Friend => &[],
        Page::Downloads | Page::Notifications | Page::Lists | Page::ListDelete | Page::GameCollections | Page::PlayTime | Page::RemotePlay | Page::Captures | Page::Power | Page::OpenNow | Page::OpenOne | Page::GogDownload | Page::SteamDownload | Page::GameOptions | Page::Hidden | Page::Music | Page::Library | Page::GameSettings | Page::StatsOverlay => &[],
        Page::GogAccount => GOG_ACCOUNT_ITEMS,
        Page::SteamAccount => STEAM_ACCOUNT_ITEMS,
        Page::Main => MAIN_ITEMS,
        Page::Settings => SETTINGS_ITEMS,
        Page::Audio => AUDIO_ITEMS,
        Page::Video => VIDEO_ITEMS,
        Page::Interface => INTERFACE_ITEMS,
        Page::Launchers => LAUNCHER_ITEMS,
        Page::Performance => PERFORMANCE_ITEMS,
        Page::GpuTuning => GPU_TUNING_ITEMS,
        Page::KeepVideo => KEEP_ITEMS,
        Page::FileActions => FILE_ITEMS,
        Page::AppActions => APP_ITEMS,
        Page::InGame => INGAME_ITEMS,
        Page::Achievements => ACH_ITEMS,
        Page::Guide => GUIDE_ITEMS,
        Page::GuideSetup => GUIDE_SETUP_ITEMS,
        Page::HdrCal => HDRCAL_ITEMS,
        Page::Scaling => SCALING_ITEMS,
        Page::Cpu => CPU_ITEMS,
    }
}

pub(crate) fn title(page: Page) -> &'static str {
    match page {
        Page::Main => "Menu",
        Page::Settings => "Settings",
        Page::Audio => "Audio",
        Page::Video => "Video",
        Page::Interface => "Interface",
        Page::Launchers => "Launchers",
        Page::Performance => "Performance",
        Page::GpuTuning => "GPU tuning",
        Page::Power => "Power",
        Page::KeepVideo => "Keep these settings?",
        Page::Quick => "Quick settings",
        Page::Wifi => "Wi-Fi",
        Page::Bluetooth => "Bluetooth",
        Page::BtPair => "Pair a device",
        Page::FileActions | Page::AppActions => "Options",
        Page::InGame => "Game",
        Page::Achievements => "Achievements",
        Page::Guide => "Guide",
        Page::GuideSetup => "AI guide",
        Page::HdrCal => "HDR calibration",
        Page::Scaling => "Upscaling & frames",
        Page::Cpu => "Processor",
        Page::StatsOverlay => "Stats overlay",
        Page::Network => "Network",
        Page::NetAdapter => "Connection",
        Page::NetIp => "IP settings",
        Page::NetSaved => "Saved Wi-Fi",
        Page::NetSavedOne => "Saved network",
        Page::TileOptions => "Options",
        Page::TileMove => "Move to",
        Page::OpenNow | Page::OpenOne => "Open now",
        Page::Friends | Page::Friend => "Friends",
        Page::GogAccount => "GOG account",
        Page::SteamAccount => "Steam sign-in",
        Page::SteamDownload => "Install",
        Page::Downloads => "Downloads",
        Page::Notifications => "Notifications",
        Page::Lists => "Lists",
        Page::ListDelete => "Delete a collection",
        Page::GameCollections => "Collections",
        Page::PlayTime => "Play time",
        Page::RemotePlay => "Remote play",
        Page::Captures => "Captures",
        Page::GogDownload => "Install",
        Page::GameOptions => "Options",
        Page::Hidden => "Hidden games",
        Page::Music => "Music",
        Page::Library => "Find games",
        Page::GameSettings => "Performance",
    }
}

/// The page one level up.
pub(crate) fn parent(page: Page) -> Option<Page> {
    match page {
        Page::Main | Page::KeepVideo | Page::Quick | Page::FileActions | Page::AppActions | Page::InGame | Page::Achievements | Page::Guide | Page::GameSettings => None,
        Page::Wifi | Page::Bluetooth => Some(Page::Quick),
        Page::BtPair => Some(Page::Bluetooth),
        Page::Network => Some(Page::Quick),
        Page::NetAdapter | Page::NetSaved => Some(Page::Network),
        Page::NetIp => Some(Page::NetAdapter),
        Page::NetSavedOne => Some(Page::NetSaved),
        Page::TileOptions => None,
        Page::TileMove => Some(Page::TileOptions),
        Page::OpenNow => Some(Page::Main),
        Page::OpenOne => Some(Page::OpenNow),
        Page::Friends => Some(Page::Main),
        Page::Friend => Some(Page::Friends),
        Page::GogAccount => Some(Page::Launchers),
        Page::SteamAccount => Some(Page::Launchers),
        Page::SteamDownload => None,
        Page::Downloads => Some(Page::Main),
        Page::Notifications => Some(Page::Main),
        Page::PlayTime => Some(Page::Main),
        Page::Lists => Some(Page::Library),
        Page::ListDelete => Some(Page::Lists),
        Page::GameCollections => Some(Page::GameOptions),
        Page::RemotePlay => Some(Page::Main),
        Page::Captures => Some(Page::Main),
        Page::GogDownload => None,
        Page::GameOptions => None,
        Page::Library => None,
        Page::Hidden => Some(Page::Launchers),
        Page::Music => Some(Page::Quick),
        Page::Settings | Page::Power | Page::Performance => Some(Page::Main),
        Page::GpuTuning | Page::Scaling | Page::Cpu | Page::StatsOverlay => Some(Page::Performance),
        Page::Audio | Page::Video | Page::Interface | Page::Launchers | Page::GuideSetup => Some(Page::Settings),
        Page::HdrCal => Some(Page::Video),
    }
}

/// One row of the Captures page: the game and the size.
fn capture_label(c: &capture::Clip) -> String {
    let t: String = if c.title.chars().count() > 22 { c.title.chars().take(21).collect::<String>() + "\u{2026}" } else { c.title.clone() };
    format!("{t}  ({})", capture::size_text(c.bytes))
}
