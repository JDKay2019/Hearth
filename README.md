# Hearth

Hearth turns a Windows 11 gaming PC into something you can use from the couch
with a controller. You sign in and land on its home screen: a row of game
covers from every launcher you use, with Steam, GOG Galaxy and the rest running
hidden behind it. Pressing Play starts the game. The Xbox button brings you back
to the home screen. Windows is still underneath, one switch away, for when you
need the mouse.

Steam's Big Picture mode covers Steam. Hearth covers the whole PC: your games
from several launchers in one list, a file browser, a web browser, Wi-Fi and
Bluetooth, display and audio settings, a stats overlay, and an in-game menu,
all drivable from a gamepad.

![Hearth home screen: a row of recent game covers, controller hints along the bottom](docs/images/home.jpg)

Hearth is a personal project, not a product. It is not affiliated with or
endorsed by Valve, GOG, Epic Games, Ubisoft, Microsoft, Electronic Arts,
Blizzard, AMD or Sony. Those names belong to their owners.

## What it does

**Starting up.** Hearth can start before the Windows desktop appears, so
signing in shows a splash screen and then the home screen. Steam starts
hidden once the home screen is up. The taskbar is hidden while you are in
Game Mode and comes back when you switch to the desktop.

**Playing.** Games sit in rows (Recent, Favourites, All games, one row per
launcher, and Your games for anything you add by hand). A opens a game's card
with play time, last played and achievements; A again starts it. While a game
runs, a Resume card brings you back to it. The Xbox button opens an in-game
overlay with FPS and GPU readings, screenshots, friends, achievements, and
settings, without leaving the game. Holding it for a second goes back to the
home screen while the game keeps running.

**Library and launchers.** Hearth reads installed games from Steam, GOG
Galaxy, Epic, Ubisoft Connect, the Xbox app, the EA app and Battle.net. It also
lists Steam and GOG games you own but have not installed, and can install them:
Steam through its own client (or SteamCMD as a fallback), GOG directly from
GOG's servers without Galaxy. There are search, sort orders, favourites,
collections, a few automatic lists (Unplayed, Under 20 GB and so on), a Play
time page, and hide and uninstall options. Steam, GOG and the Microsoft Store
can be browsed from the Store section.

**Settings and performance.** Audio output and volume, display resolution,
refresh rate, scale and HDR (with a 15-second "keep these settings?" safety
net), HDR calibration, multi-monitor projection, and Windows power mode. On
AMD graphics cards, Hearth also sets frame rate limits, Radeon Chill,
Anti-Lag, FSR, Fluid Motion Frames and GPU tuning through AMD's ADLX library,
and can apply different values for each game. A stats overlay shows FPS,
frame time, GPU, CPU and memory over games.

**Controller and TV use.** The whole interface works with a gamepad, a mouse
or a keyboard. Apps, the built-in web browser and the Windows desktop get a
pointer controlled by the sticks, and an on-screen keyboard. The interface
scales up to 200%, and has high-contrast and reduced-motion options, an
accent colour taken from the selected game, and Xbox or PlayStation button
prompts. The layout adapts to a narrow window, such as a phone streaming from
the PC.

**Remote and streaming.** A page for starting Sunshine and opening Moonlight
(installed separately), and Sleep, Hibernate and a sleep timer that waits
while a stream counts as activity.

**Local and cloud AI guide.** An optional in-game assistant that you can ask
what to do next or where you are stuck. It can use your own Anthropic, OpenAI
or Google API key, or a model running on your PC in Ollama or LM Studio.

## Screenshots

![The game card: play, play time, last played and achievements](docs/images/game-card.jpg)

![The menu's Settings page: Audio, Video, Interface, Launchers, AI guide](docs/images/settings.jpg)

![Quick settings: network, Wi-Fi, Bluetooth, music and volume](docs/images/quick-settings.jpg)

![The Friends page with sample friends and their status](docs/images/friends.jpg)

![AI guide settings with the Local provider, Ollama and a model chosen](docs/images/ai-guide-local.jpg)

![Five start-up splash styles: Dots, Ring, Sweep, Glow, Controller](docs/images/splash-styles.png)

![The in-game stats overlay: FPS, GPU, VRAM, CPU and RAM](docs/images/performance-overlay.png)

## Requirements

- Windows 11 (64-bit). The installer refuses older versions.
- Steam. Game Mode needs it; without Steam, Hearth starts on the desktop.
- A controller helps. An Xbox-compatible (XInput) pad is the main target;
  PlayStation pads work through Steam Input or similar, and button prompts
  switch to PlayStation symbols when a DualSense or DualShock is connected.
- WebView2, which comes with Windows 11, for the built-in browser and Steam chat.
- An AMD graphics card for the AMD-specific performance settings. Everything
  else works on any GPU.

## Install

Download `Hearth-Setup-<version>.exe` or `Hearth-Portable-<version>.zip` from
the [Releases](https://github.com/JDKay2019/Hearth/releases) page.

**Installer.** Run it as an administrator. It makes a System Restore point
first (if System Restore is on), then asks which startup options you want:

- *Start in Game Mode at login.* Unticked, Hearth installs but starts on the desktop.
- *Quieter sign-in.* Hides the "Welcome" text and the lock-screen picture while
  signing in. Meant for PCs that sign in automatically.
- *Start before the desktop appears.* Adds Hearth to Windows' `Userinit` list so
  the splash is up before Explorer starts and you never see the desktop.

You should reboot afterwards: hardware-accelerated GPU scheduling, which the
installer turns on, needs it. The full list of what the installer changes is
in [the manual](docs/MANUAL.md#what-the-installer-changes). Every change is
backed up first and put back on uninstall.

**Portable.** Unzip `Hearth-Portable-<version>.zip` anywhere and run
`Hearth Portable.exe`. It is just the home screen: nothing is installed,
nothing in Windows changes, and it does not start at sign-in or hide the
taskbar. Menu › Minimize to desktop puts it away (the Xbox button brings it
back) and Menu › Quit Hearth closes it. Settings are shared with an installed
copy in `%LOCALAPPDATA%\Hearth`. Run only one home screen at a time.

## First run

On the first sign-in after installing, Hearth applies a few per-user settings
(listed in the manual), shows the splash and opens the home screen. Your
launchers' games are found automatically. The first things worth doing:

1. Press **Menu** and open **Settings** to check audio output and display mode.
2. Press **Y** on the game rows to search, sort or switch the list of
   installed and owned games.
3. In **Settings › Launchers**, sign in to GOG if you want to install GOG
   games without Galaxy.
4. Optional: set up the AI guide in **Settings › AI guide**. Nothing is
   chosen for you.

Basic controls: **A** selects, **B** goes back, **X** favourites a game, **Y** is
find (and Menu elsewhere), **Menu** opens the main menu, **View** opens Quick
settings, **LB / RB** switch sections, and the **Xbox button** is Home. The
manual has the full table, including the keyboard and mouse.

## Getting back to the desktop

- **Ctrl+Shift+F12** toggles between Game Mode and the desktop. It can be
  changed with `hotkey` in the config.
- **Menu › Switch to desktop** on the home screen, or in the in-game overlay.
- On the desktop, double-click Hearth's tray icon, or choose *Return to Game
  Mode* from its menu, to go back.
- From a controller, set a Steam Guide-button chord that sends Ctrl+Shift+F12
  (the manual has the steps).

## If it will not start, or you want it gone

You are never locked out of Windows. In order of effort:

- **Ctrl+Alt+Del › Task Manager** always works. From there you can start
  Explorer or any other program.
- **Start › Hearth › Restore taskbar (emergency)**, or
  `"C:\Program Files\Hearth\hearth.exe" --restore`, shows the taskbar and
  stops Hearth until your next sign-in.
- **Stay on the desktop at sign-in** by choosing *Start in: Desktop* in the
  tray menu, or setting `start_in = "desktop"` in the config.
- **Uninstall** from Settings › Apps › Hearth. It stops Hearth, shows the
  taskbar, puts back every backed-up setting (including the `Userinit` entry and
  the logon task), and asks whether to keep your settings and logs. Reboot
  afterwards so GPU scheduling goes back to what it was.
- **Uninstaller will not run** (for example in Safe Mode): from an
  administrator PowerShell, run

  ```powershell
  powershell -ExecutionPolicy Bypass -File "C:\Program Files\Hearth\Uninstall-Hearth.ps1"
  ```

  Add `-RemoveData` to delete settings, backups and logs too.
- The **System Restore point** made at install time is the last resort.

If Hearth's home screen closes it is restarted. After three closes in a minute
Hearth uses Steam's Big Picture instead until the next sign-in. If Steam
closes three times within a minute, Hearth gives up and switches to the desktop.

## Uninstalling and upgrading from ConsoleMode

Hearth was called ConsoleMode before 1.0.0. Run the Hearth installer over an
existing ConsoleMode install and it stops the old program, moves your settings,
art and sign-ins across, swaps the old `Userinit` entry for Hearth's in one
write, and removes the old program, scheduled tasks and Start menu group. If
that migration fails, the old install is left where it is and the installer
says so.

## Configuration

Machine defaults live in `%ProgramData%\Hearth\config.toml`; a file of the
same name in `%LOCALAPPDATA%\Hearth` overrides any key for one user. Changes
apply at the next sign-in.

| Key | Default | Meaning |
|---|---|---|
| `start_in` | `gamemode` | `gamemode` or `desktop` |
| `hotkey` | `Ctrl+Shift+F12` | Toggles Game Mode and the desktop |
| `[hdr] ensure_on` | `true` | Turn HDR on at sign-in (never turns it off) |
| `[watchdog]` | on, 3 in 60 s | Restart Steam if it closes; how many times |
| `[steam] on_exit` | `reopen` | `reopen`: one Exit Big Picture brings it back, two within 15 s go to the desktop; `desktop`: straight there |
| `[cover]` | on, 15 s / 60 s | Splash timeouts (normal and first start after sign-in) |
| `[home] enabled` | `true` | `false` uses Steam's Big Picture instead of Hearth's home screen |

Most interface choices are in the Settings menu and are stored in
`%LOCALAPPDATA%\Hearth\home.ini`. A few keys are only set by editing it:

- `guide_local_url=http://that-pc:11434/v1` points the local AI guide at a
  server on another PC.
- `pointer_off=app.exe;other.exe` and `pointer_on=app.exe` change which apps get
  the controller-as-mouse pointer. The Xbox app and Game Bar are off by default.
- `dl_pause_playing`, `dl_window` and `dl_limit` are the Downloads rules, also
  shown on the Downloads page.

## Troubleshooting

- **Logs.** `%LOCALAPPDATA%\Hearth\hearth.log` (session manager; the tray menu
  has *Open log folder*) and `home.log` (home screen) in the same folder.
  Install and uninstall logs are `%ProgramData%\Hearth\setup.log` and
  `uninstall.log`; the network helper writes `network.log` there.
- **Switching or "Exit Big Picture" detection stops working after a Steam
  update.** Open Big Picture and run `hearth.exe --probe`. It lists Steam's
  windows in the log; put the right title or class under `[steam]` in the config.
- **A game window opens behind the home screen.** Hearth brings it forward.
  If it keeps happening, check `home.log` for lines starting `launch:`.
- **The controller moves the mouse over a game.** It should not: full-screen
  windows Hearth did not start are left alone. If an app takes the controller
  itself, add it to `pointer_off`.
- **Keys and clicks from the controller do nothing over one window.** Windows
  ignores synthetic input over windows running as administrator.
- **Switching to the desktop does nothing.** Never start Hearth from an elevated
  window or installer; Windows drops the virtual-desktop keys it sends there.

## Known limitations

- Hearth is built on and tested against one AMD PC. Xbox app, EA app and
  Battle.net games are listed but have not been tried on a PC that had them.
  Wi-Fi and Bluetooth changes, pairing and Spatial sound Off are also lightly tested.
- The AMD performance page needs an AMD GPU with a current driver. The
  Ryzen Master processor page needs AMD's Ryzen Master SDK and an
  administrator task.
- EA, Battle.net and Xbox do not keep a readable list of owned games, so
  only installed games from those show up.
- Steam stays running hidden behind Hearth; replacing it is not a goal.
- Several newer features have had less use than the rest: the Downloads
  night window, achievement popups, the cloud-save warning, Sleep when idle,
  Remote play, collections and smart lists, Captures, and the sound packs. Please
  report anything that misbehaves.
- The battery reading for wireless controllers was only tried on a dongle
  that reports itself as wired.
- Switching desktops uses Windows' own keyboard shortcut, because Windows has
  no public way to do it.
- The firmware logo at power-on and the Windows boot animation cannot be hidden.

## Building from source

You need Rust (stable, MSVC toolchain) and, for the installer,
[Inno Setup 6](https://jrsoftware.org/isinfo.php).

```powershell
cargo test --release --workspace
cargo build --release --workspace
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\hearth.iss
```

This builds `hearth.exe` (the session manager, in `src/`) and
`hearth-home.exe` (the home screen, in `home/`, built with eframe and egui).
The installer is written to `dist\Hearth-Setup-<version>.exe`;
`installer\Make-Portable.ps1` makes the portable zip from the same build.
`SPEC.md` and `SPEC-v2.md` are the early design notes.

## More

The [manual](docs/MANUAL.md) covers every page and setting. Issues and
suggestions are welcome on GitHub.

## Licence

See [LICENSE](LICENSE).
