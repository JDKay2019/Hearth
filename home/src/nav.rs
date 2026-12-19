//! Input: controller moves (nav), mouse and keyboard turned into moves.

use super::*;

/// The game card: art, Play, play time and achievements for one game (A on a game).
/// The mouse in one window this frame: hovering (after it moved) selects,
/// a click chooses.
#[derive(Clone, Copy, Default)]
pub(crate) struct Mouse {
    pub(crate) pos: Option<Pos2>,
    pub(crate) moved: bool,
    pub(crate) clicked: bool,
}

impl Mouse {
    pub(crate) fn read(ctx: &egui::Context) -> Mouse {
        ctx.input(|i| Mouse { pos: i.pointer.hover_pos(), moved: i.pointer.delta() != Vec2::ZERO, clicked: i.pointer.primary_clicked() })
    }
    pub(crate) fn over(&self, r: Rect) -> bool {
        self.pos.is_some_and(|p| r.contains(p))
    }
    pub(crate) fn hover(&self, r: Rect) -> bool {
        self.moved && self.over(r)
    }
    pub(crate) fn click(&self, r: Rect) -> bool {
        self.clicked && self.over(r)
    }
}

/// What clicking a button hint does.
pub(crate) fn hint_nav(glyph: &str) -> Option<Nav> {
    match glyph {
        "A" => Some(Nav::Accept),
        "B" => Some(Nav::Back),
        "X" => Some(Nav::X),
        "Y" => Some(Nav::Y),
        "\u{2261}" => Some(Nav::Menu),
        "" => Some(Nav::Quick),
        "LB" => Some(Nav::PrevTab),
        "RB" => Some(Nav::NextTab),
        "LT" => Some(Nav::PrevSection),
        "RT" => Some(Nav::NextSection),
        _ => None,
    }
}

pub(crate) fn mouse_clicked(ui: &egui::Ui, r: Rect, id: Id) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    if resp.has_focus() {
        resp.surrender_focus();
    }
    resp.clicked() && ui.input(|i| i.pointer.any_click())
}

impl App {
    pub(crate) fn nav(&mut self, n: Nav) {
        if self.ov_closing.is_some() {
            return; // the overlay is sliding away
        }
        // Y finds games on the home screen's rows; everywhere else it is Menu, as before.
        let n = if n == Nav::Y && !self.finds() { Nav::Menu } else { n };
        sound::nav(n);
        if self.chat_open() {
            self.chat_nav(n);
            return;
        }
        if self.overlay {
            if let Some(page) = self.menu.as_ref().map(|m| m.page) {
                if matches!(n, Nav::PrevTab | Nav::NextTab) {
                    let (i, len) = (ov_section(page), OV_SECTIONS.len());
                    let j = if n == Nav::NextTab { (i + 1) % len } else { (i + len - 1) % len };
                    self.open_page(OV_SECTIONS[j].0);
                    return;
                }
                if page == Page::Guide {
                    self.guide_nav(n);
                    return;
                }
                if page == Page::Achievements {
                    match n {
                        Nav::Up => self.ov_ach_sel = self.ov_ach_sel.saturating_sub(1),
                        Nav::Down => self.ov_ach_sel += 1,
                        Nav::Back | Nav::Home | Nav::Menu => self.menu = None,
                        _ => {}
                    }
                    return;
                }
            }
        }
        if let Some(m) = &mut self.menu {
            let list = page_items(m.page, &self.qs, &self.netui, &self.settings);
            m.sel = m.sel.min(list.len().saturating_sub(1));
            match n {
                Nav::Up => {
                    m.sel = (m.sel + list.len() - 1) % list.len();
                    while list[m.sel].action == Action::Caption {
                        m.sel = (m.sel + list.len() - 1) % list.len();
                    }
                    m.confirm = None;
                }
                Nav::Down => {
                    m.sel = (m.sel + 1) % list.len();
                    while list[m.sel].action == Action::Caption {
                        m.sel = (m.sel + 1) % list.len();
                    }
                    m.confirm = None;
                }
                Nav::Left | Nav::Right => {
                    let a = list[m.sel].action;
                    if a.adjustable() {
                        self.adjust(a, if n == Nav::Right { 1 } else { -1 });
                    }
                }
                Nav::Back => self.go_back(),
                Nav::PrevTab | Nav::NextTab | Nav::X | Nav::Y | Nav::PrevSection | Nav::NextSection => {}
                // View: Quick Settings open and close; the Xbox button closes any page.
                Nav::Quick if matches!(m.page, Page::Quick | Page::Wifi | Page::Bluetooth | Page::BtPair) => self.menu = None,
                Nav::Quick => self.open_page(Page::Quick),
                Nav::Home => {
                    if m.page == Page::KeepVideo {
                        self.revert_video();
                    }
                    self.menu = None;
                }
                // The menu button closes the menu from any page (a trial mode reverts).
                Nav::Menu => {
                    if m.page == Page::KeepVideo {
                        self.revert_video();
                    }
                    self.menu = None;
                }
                Nav::Accept => {
                    let item = &list[m.sel];
                    let armed = m.confirm.is_some_and(|(i, at)| i == m.sel && at.elapsed() >= CONFIRM_DELAY);
                    match item.action {
                        Action::Open(p) => self.open_page(p),
                        Action::Back => self.go_back(),
                        Action::Close => self.menu = None,
                        Action::Resume => self.menu = None,
                        // Back to the game, which is captured once it is in front.
                        Action::Screenshot => {
                            self.menu = None;
                            self.screenshot(Duration::from_millis(800));
                        }
                        Action::GoHome => {
                            self.menu = None;
                            self.overlay = false;
                            if self.dry_run {
                                self.toast("Dry run: would go to the home screen".into());
                            } else {
                                system::manager("--home");
                            }
                        }
                        Action::ApplyVideo => self.apply_video(),
                        Action::ApplyProject => self.apply_project(),
                        Action::TileAddGame => {
                            self.menu = None;
                            if let Some(a) = self.sections.selected_app().cloned() {
                                self.add_own_game(&a.name, &format!("app:{}", a.id));
                            }
                        }
                        Action::TileOpen => {
                            self.menu = None;
                            if let Some(a) = self.sections.selected_app().cloned() {
                                self.open_tile(sections::Tile::App(a));
                            }
                        }
                        Action::TileClose => {
                            self.menu = None;
                            match self.sections.selected_app().and_then(|a| self.sections.window_of(a).map(|w| (a.name.clone(), w.hwnd))) {
                                Some((name, _)) if self.dry_run => self.toast(format!("Test run: would close {name}")),
                                Some((name, h)) => {
                                    shell::close_window(h);
                                    self.sections.recheck_open();
                                    self.toast(format!("Closing {name}"));
                                }
                                None => self.toast("That app isn't open now".into()),
                            }
                        }
                        Action::OpenItem(i) => {
                            self.settings.open_pick = i as usize;
                            self.open_page(Page::OpenOne);
                        }
                        Action::FriendItem(i) => {
                            self.settings.friend = friend_list().get(i as usize).cloned();
                            if self.settings.friend.is_some() {
                                self.open_page(Page::Friend);
                            }
                        }
                        Action::FriendJoin => {
                            let Some(f) = self.settings.friend.clone() else { return };
                            self.open_steam_link(&f.join_link().unwrap_or_default(), &format!("Joining {}\u{2019}s game", f.name));
                        }
                        Action::FriendMessage => {
                            let Some(f) = self.settings.friend.clone() else { return };
                            let id = (f.id.parse::<u64>().unwrap_or(0) & 0xFFFF_FFFF) as u32;
                            if steamchat::friend(id).is_some() {
                                self.open_chat(id);
                            } else {
                                self.chat_signin = true;
                                self.want_chat_engine = true;
                            }
                        }
                        Action::FriendSignIn => {
                            self.chat_signin = true;
                            self.want_chat_engine = true;
                        }
                        Action::FriendProfile => {
                            if let Some(f) = self.settings.friend.clone() {
                                self.open_web(format!("https://steamcommunity.com/profiles/{}", f.id));
                            }
                        }                        Action::GuideKeyState | Action::GuideSize => {}
                        a @ (Action::GuideKeyPaste | Action::GuideKeyType) => self.guide_key_action(a),
                        Action::GuideKeyRemove if armed => {
                            m.confirm = None;
                            self.guide_key_action(Action::GuideKeyRemove);
                        }
                        Action::FriendKey => {
                            // A key copied from Steam's page fills itself in.
                            let copied = shell::clipboard_text().map(|t| t.trim().to_string()).filter(|t| friends::valid_key(t)).unwrap_or_default();
                            self.open_prompt(PromptKind::SteamKey, copied);
                        }
                        Action::FriendKeyRemove => {
                            if self.dry_run {
                                self.toast("Test run: the key stays".into());
                            } else {
                                friends::remove_key();
                                self.toast("Steam key removed".into());
                            }
                        }
                        Action::FriendRefresh => {
                            let c = self.ctx.clone();
                            friends::refresh(true, move || c.request_repaint());
                        }
                        Action::OpenSwitch => self.open_switch(),
                        Action::GogAccount => {
                            if gog::signed_in() {
                                self.open_page(Page::GogAccount);
                            } else {
                                self.gog_sign_in();
                            }
                        }
                        Action::SteamAccount => {
                            if steamcmd::signed_in() {
                                self.open_page(Page::SteamAccount);
                            } else {
                                self.steam_sign_in();
                            }
                        }
                        Action::SteamSignOut if self.dry_run => self.toast("Test run: SteamCMD stays signed in".into()),
                        Action::SteamSignOut => {
                            steamcmd::sign_out();
                            self.toast("SteamCMD signed out".into());
                            self.menu = Some(Menu::at(Page::Launchers, 0));
                        }
                        Action::SteamPause | Action::SteamResume | Action::SteamCancel => {
                            self.menu = None;
                            let Some((id, name)) = self.settings.steam_pick.clone() else { return };
                            match item.action {
                                _ if self.dry_run => self.toast(format!("Test run: {name}'s install is left as it is")),
                                Action::SteamPause => {
                                    steamcmd::pause(id);
                                    self.toast(format!("{name} paused; A on it resumes"));
                                }
                                Action::SteamResume => {
                                    steamcmd::install(id, &name);
                                    self.toast(format!("Installing {name}"));
                                }
                                _ => {
                                    steamcmd::cancel(id);
                                    self.toast(format!("{name}'s install cancelled; its files are deleted"));
                                }
                            }
                        }
                        Action::GogSignOut if self.dry_run => self.toast("Test run: you stay signed in to GOG".into()),
                        Action::GogSignOut => {
                            gog::sign_out();
                            self.toast("Signed out of GOG".into());
                            self.menu = Some(Menu::at(Page::Launchers, 0));
                            self.refresh();
                        }
                        Action::GogPause | Action::GogResume | Action::GogCancel => {
                            self.menu = None;
                            let Some((id, name)) = self.settings.gog_pick.clone() else { return };
                            match item.action {
                                _ if self.dry_run => self.toast(format!("Test run: {name}'s install is left as it is")),
                                Action::GogPause => {
                                    gog::pause(&id);
                                    self.toast(format!("{name} paused; A on it resumes"));
                                }
                                Action::GogResume => {
                                    gog::install(&id, &name);
                                    self.toast(format!("Installing {name}"));
                                }
                                _ => {
                                    gog::cancel(&id);
                                    self.toast(format!("{name}'s install cancelled; its files are deleted"));
                                }
                            }
                        }
                        Action::DlItem(i) => {
                            let Some(r) = self.settings.dl_rows.get(i as usize).cloned() else { return };
                            match r.source {
                                downloads::Source::Gog => {
                                    self.settings.gog_pick = Some((r.id, r.name));
                                    self.open_page(Page::GogDownload);
                                }
                                downloads::Source::SteamCmd => {
                                    self.settings.steam_pick = Some((r.id.parse().unwrap_or(0), r.name));
                                    self.open_page(Page::SteamDownload);
                                }
                                downloads::Source::Steam => self.toast(format!("Steam downloads {} itself; pause it in Steam's Downloads", r.name)),
                            }
                        }
                        Action::NotifClear => {
                            notifs::clear();
                            self.settings.notif_rows.clear();
                            self.menu = Some(Menu::at(Page::Notifications, 0));
                        }
                        Action::DlPauseAll | Action::DlResumeAll => {
                            if self.dry_run {
                                self.toast("Test run: the downloads are left as they are".into());
                            } else {
                                let pause = item.action == Action::DlPauseAll;
                                for r in self.settings.dl_rows.clone() {
                                    match (r.source, pause) {
                                        (downloads::Source::Gog, true) if r.active => gog::pause(&r.id),
                                        (downloads::Source::Gog, false) if !r.active => gog::install(&r.id, &r.name),
                                        (downloads::Source::SteamCmd, true) if r.active => steamcmd::pause(r.id.parse().unwrap_or(0)),
                                        (downloads::Source::SteamCmd, false) if !r.active => steamcmd::install(r.id.parse().unwrap_or(0), &r.name),
                                        _ => {}
                                    }
                                }
                                self.toast(if pause { "Downloads paused".into() } else { "Downloads resumed".into() });
                            }
                        }
                        Action::MusicPlay | Action::MusicNext | Action::MusicPrev => {
                            let c = match item.action {
                                Action::MusicNext => media::Cmd::Next,
                                Action::MusicPrev => media::Cmd::Previous,
                                _ => media::Cmd::PlayPause,
                            };
                            if self.dry_run {
                                self.toast("Test run: the music is left as it is".into());
                            } else {
                                media::send_async(c);
                            }
                        }
                        Action::GameHide => {
                            self.menu = None;
                            self.hide_game(self.settings.game_pick);
                        }
                        Action::GameRename => {
                            let id = self.settings.game_pick;
                            self.menu = None;
                            self.card_last = self.card.take();
                            let name = own::find(id).map(|a| a.name).unwrap_or_default();
                            self.open_prompt(PromptKind::GameName(id), name);
                        }
                        Action::GameRemove => {
                            let id = self.settings.game_pick;
                            self.menu = None;
                            self.card_last = self.card.take();
                            let name = own::find(id).map(|a| a.name).unwrap_or_default();
                            own::remove(id);
                            self.refresh();
                            self.toast(format!("{name} removed from Your games"));
                        }
                        Action::GameUninstall => {
                            self.menu = None;
                            self.uninstall_game(self.settings.game_pick);
                        }
                        Action::GameSteamCmd => {
                            self.menu = None;
                            let id = self.settings.game_pick;
                            if let Some(g) = self.all_games.iter().find(|g| g.appid == id).cloned() {
                                self.steamcmd_install(id, &g.name);
                            }
                        }
                        Action::Unhide(i) => {
                            if let Some((id, name)) = self.settings.hidden_list.get(i as usize).cloned() {
                                self.hidden.remove(&id);
                                if !self.dry_run {
                                    prefs::set_hidden(&self.hidden);
                                }
                                self.settings.hidden_list.retain(|(x, _)| *x != id);
                                self.apply_filter();
                                self.toast(format!("{name} is back in the library"));
                            }
                        }
                        Action::OpenClose => self.open_close(),
                        Action::CloseGame => {
                            self.read_open_now();
                            match self.settings.open_now.iter().position(|o| o.game) {
                                Some(i) => {
                                    self.settings.open_pick = i;
                                    self.open_close();
                                }
                                None => self.toast("No game is running".into()),
                            }
                        }
                        Action::TileCat(i) => {
                            if let (Some(a), Some(c)) = (self.sections.selected_app().cloned(), sections::CATEGORIES.get(i as usize)) {
                                self.sections.set_category(&a, c);
                                self.toast(format!("{} moved to {c}", a.name));
                            }
                            self.menu = None;
                        }
                        Action::MakePrimary => self.make_primary(),
                        Action::KeepVideo => self.keep_video(),
                        Action::RevertVideo => self.revert_video(),
                        Action::HdrReset => self.hdr_reset(),
                        Action::AmdApply => self.amd_apply(),
                        Action::CpuApply => self.cpu_apply(),
                        a if a.adjustable() => self.adjust(a, 1),
                        a @ (Action::Info | Action::Note | Action::WifiNet(_) | Action::WifiRescan | Action::BtFound(_) | Action::NetAdapter(_) | Action::NetRow(_) | Action::NetField(_) | Action::NetSaved(_)) => self.quick_action(a),
                        _ if item.confirm && !armed => {
                            // First press (or a repeat within 500 ms): only arm.
                            if m.confirm.map(|(i, _)| i) != Some(m.sel) {
                                m.confirm = Some((m.sel, Instant::now()));
                            }
                        }
                        a @ (Action::BtDevice(_) | Action::NetApply | Action::NetForget) => self.quick_action(a),
                        a @ (Action::ListOpen(_) | Action::ListNew | Action::ListDel(_) | Action::ColToggle(_) | Action::ColNew | Action::GameShots) => self.list_action(a),
                        Action::StatRow(_) => {}
                        a => self.run_action(a),
                    }
                }
            }
            return;
        }
        match self.view {
            View::Files => {
                if let Some(v) = &mut self.viewer {
                    match v.nav(n) {
                        viewer::Out::None => {}
                        viewer::Out::Close(p) => {
                            self.viewer = None;
                            if let Some(name) = p.file_name() {
                                if let Some(f) = &mut self.files {
                                    f.select_name(&name.to_string_lossy());
                                }
                            }
                        }
                        viewer::Out::External(p) => self.open_external(&p),
                    }
                    return;
                }
                let o = self.files.as_mut().map_or(files::Out::Close, |f| f.nav(n));
                self.files_out(o);
                return;
            }
            View::Apps => {
                let o = self.apps.as_mut().map_or(apps::Out::Close, |a| a.nav(n));
                self.apps_out(o);
                return;
            }
            View::Store => {
                let owned = self.owned_fn();
                let o = self.stores.get_mut(&self.shop).map_or(store::Out::Close, |st| st.nav(n, &owned));
                self.store_out(o);
                return;
            }
            View::Home => {}
        }
        // Bumpers: sections (Games, Apps, Media, Store); triggers: the tabs.
        if matches!(n, Nav::PrevTab | Nav::NextTab) && self.card.is_none() {
            let ctx = self.ctx.clone();
            self.sections.switch(&ctx, if n == Nav::NextTab { 1 } else { -1 });
            return;
        }
        if self.sections.section != sections::Section::Games && self.top.is_none() && self.card.is_none() {
            match n {
                Nav::Menu if self.sections.selected_app().is_some() => {
                    self.settings.tile_open = self.sections.selected_app().is_some_and(|a| self.sections.window_of(a).is_some());
                    self.menu = Some(Menu::at(Page::TileOptions, 0));
                }
                Nav::Menu | Nav::Back => self.menu = Some(Menu::at(Page::Main, 0)),
                Nav::Quick => self.open_page(Page::Quick),
                Nav::Home => {
                    if !self.resume_game() {
                        self.sections.section = sections::Section::Games;
                    }
                }
                n => match self.sections.nav(n) {
                    sections::Out::None => {}
                    sections::Out::Top => self.top = Some(0),
                    sections::Out::Open(t) => self.open_tile(t),
                },
            }
            return;
        }
        if self.pick.is_some() && self.menu.is_none() && self.card.is_none() && !self.overlay && self.pick_nav(n) {
            return;
        }
        if self.card.is_some() {
            self.card_nav(n);
            return;
        }
        match n {
            // Focus in the top bar's status icons.
            _ if self.top.is_some() => {
                match n {
                    Nav::Down | Nav::Back => self.top = None,
                    Nav::Accept => self.open_page(Page::Quick),
                    Nav::Left | Nav::Right => {}
                    Nav::Menu => self.menu = Some(Menu::at(Page::Main, 0)),
                    Nav::Quick => self.open_page(Page::Quick),
                    Nav::Home => self.top = None,
                    Nav::PrevSection => self.switch_filter(-1),
                    Nav::NextSection => self.switch_filter(1),
                    Nav::Up | Nav::X | Nav::PrevTab | Nav::NextTab | Nav::Y => {}
                }
            }
            Nav::Y => self.open_find(),
            Nav::Back if self.find.searching() => self.clear_search(),
            // Up and Down move between rows; Up from the first: the status icons by the clock.
            Nav::Up => {
                if !self.move_row(-1, false) {
                    self.top = Some(0);
                }
            }
            Nav::Down => {
                self.move_row(1, false);
            }
            Nav::X => {
                if let Some(id) = self.games.get(self.sel).map(|g| g.appid) {
                    self.toggle_favourite(id);
                }
            }
            Nav::Left => self.sel = self.sel.saturating_sub(1),
            Nav::Right => {
                if self.sel + 1 < self.games.len() {
                    self.sel += 1;
                }
            }
            Nav::Accept => self.open_card(),
            Nav::Menu | Nav::Back => self.menu = Some(Menu::at(Page::Main, 0)),
            Nav::Quick => self.open_page(Page::Quick),
            // The Xbox button on the home screen: back into a running game,
            // else to the first game.
            Nav::Home => {
                if self.resume_game() {
                    return;
                }
                if self.find.searching() {
                    self.clear_search();
                }
                if self.filter.is_some() || self.fav_tab || self.missing_tab || !self.recent_tab || self.list_tab != 0 {
                    self.list_tab = 0;
                    self.missing_tab = false;
                    self.filter = None;
                    self.fav_tab = false;
                    self.recent_tab = true;
                    self.games.clear();
                    self.apply_filter();
                }
                self.sel = 0;
            }
            Nav::PrevSection => self.switch_filter(-1),
            Nav::NextSection => self.switch_filter(1),
            Nav::PrevTab | Nav::NextTab => {}
        }
    }

    /// Right click: back. The wheel: up and down, a step per notch.
    pub(crate) fn mouse_navs(&mut self, ctx: &egui::Context) -> Vec<Nav> {
        let (back, dy) = ctx.input(|i| {
            let dy: f32 = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                        egui::MouseWheelUnit::Line => delta.y * 40.0,
                        egui::MouseWheelUnit::Page => delta.y * 400.0,
                        egui::MouseWheelUnit::Point => delta.y,
                    }),
                    _ => None,
                })
                .sum();
            (i.pointer.secondary_clicked(), dy)
        });
        let mut v = Vec::new();
        if back {
            v.push(Nav::Back);
        }
        self.wheel += dy;
        while self.wheel >= 40.0 {
            self.wheel -= 40.0;
            v.push(Nav::Up);
        }
        while self.wheel <= -40.0 {
            self.wheel += 40.0;
            v.push(Nav::Down);
        }
        if dy == 0.0 && self.wheel.abs() < 40.0 {
            self.wheel *= 0.9; // a part-notch fades
        }
        v
    }

    pub(crate) fn keyboard(&self, ctx: &egui::Context) -> Vec<Nav> {
        // Steam's desktop controller layout turns the D-pad into arrow keys;
        // skip keys that arrive right after real controller input.
        if self.pad.recently_used(250) {
            return Vec::new();
        }
        // In a text box Backspace deletes (also the controller keyboard's X); only Escape cancels.
        let typing = self.prompt.is_some() || self.entry.is_some();
        ctx.input(|i| {
            let mut v = Vec::new();
            for (k, n) in [
                (Key::ArrowLeft, Nav::Left),
                (Key::ArrowRight, Nav::Right),
                (Key::ArrowUp, Nav::Up),
                (Key::ArrowDown, Nav::Down),
                (Key::Enter, Nav::Accept),
                (Key::Space, Nav::Accept),
                (Key::Escape, Nav::Back),
                (Key::Backspace, Nav::Back),
                (Key::Tab, Nav::Menu),
                (Key::F1, Nav::Menu),
                (Key::F2, Nav::Quick),
                (Key::PageUp, Nav::PrevTab),
                (Key::PageDown, Nav::NextTab),
                (Key::Q, Nav::PrevTab),
                (Key::E, Nav::NextTab),
                (Key::Z, Nav::PrevSection),
                (Key::C, Nav::NextSection),
                (Key::X, Nav::X),
                (Key::Y, Nav::Y),
            ] {
                if i.key_pressed(k) && !(typing && k == Key::Backspace) {
                    v.push(n);
                }
            }
            v
        })
    }
}
