# Hearth manual

Reference for every page and setting. The [README](../README.md) covers what
Hearth is, install, recovery and building. Menu names are written as
Menu › Page; "A", "B", "X", "Y", "LB", "RB", "LT", "RT", "Menu" and "View" are
controller buttons (keyboard and mouse equivalents are in the first table).

Contents: [Home screen](#home-screen) · [Game card](#game-card) · [Find games](#find-games-and-lists) ·
[In-game overlay](#in-game-overlay) · [Sections](#sections-media-apps-store) · [Files](#files) ·
[Quick settings](#quick-settings) · [Launchers](#launchers-and-installing) · [Friends](#friends) ·
[AI guide](#ai-guide) · [Performance](#performance) · [Settings](#settings) ·
[Downloads, Notifications, Play time](#downloads-notifications-and-play-time) ·
[Power and Remote play](#power-and-remote-play) · [Captures](#captures) ·
[Pointer and keyboard](#controller-as-a-pointer-and-the-on-screen-keyboard) ·
[Switching](#switching-between-game-mode-and-the-desktop) · [Start-up](#start-up) ·
[Config](#config) · [Installer changes](#what-the-installer-changes) · [Manual steps](#manual-steps) ·
[Portable](#portable-version) · [ConsoleMode](#upgrading-from-consolemode) · [Uninstall](#uninstall)

## Home screen

Game Mode opens Hearth's own home screen rather than Big Picture. Games from
every launcher it can read sit in rows of large covers: **Recent games** (latest
played first), **Favourites** (once you have any), **All games**, a row per
launcher (including games you own but have not installed), and **Your games**.
The selected game's art fills the screen, with its logo at top left and a line
under it: last played or download progress, launcher, favourite. The next row's
name shows below the covers.

While a game runs, a **Resume** card sits beside the logo. It shows a live
picture of the game (Windows' own live preview, so it costs next to nothing,
and only while the home screen is in front), the game's name and how long it
has been running. Selecting the game or clicking the card goes back into it. The
live picture can be turned off in Settings › Interface.

Behind a game the home screen rests: it drops its artwork, trims its memory
and pauses its Wi-Fi, Bluetooth and Steam download checks until you come back.
Steam keeps running hidden. Its small "Launching" window is hidden when Hearth
starts a Steam game, and shown again if it is still open after 20 seconds, as
when Steam asks something.

### Controls

| Input | Does |
|---|---|
| D-pad / left stick | Left and right along a row, up and down between rows. The game last selected in each row is remembered. |
| **A** | Open the game's card; A again on **Play** starts it |
| **X** | Add the game to Favourites or take it off (a star marks favourites) |
| **Y** on the game rows | Find games (below). Elsewhere Y is Menu. |
| **Menu** (or **Y** away from the game rows) | Main menu: Switch to desktop, Web browser, Files, Apps, Open now, Friends, Refresh library, Downloads, Notifications, Play time, Performance, Settings, Remote play, Power |
| **Menu** on a game's card | Its Options: Uninstall, Hide game, Collections, Screenshots and others |
| **View** (or click the status control) | Quick settings |
| **LB / RB** (keyboard Q / E or Page Up / Down) | Switch section: Games, Apps, Media, Store |
| **LT / RT** (keyboard Z / C) | In Games, the previous or next row (wrapping round); in Apps, its categories |
| **Up** from the first row | The status control by the clock: network, Bluetooth, volume and (on PCs with a battery) battery in one button, shown on every page. A opens Quick settings; Down or B goes back. |
| **B** | Back one level; close the menu |
| **Xbox button** | Home. From any app or the desktop it brings the home screen back; on the home screen it closes menus and jumps to the first game of Recent games. In a game, a press opens the in-game overlay, and holding it for 1 second returns to the home screen while the game keeps running (the game is first in its row with a "Playing" badge). |
| Hold **View + Menu** for 1 s | Back to the home screen from any app in front (browser, a launcher, the Xbox app) and during games; the game keeps running |
| D-pad left / right in menus | Change the selected value |
| Mouse | Hovering selects, a click opens or chooses, right click is Back, the wheel scrolls |
| Keyboard | Arrows move; **Enter** / **Space** choose; **Esc** / **Backspace** back; **Tab** menu; **F2** Quick settings; **Q / E** sections; **Z / C** tabs; **X** favourite; **Y** find games. In a game, **Ctrl+Shift+Tab** opens the overlay (claimed only while a game is in front). |

Every connected controller is read, so Steam Input's virtual pad does not hide
the Xbox button. Turn off Steam's own Xbox-button overlay in Steam's controller
settings so the two do not compete.

### Window shape

The layout follows the size of the window or stream. On a nearly square or tall
screen, such as a phone streaming through Moonlight, everything is drawn
smaller, the LB / RB glyphs go, the sections move to the left, and button hints
shorten. Apps categories are not shown as tabs there (LT / RT still switch them).

### Your games

**Your games** holds anything that is not in a launcher's library. That means the
non-Steam games you added to Steam (read from Steam's own list; they start
through Steam, so its controller settings and overlay apply, and they keep
Steam's art and last-played time), and any program you add with **Add to Your
games**, found in a file's Options in Files (an .exe) or an app's Options in
Apps. A game without art borrows it from a game of the same name in your library
or shows its program's icon. Games you added have **Rename** and **Remove from
Your games** in their Options. The list is kept in `own-games.txt` beside
`home.ini`; programs on a drive that is not plugged in are left out until it is.

## Game card

A on a game opens its card: art and logo, where it comes from, **Play** (or
**Install** / **Resume**), play time, last played, and achievements in two
columns, unlocked first with their dates, then locked, each with its rarity
(Common, Uncommon, Rare, Ultra rare, and the share of players who have it).
Hidden achievements stay hidden until unlocked. The D-pad moves into the list,
X favourites, B closes. Steam games also show **Cloud saves: Synced** or **N
waiting**.

Achievements and play time come from files on the PC, with no sign-in: Steam's
achievement cache (`appcache\stats`, filled once a game has run on this PC) and
`localconfig.vdf`, and GOG Galaxy's database. Other launchers' achievements are
not shown. Icons are downloaded the first time a card opens and kept in
`%LOCALAPPDATA%\Hearth\art\ach`. Rarity uses Steam's public global percentages
(fetched at most once a day per game, no account) and GOG Galaxy's own figures.
Covers are Steam's cached library covers or, for GOG, downloaded once. A game
without a cover shows its wide art and name.

**Cloud saves.** The card reads `userdata\<account>\<app>\remotecache.vdf` to
count files changed on this PC that Steam has not yet sent. If Steam wrote its
cloud log in the last 15 seconds, choosing Sleep, Hibernate, Restart, Shut down or
Close game shows a warning first; choosing it again within 20 seconds goes ahead.
Steam gives no exact "sync in progress" signal, so this is a best guess. GOG
cloud saves are not shown.

## Find games and lists

**Y** on the game rows opens Find games:

- **Search.** Results show as you type, best matches first, and first letters
  work ("cs2" finds Counter-Strike 2). Search results replace the rows; **B**
  clears the search.
- **All games shows:** Installed, Everything you own, or Not installed. A on a
  not-installed game installs it.
- **Sort by:** Recently played, Name, Store, Most played, Longest unplayed or
  Size on disk (installed games first).
- **Lists.** Smart lists that fill themselves: **Unplayed**, **Played this
  month**, **Under 20 GB** and **Controller support**. Sizes, controller support
  and Steam's play time are found in the background from local files. Choosing
  one shows it as a row until you move on. Your own **collections** (**New
  collection**) get a row after Favourites once they have games in them; a
  game's Options has **Collections** to add or remove it, and **Screenshots**
  to open its `Pictures\Hearth` folder. Collections are kept in
  `collections.txt`, and install sizes are cached in `sizes.txt`, in
  `%LOCALAPPDATA%\Hearth`.
- **Surprise me** picks a random installed game, leaning toward ones never
  played or not played for a while.
- **Ask the guide to pick** (when an AI guide is set up) sends the guide each
  installed game's title, store, play time, last played and number of
  achievements unlocked, never a screenshot or achievement names, and asks it
  not to spoil anything. The pick shows as a banner at the bottom: A opens its
  card, B dismisses it. Without an answer you get a random pick.

## In-game overlay

The Xbox button, or Ctrl+Shift+Tab, in a game opens a panel that slides in from
the left over the game. B goes back to the game. An icon rail (LB / RB) has ten
sections:

- **Game:** the game's art, this session's play time, live FPS, GPU load,
  temperature, power and VRAM, Resume, **Screenshot**, **Close game**, Home
  screen, Switch to desktop, and the latest achievements.
- **Open now**, **Friends**, **Music** (see Quick settings), **Achievements**
  (all of them), **Guide**, **Performance**, **Display**, **Audio** and
  **Quick settings**.

The overlay's window is made when a game starts and waits hidden off screen.

**Screenshots.** **Screenshot** in the overlay, or **View + RB** during a game
(no overlay, so the game does not pause), saves the game's window at full
resolution as a PNG in `%USERPROFILE%\Pictures\Hearth\<game>\` (HDR is converted
to an ordinary picture) and shows a short note. Find them in Files under
**Screenshots**.

**Open now** (also in the main menu) lists the running game and every open app
window. Choose one to **Switch to** it or **Close** it, after a confirmation. An
app closes as its own close button would (it may ask to save); a game is asked to
close and ended if it is still open 10 seconds later. In Media and Apps, an open
app has a green **Open** badge: A switches to its window instead of starting it
again.

### Per-game settings

In the overlay, **Performance** has three tabs along the top (Left / Right): the
running game, **All games** (your usual settings) and **Stats overlay**. It
starts on the game each time the overlay opens.

On the game's tab, the game gets settings of its own in place of your usual ones:

- Windows power mode.
- The **screen**: resolution, refresh rate and HDR, so a game can run at 120 Hz
  while everything else stays at 60.
- **Sound**: the audio output (the TV or a headset, for example) and its volume.
- AMD graphics settings: frame rate limit, Radeon Chill and its FPS range,
  Anti-Lag, vertical sync, FSR upscaling and frame generation, Fluid Motion
  Frames, Super Resolution, Boost, Image Sharpening.
- The GPU's **power limit** and **max clock**.
- With AMD's Ryzen Master SDK, the processor's Curve Optimizer and power limit.

Every row starts at **Usual** (Left past the lowest value goes back to it), and
an overridden row is marked **OVERRIDE**. Changes apply at once. Next time,
Hearth applies them just before it starts the game, because the driver reads
most graphics settings as a game starts, or when it sees the game running if it
was started some other way. Your usual settings come back when the game ends.
What they replaced is first written to `game-settings-restore.txt`, so they
come back even if Hearth was closed in between. While a game's overrides are
on, the setting it overrides is marked **GAME OVERRIDE** on the All games tab
and cannot be changed there. Overrides are stored in `game-settings.txt`
beside `home.ini`.

The screen mode is switched for this sign-in only and never saved. A mode the
screen does not list is never tried, and a refresh rate the resolution lacks
becomes the nearest one it has. A game that is already running keeps its screen
mode when you edit its overrides; the change is used at its next start. An
audio device that is not plugged in is skipped. If the game never starts,
everything goes back at once. **Put usual settings back now** (on the game's
overrides) and **Put usual game settings back** / **Back to the saved mode**
(Settings › Video) do it by hand; the last one also resets the screen to its
saved mode when nothing is noted, which is the way out of a wrong resolution.

## Sections: Media, Apps, Store

LB / RB, or a click along the top, switch between **Games**, **Apps**,
**Media** and **Store**.

**Media.** Stremio first (its app if installed, otherwise Stremio Web), then
Netflix, YouTube, Disney+, Prime Video, Twitch and Spotify (in the built-in
browser unless the service's own app is installed), your media apps (VLC, Plex,
Kodi, Media Player, Photos and so on) and your Videos, Music and Pictures
folders, which open in Files.

**Apps.** Every installed app, as the Start menu lists them (games in your
library stay in Games). Tabs, switched with LT / RT: Favourites, All, Browsers,
Communication, Gaming, Productivity, Creative, Tools and Other, sorted by name.
**X** pins an app to Favourites. **Menu** opens its Options: Open, Favourite,
**Move to category** (Media moves it into the Media section), **Add to Your
games**, and the main menu. Choices are kept in `home.ini`.

**Store.** **Steam**, **GOG** (shown whether or not Galaxy is installed) and
**Microsoft Store** open Hearth's own store pages. The stores of other
launchers you have installed (Epic Games Store, Xbox, Ubisoft Connect, EA app,
Battle.net, Amazon Games, itch) open in their own apps, maximized with the
controller as a pointer. What you buy appears in Games once its launcher has it.

Hearth's own stores show shelves of games from each shop's public data, with
prices in your Windows region's currency and the selected game large above them.

- Steam: Specials, Top sellers, New releases, Coming soon, Free to play.
- GOG: Specials, Bestsellers, New releases, Coming soon.
- Microsoft Store: Popular on Game Pass, Recently added, Coming to Game Pass,
  Leaving soon.

Steam and GOG shelves end in **See all**, and a **Browse by genre** shelf follows.
**Browse** shows every game in the shop as a grid that loads as you scroll.
Chips along the top (Up from the grid) set **Sort** (Popular, Top sellers, New
and trending, Newest, Coming soon, price, name; GOG also Top rated and Biggest
discount), **Genre**, **Show** (Everything, Free, Under £10, On sale; Steam also
Full controller support) and **Search**. LB / RB jump three rows. Games you own
have an **Owned** badge. X searches. A opens a game's page: art, price, release
date, rating and reviews, about, screenshots (A on one shows it full screen) and,
further down, the full description, system requirements and languages.

**Buy on Steam** opens the game in the Steam client to pay there, **Buy on GOG**
opens its gog.com page in the built-in browser, and **Buy in the Store** opens
the Microsoft Store app. A game you own shows **Play** or **Install** and opens
its card. Only games are listed (no hardware, demos or soundtracks) and
adult-only titles are left out. No account is needed to browse.

## Files

Menu › Files. Your folders (Home, Desktop, Documents, Downloads, Pictures,
Music, Videos) and drives are on the left; the folder is on the right.

- The D-pad moves. **A** opens a folder, or a file in its usual app. **B** goes
  up a folder, then to the places list, then closes Files. **Left** goes to the
  places. **LB / RB** page up and down.
- **Pictures** (JPG, PNG, GIF, BMP, WebP, TIFF, ICO) open full screen: Left /
  Right or LB / RB for the folder's other pictures, A shows or hides details,
  Y / Menu opens it in its usual app to edit, B returns to Files.
- **Videos, music, PDFs and text files** (MP4, WebM, MOV, MP3, M4A, WAV, FLAC,
  OGG, PDF, TXT and others) open in the built-in page view with the pointer
  controls; B closes it. Anything else, and video formats the page view cannot
  play, opens in its usual app.
- **Y / Menu** is Options: Open, **Add to Your games** (on an .exe), Rename,
  Copy, Move, Paste here, New folder, Move to Recycle Bin (A twice), Show
  hidden files. Copy or Move an item, open another folder, then Paste here.
  Names are typed on the on-screen keyboard (RB when done). Nothing is
  overwritten: a clash gets "- Copy" added.

## Quick settings

View, or click the status control.

- **Network ›** shows Ethernet, or Wi-Fi with the network's name, or "not
  connected", and opens each adapter's details: status, link speed (Ethernet) or
  network, signal, band and channel, Wi-Fi standard, security and link rate
  (Wi-Fi), IP address, subnet mask, gateway, DNS servers, whether IP and DNS are
  automatic, DHCP server and lease, IPv6 address, MAC address and adapter. From
  there:
  - **IP settings:** address automatic (DHCP) or manual (address, subnet mask,
    gateway), and DNS automatic or manual (preferred, alternate), typed on the
    on-screen keyboard. Nothing changes until **Apply** (A twice). A manual
    address needs manual DNS servers.
  - **Saved Wi-Fi networks:** per network, **Connect automatically** on or off
    and **Forget this network** (A twice).
  - Changes that need administrator rights go through the network helper (see
    [What the installer changes](#what-the-installer-changes)), so no prompt
    appears. The helper is not part of the portable version.
- **Wi-Fi** on or off, and **Wi-Fi networks**: saved and open networks connect
  with A; a new secured one asks for its password on the on-screen keyboard (RB
  to connect). It is saved as a normal Windows Wi-Fi profile.
- **Bluetooth** on or off, and **Bluetooth devices**: paired devices with their
  state (A twice removes one), and **Pair a new device**, which searches for 30
  seconds; A pairs, and devices that show a code get it in a message.
- **Controller** rows, one per connected pad (numbered 1 to 4 when there are
  several): a wireless pad's battery (Full, Medium, Low, Critical) or Wired. The
  same shows by the clock as a controller icon with four bars, red when low, and
  a toast appears once when a pad becomes low or critical. It is checked every 20
  seconds, and behind a running game only while the in-game menu is open.
- **Music ›** shows what is playing in another app (Spotify, a browser, Media
  Player, anything Windows' own media controls show) with Play / Pause, Next and
  Previous. It is also in the in-game overlay.
- Volume and mute.

## Launchers and installing

A tab appears for each installed launcher (Steam, GOG Galaxy, Epic, Ubisoft
Connect, EA app, Battle.net, Xbox app). Tiles in the All tab carry a launcher
badge.

**What is listed.**

- Steam: from its library files. GOG: from the registry (DLC is skipped). Epic:
  from its install manifests. Ubisoft: from the registry.
- Xbox app games come from installed Store packages that carry a Microsoft game
  config, and start through Windows. EA and Battle.net games come from Windows'
  installed programs and start through their own exe, which hands over to the EA
  app or Battle.net. An empty tab says so, and A opens the launcher itself.
- **Games you own but have not installed** appear in their launcher's tab after
  the installed ones, dimmed with an Install badge (the All tab shows installed
  games only). A asks the launcher to install: Steam's install window, or the
  game's page in GOG Galaxy, opens with the controller as a pointer. Steam's list
  comes from the games Steam keeps library artwork for (betas and playtests left
  out); GOG's comes from Galaxy's library database, read-only. EA, Battle.net and
  Xbox do not keep a readable list of owned games, so there A on the empty tab
  opens the launcher to install from.
- A **Not installed** row under All games lists everything you own that is not
  installed (Steam and GOG).

**How games start.** GOG games start through Galaxy, so play time and cloud
saves work; without Galaxy, or for a game Hearth installed, the game's exe runs
directly. Epic and Ubisoft games start through their launchers' links. GOG
Galaxy and Epic can start hidden with Game Mode (on by default for a launcher
that has games), so a game starts without waiting for its launcher
(Settings › Launchers).

**When a game closes.** For a non-Steam game, when nothing has run from its
folder for 15 seconds, the home screen comes back unless another app is in
front. A game added to Steam counts as running from its program's folder, never
from a launcher's own folder (GOG Galaxy names its own folder as "Start in"), so
a launcher left open does not keep the game counted as running. Quitting a game,
or leaving Big Picture if Steam opens it, also brings the home screen back.

**Launch animation.** When a game starts, the animation lasts until the game's
own window has been in front for a moment. A launcher or Steam's "Launching"
window in front first does not end it. It stops after at most 90 seconds, and any
button ends it. If a game's window comes up behind the home screen, Hearth
brings it to the front.

### Installing Steam games

A on a Steam game you do not have asks Steam to install it. Steam must be running
anyway, for its DRM. If Steam does not start the download within two minutes,
Hearth says so, and **Menu on the card › Install with SteamCMD** is the fallback.
SteamCMD is Valve's own command-line client, run hidden. It is also used when
Steam is not running, and for every install if you set **Settings › Launchers ›
Steam installs with: SteamCMD**.

With SteamCMD the cover and card show exact progress, and A offers **Pause**,
**Resume install** and **Cancel install** (which deletes the folder it made). The
game goes into a Steam library folder, the one with the most free space unless
you pick one in **SteamCMD folder**. When it finishes, Hearth hands it to Steam
and restarts Steam, hidden, once no game is running, so Steam sees it. Steam
still runs the game and handles updates. The first time, **SteamCMD sign-in** (or
a SteamCMD install) downloads SteamCMD from Valve and opens its window: type your
Steam password and Steam Guard code there. SteamCMD keeps its own saved login in
`%LOCALAPPDATA%\Hearth\steamcmd`; Hearth never sees the password.

Steam installs and updates show their progress on the game's cover and card, and
in the All tab while they download. Steam does not record progress while it
downloads, so Hearth works it out from the rate Steam logs each minute. It is
close but not exact. Hearth says when the game is ready to play.

### GOG without Galaxy

Sign in under **Settings › Launchers › GOG account**. GOG's own sign-in page
opens in the built-in browser; you type your password there and Hearth never
sees it. After that, the GOG games you own are listed even without Galaxy, and A
on one that is not installed downloads it from GOG as Galaxy would: the newest
build, English, 64-bit, with the DLC you own. It goes to **GOG folder**
(`Games\GOG` on the drive with the most free space, or the drive you pick there).
The cover and card show progress, and A on it offers **Pause**, **Resume
install** and **Cancel install** (which deletes what it downloaded). A paused or
interrupted install carries on where it stopped, and every piece is checked
(MD5) as it arrives. Games that only GOG Galaxy can install (old generation-1
builds) say so. Redistributables such as Visual C++ and DirectX are not
installed; most PCs have them already. The sign-in is stored encrypted for your
Windows user in `%LOCALAPPDATA%\Hearth\gog-auth.bin`. GOG artwork comes from
GOG's public product API on first sight and is kept in
`%LOCALAPPDATA%\Hearth\art`.

### Uninstall and hide

**Uninstall** (Menu on a game's card, then confirm): Steam asks in its own
window; a GOG game that Hearth installed is deleted (only a folder holding that
game's GOG info file); for other launchers, the launcher opens so you can
uninstall there. **Hide game** takes a game out of every tab and deletes
nothing; **Settings › Launchers › Hidden games** lists them, and A shows one
again.

### Apps opened from the home screen

The browser, a launcher and the Xbox app open maximized. Close them, or hold View
+ Menu for a second, to come back. If closing a launcher leaves the bare desktop,
the home screen returns.

Steam's setting "Use the Big Picture Overlay when using a Steam Input enabled
controller from the desktop" (Steam › Settings › Controller, on by default) opens
Big Picture behind games. Hearth minimizes it when it comes forward by itself and
closes it when the game ends. Turning that Steam setting off avoids it.

## Friends

Menu › Friends, or the overlay. Your Steam friends are listed with unread
conversations first ("2 new"), then those playing ("Playing Warframe"), online,
away and offline.

**Sign in to Steam chat** once. Hearth shows Steam's QR code to scan with the
Steam mobile app (Steam Guard › Scan a QR code). Steam signs you in on its own
web chat page, which runs hidden behind the home screen and is never shown;
Hearth never sees your password. Once signed in, the chat starts with the home
screen. The sign-in is kept in `%LOCALAPPDATA%\Hearth\WebView`, like the
built-in browser's, and behind a game the chat is asked to use less memory.

Choose a friend to **Message** them, **Join game** (handed to the Steam client,
and only when Steam shares their game or lobby) or open their **Steam profile**.
Messages are drawn by Hearth in its own style, yours in the accent colour. A
writes a message on the controller keyboard, Up / Down scroll back through older
messages, B goes back. It works the same inside the overlay, and new messages
show up as a note on the home screen. A Steam Web API key is optional: if you
added one earlier it still adds lobby details for Join game (**Change key**,
**Remove key**).

## AI guide

An optional assistant for the game you are playing, in the overlay's **Guide**
section. Choose **I'm stuck here** (sends a screenshot), **What should I do
next?**, **Tips for this game** or **Ask a question…** (on the controller
keyboard). **Send a screenshot** adds one to the others. The reply appears as it
is written; Up / Down scroll, B stops it, and you can follow up. The chat is
forgotten when the game changes.

Set it up in **Settings › AI guide**. The provider and model have no defaults.

- **Anthropic, OpenAI or Google.** Pick a provider and model and paste your own
  developer API key (**Paste key** after copying it, or **Type key**). A
  claude.ai, ChatGPT or Gemini app subscription is not an API key, and the
  provider bills the key's use. The key is encrypted for your Windows account
  (`%LOCALAPPDATA%\Hearth\ai-<provider>.key`) and only its last four characters
  are shown. A question sends the provider the game's name and launcher, your
  latest unlocked achievements, the conversation and the screenshot if one is on
  (not saved on the PC). **Web search** and **Avoid spoilers** are on by
  default. Web search costs extra and is not available on Gemini's free tier.
- **Local** (free, nothing leaves the PC): a model running on this PC in
  [Ollama](https://ollama.com) or [LM Studio](https://lmstudio.ai). Install one
  yourself, download a model, and keep its server running (Ollama's runs in the
  background; in LM Studio turn on Developer › Start server). In Settings › AI
  guide pick **Local**, then **Server** (Ollama or LM Studio) and **Model**; the
  list is what the server has downloaded, and the row says so when the server
  is not running. There is no key and no web search. **Size: game / idle**
  suggests model sizes from the PC's video memory. A model in the GPU's memory
  competes with the game, so use a small one while playing or run it on the CPU,
  and expect small models to get game facts wrong. A screenshot needs a model
  that accepts pictures; otherwise turn **Send a screenshot** off. For a server
  on another PC, add `guide_local_url=http://that-pc:11434/v1` to
  `%LOCALAPPDATA%\Hearth\home.ini` (the server must listen on the network).
  Ollama examples: `ollama pull qwen3.5:4b` or `ollama pull gemma4:e2b` for use
  in a game; `ollama pull gemma4:12b` or `ollama pull qwen3:14b` when nothing else
  is running on a 16 GB graphics card.

## Performance

Menu › Performance. The GPU settings are AMD's own, through AMD's ADLX library,
and are the same values Adrenalin shows. Live GPU load, temperature and power
show under the title. Driver settings change when you choose **Apply changes**
(top of each page, greyed until something changed); leaving the page without
applying drops them. AMD's driver reads most of them, the frame rate limit
included, when a game starts, so restart a running game to use them. Rows that
depend on another (Chill min/max on Radeon Chill, Sharpness on Image
Sharpening) are greyed while that one is off, because the driver refuses them
then, and a change the driver refuses shows a message.

- **Windows power mode:** Best efficiency, Balanced or Best performance (the
  slider in Windows' Settings › Power mode).
- **Frame rate and image:** Frame rate limit (Frame Rate Target Control), Radeon
  Chill with min and max FPS, Anti-Lag, Image Sharpening and sharpness, Enhanced
  Sync, vertical sync.
- **Upscaling and frames:** FSR upscaling (driver-wide; the FSR 4 upgrade on RDNA
  4), FSR frame generation, AMD Fluid Motion Frames with its AFMF 2 options
  (quality, search, priority, fast motion), Radeon Super Resolution and sharpness,
  and Radeon Boost with its minimum resolution. ADLX offers only on / off and
  these options; FSR quality modes stay in Adrenalin. If the driver refuses to
  turn on Fluid Motion Frames (some drivers only offer it per game), the row shows
  "Not available" from then on.
- **GPU tuning:** power limit and max clock offset, and **Reset to AMD defaults**
  (two presses), which resets all of Adrenalin's tuning.
- **Processor (Ryzen Master):** the all-core Curve Optimizer offset and the power
  limit (PPT), changed with Apply changes. It needs AMD's Ryzen Master SDK.
  Hearth's "Hearth CPU" task runs the SDK's own tool with administrator rights,
  which the SDK requires, so it takes a second or two. Changes last until the PC
  restarts, when the BIOS settings come back. A Curve Optimizer set per core is
  left to Ryzen Master.
- **Stats overlay ›** a small panel over games (borderless and windowed;
  exclusive full screen hides it). It is hidden while the home screen is in front
  and over the desktop, File Explorer or the Windows desktop, unless a
  full-screen game is in front, apart from a preview while this page is open. It
  goes by what is really on screen, not by which window has focus, and follows
  the game to another virtual desktop.
  - **Show:** Off, FPS, Basic, Full or Custom. Turning any metric on or off makes
    it Custom.
  - **Metrics:** FPS, frame time, GPU usage, clock, temperature, hotspot, power
    and fan, VRAM (from AMD's monitoring), CPU usage and memory (from Windows),
    and the time. CPU temperature is not offered: only Ryzen Master can read it,
    and too slowly for a live overlay.
  - **Layout:** rows, one line, or rows with graphs of the last minute.
    **Position:** top or bottom, left, centre or right. **Size** (small, medium,
    large) and **Opacity**.
  - **Colours:** each reading has its own (11 to choose from; GPU green, CPU blue,
    VRAM purple, RAM pink at first), applied to its name, its number or both.

## Settings

Menu › Settings.

**Audio.** Volume (5% steps), mute, the output device (changes Windows' default
device for games, media and calls) and **Spatial** sound for that output: Off,
Windows Sonic, or Dolby Atmos and DTS when their apps are set up. Only formats
the output offers are listed, and the change is made in Windows' own setting.

**Video.** Resolution, refresh rate, scale and HDR for each screen that is on
(**Screen** picks which when more than one is). A new resolution or refresh rate
applies when you pick **Apply resolution**, then asks **Keep these settings?** and
goes back by itself after 15 seconds unless you choose **Keep changes**, so a mode
your TV cannot show never strands you. **Scale** (text size, as in Windows' Display
settings) and HDR change at once; Hearth's `[hdr] ensure_on` follows the main
display's HDR. **Make this the main display** moves the taskbar, the home screen
and games to that screen.

**Multiple displays** (when two or more screens are plugged in). **Project** is
Windows' Win+P choice (PC screen only, Duplicate, Extend, Second screen only).
**Apply projection** switches and asks **Keep these settings?** the same way, so a
screen that goes dark comes back by itself.

**HDR calibration** (also in the overlay). Sliders for darkest black, peak
brightness and full-screen brightness, applied live about half a second after you
stop moving them. Hearth writes its own HDR display profile (the same kind
Windows HDR Calibration makes) and makes it your HDR default; "Windows now" under
the title shows what Windows reports. These values tell HDR games and Auto HDR
what the display can do, so the desktop looks the same, and some games only read
them at start-up. **Reset to Windows' default** removes Hearth's profile. A
game's own HDR settings (peak brightness, paper white) take priority.

**Interface.**

- **UI scale** 80 to 200%, for a TV across the room.
- **Accent colour:** "From the game" (the default: highlights, glows and the
  background take the colour of the selected game's cover, or the running game's
  in the overlay) or a fixed Ember, Ice, Mint, Violet, Rose or Gold.
- **Button prompts:** Automatic shows the buttons of whatever you used last
  (Xbox buttons, PlayStation symbols when a DualSense or DualShock is connected,
  or keyboard keys after a key press or mouse move), or fix one.
- **Navigation sounds** and **Achievement popups** on or off. **High contrast**
  (lighter grey text) and **Reduce motion** (no sliding or fading) on or off.
- **Launch animation:** Zoom (the cover grows into its art, then its logo), Sweep
  (a band of the accent colour uncovers the art), Fade (quietly to dark, then the
  logo) or Off. Changing it plays a preview.
- **Splash screen** while Game Mode starts: Ring (default; an arc turning under
  the name), Sweep (a light band across the name over a filling line), Glow (a
  slowly breathing colour pool), Controller (an outline that draws itself) or Dots
  (three pulsing dots). Changing it shows a 3-second preview.
- **Live picture of the game** on the Resume card, on or off.
- **Web browser:** the built-in one (default), Windows' default browser or any
  installed browser. An external browser opens full screen as its own program
  (F11 is pressed for it if needed), and closing it brings the home screen back.
- **Desktop switching:** Minimize or Slide (see Switching).

All of these are saved in `%LOCALAPPDATA%\Hearth\home.ini`.

**Achievement popups.** While a Steam game runs, Hearth watches its local
progress file and shows "Achievement unlocked: name" over the game, or as a toast.
Steam games only, and nothing is downloaded.

**Sound pack.** Put `move.wav`, `select.wav` and `back.wav` (any of them; plain
WAV under 2 MB) in `%LOCALAPPDATA%\Hearth\sounds` to replace the navigation tones.

**Launchers.** GOG account, GOG folder, SteamCMD options and folder, Steam installs
with, which launchers start hidden with Game Mode, and Hidden games (see
Launchers and installing).

## Downloads, Notifications and Play time

**Downloads** (Menu › Downloads). One list of what Hearth installs (GOG and
SteamCMD, with progress and speed; A opens Pause / Resume / Cancel) and what
Steam's own client is downloading, which is shown only because Steam cannot be
paced from outside. Rules for Hearth's own downloads:

- **Hold while I play:** GOG is held between pieces, SteamCMD is frozen, and
  nothing new starts while a game runs.
- **Only download between:** Any time, 11 pm to 7 am, midnight to 8 am, 1 to 7
  am, or 2 to 6 am. Outside the window downloads wait and carry on by themselves.
- **Speed limit:** No limit to 50 MB/s. This applies to GOG only, by spacing the
  pieces out; SteamCMD has no limit option.
- **Pause all / Resume all.**

When an install finishes while a game is running, a short notice shows over the
game for six seconds instead of a toast. The rules are saved in `home.ini`
(`dl_pause_playing`, `dl_window`, `dl_limit`).

**Notifications** (Menu › Notifications). Everything Hearth showed as a toast or
over a game this session, newest first with its age ("5 min ago"). The line under
the title shows the selected one in full. **Clear the list** empties it; the list
is kept in memory only, up to 40 entries.

**Play time** (Menu › Play time). Time played this week and this month, games
played, most played this month, the latest sessions and the most played overall.
Hearth keeps its own play log in `%LOCALAPPDATA%\Hearth\playlog.txt` (start,
length, game), recording sessions of a minute or more for games that were started
or seen running while the home screen was running. The overall list uses Steam's
own total where that is higher.

## Power and Remote play

**Power** (Menu › Power): Sleep, Hibernate, Restart, Shut down. Hibernate,
Restart and Shut down need a second press of A, half a second or more after the
first. Hibernate says "Turned off in Windows" until you run `powercfg /hibernate
on` as administrator. All four wait once if Steam seems to be syncing cloud saves.

- **Sleep when idle** (Never, or 15 minutes to 3 hours; default Never): sleeps the
  PC when no keyboard, mouse or controller input has come in for that long. A
  notice (over a game, otherwise a toast) warns 30 seconds before. It never sleeps
  while a game is running, and a Sunshine / Moonlight stream counts as input. The
  timer starts again after a sleep.
- **Sleep in** (15 minutes to 2 hours): a one-off countdown, for falling asleep to
  a video. Touching things does not cancel it; set it to Not set to cancel.
- A controller cannot wake the PC from sleep, because Windows does not wake on
  an XInput pad or its dongle. Use the power button or a key.

**Remote play** (Menu › Remote play). Shows whether **Sunshine** (the streaming
host Moonlight connects to) is installed and running, and starts or stops it. If
it runs as a Windows service it only shows that, since stopping it needs
administrator rights. It also opens **Moonlight** to stream from another PC.
Hearth installs and configures neither. Steam Remote Play is turned on in Steam's
own settings.

## Captures

Menu › Captures. Hearth does not record video itself; it uses the **Xbox Game
Bar**, so no second encoder takes GPU time.

- **Save the last moments** sends Win+Alt+G. The Game Bar keeps the last 30
  seconds when "Record in the background" is on in Windows.
- **Start or stop recording** sends Win+Alt+R.
- **Open the captures folder** shows Videos\Captures in Files.
- The newest clips are listed, and A plays one in the built-in player.

If Game Bar captures are switched off in Windows, Hearth says so and presses
nothing. A Steam game's Options also has **Controller layout**, which opens
Steam's own configurator.

## Controller as a pointer and the on-screen keyboard

**Browsing.** In the built-in browser, the left stick moves the pointer, A clicks
(hold to drag), B goes back, the right stick scrolls, LB / RB switch tabs, X
right-clicks and Y opens the on-screen keyboard. If Steam Input's desktop layout
is on for your controller, both act at once, so turn one off.

**Web browser** (Menu › Web browser) shows pages inside the home screen using
Microsoft's WebView2, with a bar along the top. B or LB goes back, RB forward,
Menu types an address or search, View closes it. Sign-ins are kept in
`%LOCALAPPDATA%\Hearth\WebView`, apart from your own browsers.

**Apps and files.** They open maximized, and the controller then works the app
the same way: left stick moves the pointer, A clicks, X right-clicks, right stick
scrolls, Y shows the on-screen keyboard, and **B is Escape**. The Xbox button
comes back to the home screen. An app that opens full screen (a game) is left
alone. Windows only lets a program host web pages inside another window, not
other programs, which is why apps cannot be drawn inside the home screen.

**The desktop.** When any window other than a game is in front, the same pointer
controls apply, plus: the D-pad sends arrow keys, **Menu** opens the Start menu
and **View** opens Task View. Hold both for a second, or press the Xbox button,
for the home screen. A window covering the whole screen that Hearth did not
start (a game launched some other way) is left alone, so the mouse never moves
under a game. Windows ignores the controller's keys and clicks over windows
running as administrator.

Apps that take the controller themselves get no pointer: the Xbox app and Game
Bar by default. Add more with `pointer_off=app.exe;other.exe` in
`%LOCALAPPDATA%\Hearth\home.ini`, or turn the pointer back on for one with
`pointer_on=xboxpcapp.exe`. Games never get it.

**On-screen keyboard** (Y in the browser). A panel along the bottom that types
into whatever text box has focus. The D-pad or left stick moves, A types. The
shortcuts follow Steam's keyboard and are shown on the keys: B closes, X is
backspace, Y is space, **LT shift, RT Enter**, a left stick click is caps lock, and
LB / RB move the text cursor. Symbols change to PlayStation ones with a Sony
controller. Windows' own touch keyboard does not open for a background program
on Windows 11, which is why Hearth has its own.

## Switching between Game Mode and the desktop

| From | How |
|---|---|
| Keyboard | **Ctrl+Shift+F12** toggles Game Mode and the desktop (change `hotkey` in the config) |
| Controller | A Steam Guide-button chord that sends Ctrl+Shift+F12 (below) |
| Inside Steam | **Exit Big Picture** (or **Switch to Desktop**) twice within 15 s. Once only brings Big Picture back, so Game Mode never drops you on a bare desktop by accident. Set `on_exit = "desktop"` to go straight there. |
| Home screen | Menu › Switch to desktop, also in the in-game overlay |
| Desktop | Double-click the tray icon, or right-click it and choose **Return to Game Mode** |
| Start menu | **Hearth › Game Mode** and **Switch to Desktop** |

On the desktop, the Xbox button goes straight back into a running game, or to
the home screen.

**Desktop switching** (Settings › Interface). *Minimize*, the default, puts the
home screen and Big Picture down when you go to the desktop. *Slide* puts Game
Mode on Windows' first virtual desktop, where you sign in (so there is no slide at
start); going to the desktop slides to another one (created the first time if
there is none) and back again. A running game stays where it is, and windows
already open on desktop 1 stay behind the console. Windows has no public way to
switch desktops, so Hearth presses Win+Ctrl+Left / Right for you. Windows ignores
those keys while an administrator window is in front, such as the installer;
Hearth keeps trying for 30 seconds and lands as soon as that window goes.

**Controller chord.** In Big Picture, go to Settings › Controller › Guide Button
Chord Layout › Edit, pick a button to hold with Guide (for example Guide + Start),
and set it to Keyboard shortcut › Ctrl + Shift + F12. Optionally add
`C:\Program Files\Hearth\hearth.exe` to Steam as a non-Steam game, set its launch
options to `--desktop` and rename it Switch to Desktop.

**Tray menu** (desktop only): Return to Game Mode, Start in (Game Mode or
Desktop), Open log folder, Exit Hearth. Exit shows the taskbar and stops Hearth
until your next sign-in.

## Start-up

- Hearth starts from a logon task the moment you sign in; Windows holds back
  ordinary startup programs for several seconds. With *Start before the desktop
  appears*, it starts from the Winlogon `Userinit` list instead, even earlier.
- A splash screen covers the desktop, the taskbar and Steam's own splash while
  Game Mode starts or Steam restarts, in the style chosen in Settings › Interface.
  It is drawn on a thread of its own and appears before Hearth does anything else
  at sign-in, even before reading its settings, on both virtual desktops during a
  slide. The home screen draws the same splash on the same clock for its first
  frames before fading in. Hearth and the home screen run at high priority until
  the home screen is up, and at sign-in Steam starts only once it is. The splash
  always lifts after 15 seconds (60 at sign-in), so a Steam prompt that needs an
  answer is never hidden for long.
- To skip the Windows sign-in screen too, set up auto sign-in (see Manual steps).
- If the home screen closes it is started again; after three closes in a minute,
  Big Picture is used instead until you sign in again. Set `[home] enabled = false`
  in the config to use Big Picture always.

## Config

`%ProgramData%\Hearth\config.toml` holds the machine defaults. A file at
`%LOCALAPPDATA%\Hearth\config.toml` overrides any key for one user (the tray's
"Start in" option writes there). Changes apply at the next sign-in.

```toml
start_in = "gamemode"          # "gamemode" | "desktop"
hotkey = "Ctrl+Shift+F12"

[hdr]
ensure_on = true               # turn HDR on at login; never turns it off

[watchdog]
enabled = true
max_restarts = 3
window_seconds = 60

[steam]
window_title = "Steam Big Picture Mode"
window_class = ""
on_exit = "reopen"             # "reopen" | "desktop"

[cover]
enabled = true
timeout_seconds = 15
boot_timeout_seconds = 60      # first start after sign-in

[home]
enabled = true
```

Hearth recognises Big Picture by its window title (owned by `steam.exe` or
`steamwebhelper.exe`). If switching or "Exit Big Picture" detection stops working
after a Steam update, open Big Picture and run `hearth.exe --probe`. It lists
Steam's windows in the log; put the right title or class under `[steam]`.

## What the installer changes

Every value is backed up before it changes and restored on uninstall.

**Machine** (backup in `%ProgramData%\Hearth\backup.json`):

- Hardware-accelerated GPU scheduling on (`HwSchMode = 2`; needs a reboot).
- The High performance power plan.
- Autostart at sign-in: a scheduled task `\Hearth` (logon trigger, every user, not
  elevated). If the task cannot be created it falls back to
  `HKLM\...\Run\Hearth`.
- The network helper: a scheduled task `\Hearth Network` that any user may start.
  It runs `hearth.exe --apply-network` as SYSTEM and applies one request written
  by the home screen to `%ProgramData%\Hearth\network` (IP address, DNS, or a
  saved Wi-Fi network's auto-connect or forget). Every value is checked
  (addresses, subnet, gateway on the same network, network names without quotes)
  and it runs only fixed `netsh` commands. Its log is
  `%ProgramData%\Hearth\network.log`. Any program running as you could ask it for
  these same changes. It is removed on uninstall.

**Per user, at first sign-in** (backup in `%LOCALAPPDATA%\Hearth\backup.json`):

- Optimizations for windowed games (`SwapEffectUpgradeEnable=1` added to
  `DirectXUserGlobalSettings`; other entries such as Auto HDR are kept).
- Windows Game Mode on (`AutoGameModeEnabled = 1`).
- Game Bar no longer opens on the controller's Xbox button
  (`HKCU\Software\Microsoft\GameBar\UseNexusForGameBarEnabled = 0`), because
  Hearth uses that button for Home. Win+G still opens Game Bar. Restored on
  uninstall.
- Two HDR profiles, `Hearth HDR A.icm` and `B.icm`, in
  `%SystemRoot%\System32\spool\drivers\color` (writable by users so the sliders
  can update them), removed on uninstall. They become your HDR default only when
  you use HDR calibration.

**Optional: Quieter sign-in** (an installer tick box, for PCs with auto sign-in):

- No "Welcome" or status text while signing in
  (`HKLM\...\Policies\System\DisableStatusMessages = 1`).
- A plain background instead of the lock-screen picture
  (`HKLM\SOFTWARE\Policies\Microsoft\Windows\System\DisableLogonBackgroundImage = 1`).

Both are backed up in the machine `backup.json` and restored on uninstall, or
when you reinstall without the tick box.

**Optional: Start before the desktop appears** (an installer tick box). Adds
Hearth to Winlogon's `Userinit` list
(`HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon`), so the splash is
up before Explorer starts and the desktop never shows. Only Hearth's own entry
is added or removed, and only when the value starts with `userinit.exe`;
uninstalling, or reinstalling without the tick box, takes it out again. The
logon task still runs too; that second copy finds the first and exits.

A System Restore point is made before installing, if System Restore is on.

## Manual steps

Hearth leaves these to you on purpose.

- **Startup apps:** Settings › Apps › Startup. Turn off what you do not need in
  Game Mode.
- **Auto sign-in (optional):** use
  [Sysinternals Autologon](https://learn.microsoft.com/sysinternals/downloads/autologon),
  which stores the password as an LSA secret. Never put a plaintext password in
  the registry.
- **AMD Adrenalin:** FSR 4 quality modes, FreeSync and 10-bit colour stay in
  Adrenalin.
- **Boot animation:** the spinning dots before sign-in are the Windows boot
  animation. It can be turned off with `bcdedit /set {current} bootuxdisabled on`
  as administrator. Hearth does not do this for you, because with BitLocker on, a
  boot-configuration change can make Windows ask for the recovery key. The PC
  maker's logo at power-on cannot be hidden.
- **Steam:** "Start Steam in Big Picture Mode" in Steam's interface settings is
  not needed; Hearth starts Steam with `-gamepadui` itself.

## Portable version

`Hearth-Portable-<version>.zip` holds just the home screen
(`Hearth Portable.exe`) and a short README. Unzip it anywhere and run it:
nothing is installed and nothing in Windows is changed. Without the session
manager it does not start at sign-in, cover the desktop or hide the taskbar.
Menu › **Minimize to desktop** minimises it (the Xbox button brings it back) and
Menu › **Quit Hearth** closes it. Desktop switching (Slide) is not offered, and
HDR calibration appears only if the installed version has set it up. Settings
and art are shared with an installed copy in `%LOCALAPPDATA%\Hearth`. Only one
home screen runs at a time: stop the installed Hearth (`hearth.exe --stop-all`)
before running the portable one.

## Upgrading from ConsoleMode

Hearth was called ConsoleMode before version 1.0.0. Run the Hearth installer over
a ConsoleMode install. It stops ConsoleMode and installs Hearth to
`C:\Program Files\Hearth`. Then `hearth.exe --migrate-legacy` swaps the `Userinit`
entry (one write, so sign-in never points at a missing program), moves
`%ProgramData%\ConsoleMode` and every user's `%LOCALAPPDATA%\ConsoleMode` and
`Pictures\ConsoleMode` to Hearth's folders, and deletes the old scheduled tasks,
Run value and HDR profile names. Only when that succeeds are the old program
folder, Start menu group and Apps entry removed; otherwise the old install is left
in place and the installer says so. The portable version moves the settings
folder the first time it runs.

## Uninstall

Settings › Apps › Hearth › Uninstall. It stops Hearth in every signed-in session,
restores every backed-up value for the machine and for every user (including
users who are signed out), and asks whether to remove settings and logs; if you
say no they are kept for a later reinstall. Reboot afterwards so GPU scheduling
reverts.

If the uninstaller cannot run, for example in Safe Mode, run this from an
administrator PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File "C:\Program Files\Hearth\Uninstall-Hearth.ps1"
```

Add `-RemoveData` to delete config, backups and logs as well. The System Restore
point from install time is the last resort. If Hearth misbehaves but you do not
want to uninstall, see "If it will not start" in the README.
