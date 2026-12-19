//! Files, Store and Apps views, prompts (text boxes and confirmations), toasts.

use super::*;

impl App {
    pub(crate) fn open_files(&mut self) {
        match &mut self.files {
            Some(f) => {
                f.load_places(); // the Screenshots folder may be new
                f.reload();
            }
            None => self.files = Some(files::Files::new()),
        }
        self.view = View::Files;
        self.top = None;
    }

    pub(crate) fn open_store(&mut self, shop: store::Shop) {
        let ctx = self.ctx.clone();
        self.shop = shop;
        self.stores.entry(shop).or_insert_with(|| store::Store::new(&ctx, shop)).opened();
        self.view = View::Store;
        self.top = None;
    }

    /// The library game a store knows by `key` (see `store::Detail::own_key`).
    pub(crate) fn store_game(&self, shop: store::Shop, key: &str) -> Option<&Game> {
        self.all_games.iter().find(|g| store_key(shop, g).is_some_and(|k| k == key) || (store_key(shop, g).is_some() && store::name_key(&g.name) == key))
    }

    /// Owned games for the store showing: Some(installed).
    pub(crate) fn owned_fn(&self) -> impl Fn(&str) -> Option<bool> + use<> {
        let shop = self.shop;
        // By key, and by name (`store::name_key`).
        let mut owned: HashMap<String, bool> = HashMap::new();
        for g in self.all_games.iter().filter(|g| store_key(shop, g).is_some()) {
            owned.insert(store::name_key(&g.name), g.installed);
            owned.insert(store_key(shop, g).unwrap_or_default(), g.installed);
        }
        move |k| owned.get(k).copied()
    }

    pub(crate) fn store_out(&mut self, o: store::Out) {
        match o {
            store::Out::None => {}
            store::Out::Close => self.view = View::Home,
            store::Out::Menu => self.menu = Some(Menu::at(Page::Main, 0)),
            store::Out::Search => self.open_prompt(PromptKind::StoreSearch, String::new()),
            store::Out::Buy { name, link } => {
                let app = if self.shop == store::Shop::Microsoft { "the Microsoft Store" } else { self.shop.name() };
                if link.starts_with("http") && webview::available() {
                    // GOG: its page in the built-in browser.
                    self.web_url = Some(link);
                    self.want_web = true;
                } else if link.is_empty() {
                    self.toast(format!("{name} has no store page"));
                } else if self.dry_run {
                    self.toast(format!("Test run: would open {name} in {app}"));
                } else if shell::open(&link, None) {
                    remote::expect_app();
                    self.toast(format!("Opening {name} in {app}\u{2026}"));
                } else {
                    self.toast(format!("Couldn't reach {app}"));
                }
            }
            store::Out::Library(key) => {
                let Some(g) = self.store_game(self.shop, &key).cloned() else { return };
                let id = g.appid;
                self.view = View::Home;
                self.sections.section = sections::Section::Games;
                if let Some(i) = self.games.iter().position(|x| x.appid == id) {
                    self.sel = i;
                }
                self.card = Some(Card { appid: g.appid, info: None, rx: achievements::load(&g, self.ctx.clone()), sel: 0 });
                self.card_since = Instant::now();
            }
        }
    }

    pub(crate) fn open_apps(&mut self) {
        let ctx = self.ctx.clone();
        self.apps.get_or_insert_with(|| apps::Apps::new(&ctx)).opened(&ctx);
        self.view = View::Apps;
        self.top = None;
    }

    pub(crate) fn files_out(&mut self, o: files::Out) {
        match o {
            files::Out::None => {}
            files::Out::Close => self.view = View::Home,
            files::Out::Open(p) => self.open_file(&p),
            files::Out::Options => self.menu = Some(Menu::at(Page::FileActions, 0)),
        }
    }

    /// A file chosen in Files: pictures in our viewer, videos / music / PDFs /
    /// text in the built-in page view, anything else in its usual app.
    pub(crate) fn open_file(&mut self, p: &std::path::Path) {
        if viewer::is_picture(p) {
            self.viewer = Some(viewer::Viewer::new(&self.ctx, p));
        } else if files::web_viewable(p) && webview::available() {
            self.web_url = Some(files::file_url(p));
            self.web_file = p.file_name().map(|n| n.to_string_lossy().into_owned());
            self.want_web = true;
            remote::VIEWER.store(true, Ordering::Relaxed);
        } else {
            self.open_external(p);
        }
    }

    pub(crate) fn open_external(&mut self, p: &std::path::Path) {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if self.dry_run {
            self.toast(format!("Test run: would open {name}"));
        } else if shell::open(&p.to_string_lossy(), p.parent()) {
            remote::expect_app();
            self.toast(format!("Opening {name}\u{2026}"));
        } else {
            self.toast(format!("Nothing on this PC opens {name}"));
        }
    }

    pub(crate) fn apps_out(&mut self, o: apps::Out) {
        match o {
            apps::Out::None => {}
            apps::Out::Close => self.view = View::Home,
            apps::Out::Launch(a) => {
                if self.dry_run {
                    self.toast(format!("Test run: would open {}", a.name));
                } else if shell::open(&a.target(), None) {
                    remote::expect_app();
                    self.toast(format!("Opening {}\u{2026}", a.name));
                } else {
                    self.toast(format!("Couldn't open {}", a.name));
                }
            }
            apps::Out::Switch(h) => {
                if self.dry_run {
                    self.toast("Test run: would switch to that app".into());
                } else {
                    shell::switch_to(h);
                }
            }
            apps::Out::Options => self.menu = Some(Menu::at(Page::AppActions, 0)),
            apps::Out::Menu => self.menu = Some(Menu::at(Page::Main, 0)),
        }
    }

    /// The Files view's Options page.
    pub(crate) fn file_action(&mut self, a: Action) {
        let Some(mut f) = self.files.take() else { return };
        let ctx = self.ctx.clone();
        let dry = self.dry_run;
        let sel = f.selected().map(|e| (e.path.clone(), e.name.clone()));
        let mut msg: Option<String> = None;
        let mut prompt: Option<(PromptKind, String)> = None;
        let mut out = files::Out::None;
        let mut add: Option<std::path::PathBuf> = None;
        const CHOOSE: &str = "Choose a file or folder first";
        match a {
            Action::FileOpen => out = f.accept(),
            Action::FileRename => match sel {
                Some((path, name)) => prompt = Some((PromptKind::Rename(path), name)),
                None => msg = Some(CHOOSE.into()),
            },
            Action::FileCopy | Action::FileCut => match sel {
                Some((path, name)) => {
                    let cut = a == Action::FileCut;
                    f.clip = Some((vec![path], cut));
                    msg = Some(format!("{} {name}: open another folder and choose Paste here", if cut { "Moving" } else { "Copying" }));
                }
                None => msg = Some(CHOOSE.into()),
            },
            Action::FilePaste => match f.clip.clone() {
                None => msg = Some("Nothing to paste: choose Copy or Move on something first".into()),
                Some((paths, cut)) => {
                    let dest = f.dir.clone();
                    if cut && paths.iter().all(|p| p.parent() == Some(dest.as_path())) {
                        msg = Some("It's already in this folder".into());
                    } else if dry {
                        msg = Some(format!("Test run: would {} it here", if cut { "move" } else { "copy" }));
                    } else {
                        if cut {
                            f.clip = None;
                        }
                        let first = paths.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                        let (what, ok) = if cut { ("move it here", "Moved") } else { ("copy it here", "Copied") };
                        f.run(&ctx, what.into(), move || if cut { shell::move_to(&paths, &dest) } else { shell::copy(&paths, &dest) }, ok.into(), first);
                    }
                }
            },
            Action::FileNewFolder => prompt = Some((PromptKind::NewFolder(f.dir.clone()), "New folder".into())),
            Action::FileDelete => match sel {
                Some((_, name)) if dry => msg = Some(format!("Test run: would move {name} to the Recycle Bin")),
                Some((path, name)) => f.run(&ctx, format!("move {name} to the Recycle Bin"), move || shell::recycle(&[path]), format!("{name} moved to the Recycle Bin"), None),
                None => msg = Some(CHOOSE.into()),
            },
            Action::FileAddGame => match sel {
                Some((path, _)) if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) => add = Some(path),
                _ => msg = Some("Choose a program (an .exe file) first".into()),
            },
            _ => {}
        }
        self.files = Some(f);
        if let Some(path) = add {
            let name = own::name_for_exe(&path);
            self.add_own_game(&name, &path.to_string_lossy());
        }
        self.files_out(out);
        if let Some(m) = msg {
            self.toast(m);
        }
        if let Some((kind, text)) = prompt {
            self.open_prompt(kind, text);
        }
    }

    pub(crate) fn open_prompt(&mut self, kind: PromptKind, text: String) {
        self.prompt = Some(Prompt { kind, text });
        remote::TYPING.store(true, Ordering::Relaxed);
        osk::show();
        if self.overlay {
            self.overlay_focus = 10; // the keyboard types into whatever is in front
        }
        system::log(&format!("keyboard: opened (in-game menu {})", self.overlay));
        // Only if it opened (it isn't started in test runs).
        self.prompt_osk = osk::visible();
    }

    pub(crate) fn close_prompt(&mut self) {
        if let Some(Prompt { kind: PromptKind::LibrarySearch, .. }) = self.prompt {
            // Cancelled: the search as it was.
            self.find.search = std::mem::take(&mut self.find.before);
            if self.find.searching() {
                self.games.clear();
                self.sel = 0;
                self.apply_filter();
            } else {
                self.clear_search();
            }
        }
        self.prompt = None;
        remote::TYPING.store(false, Ordering::Relaxed);
        osk::hide();
    }

    pub(crate) fn finish_prompt(&mut self) {
        let Some(pr) = self.prompt.take() else { return };
        if let PromptKind::Net(f) = pr.kind {
            let r = self.netui.draft.as_mut().map_or(Ok(()), |d| d.set_field(f, &pr.text));
            match r {
                Ok(()) => self.close_prompt(),
                Err(why) => {
                    self.toast(why.into());
                    self.prompt = Some(pr);
                }
            }
            return;
        }
        if let PromptKind::ChatMessage(id) = pr.kind {
            self.close_prompt();
            let text = pr.text.trim().to_string();
            if text.is_empty() {
                return;
            }
            if self.dry_run {
                self.toast("Test run: message not sent".into());
            } else if let Some(e) = &self.chat_engine {
                e.send(id, &text);
                self.chat_scroll = 0;
            }
            return;
        }
        if let PromptKind::SteamKey = pr.kind {
            let k = pr.text.trim().to_string();
            if !friends::valid_key(&k) {
                self.toast("A Steam Web API key is 32 letters and numbers".into());
                self.prompt = Some(pr);
                return;
            }
            self.close_prompt();
            if self.dry_run {
                self.toast("Test run: key not saved".into());
            } else if friends::set_key(&k) {
                let c = self.ctx.clone();
                friends::refresh(true, move || c.request_repaint());
                self.toast("Steam key added: loading your friends\u{2026}".into());
            } else {
                self.toast("The key couldn\u{2019}t be saved".into());
            }
            return;
        }
        if let PromptKind::GuideAsk = pr.kind {
            self.close_prompt();
            self.guide_typed(pr.text);
            return;
        }
        if let PromptKind::GuideKey = pr.kind {
            if self.guide_set_key(&pr.text) {
                self.close_prompt();
            } else {
                self.prompt = Some(pr);
            }
            return;
        }
        if let PromptKind::NewCollection(id) = pr.kind {
            self.close_prompt();
            self.new_collection(&pr.text, id);
            return;
        }
        if let PromptKind::GameName(id) = pr.kind {
            self.close_prompt();
            if !pr.text.trim().is_empty() {
                own::rename(id, &pr.text);
                self.refresh();
            }
            return;
        }
        if let PromptKind::LibrarySearch = pr.kind {
            self.close_prompt(); // (already taken: this keeps the search)
            self.find.search = pr.text.trim().to_string();
            if self.find.searching() {
                self.games.clear();
                self.sel = 0;
                self.apply_filter();
            } else {
                self.clear_search();
            }
            return;
        }
        if let PromptKind::StoreSearch = pr.kind {
            self.close_prompt();
            if let Some(st) = self.stores.get_mut(&self.shop) {
                st.search(&pr.text);
            }
            return;
        }
        let name = pr.text.trim().to_string();
        if let Some(why) = files::bad_name(&name) {
            self.toast(why.into());
            self.prompt = Some(pr);
            return;
        }
        self.close_prompt();
        let (from, to) = match &pr.kind {
            PromptKind::Rename(path) => (Some(path.clone()), path.with_file_name(&name)),
            PromptKind::NewFolder(dir) => (None, dir.join(&name)),
            PromptKind::Net(_) | PromptKind::StoreSearch | PromptKind::SteamKey | PromptKind::ChatMessage(_) | PromptKind::LibrarySearch | PromptKind::GameName(_) | PromptKind::NewCollection(_) | PromptKind::GuideAsk | PromptKind::GuideKey => return,
        };
        if from.as_ref() == Some(&to) {
            return;
        }
        let same_but_case = from.as_ref().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(&to.to_string_lossy()));
        if to.exists() && !same_but_case {
            self.toast(format!("There's already something called {name} here"));
            return;
        }
        if self.dry_run {
            self.toast(format!("Test run: would {} {name}", if from.is_some() { "rename it to" } else { "make the folder" }));
            return;
        }
        let r = match &from {
            Some(f) => std::fs::rename(f, &to),
            None => std::fs::create_dir(&to),
        };
        match r {
            Ok(()) => {
                if let Some(f) = &mut self.files {
                    f.reload();
                    f.select_name(&name);
                }
            }
            Err(e) => {
                system::log(&format!("files: {e}"));
                self.toast(format!("Couldn't {}", if from.is_some() { "rename it" } else { "make the folder" }));
            }
        }
    }

    /// The name box for Rename / New folder: centred over a dimmed screen.
    pub(crate) fn prompt_frame(&mut self, ui: &mut egui::Ui, screen: Rect, s: f32) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        // Searching the library: lightly dimmed, so the results show through.
        let dim = if matches!(self.prompt, Some(Prompt { kind: PromptKind::LibrarySearch, .. })) { 110 } else { 170 };
        p.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_premultiplied(0, 0, 0, dim));
        let panel = Rect::from_center_size(Pos2::new(screen.center().x - if self.menu.is_some() && !self.overlay { 180.0 * s } else { 0.0 }, // clear of a side menu
            screen.top() + 300.0 * s), Vec2::new((820.0 * s).min(screen.width() - 40.0 * s), 230.0 * s));
        p.rect_filled(panel, theme::radius(16.0 * s), theme::SURFACE);
        p.rect_stroke(panel, theme::radius(16.0 * s), Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
        let Some(pr) = &mut self.prompt else { return };
        let title = match pr.kind {
            PromptKind::Rename(_) => "Rename",
            PromptKind::NewFolder(_) => "New folder",
            PromptKind::SteamKey => "Steam Web API key",
            PromptKind::ChatMessage(_) => "Write a message",
            PromptKind::LibrarySearch => "Find a game",
            PromptKind::GameName(_) => "Game name",
            PromptKind::NewCollection(_) => "Collection name",
            PromptKind::GuideAsk => "Ask the guide",
            PromptKind::GuideKey => "API key",
            PromptKind::StoreSearch => match self.shop {
                store::Shop::Steam => "Search the Steam Store",
                store::Shop::Gog => "Search GOG",
                store::Shop::Microsoft => "Search the Microsoft Store",
            },
            PromptKind::Net(f) => match f {
                netui::F_IP => "IP address",
                netui::F_MASK => "Subnet mask",
                netui::F_GATEWAY => "Gateway (blank for none)",
                netui::F_DNS1 => "Preferred DNS server",
                _ => "Alternate DNS server (blank for none)",
            },
        };
        p.text(Pos2::new(panel.left() + 40.0 * s, panel.top() + 48.0 * s), Align2::LEFT_CENTER, title, FontId::proportional(30.0 * s), Color32::WHITE);
        let field = Rect::from_min_size(Pos2::new(panel.left() + 40.0 * s, panel.top() + 88.0 * s), Vec2::new(panel.width() - 80.0 * s, 56.0 * s));
        let resp = ui.put(field, egui::TextEdit::singleline(&mut pr.text).password(matches!(pr.kind, PromptKind::GuideKey)).font(FontId::proportional(28.0 * s)).align(egui::Align2::LEFT_CENTER));
        if !resp.has_focus() && !resp.lost_focus() {
            resp.request_focus();
        }
        p.text(Pos2::new(panel.left() + 40.0 * s, panel.bottom() - 40.0 * s), Align2::LEFT_CENTER, "RB Done     B Cancel", FontId::proportional(22.0 * s), theme::text_muted());
        let mut done: Option<bool> = None;
        if resp.lost_focus() {
            done = Some(ctx.input(|i| i.key_pressed(egui::Key::Enter)));
        }
        if self.prompt_osk && !osk::visible() {
            done = Some(false); // the keyboard was closed (B)
        }
        match done {
            Some(true) => self.finish_prompt(),
            Some(false) => self.close_prompt(),
            None => {}
        }
    }

    /// The Files or Apps view, with its title and the clock.
    pub(crate) fn view_frame(&mut self, ui: &egui::Ui, p: &Painter, screen: Rect, s: f32) {
        if let Some(v) = &mut self.viewer {
            v.draw(p, screen, s);
            return;
        }
        if self.view == View::Store {
            let active = self.menu.is_none() && self.prompt.is_none();
            let owned = self.owned_fn();
            let o = self.stores.get_mut(&self.shop).map_or(store::Out::None, |st| st.draw(ui, p, screen, s, active, &owned));
            if self.stores.get(&self.shop).is_some_and(|st| !st.covered()) {
                self.status_bar(ui, p, screen, s, false);
            }
            self.store_out(o);
            return;
        }
        let black = |a: u8| Color32::from_rgba_premultiplied(0, 0, 0, a);
        vgradient(p, Rect::from_min_max(screen.min, Pos2::new(screen.right(), screen.top() + 220.0 * s)), theme::fade(theme::accent(), 0.14), black(0));
        let title = if self.view == View::Files { "Files" } else { "Apps" };
        p.text(Pos2::new(screen.left() + theme::MARGIN * s, screen.top() + theme::BAR_Y * s), Align2::LEFT_CENTER, title, FontId::new(40.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
        self.status_bar(ui, p, screen, s, false);
        let active = self.menu.is_none() && self.prompt.is_none();
        match self.view {
            View::Files => {
                let o = self.files.as_mut().map_or(files::Out::None, |f| f.draw(ui, p, screen, s, active));
                self.files_out(o);
            }
            View::Apps => {
                let o = self.apps.as_mut().map_or(apps::Out::None, |a| a.draw(ui, p, screen, s, active));
                self.apps_out(o);
            }
            View::Home | View::Store => {}
        }
    }

    pub(crate) fn toast(&mut self, text: String) {
        notifs::record(&text);
        self.toast = Some((text, Instant::now()));
    }

    /// Something finished in the background: over the game if one is running, else a toast.
    pub(crate) fn notify(&mut self, text: String) {
        if self.running.load(Ordering::Relaxed) != 0 && !self.dry_run {
            notifs::record(&text);
            notice::show(&text);
        } else {
            self.toast(text);
        }
    }
}
