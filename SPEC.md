# Hearth v1 — Build Spec

A tiny Rust session manager that makes a Windows 11 PC boot into Steam's Deck UI
(Big Picture / `-gamepadui`) like SteamOS Game Mode, with instant switching to the
desktop and back. Packaged as an Inno Setup EXE installer with a clean uninstaller.

Target machine: Windows 11, AMD Radeon RX 9070 XT, HDR display, HDR always on.

---

## 1. Goals and priorities

In this order:

1. **Stability.** Never leave the user stranded (no hidden taskbar with no UI, no
   boot loop). Every change is reversible.
2. **Minimal resources.** Target < 5 MB working set and 0% CPU when idle.
   No polling loops: event-driven only (message loop, WinEvent hooks, process waits).
3. **Instant switching.** Game Mode ⇄ Desktop in well under a second, both ways.
4. **SteamOS-like feel.** Boots straight into Steam's Deck UI, controller-first.

### Non-goals for v1

- Custom UI (that's v2). The UI is Steam's own `-gamepadui`.
- Replacing the Windows shell. **Explorer stays the shell**, kept running and hidden
  in Game Mode, so switching is just show/hide.
- Adrenalin per-game tuning (manual; not reliably scriptable).
- Bundling Steam or AMD drivers (not redistributable).

---

## 2. Architecture

```
hearth.exe            Rust, windows subsystem (no console window)
├─ session (default)        runs at every login, single instance
├─ --apply-settings         machine-wide settings, run elevated by installer
├─ --revert-settings        undo machine-wide settings, run elevated by uninstaller
├─ --desktop / --gamemode   tell the running instance to switch (for shortcuts)
└─ --restore                emergency: show taskbar, stop managing, exit
```

- Crates: `windows` (windows-rs) for Win32, `serde` + `toml` for config. Keep the
  dependency list short. No async runtime; a single Win32 message loop thread is enough.
- Single instance: named mutex `Global\Hearth.Session.<SessionId>`. A second
  launch with a flag forwards the command to the running instance (e.g. via a
  registered window message / `WM_COPYDATA` to a hidden message-only window) and exits.
- Release profile: `opt-level = "z"` or `"s"`, `lto = true`, `codegen-units = 1`,
  `panic = "abort"` **only if** the restore-on-panic requirement (§6) is still met;
  otherwise keep unwinding and use a panic hook.

---

## 3. States and transitions

Two states: **GameMode** and **Desktop**.

### Startup (at login)

1. Load config (§7). Apply per-user settings if not yet applied for this user (§8.2).
2. If `hdr.ensure_on = true`, check HDR state and enable it if off (§5).
3. If `start_in = "gamemode"` → enter GameMode. Otherwise Desktop.

### Enter GameMode

1. Hide the taskbar (`Shell_TrayWnd` and every `Shell_SecondaryTrayWnd`).
2. Ensure Steam is running in the Deck UI:
   - Steam path from `HKCU\Software\Valve\Steam\SteamExe`.
   - If Steam is not running: start `steam.exe -gamepadui`.
   - If Steam is running: open `steam://open/bigpicture`.
3. When the Big Picture window exists, restore it if minimized and bring it to the
   foreground (use the `AllowSetForegroundWindow` / `AttachThreadInput` technique so
   Windows' focus-stealing rules don't block it).
4. Hide the tray icon (§4.3).

### Enter Desktop

1. Minimize the Big Picture window (do **not** close Steam: that keeps return instant).
2. Show the taskbar.
3. Show the tray icon.
4. Running games are left alone.

### Detecting Steam's own exit from Big Picture

If the user picks "Exit Big Picture" or "Switch to Desktop" inside Steam, the
manager must notice and enter Desktop (show the taskbar). Use `SetWinEventHook`
(`EVENT_OBJECT_DESTROY`, `EVENT_OBJECT_HIDE`, `EVENT_SYSTEM_MINIMIZESTART`) filtered to
the Big Picture window. **No timers or polling.**

Identify the Big Picture window by process (`steamwebhelper.exe` / `steam.exe`) plus
window title/class. **Verify the actual class/title on the target machine at build
time**; don't hard-code a guess without checking (current Steam builds have used an
SDL window titled "Steam Big Picture Mode").

---

## 4. Switching inputs

### 4.1 Keyboard

Global hotkey via `RegisterHotKey` (default `Ctrl+Shift+F12`, configurable). Toggles
GameMode ⇄ Desktop.

### 4.2 Controller: zero-cost approach (default)

Do **not** poll XInput. Steam Input owns the controller anyway. Instead, the user (or
setup notes) binds a **Steam Guide Button Chord** to send the keyboard hotkey above.
That costs nothing in the manager. Document the steps in the README.

### 4.3 Tray icon (Desktop only)

Menu: **Return to Game Mode** · **Start in: Game Mode / Desktop** (toggle) ·
**Open log folder** · **Exit Hearth** (shows the taskbar first).

### 4.4 Shortcuts

The installer creates Start-menu shortcuts that run `hearth.exe --gamemode` and
`hearth.exe --desktop`. The `--desktop` shortcut can also be added to Steam as a
non-Steam game named "Switch to Desktop".

---

## 5. HDR

- HDR stays on at all times (user preference). The manager only **ensures** it's on.
- Read state with `DisplayConfigGetDeviceInfo`
  (`DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO`); enable with
  `DisplayConfigSetDeviceInfo` (`DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE`).
- Only touch displays that report HDR as supported. Never turn HDR **off**.
- Controlled by `hdr.ensure_on` in config (default `true`).

---

## 6. Stability requirements (must-haves)

- **The taskbar is always restored** when the manager exits for any reason: normal
  exit, `--restore`, panic (panic hook), and `WM_ENDSESSION`. If the process is
  killed hard, the next launch or `--restore` must recover.
- **Steam watchdog:** while in GameMode, wait on the Steam process handle
  (`RegisterWaitForSingleObject` or `MsgWaitForMultipleObjects`, which is event-driven).
  If Steam exits unexpectedly: wait 2 s, restart it in the Deck UI. If it dies
  **3 times within 60 s**, give up: enter Desktop, show the taskbar, show a tray
  notification. No boot loop.
- If Steam isn't installed: start in Desktop with a tray notification, don't crash.
- **Explorer restarts** (e.g. `explorer.exe` crashes): listen for the
  `TaskbarCreated` registered message and re-apply the hidden/shown taskbar state.
- Ctrl+Alt+Del → Task Manager must always work as a manual escape.
- Taskbar hiding on Windows 11 can be undone by Explorer. If `ShowWindow(SW_HIDE)`
  doesn't hold, fall back to AppBar auto-hide (`SHAppBarMessage`, `ABM_SETSTATE`) and
  restore the previous auto-hide state on exit.

---

## 7. Config

`%ProgramData%\Hearth\config.toml` (machine defaults), optionally overridden by
`%LOCALAPPDATA%\Hearth\config.toml` (per user).

```toml
start_in = "gamemode"          # "gamemode" | "desktop"
hotkey = "Ctrl+Shift+F12"

[hdr]
ensure_on = true

[watchdog]
enabled = true
max_restarts = 3
window_seconds = 60
```

Log: `%LOCALAPPDATA%\Hearth\hearth.log`, capped at ~1 MB, one rollover file.

---

## 8. Settings applied

Before changing any value, save its previous value (or "absent") to
`%ProgramData%\Hearth\backup.json` (machine) or
`%LOCALAPPDATA%\Hearth\backup.json` (user). Revert restores exactly those values.

### 8.1 Machine-wide (`--apply-settings`, elevated, run by the installer)

| Setting | Change |
|---|---|
| Hardware-accelerated GPU scheduling | `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers` `HwSchMode` = DWORD `2` (needs reboot) |
| Power plan | Switch to High performance via `powercfg`; save the previous active plan GUID |
| Autostart | `HKLM\Software\Microsoft\Windows\CurrentVersion\Run` `Hearth` = `"<install dir>\hearth.exe"` |

### 8.2 Per-user (applied by the session on first run for each user, no admin)

| Setting | Change |
|---|---|
| Optimizations for windowed games | `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` `DirectXUserGlobalSettings`: ensure `SwapEffectUpgradeEnable=1;` is present. **Edit the string, don't overwrite it**: keep other keys like `AutoHDREnable`. |
| Game Mode | `HKCU\Software\Microsoft\GameBar` `AutoGameModeEnabled` = DWORD `1` |

### 8.3 Deliberately not automated

- **Startup app trimming:** too personal; list it in the README as a manual step.
- **Auto-login:** optional, and **never** write a plaintext password to the registry.
  If offered, point the user to Sysinternals Autologon, which stores it as an LSA secret.
- **Adrenalin settings** (FSR 4, Anti-Lag 2, frame cap, FreeSync, 10-bit): manual.

---

## 9. Installer (Inno Setup, `installer/hearth.iss`)

- Installs `hearth.exe`, `README.md` and a default `config.toml` to
  `{autopf}\Hearth` and `{commonappdata}\Hearth`.
- Requires admin. Windows 11 x64 only.
- Before installing: create a System Restore point
  (`powershell -NoProfile -Command "Checkpoint-Computer -Description 'Before Hearth' -RestorePointType MODIFY_SETTINGS"`);
  don't fail the install if restore points are disabled, just warn.
- Prerequisite check: Steam present (`HKCU\Software\Valve\Steam\SteamExe` or
  `HKLM\SOFTWARE\WOW6432Node\Valve\Steam\InstallPath`). If missing, offer to open
  the official Steam download page.
- Wizard option: **Start in Game Mode at login** (default on).
- Post-install: run `hearth.exe --apply-settings`, then recommend a reboot (HAGS).
### Uninstall

Listed in Settings → Apps like any program. Order matters:

1. **Stop the session** in every logged-in user session: signal the running instance
   to exit cleanly (it shows the taskbar on the way out). If it doesn't exit within
   5 s, terminate it and run `hearth.exe --restore` for the current user.
2. **Revert machine settings** with `hearth.exe --revert-settings` (elevated):
   HAGS, power plan and Run key go back to the values in
   `%ProgramData%\Hearth\backup.json`.
3. **Revert per-user settings for every user**, not just the one uninstalling:
   - Current user: revert directly from their `backup.json`.
   - Other users who are logged off: load their hive (`RegLoadKey` on
     `NTUSER.DAT` under `HKEY_USERS\HearthTmp`), revert from their
     `backup.json`, unload it.
   - Other users who are logged in: their hive is already under
     `HKEY_USERS\<SID>`; revert there.
4. **Taskbar auto-hide:** if the AppBar fallback changed auto-hide, restore the saved
   state.
5. **Remove** the program files, shortcuts and Start-menu entries. Remove the config,
   backups and logs only if the user ticks "Remove all settings and logs"
   (default off, so a reinstall picks up where it left off).
6. **Tell the user** a reboot is needed for HAGS to revert.

### If backup.json is missing or corrupt

Don't guess. Revert to Windows defaults instead (HAGS: leave as is and log it;
power plan: Balanced; remove only the `SwapEffectUpgradeEnable=1;` entry the program
added; leave `AutoGameModeEnabled` on, since that's the Windows default) and list
exactly what was done in the uninstall log.

### Recovery if the uninstaller can't run

- `hearth.exe --restore` works on its own, with no installer needed.
- Ship `Uninstall-Hearth.ps1` alongside the EXE that does steps 1–5 without the
  Inno uninstaller, for use from Safe Mode or if the uninstaller is broken.
- The System Restore point from install time is the last resort.

---

## 10. Acceptance checklist

- [ ] Clean boot → lands in the Deck UI with no taskbar visible.
- [ ] Hotkey and Steam chord switch Desktop ⇄ GameMode in < 500 ms each way.
- [ ] "Exit Big Picture" inside Steam → taskbar comes back automatically.
- [ ] Kill `steam.exe` in GameMode → restarts in Deck UI; kill it 3× fast → falls
      back to Desktop with a notification.
- [ ] Kill `explorer.exe` and restart it → taskbar state is correct afterwards.
- [ ] Kill `hearth.exe` → `hearth.exe --restore` brings the taskbar back.
- [ ] HDR off before login → on after login. HDR never gets turned off.
- [ ] Idle in Desktop and GameMode: ~0% CPU, < 5 MB working set (check in Task Manager
      / Process Explorer).
- [ ] Uninstall → every value in `backup.json` restored, no Run key, taskbar normal.
- [ ] Uninstall while a second user is logged off → their per-user settings reverted.
- [ ] Delete `backup.json`, then uninstall → falls back to Windows defaults, logs it.
- [ ] `Uninstall-Hearth.ps1` from Safe Mode → system back to normal.
- [ ] Second user account on the PC → works independently, per-user settings applied.

---

## 11. Out of scope here, done separately on the PC

- Win7-style search: disable web results in Start, set indexer to Enhanced.
- Adrenalin tuning and the HDR Calibration app.
- v2: a custom Rust UI (home, library, quick access) to replace parts of the Deck UI.
