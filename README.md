# Hearth

Boots Windows 11 straight into Steam's Deck UI (Big Picture, `-gamepadui`), like
SteamOS Game Mode, with instant switching to the desktop and back. Explorer stays
the shell: in Game Mode the taskbar is just hidden.

Hearth was called ConsoleMode before version 1.0.0. Installing it over a
ConsoleMode install moves everything over (settings, backups, art, sign-ins,
the sign-in startup entry, screenshots) and removes the old program; see
**Upgrading from ConsoleMode** near the end.

## New in 1.3.0

Six packages that bring more of SteamOS to Hearth. The owner tried the build on their PC and found no faults, but only part of it was checked in detail. **Not individually confirmed live, so treat as untested:** the Downloads page and night window, achievement popups and cloud-save warning, Sleep when idle, Hibernate and Remote play (Sunshine / Moonlight), collections and smart lists, Captures (Game Bar clips), UI scale, high contrast, reduce motion and sound packs.

- **Per-game settings:** resolution, refresh rate, HDR, audio output and volume, GPU power limit and max clock; put back when the game ends.
- **Downloads page:** hold while playing, a night window, GOG speed limit.
- **Notifications page,** achievement popups, Steam cloud-save status and a warning before sleep.
- **Power:** Hibernate, Sleep when idle, Remote play page.
- **Library:** collections, smart lists, more sort orders, Play time page.
- **Captures page,** UI scale up to 200%, High contrast, Reduce motion, sound packs, controller layout shortcut.
- **Fixes:** "Switch to desktop" does what the screen shows; a failed launch puts per-game settings back; Resume finds a Steam game's window; EA games found through the registry.
## Screenshots

![Hearth home screen: a row of recent game covers, controller hints along the bottom](docs/images/home.jpg)

![The game card: play, play time, last played and achievements](docs/images/game-card.jpg)

![The menu's Settings page: Audio, Video, Interface, Launchers, AI guide](docs/images/settings.jpg)

![Quick settings: network, Wi-Fi, Bluetooth, music and volume](docs/images/quick-settings.jpg)

![The Friends page with sample friends and their status](docs/images/friends.jpg)

![AI guide settings with the Local provider, Ollama and a model chosen](docs/images/ai-guide-local.jpg)

![Five start-up splash styles: Dots, Ring, Sweep, Glow, Controller](docs/images/splash-styles.png)

![The in-game stats overlay: FPS, GPU, VRAM, CPU and RAM](docs/images/performance-overlay.png)


## Home screen

**Any window shape.** The layout follows the window (or stream) size: on a nearly square or tall screen, such as a phone streaming through Moonlight, everything is drawn smaller to fit, the LB / RB glyphs go, the sections sit at the left, and the button hints shorten so nothing overlaps. Apps categories are not shown as tabs there (LT / RT still switch them). Test with `hearth-home.exe --windowed --size=1000x925`.

Game Mode opens Hearth's own home screen rather than Big Picture. Your games
from every launcher it can read sit in rows of large covers: **Recent games**
(latest played first), **Favourites** (once you have any), **All games**
(installed, or as **Y** sets it), then a row per launcher (Steam, GOG, …, with the games you own but
haven't installed), and **Your games** last (below). The selected game's art fills the screen behind them, with
its logo top left and a line under it (last played or download progress,
launcher, favourite). While a game runs, a **Resume** card sits beside the
logo: a live picture of the game (Windows' own live preview, so it costs
nothing; only while the home screen is in front, and it can be turned off in
Settings › Interface), its name and how long it has been playing; selecting the game, or
clicking the card, goes back into it. Behind a game the home screen rests: it
drops its artwork, trims its memory and pauses its Wi-Fi, Bluetooth and Steam
download checks until you come back. The next row's name shows below the covers. Steam keeps
running quietly behind it; its small "Launching..." window is hidden when
Hearth starts a Steam game (if it's still open after 20 s, as when Steam
asks something, it's shown again).

**Game overrides:** the overlay's **Performance** has three tabs along the top
(Left/Right): *the running game*, **All games** (your usual settings) and
**Stats overlay** (its settings). It starts on the game each time the overlay
opens. There the game
gets its own settings in place of your usual ones: Windows power mode;
the **screen** (resolution and refresh rate, say 120 Hz for a game and your
usual 60 for everything else; HDR on or off) and **sound** (the audio output,
such as the TV or a headset, and its volume);
the AMD graphics settings (frame rate limit, Radeon Chill and its FPS range,
Anti-Lag, vertical sync, FSR upscaling and frame generation, Fluid Motion
Frames, Super Resolution, Boost, Image Sharpening); the GPU's **power limit**
and **max clock** (as in GPU tuning); and, with AMD's Ryzen Master
SDK, the processor's Curve Optimizer and power limit. Every row starts at
**Usual** (your normal setting; Left past the lowest value goes back to it), and
an overridden row is marked **OVERRIDE**. Changes apply at once. Next time,
Hearth applies them just before it starts the game (the driver reads most
graphics settings as a game starts), or as soon as it sees the game running if
it was started some other way; your usual settings come back when the game
ends. What they replaced is noted in `game-settings-restore.txt` first, so it
comes back even if Hearth was closed in between. While a game's overrides
are on, the usual setting it overrides is marked **GAME OVERRIDE** on
Performance for **All games** and can't be changed there. Kept in `game-settings.txt` beside
`home.ini`.

The screen mode is switched for this sign-in only (never saved) just before the
game starts. A mode the screen doesn't list is never tried, and a refresh rate
the resolution lacks becomes the nearest one it has. A game that is already
running keeps its screen mode when you edit its overrides; the change is used
at its next start. An audio device that isn't plugged in is skipped. If the
game never starts, everything goes back at once; otherwise when it ends or, if
Hearth was restarted, when it next sees no game running. **Put usual settings
back now** (on the game's overrides) and **Put usual game settings back** /
**Back to the saved mode** (Settings › Video) do it by hand; the last one also
sets the screen to its saved mode when nothing is noted, the way out of a wrong
resolution.

**Your games** holds games that aren't in a launcher's library: the non-Steam
games you added to Steam (read from Steam's own list; they start through Steam,
so its controller settings and overlay apply, and keep Steam's art and last
played), and any program or app you add here: **Add to Your games** in a file's
Options in Files (an .exe) or an app's Options in the Apps section. A game
without art borrows it from a game of the same name in your library, or shows
its program's icon. A game you added has **Rename** and **Remove from Your
games** in its Options; your list is kept in `own-games.txt` beside `home.ini`.
A program on a drive that isn't plugged in is left out until it is.

| Button | Does |
|---|---|
| D-pad / left stick | Left / right along a row, up / down between rows (the game last selected in each row is remembered) |
| **A** | Open the game's card (see below); A again on **Play** starts it |
| **X** | Add the game to Favourites, or take it off (a star marks favourites) |
| **Menu** on a game's card | Its Options: **Uninstall** and **Hide game** (see below) |
| **LB / RB** (keyboard: Q / E or Page Up / Down) | Switch section: **Games**, **Apps**, **Media**, **Store** (see below) |
| **LT / RT** (keyboard: Z / C) | In Games the previous / next row (wrapping round); in Apps its categories |
| **Y** on the game rows | **Find games**: **Search** (type a name; results show as you type, best matches first, and first letters work too: "cs2" finds Counter-Strike 2), **All games shows** (Installed, Everything you own or Not installed) and **Sort by** (Recently played, Name, Store, Most played, Longest unplayed or Size on disk; installed games first), and **Lists**: smart lists that fill themselves (**Unplayed**, **Played this month**, **Under 20 GB**, **Controller support**; sizes, controller support and Steam's play time are found in the background from local files) and your own **collections** (**New collection**; a collection with games in it gets its own row after Favourites; a game's **Menu** options have **Collections** to put it in or take it out, and **Screenshots** to open its Pictures\Hearth folder). Choosing a smart list shows it as a row until you move on. Search results replace the rows; **B** clears the search. Also **Surprise me** (a random installed game, leaning toward ones never played or not played for a while) and, when an AI guide is set up, **Ask the guide to pick** (the guide is sent each installed game's title, store, play time, last played and number of achievements unlocked, never a screenshot or achievement names, and is asked not to spoil anything). The pick shows at the bottom as a shortcut: **A** opens the game's card, **B** dismisses. Without an answer from the guide you get a surprise pick. Elsewhere Y is Menu, as before |
| **Start** (or **Y** away from the game rows) | Menu: Switch to desktop, Web browser, Files, Apps, Open now, Friends, Refresh library, Downloads, Notifications, Play time, Performance, Settings, Remote play, Power |
| **Up** from the first row | The status control by the clock: network, Bluetooth, volume (and battery on PCs that have one) in one rounded button, shown on every page. A opens Quick settings, Down or B goes back |
| **View** (or click the status control) | Quick settings: network, Wi-Fi, Bluetooth, volume |
| **Xbox button** | Home: from any app or the desktop it brings the home screen back; on the home screen it closes menus and goes to the first game of Recent games. In a game, a **press opens the in-game overlay** at once (see below; B closes it), and **holding it for 1 s** closes it again and brings the home screen up while the game keeps running: the game is first in its row with a "Playing" badge, and the Xbox button again (or **Resume** on its card) goes back into it. Every controller is read, so Steam Input's virtual pad doesn't hide the press (turn off Steam's own Xbox-button overlay in Steam's controller settings) |
| **B** | Back one level / close the menu |
| Hold **View + Menu** for 1 s | Back to the home screen from any app in front (browser, a launcher, the Xbox app) and during games; the game keeps running |
| D-pad left / right (in menus) | Change the selected value |
| Mouse | Hovering selects, a click opens or chooses (covers, tabs, menu rows, button hints, the card's Play button, the overlay's icons); **right click** is Back, the **wheel** scrolls |
| Keyboard | Arrows move, **Enter** / **Space** choose, **Esc** / **Backspace** back, **Tab** menu, **F2** Quick settings, **Q / E** sections, **Z / C** tabs, **X** favourite, **Y** find games; in a game **Ctrl+Shift+Tab** opens the overlay (only claimed while a game is in front) |

- **Sections** (LB / RB, or click one along the top): **Games** is the library
  above. The Apps section's categories sit top left and switch with LT / RT.
  - **Media:** Stremio first (its app if installed, else Stremio Web), then
    Netflix, YouTube, Disney+, Prime Video, Twitch and Spotify (in the built-in
    browser, unless the service's own app is installed), your media apps (VLC,
    Plex, Kodi, Media Player, Photos…), and your Videos, Music and Pictures
    folders (open in Files).
  - **Apps:** every installed app (as the Start menu lists them; games in your
    library stay in Games), with tabs (LT / RT) for Favourites, All, Browsers,
    Communication, Gaming, Productivity, Creative, Tools and Other, sorted
    automatically by name. **X** pins an app to Favourites; **Menu** opens its
    Options: Open, Favourite, **Move to category** (Media moves it into the Media
    section), **Add to Your games**, and the main menu. Your choices are kept in `home.ini`.
  - **Store:** **Steam**, **GOG** (shown whether or not GOG Galaxy is installed)
    and **Microsoft Store** open Hearth's own stores (below). The other
    stores of the launchers you have installed open in their own apps: Epic Games
    Store, and Xbox, Ubisoft Connect, EA app, Battle.net, Amazon Games and itch
    (their app opens; the store is a tab there). They open maximized with the
    controller as a pointer. What you buy appears in Games once its launcher
    has it.
  - **Stores (Steam, GOG, Microsoft Store):** shelves of games from each shop's
    public store data, prices in your Windows region's currency, the selected
    game large above them. Steam: Specials, Top sellers, New releases, Coming
    soon, Free to play. GOG: Specials, Bestsellers, New releases, Coming soon.
    Microsoft Store: Popular on Game Pass, Recently added, Coming to Game Pass,
    Leaving soon. Steam and GOG shelves end in **See all**, and a **Browse by
    genre** shelf follows them.
  - **Browse** (Steam and GOG): every game in the shop as a grid that loads more
    as you go down, with chips along the top (Up from the grid): **Sort**
    (Popular, Top sellers, New and trending, Newest, Coming soon, price, name;
    GOG also Top rated and Biggest discount), **Genre**, **Show** (Everything,
    Free, Under £10, On sale; Steam also Full controller support) and
    A **Not installed** row sits under All games: everything you own that isn't
    installed (Steam and GOG), A installs it.
    **Search**. LB / RB jump three rows. Games you own have an **Owned** badge.
    **X** searches (Steam and GOG search opens Browse);
    **A** opens a game's page (art, price, release date, rating
    and reviews, about, screenshots: A on one shows it full screen; **Down**
    past the screenshots scrolls through the full description, system
    requirements and languages). **Buy on
    Steam** opens the game in the Steam client to pay there, **Buy on GOG** opens
    its gog.com page in the built-in browser, **Buy in the Store** opens it in the
    Microsoft Store app. A game you own shows **Play** or **Install** and opens its
    card. Only games are listed (no hardware, demos or soundtracks), and
    adult-only titles are left out. No account is needed to browse.
- **Open now** (Menu, or the overlay): the running game and every open app
  window. Choose one to **Switch to** it or **Close** it (after a confirm). An app
  closes as its own close button would (it may ask to save); a game is asked to
  close and, if it is still open 10 s later, ended. In Media and Apps an open app
  has a green **Open** badge: A switches to its window instead of starting it
  again, and its Options add Switch to and Close app.
- **Friends** (Menu, or the overlay): your Steam friends, unread conversations
  first (“2 new”), then those playing (“Playing Warframe”), online, away and
  offline. **Sign in to Steam chat** once: Hearth shows Steam’s QR code
  to scan with the Steam mobile app (Steam Guard → Scan a QR code). Steam signs
  you in on its own web chat page, which runs hidden behind the home screen and
  is never shown; Hearth never sees your password. Choose a friend to
  **Message** them, **Join game** (handed to the Steam client; only when Steam
  shares their game or lobby) or open their **Steam profile**. Messages are
  drawn by Hearth in its own style, yours in the accent colour: A writes
  a message with the controller keyboard, Up / Down scroll back through older
  messages, B goes back. It works the same inside the in-game overlay. New
  messages show up as a note on the home screen. While a
  game is played it stays connected and is asked to use less memory. Once signed in, the chat
  starts with the home screen; the sign-in is kept in
  `%LOCALAPPDATA%\Hearth\WebView` like the built-in browser’s. A Steam Web
  API key is optional now: if you added one before, it still adds lobby details
  for Join game (**Change key**, **Remove key**).
- **Screenshots:** **Screenshot** in the overlay, or **View + RB** during a
  game (no overlay, so the game doesn't pause). The game's window is saved at
  full resolution to `%USERPROFILE%\Pictures\Hearth\<game>\` as a PNG
  (HDR screens are converted to an ordinary picture), a short note says so and
  you stay in the game. See them in Files under **Screenshots** in the places column.
- **In-game overlay** (Xbox button or Ctrl+Shift+Tab in a game): a panel that
  slides in from the left over the game, sized to the screen. An icon rail
  (LB / RB) has ten sections: **Game** (the game's art, this session's play
  time, live FPS, GPU load, temperature, power and VRAM, Resume, **Screenshot**, **Close game**,
  Home screen, Switch to desktop, and the latest achievements), **Open now**
  (see below), **Friends**, **Music** (see Quick settings), **Achievements** (all of them), **Guide** (see below), **Performance**, **Display**, **Audio** and **Quick settings**. B goes
  back to the game. Its window is made when a game starts and waits, hidden,
  off the screen.
- **AI guide** (the overlay's **Guide** section): ask an AI about the game you
  are playing. **I'm stuck here** (sends a screenshot), **What should I do
  next?**, **Tips for this game** or **Ask a question…** (controller
  keyboard); **Send a screenshot** adds one to the others. The reply appears as
  it is written: Up / Down scroll, B stops it, and you can follow up. The chat
  is forgotten when the game changes.
  - Set it up in **Settings › AI guide**: the provider (Anthropic, OpenAI or
    Google), the model, and your own developer API key (**Paste key** after
    copying it, or **Type key**). Nothing is chosen for you. A claude.ai,
    ChatGPT or Gemini app subscription is not an API key, and the provider
    bills the key's use.
  - The key is encrypted for your Windows account
    (`%LOCALAPPDATA%\Hearth\ai-<provider>.key`) and only its last four
    characters are shown.
  - A question sends the provider the game's name and launcher, your latest
    unlocked achievements, the conversation, and the screenshot if one is on
    (not saved on the PC). **Web search** and **Avoid spoilers** are on by
    default. Web search costs extra, and isn't available on Gemini's free tier.
  - **Local** (free, nothing leaves the PC): a model that runs on this PC in
    [Ollama](https://ollama.com) or [LM Studio](https://lmstudio.ai). Install
    one yourself, download a model, and keep its server running (Ollama's runs
    in the background; in LM Studio turn on **Developer › Start server**). In
    **Settings › AI guide** pick **Local**, then **Server** (Ollama or LM
    Studio) and **Model**: the list is what the server has downloaded, and the
    row says so when the server isn't running. There is no key and no web
    search. **Size: game / idle** suggests model sizes for this PC's video
    memory: a model in the GPU's memory competes with the game, so use a small
    one while playing (or run it on the CPU), and expect small models to get
    game facts wrong or invent them. A screenshot needs a model that accepts
    pictures; otherwise turn **Send a screenshot** off. For a server on another
    PC, add the line `guide_local_url=http://that-pc:11434/v1` to
    `%LOCALAPPDATA%\Hearth\home.ini` (the server must listen on the network).
    For example (Ollama): `ollama pull qwen3.5:4b` or `ollama pull gemma4:e2b`
    to use in a game, `ollama pull gemma4:12b` or `ollama pull qwen3:14b` when
    nothing else is running on a 16 GB graphics card.

- **Game card** (A on a game): the game's art and logo, where it comes from,
  **Play** (or **Install** / **Resume**), play time, last played, and its
  achievements in two columns: unlocked first with their dates, then locked,
  each with its rarity (Common, Uncommon, Rare, Ultra rare and the share of
  players who have it);
  hidden ones stay hidden until unlocked. D-pad moves into the list, X
  favourites, B closes.
  - Achievements and play time are read from files on this PC, no sign-in:
    Steam's achievement cache (`appcache\stats`, filled once a game has run on
    this PC) and `localconfig.vdf`, and GOG Galaxy's database. Icons are
    downloaded the first time a card opens and kept in
    `%LOCALAPPDATA%\Hearth\art\ach`. Other launchers' achievements aren't
    shown yet.
    Rarity: Steam's public global percentages (fetched at most once a day per
    game, no account) and GOG Galaxy's own figures.
  - Covers: Steam's cached library covers; GOG covers are downloaded once.
    Games without a cover show their wide art and name.
- **Files** (Menu > Files): your folders (Home, Desktop, Documents, Downloads,
  Pictures, Music, Videos) and drives on the left, the folder on the right.
  - D-pad moves, **A** opens a folder or opens a file in its usual app,
    **B** goes up a folder (and from the top of a place, to the places list;
    from there B closes Files), **Left** goes to the places, **LB / RB** page
    up / down.
  - Files open inside the home screen where possible:
    - **Pictures** (JPG, PNG, GIF, BMP, WebP, TIFF, ICO) full screen: Left /
      Right or LB / RB for the folder's other pictures, A shows or hides the
      details, Y / Menu opens it in its usual app (to edit), B back to Files.
    - **Videos, music, PDFs and text files** (MP4, WebM, MOV, MP3, M4A, WAV,
      FLAC, OGG, PDF, TXT, …) in the built-in page view, with the pointer
      controls; B closes it.
    - Anything else (and video formats the page view can't play) opens in its
      usual app.
  - **Y / Menu** is Options: Open, **Add to Your games** (on an .exe), Rename, Copy, Move, Paste here, New folder,
    Move to Recycle Bin (A twice), Show hidden files. Copy or Move an item,
    open another folder, then Paste here. Names are typed with the on-screen
    keyboard (RB done). Nothing is ever overwritten: a clash gets "- Copy".
- **Apps** (Menu > Apps): every installed app, as the Start menu lists them,
  with **Open now** (the apps that are open) along the top.
  - A opens an app; LB / RB jump between first letters. On an open app, A
    switches to it and Y / Menu offers Close app (A twice; the app may still ask
    to save).
  - Apps and files open maximized, and the controller then works the app like
    the browser: left stick moves the pointer, A clicks, X right-clicks, right
    stick scrolls, Y the on-screen keyboard, **B is Escape**. The Xbox button
    comes back to the home screen. An app that opens full screen (a game) is
    left alone.
  - Apps can't be drawn inside the home screen the way the web browser is:
    Windows only lets a program host web pages that way, not other programs.
- **Quick settings** (View):
  - **Network ›** (shows Ethernet, Wi-Fi with the network’s name, or not
    connected): each adapter with its details: status, link speed (Ethernet)
    or network, signal, band and channel, Wi-Fi standard, security and link
    rate (Wi-Fi); IP address, subnet mask, gateway, DNS servers, whether IP and
    DNS are automatic, DHCP server and lease, IPv6 address, MAC address and
    adapter.
  - **Controller** rows (one per connected pad, named 1-4 when there are several):
    the battery of a wireless controller (Full, Medium, Low, Critical), or
    Wired. The same shows by the clock as a controller icon with four bars
    (red when low); a toast says "Controller 2 battery is low" once when a pad
    gets low or critical. Checked every 20 s; behind a running game only while
    the in-game menu is open.
  - **Music ›**: what is playing in another app (Spotify, a browser, Media
    Player…: whatever Windows' own media controls show) with Play / Pause, Next
    and Previous. Also in the in-game overlay.
    - **IP settings:** IP address automatic (DHCP) or manual (address, subnet
      mask, gateway), and DNS servers automatic or manual (preferred,
      alternate), typed with the on-screen keyboard. Nothing changes until
      **Apply** (A twice). A manual address needs manual DNS servers.
    - **Saved Wi-Fi networks:** per network, **Connect automatically** on / off
      and **Forget this network** (A twice).
    - Changes that need administrator rights go through the network helper
      (see What the installer changes), so no prompt appears. Not in the portable version.
  - **Wi-Fi** on / off, and **Wi-Fi networks**: saved and open networks connect
    with A; a new secured one asks for its password (typed with the on-screen
    keyboard, RB to connect). Saved as a normal Windows Wi-Fi profile.
  - **Bluetooth** on / off, and **Bluetooth devices**: paired devices with
    their state (A twice removes one), and **Pair a new device**, which searches
    for 30 s; A pairs (devices that show a code get it in a message).
  - Volume and mute.
- **Launchers.** A tab appears for each launcher that is installed (Steam, GOG
  Galaxy, Epic, Ubisoft Connect, EA app, Battle.net, Xbox app); tiles in the All
  tab carry a launcher badge.
  - Games are listed for Steam (its library files), GOG (registry; DLC is
    skipped), Epic (its install manifests) and Ubisoft (registry).
  - Xbox app games are listed from the installed Store packages that carry a
    Microsoft game config, and start through Windows. EA and Battle.net games
    are listed from Windows' installed programs and start through their own
    exe, which hands over to the EA app or Battle.net. An empty tab says so, and
    A opens the launcher itself.
  - **Games you own but haven't installed** appear in their launcher's tab,
    after the installed ones, dimmed with an Install badge (the All tab shows
    installed games only). A asks the launcher to install it: Steam's install
    window, or the game's page in GOG Galaxy, opens with the controller as a
    pointer. Steam's come from the games Steam keeps library artwork for (betas
    and playtests left out), GOG's from Galaxy's library database (read only).
    EA, Battle.net and Xbox don't keep a readable list of owned games, so for
    those, A on the empty tab opens the launcher to install from there.
  - **Installing Steam games:** A on a Steam game you don't have asks Steam to
    install it (Steam must be running anyway, for its DRM). If Steam doesn't
    start the download within two minutes, Hearth says so, and **Menu on
    the card › Install with SteamCMD** is the fail-safe: SteamCMD, Valve's own
    command-line client, installs it hidden. It is also used when Steam isn't
    running, and for every install with **Settings › Launchers › Steam installs
    with: SteamCMD**. With SteamCMD
    the cover and card show the exact progress, and A on it offers **Pause**,
    **Resume install** and **Cancel install** (which deletes the folder it
    made). It goes into a Steam library folder (**Settings › Launchers ›
    SteamCMD folder**: the one with the most free space unless you pick one), and
    when it's done Hearth hands it to Steam and restarts Steam, hidden, once
    no game is running, so Steam sees it. Steam still runs the game, and
    updates stay with Steam. The first time, **SteamCMD sign-in** (or a SteamCMD install)
    downloads SteamCMD from Valve and opens its window: type your Steam password
    and Steam Guard code there. SteamCMD keeps its own saved login in
    `%LOCALAPPDATA%\Hearth\steamcmd`; Hearth never sees the password.
  - **Steam installs and updates** show their progress on the game's cover and
    card, and in the All tab while they download. Steam doesn't record
    progress while it downloads, so it is worked out from the rate Steam logs
    each minute: close, not exact. Hearth says when the game is ready to
    play.
  - **Uninstall** (Menu on a game's card, then confirm): Steam asks in its own
    window; a GOG game Hearth installed is deleted (only a folder holding
    that game's GOG info file); other launchers open, to uninstall there.
  - **Hide game** (same Options) takes a game out of every tab; nothing is
    deleted. **Settings › Launchers › Hidden games** lists them, A shows one
    again.
  - **Downloads** (Menu › Downloads): one list of what Hearth installs (GOG, SteamCMD,
    with progress and speed; A opens Pause / Resume / Cancel) and what Steam's own
    client is downloading (shown only: Steam can't be paced from outside). Rules for
    Hearth's own downloads: **Hold while I play** (GOG is held between pieces, SteamCMD
    is frozen, and nothing new starts while a game runs), **Only download between**
    (Any time, 11 pm – 7 am, Midnight – 8 am, 1 – 7 am, 2 – 6 am: outside it they wait,
    and carry on by themselves), **Speed limit** (No limit to 50 MB/s; GOG only, it
    spaces the pieces out; SteamCMD has no limit option) and **Pause all / Resume
    all**. When an install finishes while a game is running, a short notice shows
    over the game for six seconds instead of a toast. Settings are saved in
    `home.ini` (`dl_pause_playing`, `dl_window`, `dl_limit`). Test flag: `--dl-sample`.
  - **Notifications** (Menu › Notifications): everything Hearth showed as a toast or
    over a game this session, newest first with its age ("5 min ago"); the
    line under the title shows the selected one in full; **Clear the list** empties it (kept in
    memory only, up to 40).
  - **Play time** (Menu › Play time): time played this week and this month, games played,
    most played this month, the latest sessions and the most played overall. Hearth keeps
    its own play log (`%LOCALAPPDATA%\Hearth\playlog.txt`: start, length, game; sessions of a
    minute or more, only games started or seen running while the home screen runs, from the
    first run of this version); the overall list uses Steam's own total where it is higher.
    Collections are in `collections.txt` and install sizes are cached in `sizes.txt` in the same folder. Test flag: `--lists-sample`.
  - **Achievement popups** (Settings › Interface, on by default): while a Steam game
    runs, Hearth watches its local progress file and shows "Achievement unlocked:
    name" over the game (or as a toast). Steam games only; nothing is downloaded.
    Test flag: `--ach-sample`.
  - **Cloud saves** (Steam): a game's card shows **Cloud saves: Synced** or **N
    waiting** (files changed on this PC that Steam has not sent yet, from
    `userdata\<account>\<app>\remotecache.vdf`). If Steam wrote its cloud log in the
    last 15 s (a sync is probably running), choosing Sleep, Restart, Shut down or Close
    game shows a warning first; choosing it again within 20 s goes ahead. Steam gives
    no exact "sync in progress" signal, so this is a careful guess. GOG cloud saves
    are not shown (they need Galaxy).
  - **GOG without Galaxy:** sign in to GOG in **Settings › Launchers › GOG
    account** (GOG's own sign-in page opens in the built-in browser; you type
    your password there, Hearth never sees it). Then the games you own on
    GOG are listed even without Galaxy, and **A on one that isn't installed
    downloads it** from GOG itself, as Galaxy would: the newest build, English,
    64-bit, with the DLC you own. It goes to **GOG folder** (`Games\GOG` on the
    drive with the most free space, or the drive you pick there). Its cover
    and card show the progress; A on it then offers **Pause**, **Resume
    install** and **Cancel install** (which deletes what it downloaded). A
    paused or interrupted install carries on where it stopped. Every piece is
    checked (MD5) as it arrives. Games only GOG Galaxy can install (old
    generation-1 builds) say so. Redistributables (Visual C++, DirectX) aren't
    installed; most PCs have them already. The sign-in is kept encrypted for
    your Windows user in `%LOCALAPPDATA%\Hearth\gog-auth.bin`.
  - GOG games start through Galaxy, so play time and cloud saves work; without
    Galaxy, or for a game Hearth installed, the game's exe runs directly. Epic and Ubisoft games start through
    their launchers' links.
  - GOG artwork comes from GOG's public product API on first sight and is kept
    in `%LOCALAPPDATA%\Hearth\art`.
  - When a non-Steam game closes (nothing running from its folder for 15 s), the
    home screen comes back, unless another app is in front. A game added to
    Steam counts as running from its program's folder, never from a launcher's
    own folder (GOG Galaxy names its own folder as "Start in"), so a launcher
    left open doesn't keep the game counted as running.
  - **Settings › Launchers:** GOG Galaxy and Epic can start hidden with Game Mode
    (on by default for a launcher that has games), so a game starts without
    waiting for its launcher.
- **Apps opened from the home screen** (the browser, a launcher, the Xbox app):
  close them, or hold View + Menu for a second, to come back. Launchers open
  maximized; if closing one leaves the bare desktop, the home screen returns.
- **Browsing with the controller** (while the browser is in front): left stick
  moves the pointer, A clicks (hold to drag), B goes back, right stick scrolls,
  LB / RB switch tabs, X right-clicks, Y opens the on-screen keyboard. If Steam
  Input's desktop layout is on for your controller, both act at once: turn one
  off.
- **The desktop with the controller** (Switch to desktop, or any other window in
  front while no game runs): the same pointer controls (left stick, A, X, right
  stick, Y keyboard), B is Escape, the D-pad sends arrow keys, **Menu** opens the
  Start menu and **View** opens Task View (switch windows); hold both for a second
  for the home screen, or press the Xbox button. A window covering the whole
  screen that Hearth didn't start (a game launched some other way) is left
  alone, so the mouse never moves under a game. Windows ignores the controller's
  keys and clicks over windows running as administrator.
  **Apps that take the controller themselves get no pointer**: the Xbox app (and
  Game Bar) by default; add more with `pointer_off=app.exe;other.exe` in
  `%LOCALAPPDATA%\Hearth\home.ini`, or turn the pointer back on for one with
  `pointer_on=xboxpcapp.exe`. Games never get it.
- **On-screen keyboard** (Y in the browser): a panel along the bottom that
  types into whatever text box has focus. D-pad or left stick moves, A types.
  The shortcuts follow Steam's keyboard and are shown on the keys: B closes,
  X backspace, Y space, **LT shift, RT Enter**, left stick click caps lock,
  LB / RB move the text cursor (PlayStation symbols with a Sony controller).
  (Windows' own touch keyboard won't open for a background program on
  Windows 11.)
- **Big Picture popping up around Steam games:** Steam's "Use the Big Picture
  Overlay when using a Steam Input enabled controller from the desktop" (Steam ›
  Settings › Controller, on by default) opens Big Picture behind games.
  Hearth minimizes it when it comes forward by itself and closes it when
  the game ends; turning that Steam setting off avoids it entirely.
- **Web browser** opens the built-in browser: web pages inside the home screen
  itself (Microsoft's WebView2, part of Windows 11), with a bar along the top.
  Left stick moves the pointer, A clicks, right stick scrolls, B or LB goes
  back, RB goes forward, Menu types an address or search, Y opens the
  on-screen keyboard, View closes it. Sign-ins are kept in
  `%LOCALAPPDATA%\Hearth\WebView`, apart from your own browsers.
  Settings › Interface › Web browser can switch to Windows' default or any
  installed browser instead; that opens full screen as its own program (F11 is
  pressed for it if needed), and closing it brings the home screen back.
- **Performance** (all GPU settings are AMD's own, through AMD's ADLX library,
  the same values Adrenalin shows):
  - Live GPU load, temperature and power under the title.
  - Driver settings change when you choose **Apply changes** (top of each
    Performance page; greyed until something changed). Leaving the page without
    applying drops them. AMD's driver reads most of them, the frame rate limit
    included, when a game starts: restart a running game to use them.
  - **Stats overlay  ›:** a small panel over games (borderless and windowed;
    exclusive full screen hides it), hidden while the home screen is in front
    and over the desktop, File Explorer or the Windows desktop (Slide on) unless a
    full-screen game is in front, except as a preview while this page is open. It goes by what is really on
    screen (the window in front in the middle), not by which window has the
    focus, and follows the game to another virtual desktop. **Show:** Off, FPS, Basic,
    Full or Custom; turning any metric on or off makes it Custom. Metrics: FPS,
    frame time, GPU usage, clock, temperature, hotspot, power and fan, VRAM
    (from AMD's monitoring), CPU usage and memory (from Windows), and the time.
    **Layout:** rows, one line, or rows with graphs of the last minute.
    **Position:** top or bottom, left, centre or right of the game's screen.
    **Size** (small, medium, large) and **Opacity**. **Colours:** each reading
    has its own colour (11 to pick from; GPU green, CPU blue, VRAM purple and
    RAM pink at first), on its name, its number or both (**Colour the**). It
    shows over the game whatever has the keyboard, as long as the game is what
    is on screen. CPU temperature isn't
    offered: only Ryzen Master can read it, too slowly for a live overlay.
  - **Windows power mode:** Best efficiency, Balanced or Best performance (the
    Settings › Power mode slider).
  - Rows that depend on another (Chill min/max on Radeon Chill, Sharpness on
    Image Sharpening) are greyed while that one is off: the driver refuses
    them then. A change the driver refuses shows a message.
  - Frame rate limit (Frame Rate Target Control), Radeon Chill with min/max
    FPS, Anti-Lag, Image Sharpening and sharpness, Enhanced Sync, and Vertical
    sync.
  - **Upscaling & frames:** AMD FSR upscaling (driver-wide; the FSR 4 upgrade
    on RDNA 4), FSR frame generation, AMD Fluid Motion Frames with its AFMF 2
    options (quality, search, priority, fast motion), Radeon Super Resolution
    and sharpness, and Radeon Boost with its minimum resolution. Only on/off
    and these options are offered by ADLX: FSR quality modes stay in Adrenalin.
    If the driver refuses to turn on Fluid Motion Frames (some drivers only
    offer it per game), the row shows "Not available" from then on.
  - **GPU tuning:** power limit and max clock offset, and **Reset to AMD
    defaults** (two presses), which resets *all* of Adrenalin's tuning.
  - **Processor (Ryzen Master):** the all-core Curve Optimizer offset and the
    power limit (PPT), changed with **Apply changes**. Needs AMD's Ryzen
    Master SDK; Hearth's "Hearth CPU" task runs the SDK's own tool
    with administrator rights (the SDK refuses without them), so it takes a
    second or two. Changes last until the PC restarts (the BIOS settings come
    back); a Curve Optimizer set per core is left to Ryzen Master.
- **Settings**:
  - **Audio:** volume (5% steps), mute, and the output device (changes Windows'
    default device for games, media and calls), and **Spatial** sound for that
    output: Off, Windows Sonic, or Dolby Atmos and DTS when their apps are set up
    (only the formats the output offers are listed; changes Windows' own setting).
  - **Video:** resolution, refresh rate, scale and HDR, for each screen that is on
    (**Screen** picks which, when more than one is on). A new resolution or refresh
    rate takes effect when you pick **Apply resolution**, then asks **Keep these
    settings?** and goes back by itself after 15 s unless you choose **Keep
    changes**, so a mode your TV can't show never strands you. **Scale** (text
    size, as in Windows' Display settings) and HDR change at once; Hearth's
    `[hdr] ensure_on` follows the main display's HDR. **Make this the main
    display** moves the taskbar, the home screen and games to that screen.
  - **Multiple displays** (when two or more screens are plugged in): **Project**
    is Windows' Win+P choice (PC screen only, Duplicate, Extend, Second screen
    only); **Apply projection** switches and asks **Keep these settings?** the
    same way, so if the screen you're looking at goes dark it comes back by itself.
  - **HDR calibration** (also in the in-game overlay): darkest black, peak
    brightness and full-screen brightness sliders, applied live about half a
    second after you stop moving them. Hearth writes its own HDR display
    profile (the same kind Windows HDR Calibration makes) and makes it your
    HDR default; "Windows now" under the title shows what Windows reports.
    These values tell HDR games and Auto HDR what the display can do, so the
    desktop looks the same; some games only read them when they start.
    **Reset to Windows' default** removes Hearth's profile again.
    A game's own HDR settings (peak brightness, paper white) come first.
  - **Interface:** UI scale (80–200%, for a TV across the room); **Accent colour**: "From the game"
    (the default: highlights, glows and the background take the colour of the
    selected game's cover, or the running game's in the overlay) or a fixed
    Ember, Ice, Mint, Violet, Rose or Gold; **Button prompts**: Automatic shows
    the buttons of what you used last (Xbox buttons, PlayStation symbols when a
    DualSense or DualShock is connected, or keyboard keys after a key press or
    mouse move), or fix one of them; **Navigation sounds** and **Achievement popups** on or off; **High contrast** (lighter grey text) and **Reduce motion** (no sliding or fading) on or off;
    **Launch animation** when a game starts: **Zoom** (its cover grows into its
    art, then its logo), **Sweep** (a band of the accent colour uncovers the
    art), **Fade** (quietly to dark, the logo) or Off. Changing it plays a
    preview; a launch plays until the game's own window is in front (a launcher
    or Steam's "Launching" window in front first doesn't end it; at most 90
    seconds), and a button ends it. If a game's window comes up behind the home
    screen, it is brought to the front (with the animation off too);
    **Splash screen** shown while Game Mode starts: **Ring** (the default; an arc
    turning under the name), **Sweep** (a light band across the name over a
    filling line), **Glow** (a slowly breathing colour pool behind it),
    **Controller** (an outline that draws itself above it) or **Dots** (three
    pulsing dots); changing it shows a 3-second preview;
    **Live picture of the game** on the Resume card on or off.
    All saved
    in `%LOCALAPPDATA%\Hearth\home.ini`.
- **Power** is a page of its own (Sleep, Hibernate, Restart, Shut down).
  Hibernate, Restart and Shut down need a second press of A, half a second or
  more after the first; Hibernate says "Turned off in Windows" until you run
  `powercfg /hibernate on` (as administrator). Sleep, Hibernate, Restart and
  Shut down wait once if Steam seems to be syncing cloud saves.
  - **Sleep when idle** (Never, 15 min to 3 hours; default Never): sleeps the PC
    when nobody has touched the keyboard, mouse or a controller for that long.
    A notice (over a game, else a toast) warns 30 s before. Never while a game
    is running; a stream from Sunshine / Moonlight counts as input. After a
    sleep the timer starts again.
  - **Sleep in** (15 min to 2 hours): a one-off countdown (to fall asleep to a
    video); touching things does not cancel it, set it to Not set to cancel.
  - A controller can't wake the PC from sleep (Windows doesn't wake on an
    XInput pad or its dongle): use the power button or a key.
- **Remote play** (Menu › Remote play): shows whether **Sunshine** (the
  streaming host Moonlight connects to) is installed and running and starts or
  stops it (if it runs as a Windows service it only shows that: stopping it
  needs administrator rights), and opens **Moonlight** to stream from another
  PC. Hearth installs and configures neither. Steam Remote Play is turned on in
  Steam's own settings.
- **Captures** (Menu › Captures): clips of the game through the **Xbox Game Bar**
  (Hearth does not record video itself: a second encoder would cost GPU time).
  **Save the last moments** sends Win+Alt+G (the Game Bar keeps the last 30 s when
  "Record in the background" is on in Windows), **Start or stop recording** sends
  Win+Alt+R, **Open the captures folder** shows Videos\Captures in Files, and the
  newest clips are listed: A plays one in the built-in player. If Game Bar
  captures are switched off in Windows, Hearth says so and presses nothing. A
  Steam game's Options also has **Controller layout** (Steam's own configurator).
- **Sound pack:** put `move.wav`, `select.wav` and `back.wav` (any of them, plain
  WAV under 2 MB) in `%LOCALAPPDATA%\Hearth\sounds` to replace the navigation tones.
- Quitting a game, or leaving Big Picture if Steam opens it, brings the home
  screen back.
- If the home screen closes, it is started again; if it closes 3 times in a
  minute, Big Picture is used instead until you sign in again.
- Set `[home] enabled = false` in the config to use Big Picture as before.

## Switching

| From | How |
|---|---|
| Keyboard | **Ctrl+Shift+F12** toggles Game Mode and Desktop (change `hotkey` in the config) |
| Controller | A Steam Guide-button chord that sends Ctrl+Shift+F12 (set up below) |
| Inside Steam | **Exit Big Picture** (or **Switch to Desktop**) twice within 15 s. Once only brings Big Picture back, so Game Mode never drops you on a bare desktop by accident (set `on_exit = "desktop"` to go straight there) |
| Desktop | Double-click the tray icon, or right-click it and pick **Return to Game Mode** |
| Start menu | **Hearth › Game Mode** / **Switch to Desktop** |

**Desktop switching** (Settings › Interface): *Minimize* (the default) puts the
home screen and Big Picture down when you go to the desktop. *Slide* puts Game
Mode on Windows' first virtual desktop, where you sign in (so there is no slide
at start), and going to the desktop slides to another one (made the first time
if there is none) and back again; a running game stays where it is. Windows
already open on desktop 1 stay behind the console. Switch to desktop is also in the in-game overlay. On the desktop the Xbox
button goes straight back into a running game, or to the home screen.
(Prototype: Windows has no public way to switch desktops, so Hearth presses
Win+Ctrl+Left / Right for you. Windows ignores those keys while an
administrator window is in front, e.g. the installer; Hearth keeps trying
for 30 seconds, so it lands as soon as that window goes.)

### Controller chord (costs nothing at runtime)

1. In Big Picture: **Settings › Controller › Guide Button Chord Layout › Edit**.
2. Pick a button to hold with Guide (for example **Guide + Start**).
3. Set it to **Keyboard shortcut** › Ctrl + Shift + F12.

Optional: add `C:\Program Files\Hearth\hearth.exe` to Steam as a
non-Steam game, set its launch options to `--desktop`, and rename it
**Switch to Desktop**.

## Console-like start

- Hearth starts from a logon task, the moment you sign in (Windows holds back
  ordinary startup programs for several seconds).
- A Hearth splash screen covers the desktop, the taskbar and Steam's splash
  while Game Mode starts or Steam restarts, in the style picked in Settings ›
  Interface. It is drawn on a thread of its own and appears before anything else
  Hearth does at sign-in (even before reading its settings), on both
  virtual desktops during a slide; the home screen draws the same splash, on the
  same clock, for its first frames before fading in. Hearth and the home
  screen run at high priority until the home screen is up, and at sign-in Steam
  starts only once it is. It always lifts after 15 s (60 s at sign-in), so a
  Steam prompt that needs an answer is never hidden for long.
- To skip the Windows sign-in screen too, set up auto sign-in (see Manual steps).
- The PC maker's logo at power-on can't be hidden.

## Tray menu (Desktop only)

Return to Game Mode · Start in: Game Mode / Desktop · Open log folder · Exit Hearth
(Exit shows the taskbar and stops Hearth until your next sign-in.)

## If something goes wrong

- **Ctrl+Alt+Del › Task Manager** always works.
- **Start › Hearth › Restore taskbar (emergency)**, or run
  `"C:\Program Files\Hearth\hearth.exe" --restore`. It shows the taskbar
  and stops Hearth. It works on its own, with nothing else installed.
- If Steam closes in Game Mode it is restarted. If it closes 3 times within 60 s,
  Hearth gives up, switches to the desktop and shows a notification.
- Log: `%LOCALAPPDATA%\Hearth\hearth.log` (tray › Open log folder).
  Install and uninstall logs: `%ProgramData%\Hearth\setup.log` and `uninstall.log`.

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
```

### Checking the Big Picture window

Hearth recognises Big Picture by its window title (owned by `steam.exe` or
`steamwebhelper.exe`). If switching or "Exit Big Picture" detection doesn't work after
a Steam update, open Big Picture and run `hearth.exe --probe`. It lists Steam's
windows in the log; put the right title (or class) under `[steam]`.

## What the installer changes

Every value is backed up before it changes and restored on uninstall.

Machine (`%ProgramData%\Hearth\backup.json`):

- Hardware-accelerated GPU scheduling on (`HwSchMode = 2`, needs a reboot)
- High performance power plan
- Autostart at sign-in: a scheduled task `\Hearth` (logon trigger, every user,
  not elevated). If the task can't be created it falls back to `HKLM\...\Run\Hearth`
- Network helper: a scheduled task `\Hearth Network` that any user may start; it
  runs `hearth.exe --apply-network` as SYSTEM and applies one request written by
  the home screen to `%ProgramData%\Hearth\network` (IP address, DNS, or a saved
  Wi-Fi network’s auto-connect / forget). Every value is checked (addresses, subnet,
  gateway on the same network, network names without quotes) and it runs only fixed
  `netsh` commands; its log is `%ProgramData%\Hearth\network.log`. Any program
  running as you could ask it for these same changes. Removed on uninstall.

Per user, at first sign-in (`%LOCALAPPDATA%\Hearth\backup.json`):

- Optimizations for windowed games (`SwapEffectUpgradeEnable=1` added to
  `DirectXUserGlobalSettings`; other entries such as Auto HDR are kept)
- Windows Game Mode on (`AutoGameModeEnabled = 1`)
- Game Bar no longer opens on the controller's Xbox button
  (`HKCU\Software\Microsoft\GameBar\UseNexusForGameBarEnabled = 0`): Hearth
  uses that button for Home. Win+G still opens Game Bar. Restored on uninstall.
- Two HDR profiles, `Hearth HDR A.icm` and `B.icm`, in
  `%SystemRoot%\System32\spool\drivers\color` (writable by users so the
  sliders can update them); removed on uninstall. They only become your HDR
  default when you use HDR calibration.

Optional, **Quieter sign-in** (an installer tick box, for PCs with auto sign-in):

- No "Welcome" / status text while signing in (`HKLM\...\Policies\System\DisableStatusMessages = 1`)
- A plain background instead of the lock-screen picture (`HKLM\SOFTWARE\Policies\Microsoft\Windows\System\DisableLogonBackgroundImage = 1`)

Both are backed up in the machine `backup.json` and restored on uninstall, or
when you reinstall without the tick box.

Optional, **Start before the desktop appears** (an installer tick box): adds
Hearth to Winlogon's `Userinit` list
(`HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon`), so the splash
is up before Explorer starts and the desktop never shows. Only Hearth's
own entry is added or removed, and only when the value starts with
`userinit.exe`; uninstalling, or reinstalling without the tick box, takes it
out again. The logon task still runs too; that second copy finds the first
and exits.

A System Restore point is made before installing (if System Restore is on).

## Manual steps (deliberately not automated)

- **Startup apps:** Settings › Apps › Startup. Turn off what you don't need in Game Mode.
- **Auto sign-in (optional):** use [Sysinternals Autologon](https://learn.microsoft.com/sysinternals/downloads/autologon),
  which stores the password as an LSA secret. Never put a plaintext password in the registry.
- **AMD Adrenalin:** per-game profiles, FSR 4, FreeSync and 10-bit colour stay in Adrenalin;
  the global settings above are also in Quick access › Performance.
- **Spinning dots before sign-in:** that screen is the Windows boot animation. It
  can be turned off with `bcdedit /set {current} bootuxdisabled on` (as
  administrator). Hearth doesn't do this for you: with BitLocker on, a
  boot-configuration change can make Windows ask for the recovery key.
- **Steam:** Settings › Interface › "Start Steam in Big Picture Mode" isn't needed;
  Hearth starts Steam with `-gamepadui` itself.

## Portable version

`dist\Hearth-Portable-<version>.zip` holds just the home screen
(`Hearth Portable.exe`) and a short README. Unzip it anywhere and run it:
nothing is installed and nothing in Windows is changed. Without the session
manager it does not start at sign-in, cover the desktop or hide the taskbar;
Menu › **Minimize to desktop** minimises it (the Xbox button brings it back),
Menu › **Quit Hearth** closes it, Desktop switching (Slide) is not offered,
and HDR calibration appears only if the installed version has set it up.
Settings and art are shared with an installed copy in
`%LOCALAPPDATA%\Hearth`. Only one home screen runs at a time: stop the
installed Hearth (`hearth.exe --stop-all`) before running the portable one.

## Upgrading from ConsoleMode

Run the Hearth installer over a ConsoleMode install. It stops ConsoleMode,
installs Hearth to `C:\Program Files\Hearth`, then `hearth.exe --migrate-legacy`
swaps the Userinit entry (one write, so sign-in never points at a missing
program), moves `%ProgramData%\ConsoleMode` and every user's
`%LOCALAPPDATA%\ConsoleMode` and `Pictures\ConsoleMode` to Hearth's folders,
and deletes the old scheduled tasks, Run value and HDR profile names. Only when
that succeeded is the old program folder, Start menu group and Apps entry
removed. The portable version moves the settings folder the first time it runs.

## Uninstall

Settings › Apps › Hearth › Uninstall. It stops Hearth in every signed-in
session, restores every backed-up value for the machine and for every user
(including users who are signed out), and tells you to reboot so GPU scheduling
reverts. Config and logs are kept unless you choose to remove them.

If the uninstaller can't run (for example in Safe Mode), from an admin PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File "C:\Program Files\Hearth\Uninstall-Hearth.ps1"
```

Add `-RemoveData` to delete config, backups and logs too. The System Restore point
from install time is the last resort.

## Building

```powershell
cargo test --release --workspace
cargo build --release --workspace
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\hearth.iss
```

The installer is written to `dist\Hearth-Setup-<version>.exe`, with the
version from `AppVersion` in `installer\hearth.iss`.
