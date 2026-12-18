# Hearth v2 — Draft Spec (for review)

Status: **draft**. Part A is built and tested. Part B needs the decisions in §B.9
before any UI code is written.

---

## Part A — v1.1: console-like start (built)

Changes to v1 (see `SPEC.md`), made after the first real boot felt like
"Windows that opens Steam":

| Change | Why | Tested |
|---|---|---|
| **Cover screen.** A black, topmost, never-focused window over every monitor while Game Mode starts, while Steam restarts, and while Big Picture reopens. It lifts the moment Big Picture appears, and always after `cover.timeout_seconds` (15). | Hides the desktop, the taskbar blink and Steam's splash. The timeout means a Steam prompt that needs an answer is never hidden for long. | Up within 46 ms of start; about 3.8 s during a Steam restart; about 1.5 s during a reopen; taskbar never visible |
| **"Exit Big Picture" reopens it.** In Game Mode, a single exit brings Big Picture back. Two exits within 15 s go to the desktop. `steam.on_exit = "desktop"` restores the v1 behaviour. | Steam's "Switch to Desktop" looks exactly like "Exit Big Picture" to us, so a double exit is the deliberate route out. Hotkey and chord still work. | Reopen and double exit both work |
| **Logon task instead of the Run key.** `\Hearth` scheduled task, logon trigger, BUILTIN\Users, not elevated, normal priority. Falls back to the Run key if it can't be created. Removed on uninstall. | Explorer holds back Run-key programs for several seconds after sign-in, which shows the desktop first. | XML validated by Task Scheduler; full install not run yet |
| **Not using `steam -silent`.** | Measured: `-silent` stops `-gamepadui` from opening Big Picture at all. `-silent` plus `steam://open/bigpicture` took 6.3 s instead of 2.8 s, and still flashed a "Steam" window. The cover screen hides the splash instead. | Measured on this PC |

Still manual: auto sign-in (Sysinternals Autologon). The firmware logo can't be hidden.

---

## Part B — v2: Hearth's own home screen

### B.1 Goal

Power on → (auto sign-in) → **Hearth's home screen**, not Steam's. It should
feel like the system UI of a console: a game grid, a quick-access menu, and
power options. Steam keeps doing what it's good at (store, friends, downloads,
Steam Input, overlays, cloud saves) but stays out of sight unless asked for.

### B.2 Non-goals (v2)

- Rebuilding the Steam store, friends, chat or downloads UI. Those open
  Big Picture on the right page (`steam://store`, `steam://open/friends`,
  `steam://open/downloads`) and come back to Home when closed.
- Non-Steam launchers (Epic, GOG, Xbox). This could be v3. A non-Steam game added to
  Steam shows up anyway, if Steam lists it.
- Replacing the Windows shell. Explorer stays, hidden, as in v1.

### B.3 Process layout

```
hearth.exe        v1 manager (unchanged role): taskbar, cover, watchdog,
                       hotkey, HDR, settings, tray. < 5 MB, event-driven.
hearth-home.exe   NEW: full-screen home UI. Started and stopped by the manager.
                       Exits (or sleeps with no GPU work) while a game runs.
```

Keeping the UI in its own process keeps the manager's small, stable footprint
(and its job of never stranding you) apart from a GPU UI that needs tens of MB.
If the home UI crashes, the manager falls back to Big Picture, then the desktop.

### B.4 Screens (first version)

1. **Home:** recently played (large tiles with hero art), then the installed
   library (grid). Launch with A.
2. **Game page (B.9-3):** maybe skip in the first version; A launches straight away.
3. **Quick access (Guide chord or a key):** Library · Store · Friends · Downloads ·
   Switch to Desktop · Restart Steam · Sleep · Restart · Shut down.
4. **While a game runs:** nothing on screen. Quick access still opens on top of it
   (B.9-5).

### B.5 Data sources (verified on this PC)

- Libraries: `Steam\steamapps\libraryfolders.vdf` (5 libraries here, on C:, D: and E:).
- Installed games: `<library>\steamapps\appmanifest_<appid>.acf` (name,
  install state, size, last-updated).
- Recently played: `Steam\userdata\<id>\config\localconfig.vdf` (`LastPlayed` per app).
- Artwork: `Steam\appcache\librarycache\<appid>\` holds `library_600x900.jpg`
  (portrait cover), `library_hero.jpg`, `library_hero_blur.jpg`, `logo.png`,
  `header.jpg`. All local, no network.
- Launch: `steam://rungameid/<appid>` via `steam.exe`, so Steam Input, the overlay
  and cloud saves all work as normal.
- Running game: the `RunningAppID` value under `HKCU\Software\Valve\Steam`
  (watched with `RegNotifyChangeKeyValue`, which is event-driven).

### B.6 Controller input — the main technical risk

When no Steam game is in front, Steam applies its **desktop controller layout**,
which turns the controller into a mouse and keyboard. A custom UI reading XInput
would get double input (stick moves the mouse *and* the selection).

Options:
- **(a) Add the home screen to Steam as a non-Steam game and start it through
  Steam.** Steam then treats it as a game: Steam Input gives it a gamepad layout,
  and the overlay works. Hearth would write the shortcut into Steam's
  `shortcuts.vdf` (binary format; Steam must be closed while it's written).
- **(b) Read controllers directly (Windows.Gaming.Input / GameInput) and ask the
  user to turn off Steam's desktop layout** (Steam › Settings › Controller ›
  Desktop Layout › none). Simpler, but it's a manual step and changes Steam's
  desktop behaviour everywhere.
- **(c) Keyboard and mouse navigation only.** Steam's desktop layout already maps
  the D-pad to arrows and A to Enter, so it works with no setup, but feels less
  native (no rumble, no glyphs, no analog).

Recommendation: **(a)**, with (c) also working as a fallback.

### B.7 Rendering

- Rust, one window, borderless full-screen on the main display.
- Recommendation: **wgpu (Direct3D 12) + a small immediate-mode layer (egui)** for
  the first version: quick to build, decent text, image decoding with the `image`
  crate. Later this could move to a custom renderer for polish (animations, blur).
- HDR: draw in SDR. On an HDR desktop Windows maps SDR content at the SDR
  brightness slider level, which looks right. (Native scRGB HDR UI = later.)
- Budget: about 60–120 MB while visible (textures for about 100 covers, loaded
  lazily). Zero GPU work and trimmed memory while a game runs, or the process exits.

### B.8 Stability (as v1)

- The manager owns the fallbacks: home UI not running → Big Picture; Steam not
  running → watchdog; three failures in 60 s → desktop with notification.
- `--restore` and the hotkey keep working whatever the UI is doing.
- Uninstall: the non-Steam shortcut written in B.6(a) is removed from
  `shortcuts.vdf` (Steam closed first), and the original file is backed up.

### B.9 Decisions (answered 2026-12-12: "use defaults")

1. **Controller input:** through Steam as a non-Steam game was recommended, but
   is **deferred**: it needs Steam closed to edit the binary `shortcuts.vdf`, and
   Steam would then show the home screen as "in game". The first version reads
   XInput directly, plus the keyboard (arrows repeated by Steam's desktop layout
   are dropped). Revisit once real controller behaviour is measured.
2. **Look:** dark console style with large art (built: hero background, logo,
   wide library tiles).
3. **Scope:** home row + launch + quick access only (built).
4. **Steam pages:** Big Picture opens from the quick-access menu; leaving it
   returns to the home screen.
5. **Quick access in a game:** not yet; Steam's overlay covers it.
6. **Other launchers:** v3.

### B.9a Built (2026-12-12)

- `hearth-home.exe` (eframe/egui, glow). Quick access: Steam Big Picture,
  Switch to desktop, Refresh library, **Power ›** (a page of its own: Sleep,
  Restart, Shut down, Back; Restart/Shut down need a second A press ≥ 0.5 s later).
- Manager: `[home] enabled` (default true, used only if the exe is next to
  `hearth.exe`). Game Mode starts the home screen first, then `steam -silent`;
  the cover lifts when the home window shows. Big Picture closed/minimized → home.
  Home closed → restarted after 1 s; 3 times in 60 s → Big Picture for the session.
  Desktop minimizes the home screen (it keeps running for an instant return).
  New forward-only commands: `--bigpicture`, `--game-ended` (ignored on the desktop).
- Test safety: `--windowed`/`--dry-run` never sleeps, restarts or shuts down,
  never talks to the manager, and uses the title "Hearth Home (test)".
- Open: memory is ~315 MB private (target 60–120 MB).

### B.10 Acceptance (first version)

- Boot → auto sign-in → Home on screen with no desktop or Steam splash visible.
- Library matches Steam's installed games across all libraries, with art.
- Launch a game → it runs with Steam Input/overlay; Home uses no GPU meanwhile.
- Quit the game → back on Home within 1 s.
- Store/Friends open in Big Picture and return to Home when closed.
- Kill `hearth-home.exe` → Big Picture appears; kill it 3× → desktop.
- Manager still < 5 MB, 0% CPU idle; Home 0% CPU when nothing animates.

## Part C — v2.1 (2026-12-12): splash and settings

- **Splash:** the cover is now a splash (wordmark + three pulsing dots on the
  home screen's background, GDI, double-buffered, 40 ms timer only while shown).
  It is shown right after the config loads, before taskbar recovery, settings
  and HDR (≈3 s at sign-in on this PC, previously bare desktop). The home screen
  draws the identical splash (home/src/splash.rs) until the library and first
  hero art are in, then fades over 0.4 s. `hearth.exe --splash-preview [s]`
  shows it in a normal window.
- **Home start:** library scan moved to a thread; timings go to
  `%LOCALAPPDATA%\Hearth\home.log` (warm start: first frame 0.25 s,
  splash gone 0.7 s; first boot measured 8.5 s before this change).
- **Settings** in quick access: Audio (volume, mute, output device via
  IPolicyConfig), Video (resolution, refresh rate with Apply + 15 s
  "Keep these settings?", HDR), Interface (UI scale 80–125%, layout now
  centre-anchored). Test runs (`--windowed`) read real values but change none.
- Not yet tested live: Apply resolution / Keep / Revert, the fullscreen refit
  after a mode change, changing the output device, HDR toggle.
  (Since tested live by the user: settings changes work.)

## Part D — v2.2 (2026-12-12): launchers, browser, performance

Asked for: SteamOS-like performance menu with all GPU settings through AMD's own
framework (Adrenalin, Minimal install) plus monitoring; games from other
launchers, grouped by launcher, with installed-launcher detection; web browsing;
launchers started with the home screen; a quieter auto sign-in.

- **Quieter sign-in** (installer task `quietsignin`, `--apply-settings --quiet-signin`):
  `DisableStatusMessages=1` and `DisableLogonBackgroundImage=1`, backed up in the
  machine backup and reverted by uninstall (exe and PowerShell fallback). Auto
  sign-in itself already worked (boot 14:42:49 → logon 14:43:09); what showed was
  LogonUI's "Welcome" text. `bootuxdisabled` is documented, not automated
  (BitLocker recovery risk).
- **Launchers** (home/src/launchers.rs): detection for Steam, GOG Galaxy, Epic,
  Ubisoft Connect, EA app, Battle.net, Xbox app. Game lists: Steam, GOG
  (`HKLM\SOFTWARE\WOW6432Node\GOG.com\Games`, entries with `dependsOn` are DLC),
  Epic (`C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item`), Ubisoft
  (`...\Ubisoft\Launcher\Installs`). Non-Steam games get a stable key (FNV-1a of
  source:id with the high bit set) and their last-played time in home.ini.
  Tabs (All + each installed launcher) on LB/RB; badges on tiles in All.
  GOG art from `api.gog.com/products/<id>` (images.background, images.logo2x)
  via curl.exe, cached. Game exit for non-Steam games: a thread watches for a
  process whose image is under the install folder (up to 3 min to appear, ended
  after 15 s absent), then `--game-ended`; the manager now leaves the home screen
  down if another non-launcher app is in front. Preload: GOG
  (`/launchViaAutostart`) and Epic (`-silent`) when they have games, per-launcher
  setting in Settings › Launchers.
- **Browser:** default browser from UserChoice; Edge/Chrome/Brave get
  `--new-window --start-fullscreen`. A watcher returns to the home screen 3 s
  after the browser's last visible window closes.
- **AMD** (home/src/amd.rs): ADLX through amdadlx64.dll (present with the
  Minimal install), C vtables per the ADLX SDK headers, on its own thread.
  Verified read-only on the RX 9070 XT: FRTC 15–1000, Chill 30–300, sharpening
  10–100 step 10, Anti-Lag, Enhanced Sync, VSync modes, power limit −30…+10 %,
  max clock offset −500…+1000 MHz; RSR reports unsupported. Metrics: usage,
  clock, temperature, hotspot, board power, VRAM, fan; FPS (ADLX/PresentMon)
  only while a game runs. `--amd-probe` logs it all, changing nothing.
- **Performance page:** Overlay level, Windows power mode (overlay schemes via
  powrprof), the AMD settings above, GPU tuning sub-page with Reset to AMD
  defaults (confirm). Long menus scroll.
- **Overlay** (home/src/overlay.rs): layered, click-through, no-activate topmost
  GDI panel, 1 s timer, hidden while the home screen is in front.
  `--overlay-preview` shows it for 8 s.
- Not yet tested live: launching a GOG game and coming back, browser return,
  overlay over a real game (FPS reading), every AMD setter (dry runs only so
  far), power mode change, launcher preload at sign-in.
- Memory: working set ~150 MB, private ~320 MB; most of it is the OpenGL
  driver context. A renderer change is the remaining lever.

### D.1 Fixes after the first live test (2026-12-12)

- AMD: Chill min/max and sharpness are refused (ADLX_FAIL) while their master
  is off; those rows are now greyed (`Snapshot::master/usable`). Frame rate
  limit now switches FRTC on before setting the target (it failed the other way).
  Refused changes raise a toast via `Snapshot::failures`.
- Steam opened Big Picture around game start/exit (its desktop "Big Picture
  Overlay" setting, default on, not stored in Steam's config). The manager now
  keeps a foreground hook in home mode: an unrequested Big Picture window that
  comes forward is minimized (home refocused if no Steam game runs), and on
  `game-ended` a leftover one is closed with `steam://close/bigpicture`.
- Xbox app kept the controller: apps opened from the home screen now get a
  watcher (`watch_opened_app`): View + Menu held 1 s → `--home`; app closed
  (windows, or the process for Store apps: XboxPcAppCE.exe) → `--home`. The
  manager's new `home` command always brings the home screen back.
- Not yet tested live: all three fixes.

### D.2 Second live test fixes (2026-12-12)

- Browser / Xbox app: the per-app watchers ended at once (the home screen is
  still in front for a moment after opening an app), so nothing listened for
  View + Menu and nothing noticed the app closing. Now:
  - home/src/remote.rs: one thread reads XInput whenever something other than
    the home screen is in front and no game runs (4 Hz idle, 60 Hz driving the
    browser). View + Menu held 1 s → `--home`. While a browser is in front it
    drives it with SendInput (pointer, click/drag, back, scroll, tabs, right
    click, touch keyboard). Not started in test runs.
  - `watch_opened_app` only ends on the home screen returning after something
    else was in front; also returns home if the bare desktop is left in front
    for 2 s; maximizes launcher windows when they first come forward.
- Not yet tested live (sends real input; can't be exercised from a test run).
