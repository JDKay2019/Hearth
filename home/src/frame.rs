//! The per-frame update (eframe::App::ui): input, timers, windows, and drawing the home screen.

use super::*;
use crate::theme::Motion;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx_owned = ui.ctx().clone();
        let ctx = &ctx_owned;
        if ctx.input(|i| i.viewport().close_requested()) {
            system::log("exit: asked to close");
        }
        self.live_rect = None;
        self.chat_tick(&*frame);
        self.search_tick();
        self.art.pump(ctx);
        self.ease_accent(ctx);
        self.vdesk.tick();
        self.m = Mouse::read(ctx);
        self.gog_frame(ctx);
        if !self.first_frame {
            self.first_frame = true;
            system::log("first frame");
        }
        while let Ok(games) = self.scan_rx.try_recv() {
            self.set_games(games);
            self.loaded = true;
        }
        // Live AMD numbers: while the Performance pages are open, or for the overlay.
        let perf = self.menu.as_ref().is_some_and(|m| matches!(m.page, Page::Performance | Page::GpuTuning | Page::Scaling));
        if self.perf_open.swap(perf, Ordering::Relaxed) != perf && perf {
            self.amd.reread();
        }
        // The stats overlay's settings show the overlay itself as a preview.
        let preview = self.menu.as_ref().is_some_and(|m| m.page == Page::StatsOverlay);
        overlay::PREVIEW.store(preview, Ordering::Relaxed);
        overlay::RUNNING.store(self.running.load(Ordering::Relaxed), Ordering::Relaxed);
        self.amd.set_monitoring(perf || self.overlay_level > 0 || preview);
        let failures = self.amd.snapshot().failures;
        if failures != self.amd_failures {
            self.amd_failures = failures;
            self.toast("The AMD driver didn't accept that change".into());
        }

        // Poll the controller only while we're in front; refresh on return.
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        // The browser has the controller (remote.rs) while it's open; the page
        // taking keyboard focus doesn't count as leaving the home screen.
        let browsing = self.web.is_some() || self.want_web || self.entry.is_some() || self.prompt.is_some();
        // Quick Settings: latest state, results as toasts, and no Bluetooth
        // scan running once its page is left.
        self.qs = self.quick.snapshot();
        self.pick_tick();
        // Controller batteries every 20 s, not behind a running game (unless its menu is open).
        if self.pad_at.elapsed() >= Duration::from_secs(20) && (self.running.load(Ordering::Relaxed) == 0 || self.overlay) {
            self.pad_at = Instant::now();
            for m in padbat::refresh(self.pad_test.as_deref()) {
                self.toast(m);
            }
        }
        for m in self.quick.take_messages() {
            self.toast(m);
        }
        let done = self.files.as_mut().map(|f| f.take_done()).unwrap_or_default();
        for m in done {
            self.toast(m);
        }
        if self.view == View::Apps {
            if let Some(a) = &mut self.apps {
                a.pump(ctx);
            }
        }
        if self.qs.bt_scanning && !self.menu.as_ref().is_some_and(|m| m.page == Page::BtPair) {
            self.quick.bt_scan(false);
            self.qs.bt_scanning = false;
        }
        if self.web.is_none() && !self.want_web {
            remote::take_browser_cmds(); // nothing to act on: don't let them pile up
        }
        let running_now = self.running.load(Ordering::Relaxed);
        if running_now == 0 {
            self.ov_since = None;
        } else if self.ov_since.is_none_or(|(id, _)| id != running_now) {
            self.ov_since = Some((running_now, Instant::now()));
        }
        let asked = remote::take_overlay_request() && running_now != 0;
        if asked && self.overlay {
            self.overlay_focus = 20; // open but behind the game: bring it forward
        } else if asked {
            system::log("overlay: opened");
            self.perf_tab = 0;
            self.overlay = true;
            self.overlay_focus = 20;
            self.ov_closing = None;
            self.ov_opened = Instant::now();
            self.ov_frames = 0;
            self.menu = Some(Menu::at(Page::InGame, 0));
            self.ov_ach_sel = 0;
        }
        if remote::take_screenshot_request() && !self.overlay {
            self.screenshot(Duration::ZERO);
        }
        if remote::take_overlay_cancel() && self.overlay {
            // The Xbox button was held: home instead (no slide out).
            system::log("overlay: closed (held for home)");
            self.overlay = false;
            self.ov_closing = None;
            self.menu = None;
        }
        if self.overlay && running_now == 0 {
            // The game ended under the overlay.
            self.overlay = false;
            self.menu = None;
        }
        // HDR calibration is live: a moved slider applies once it has rested.
        if let Some(t) = self.settings.cal_moved {
            if t.elapsed() >= Duration::from_millis(400) {
                self.settings.cal_moved = None;
                self.hdr_apply();
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        // The overlay has the controller while it is open.
        self.pad.set_active((focused || self.overlay) && !browsing);
        // Back from the desktop with the Xbox button: straight into the game.
        if focused && !self.was_focused && self.running.load(Ordering::Relaxed) != 0 && remote::take_resume_request() && self.resume_game() {
            system::log("resume: back from the desktop");
        } else if focused && !self.was_focused && !browsing && self.running.load(Ordering::Relaxed) != 0 && self.launch_watch.is_none() {
            self.toast("Your game is still running \u{2013} the Xbox button resumes it".into());
        }
        if focused && !self.was_focused && !browsing {
            self.refresh();
            let running = self.running.load(Ordering::Relaxed);
            if let Some(i) = self.games.iter().position(|g| running != 0 && g.appid == running) {
                self.sel = i;
            }
            if self.view == View::Files {
                if let Some(f) = &mut self.files {
                    f.reload();
                }
            }
        }
        self.was_focused = focused;

        // A game ended: its "last played" moved, so re-sort.
        let running = self.running.load(Ordering::Relaxed);
        // Achievements unlocked in the running game: a notice over it (or a toast).
        if let Some(rx) = &self.ach_rx {
            let names: Vec<String> = rx.try_iter().collect();
            if self.ach_popup {
                for n in names {
                    self.notify(format!("Achievement unlocked: {n}"));
                }
            }
        }
        self.power_events();
        self.profile_tick(running);
        if lists::take_dirty() {
            self.apply_filter();
        }
        if running != self.last_running {
            if let Some((id, at)) = self.play_since.take() {
                self.log_session(id, at.elapsed());
            }
            self.play_since = (running != 0).then(|| (running, Instant::now()));
            if running != 0 && self.ach_popup && !self.dry_run {
                self.ach_rx = Some(achwatch::watch(running, self.running.clone(), ctx.clone()));
            }
            if running == 0 {
                self.refresh();
            }
            self.last_running = running;
        }

        let mut navs: Vec<Nav> = self.pad.rx.try_iter().collect();
        if !navs.is_empty() {
            self.keys_last = false;
        }
        if !self.script.is_empty() {
            // Start after the window has settled; then one move every 400 ms.
            if self.script_start.elapsed() >= Duration::from_millis(1500) {
                let mut return_wait = false;
                match self.script.pop_front() {
                    Some(Some(n)) => {
                    let on_power = self.menu.as_ref().is_some_and(|m| m.page == Page::Power);
                    // Scripts may look at the Power page but never press anything on it.
                    if !(n == Nav::Accept && on_power) {
                        navs.push(n);
                        self.keys_last = false;
                    }
                    }
                    Some(None) => {
                        self.script_start = Instant::now() + Duration::from_millis(500);
                        return_wait = true;
                    }
                    None => {}
                }
                if !return_wait {
                    self.script_start = Instant::now() - Duration::from_millis(1100);
                }
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let keys = self.keyboard(ctx);
        if !keys.is_empty() {
            self.keys_last = true;
        }
        navs.extend(keys);
        if !navs.is_empty() {
            self.mouse_mode = false;
        }
        if ctx.input(|i| i.pointer.delta() != Vec2::ZERO) {
            self.mouse_mode = true;
            if !self.pad.recently_used(500) {
                self.keys_last = true;
            }
        }
        // Clicks on hints, tabs and the card; right click (back) and the wheel.
        navs.extend(std::mem::take(&mut self.click_navs));
        let wheel = self.mouse_navs(ctx);
        navs.extend(wheel);
        let mut accepted = false;
        navs.retain(|n| {
            let dup = *n == Nav::Accept && accepted;
            accepted |= *n == Nav::Accept;
            !dup
        });
        if self.entry.is_some() {
            // Typing a password: Escape (Back) cancels; nothing else navigates.
            if navs.contains(&Nav::Back) {
                self.close_entry();
            }
            navs.clear();
        }
        if self.prompt.is_some() {
            if navs.contains(&Nav::Back) {
                self.close_prompt();
            }
            navs.clear();
        }
        if browsing && self.prompt.is_none() {
            // Keyboard / test scripts: Escape (Back) closes the browser.
            if navs.contains(&Nav::Back) && self.address.is_none() {
                self.close_web();
            }
            if navs.contains(&Nav::Menu) && self.address.is_none() {
                remote::send_cmd(remote::BrowserCmd::Address);
            }
            navs.clear();
        }
        // The launch animation takes the buttons; once it has settled, one ends it.
        // (The game still comes to the front when its window is up.)
        if let Some(fx) = &self.launch_fx {
            if !navs.is_empty() && fx.settled() {
                if !fx.preview {
                    system::log(&format!("launch animation: over after {:.1} s, {} frames, ended with the controller", fx.secs(), fx.frames));
                }
                self.launch_fx = None;
            }
            navs.clear();
        } else if !navs.is_empty() && self.launch_watch.as_ref().is_some_and(|w| !w.launching()) {
            // The game was up and the player is using the home screen: leave it be.
            self.launch_watch = None;
        }
        for n in navs {
            self.nav(n);
        }
        if self.overlay && self.menu.is_none() && self.ov_closing.is_none() {
            // Resume, B on its first page, or the Xbox button: back to the game,
            // while the overlay slides away (still showing its page).
            system::log("overlay: closed");
            self.ov_closing = Some(Instant::now());
            self.menu = self.ov_last.take();
            self.resume_game();
        }
        if self.overlay && self.ov_closing.is_none() {
            self.ov_last = self.menu.clone();
        }
        if self.ov_closing.is_some_and(|t| t.elapsed() >= OV_SLIDE_OUT) || (!self.overlay && self.ov_closing.is_some()) {
            self.ov_closing = None;
            self.overlay = false;
            self.menu = None;
        }
        // The overlay's window exists while a game runs: parked off the screen
        // and already drawn, so the Xbox button only has to slide it in.
        if self.overlay || self.running.load(Ordering::Relaxed) != 0 {
            self.overlay_frame(ctx);
        }
        if !self.mouse_mode {
            ctx.set_cursor_icon(CursorIcon::None);
        }

        // A display mode on trial reverts by itself unless kept.
        if let Some(deadline) = self.settings.trial.as_ref().map(|t| t.1) {
            if Instant::now() >= deadline {
                self.revert_video();
                self.toast("Display settings reverted".into());
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        // After a mode change, leave and re-enter full screen so the window
        // matches the new resolution.
        if self.refit > 0 {
            if !self.windowed {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.refit == 1));
            }
            self.refit -= 1;
            ctx.request_repaint();
        }

        // A game starting: is it up, and is its window in front?
        self.launch_tick(ctx);

        // Behind a game there is nothing to draw (and drawing would load the
        // pictures again).
        if self.rest_tick(ctx) {
            let p = ui.painter().clone();
            p.rect_filled(ui.max_rect(), CornerRadius::ZERO, splash::BG);
            return;
        }

        if self.web.is_some() || self.want_web {
            self.browser_frame(ui, frame);
            if self.web.is_some() {
                return;
            }
        }

        {
            let screen = ui.max_rect();
            let s = layout_scale(screen, self.ui_scale);
            let p = ui.painter().clone();
            p.rect_filled(screen, CornerRadius::ZERO, splash::BG);

            if self.view != View::Home {
                self.view_frame(ui, &p, screen, s);
            } else {
                let sel_game = self.games.get(self.sel).cloned();

                // Background: hero art of the selected game.
                if let Some(g) = &sel_game {
                    if let Some(t) = self.art.get(g.appid, Kind::Hero, g.hero.as_ref()) {
                        image_cover(&p, &t, screen, Color32::WHITE);
                    } else if let Some(t) = self.art.get(g.appid, Kind::Header, g.header.as_ref()) {
                        image_cover(&p, &t, screen, theme::text_off());
                    }
                }
                let black = |a: u8| Color32::from_rgba_premultiplied(0, 0, 0, a);
                vgradient(&p, Rect::from_min_max(screen.min, Pos2::new(screen.right(), screen.top() + 220.0 * s)), black(170), black(0));
                vgradient(&p, Rect::from_min_max(Pos2::new(screen.left(), screen.center().y - 180.0 * s), screen.max), black(0), black(235));
                hgradient(&p, Rect::from_min_max(screen.min, Pos2::new(screen.left() + screen.width() * 0.6, screen.bottom())), black(150), black(0));
                p.rect_filled(screen, CornerRadius::ZERO, black(120));
                let wash = theme::accent();
                vgradient(&p, Rect::from_min_max(Pos2::new(screen.left(), screen.center().y), screen.max), theme::fade(wash, 0.0), theme::fade(wash, 0.16));
                hgradient(&p, Rect::from_min_max(screen.min, Pos2::new(screen.left() + screen.width() * 0.5, screen.bottom())), theme::fade(wash, 0.10), theme::fade(wash, 0.0));

                // Top bar: status and clock.
                let focused = self.top.is_some() && self.menu.is_none();
                self.status_bar(ui, &p, screen, s, focused);
                let running = self.running.load(Ordering::Relaxed);
                // Sections, centred along the top: LB  Games  Apps  Media  Store  RB.
                let style = self.prompt_style();
                let by = screen.top() + 54.0 * s;
                // Narrow windows (a phone through Moonlight): sections left, no LB/RB.
                let compact = screen.width() / s < COMPACT_UNITS;
                let sec_font = FontId::new(if compact { 20.0 } else { 22.0 } * s, FontFamily::Name(BOLD.into()));
                let pad = Vec2::new(if compact { 14.0 } else { 20.0 } * s, 8.0 * s);
                let gap = 10.0 * s;
                let sec_g: Vec<_> = sections::SECTIONS.iter().map(|(_, n)| p.layout_no_wrap((*n).to_string(), sec_font.clone(), Color32::PLACEHOLDER)).collect();
                let sec_w: f32 = sec_g.iter().map(|g| g.size().x + pad.x * 2.0).sum::<f32>() + gap * (sec_g.len() - 1) as f32;
                let mut x = if compact { screen.left() + theme::MARGIN * s } else { screen.center().x - sec_w / 2.0 };
                let pills_left = x - 60.0 * s;
                if !compact {
                    let lb = prompts::draw(&p, Pos2::new(x - 34.0 * s, by), 15.0 * s, "LB", style);
                    if self.m.click(lb) {
                        self.click_navs.push(Nav::PrevTab);
                    }
                }
                let cur_sec = sections::SECTIONS.iter().position(|(x, _)| *x == self.sections.section).unwrap_or(0) as i32;
                for (si, ((sec, _), g)) in sections::SECTIONS.iter().zip(sec_g).enumerate() {
                    let on = *sec == self.sections.section;
                    let w = g.size().x + pad.x * 2.0;
                    let r = Rect::from_min_size(Pos2::new(x, by - g.size().y / 2.0 - pad.y), Vec2::new(w, g.size().y + pad.y * 2.0));
                    let round = CornerRadius::same((r.height() / 2.0) as u8);
                    if on {
                        p.rect_filled(r, round, theme::accent());
                        p.galley(r.min + pad, g, theme::on_accent());
                    } else {
                        p.rect_filled(r, round, Color32::from_rgba_premultiplied(0, 0, 0, 90));
                        p.galley(r.min + pad, g, theme::text_soft());
                    }
                    if self.m.click(r) {
                        let d = si as i32 - cur_sec;
                        let n = if d < 0 { Nav::PrevTab } else { Nav::NextTab };
                        self.click_navs.extend(std::iter::repeat_n(n, d.unsigned_abs() as usize));
                    }
                    x += w + gap;
                }
                if !compact {
                    let rb = prompts::draw(&p, Pos2::new(x - gap + 34.0 * s, by), 15.0 * s, "RB", style);
                    if self.m.click(rb) {
                        self.click_navs.push(Nav::NextTab);
                    }
                }
                if running != 0 {
                    let name = self.all_games.iter().find(|g| g.appid == running).map(|g| g.name.clone()).unwrap_or_else(|| "a game".into());
                    p.text(Pos2::new(screen.left() + 82.0 * s, by + 40.0 * s), Align2::LEFT_CENTER, format!("Playing {name}"), FontId::proportional(20.0 * s), theme::text_soft());
                }
                let in_games = self.sections.section == sections::Section::Games;

                // The section's tabs, top left: LT  All  Steam  GOG …  RT (launchers in
                // Games, categories in Apps; only when there is more than one).
                let show_tabs = !compact && match self.sections.section {
                    sections::Section::Games => false, // rows instead of tabs
                    sections::Section::Apps => self.sections.tabs.len() > 1,
                    sections::Section::Media | sections::Section::Store => false,
                };
                if show_tabs {
                    let mut tabs: Vec<(String, bool)> = Vec::new();
                    if !in_games {
                        tabs = self.sections.tabs.iter().enumerate().map(|(i, t)| (t.name().to_string(), i == self.sections.tab)).collect();
                    } else {
                        if !self.favs.is_empty() || self.fav_tab {
                            tabs.push(("Favourites".into(), self.fav_tab));
                        }
                        tabs.push(("All".into(), !self.fav_tab && self.filter.is_none()));
                        tabs.extend(self.chips.iter().map(|l| (l.name().to_string(), !self.fav_tab && self.filter == Some(*l))));
                    }
                    let font_on = FontId::new(28.0 * s, FontFamily::Name(BOLD.into()));
                    let font_off = FontId::proportional(24.0 * s);
                    let tgap = 24.0 * s;
                    let widths: Vec<f32> = tabs.iter().map(|(t, on)| p.layout_no_wrap(t.clone(), if *on { font_on.clone() } else { font_off.clone() }, Color32::PLACEHOLDER).size().x).collect();
                    let span = |a: usize, b: usize| widths[a..=b].iter().sum::<f32>() + tgap * (b - a) as f32;
                    // Only the tabs that fit before the sections, around the current one.
                    let start = screen.left() + theme::MARGIN * s;
                    let room = pills_left - 70.0 * s - (start + 40.0 * s);
                    let cur_t = tabs.iter().position(|(_, on)| *on).unwrap_or(0);
                    let (mut ta, mut tb) = (cur_t, cur_t);
                    loop {
                        let mut grew = false;
                        if tb + 1 < widths.len() && span(ta, tb + 1) <= room {
                            tb += 1;
                            grew = true;
                        }
                        if ta > 0 && span(ta - 1, tb) <= room {
                            ta -= 1;
                            grew = true;
                        }
                        if !grew {
                            break;
                        }
                    }
                    let lt = prompts::draw(&p, Pos2::new(start + 19.0 * s, by), 15.0 * s, "LT", style);
                    if self.m.click(lt) {
                        self.click_navs.push(Nav::PrevSection);
                    }
                    let mut tx = lt.right() + 18.0 * s;
                    for (ti, (name, on)) in tabs.iter().enumerate().filter(|(ti, _)| (ta..=tb).contains(ti)) {
                        let (font, ink) = if *on { (font_on.clone(), Color32::WHITE) } else { (font_off.clone(), theme::text_muted()) };
                        let r = p.text(Pos2::new(tx, by), Align2::LEFT_CENTER, name, font, ink);
                        if *on {
                            let u = ctx.animate_value_m(Id::unique("tab-underline"), r.left(), 0.16);
                            let w = ctx.animate_value_m(Id::unique("tab-underline-w"), r.width(), 0.16);
                            p.rect_filled(Rect::from_min_size(Pos2::new(u, r.bottom() + 4.0 * s), Vec2::new(w, 3.0 * s)), CornerRadius::same(2), theme::accent());
                        }
                        if self.m.click(r.expand(6.0 * s)) {
                            let d = ti as i32 - cur_t as i32;
                            let n = if d < 0 { Nav::PrevSection } else { Nav::NextSection };
                            self.click_navs.extend(std::iter::repeat_n(n, d.unsigned_abs() as usize));
                        }
                        tx = r.right() + tgap;
                    }
                    let rt = prompts::draw(&p, Pos2::new(tx - tgap + 18.0 * s + 13.0 * s, by), 15.0 * s, "RT", style);
                    if self.m.click(rt) {
                        self.click_navs.push(Nav::NextSection);
                    }
                }

                if !in_games {
                    self.sections.pump(&ctx);
                    let active = self.menu.is_none() && self.top.is_none() && self.card.is_none();
                    if let sections::Out::Open(t) = self.sections.draw(ui, &p, screen, s, active) {
                        self.open_tile(t);
                    }
                    // The selected tile's name and what it opens, bottom left.
                    if let Some(t) = self.sections.selected_tile() {
                        let y = screen.bottom() - 60.0 * s;
                        let line = match &t {
                            sections::Tile::App(a) if self.sections.window_of(a).is_some() => "Open now".to_string(),
                            sections::Tile::App(_) if self.sections.section != sections::Section::Apps => "App".to_string(),
                            sections::Tile::App(a) => self.sections.category(a).to_string(),
                            sections::Tile::Store { app, .. } if self.sections.window_of(app).is_some() => "Store \u{00B7} open now".to_string(),
                            sections::Tile::Store { .. } => "Store".to_string(),
                            sections::Tile::Web { url, .. } if url == sections::GOG_STORE => "Store".to_string(),
                            sections::Tile::Web { .. } => "Opens in the browser".to_string(),
                            sections::Tile::Folder { .. } => "Opens in Files".to_string(),
                        };
                        let n = p.text(Pos2::new(screen.left() + theme::MARGIN * s, y), Align2::LEFT_CENTER, t.name(), FontId::new(30.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
                        p.text(Pos2::new(n.right() + 22.0 * s, y), Align2::LEFT_CENTER, line, FontId::proportional(24.0 * s), theme::text_soft());
                    }
                } else {
                if self.games.is_empty() && self.loaded && !self.find.searching() {
                    let (title, line) = if self.fav_tab {
                        ("No favourites yet".to_string(), "Press X on a game to add it here".to_string())
                    } else { match self.filter {
                        Some(l) if l.lists_games() => (format!("No {} games installed", l.name()), format!("Press A to open {}", l.app_name())),
                        Some(l) => (format!("{} games can't be listed here yet", l.name()), format!("Press A to open {}", l.app_name())),
                        None => ("No installed games found".to_string(), "Install games in your launchers, then choose Refresh library".to_string()),
                    } };
                    p.text(screen.center(), Align2::CENTER_CENTER, title, FontId::new(40.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
                    p.text(screen.center() + Vec2::new(0.0, 56.0 * s), Align2::CENTER_CENTER, line, FontId::proportional(26.0 * s), theme::text_soft());
                }

                // The selected game, large, top left: its logo (or name) and a line about it.
                let margin = theme::MARGIN * s;
                let running_g = running;
                if let (Some(g), None) = (&sel_game, &self.card) {
                    let logo_box = Rect::from_min_size(Pos2::new(screen.left() + margin, screen.top() + 120.0 * s), Vec2::new(620.0 * s, 230.0 * s));
                    let bottom = match self.art.get(g.appid, Kind::Logo, g.logo.as_ref()) {
                        Some(t) => image_fit_left_bottom(&p, &t, logo_box).bottom(),
                        None => {
                            let job = egui::text::LayoutJob::simple(g.name.clone(), FontId::new(64.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE, 900.0 * s);
                            let gal = p.layout_job(job);
                            let pos = Pos2::new(logo_box.left(), logo_box.bottom() - gal.size().y);
                            p.galley(pos, gal.clone(), Color32::WHITE);
                            logo_box.bottom()
                        }
                    };
                    let mut bits = vec![if running_g == g.appid { "Playing now".to_string() } else { last_played_text(g) }];
                    bits.push(launchers::Launcher::of(g.source).name().to_string());
                    if self.favs.contains(&g.appid) {
                        bits.push("Favourite".into());
                    }
                    p.text(Pos2::new(screen.left() + margin, bottom + 34.0 * s), Align2::LEFT_CENTER, bits.join("  \u{00B7}  "), FontId::proportional(26.0 * s), Color32::WHITE);
                    if let Some(rg) = self.all_games.iter().find(|x| running_g != 0 && x.appid == running_g).cloned() {
                        self.live_rect = Some(self.resume_card(ui, &p, &rg, screen, s));
                    }
                }

                // The current row: its name, then its covers, large; the selected one larger.
                let tab = self.cur_tab();
                let tabs = self.tabs();
                let ti = tabs.iter().position(|t| *t == tab).unwrap_or(0);
                let row_in = theme::ease_out(ctx.animate_bool_m(Id::unique(("row-in", ti)), true, 0.22));
                if row_in < 1.0 {
                    ctx.request_repaint();
                }
                let came_from = ctx.memory_mut(|m| {
                    let last: usize = m.data.get_temp(Id::unique("row-last")).unwrap_or(ti);
                    if last != ti {
                        m.data.insert_temp(Id::unique("row-from"), last);
                        m.data.insert_temp(Id::unique("row-last"), ti);
                    }
                    m.data.get_temp::<usize>(Id::unique("row-from")).unwrap_or(ti)
                });
                let dir = if came_from > ti { -1.0 } else { 1.0 };
                let dy = (1.0 - row_in) * 60.0 * s * dir;
                let mut rp = p.clone();
                rp.set_opacity(0.25 + 0.75 * row_in);
                let row_top = screen.top() + 500.0 * s + dy;
                let title = if self.find.searching() { format!("Results for \u{201C}{}\u{201D}", self.find.search.trim()) } else { self.tab_name(tab) };
                let tr = rp.text(Pos2::new(screen.left() + margin, row_top), Align2::LEFT_CENTER, &title, FontId::new(34.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
                if self.games.len() > 1 {
                    rp.text(Pos2::new(tr.right() + 18.0 * s, row_top + 2.0 * s), Align2::LEFT_CENTER, format!("{} of {}", self.sel + 1, self.games.len()), FontId::proportional(22.0 * s), theme::text_muted());
                }
                if self.games.is_empty() && self.find.searching() {
                    rp.text(Pos2::new(screen.left() + margin, row_top + 70.0 * s), Align2::LEFT_CENTER, "No games match this search.", FontId::proportional(26.0 * s), theme::text_soft());
                }
                let gap = 26.0 * s;
                let tw = 236.0 * s;
                let th = tw * 1.5;
                let y = row_top + 40.0 * s;
                let left = screen.left() + margin;
                let fits = (((screen.right() - left) + gap) / (tw + gap)).floor().max(1.0) as usize;
                self.cols = fits;
                // Slide the row so the selection stays on screen, one cover in from the left.
                let first = self.sel.saturating_sub(1).min(self.games.len().saturating_sub(fits.saturating_sub(1)));
                let slide = ctx.animate_value_m(Id::unique(("row-slide", ti)), first as f32 * (tw + gap), 0.18);
                let bottom = y + th * 1.12 + 20.0 * s;
                let gp = rp.with_clip_rect(Rect::from_min_max(Pos2::new(screen.left(), y - 60.0 * s), Pos2::new(screen.right(), bottom)));
                let multi_source = { let mut inst = self.all_games.iter().filter(|g| g.installed); let first = inst.next().map(|g| g.source); inst.any(|g| Some(g.source) != first) };
                let mut clicked: Option<usize> = None;
                let mut hovered: Option<usize> = None;
                self.sections.take_icons(ctx);
                let games = self.games.clone();
                let order: Vec<usize> = (0..games.len()).filter(|&i| i != self.sel).chain((self.sel < games.len()).then_some(self.sel)).collect();
                for i in order {
                    let g = &games[i];
                    let x = left + i as f32 * (tw + gap) - slide;
                    if x > screen.right() + tw || x + tw * 1.2 < screen.left() {
                        continue;
                    }
                    let selected = i == self.sel && self.menu.is_none() && self.top.is_none() && self.card.is_none();
                    // The selected cover grows (from its bottom edge, so it rises) and lifts.
                    let grow = theme::ease_out(ctx.animate_bool_m(Id::unique(("grow", g.appid)), selected, 0.16));
                    let extra = 0.12 * grow;
                    // Covers after the selected one move right to make room.
                    let push = if i > self.sel { tw * 0.12 * theme::ease_out(ctx.animate_bool_m(Id::unique(("grow", games[self.sel].appid)), self.menu.is_none() && self.top.is_none() && self.card.is_none(), 0.16)) } else { 0.0 };
                    let size = Vec2::new(tw, th) * (1.0 + extra);
                    let r = Rect::from_min_size(Pos2::new(x + push, y + th * 1.12 - size.y), size);
                    if i == self.sel {
                        self.sel_rect = r;
                    }
                    {
                        // Every cover rests on a soft shadow; the selected one's is deeper.
                        let depth = 0.45 + 0.55 * grow;
                        for k in 1..=4 {
                            let e = k as f32 * 5.0 * s * depth;
                            gp.rect_filled(r.translate(Vec2::new(0.0, 8.0 * s * depth)).expand(e), CornerRadius::same((10.0 * s + e) as u8), Color32::from_rgba_premultiplied(0, 0, 0, (34.0 * depth / k as f32) as u8));
                        }
                    }
                    let radius = CornerRadius::same((10.0 * s) as u8);
                    gp.rect_filled(r, radius, Color32::from_rgb(30, 34, 44));
                    let cp = gp.with_clip_rect(r.intersect(gp.clip_rect()));
                    match self.art.get(g.appid, Kind::Cover, g.cover.as_ref()) {
                        Some(t) => image_cover(&cp, &t, r, Color32::WHITE),
                        None => {
                            // No cover: the wide art across the middle, the name below it.
                            let band = Rect::from_center_size(r.center() - Vec2::new(0.0, 30.0 * s), Vec2::new(r.width(), r.width() * 215.0 / 460.0));
                            if let Some(t) = self.art.get(g.appid, Kind::Header, g.header.as_ref()) {
                                image_cover(&cp, &t, band, Color32::WHITE);
                            } else if let Some(t) = own_icon_key(g).and_then(|k| self.sections.icon(&k)) {
                                // A game you added: its program's icon.
                                let side = (r.width() * 0.42).round();
                                image_cover(&cp, &t, Rect::from_center_size(band.center().round(), Vec2::splat(side)), Color32::WHITE);
                            }
                            let job = egui::text::LayoutJob::simple(g.name.clone(), FontId::new(20.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE, r.width() - 24.0 * s);
                            let name = cp.layout_job(job);
                            cp.galley(Pos2::new(r.center().x - name.size().x / 2.0, band.bottom() + 16.0 * s), name, Color32::WHITE);
                        }
                    }
                    if !g.installed {
                        gp.rect_filled(r, radius, Color32::from_rgba_premultiplied(0, 0, 0, 120));
                    }
                    if let Some((frac, _, _)) = download(g) {
                        let bar = Rect::from_min_max(Pos2::new(r.left() + 10.0 * s, r.bottom() - 52.0 * s), Pos2::new(r.right() - 10.0 * s, r.bottom() - 46.0 * s));
                        gp.rect_filled(bar, CornerRadius::same(3), Color32::from_white_alpha(40));
                        gp.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * frac, bar.height())), CornerRadius::same(3), theme::accent());
                    }
                    if !g.installed {
                        let b = Rect::from_center_size(r.right_bottom() - Vec2::splat(24.0 * s), Vec2::splat(30.0 * s));
                        gp.rect_filled(b, CornerRadius::same((6.0 * s) as u8), Color32::from_rgba_premultiplied(8, 10, 14, 220));
                        let ac = b.center();
                        let st = Stroke::new(2.0 * s, Color32::WHITE);
                        gp.line_segment([ac + Vec2::new(0.0, -7.0 * s), ac + Vec2::new(0.0, 5.0 * s)], st);
                        gp.line_segment([ac + Vec2::new(-5.0 * s, 0.0), ac + Vec2::new(0.0, 5.0 * s)], st);
                        gp.line_segment([ac + Vec2::new(5.0 * s, 0.0), ac + Vec2::new(0.0, 5.0 * s)], st);
                    }
                    if self.filter.is_none() && !self.fav_tab && multi_source {
                        let name = launchers::Launcher::of(g.source).name();
                        let galley = gp.layout_no_wrap(name.to_string(), FontId::new(14.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
                        let b = Rect::from_min_size(Pos2::new(r.left() + 8.0 * s, r.bottom() - galley.size().y - 14.0 * s), galley.size() + Vec2::new(14.0 * s, 6.0 * s));
                        gp.rect_filled(b, CornerRadius::same((4.0 * s) as u8), Color32::from_rgba_premultiplied(8, 10, 14, 210));
                        gp.galley(b.min + Vec2::new(7.0 * s, 3.0 * s), galley, Color32::WHITE);
                    }
                    if self.favs.contains(&g.appid) {
                        star(&gp, r.left_top() + Vec2::splat(20.0 * s), 12.0 * s, theme::WARN);
                    }
                    if running == g.appid {
                        let galley = gp.layout_no_wrap("Playing".to_string(), FontId::new(14.0 * s, FontFamily::Name(BOLD.into())), theme::INK);
                        let b = Rect::from_min_size(Pos2::new(r.right() - galley.size().x - 22.0 * s, r.top() + 8.0 * s), galley.size() + Vec2::new(14.0 * s, 6.0 * s));
                        gp.rect_filled(b, CornerRadius::same((4.0 * s) as u8), theme::GOOD);
                        gp.galley(b.min + Vec2::new(7.0 * s, 3.0 * s), galley, theme::INK);
                    }
                    if grow > 0.01 {
                        theme::glow(&gp, r, 10.0 * s, s, 1.3 * grow);
                        gp.rect_stroke(r, radius, Stroke::new(3.5 * s, theme::fade(theme::accent(), grow)), StrokeKind::Outside);
                    }
                    if grow < 0.99 {
                        gp.rect_filled(r, radius, Color32::from_rgba_premultiplied(0, 0, 0, (60.0 * (1.0 - grow)) as u8));
                    }
                    if self.menu.is_none() && self.card.is_none() && mouse_clicked(ui, r, Id::unique(("tile", g.appid))) {
                        clicked = Some(i);
                    }
                    if self.menu.is_none() && self.card.is_none() && self.m.hover(r) && r.bottom() <= bottom + 1.0 {
                        hovered = Some(i);
                    }
                }
                if let (None, Some(i)) = (clicked, hovered) {
                    self.sel = i;
                }
                if let Some(i) = clicked {
                    if i == self.sel {
                        self.open_card();
                    } else {
                        self.sel = i;
                    }
                }

                // The next row's name below, and a chevron: Down goes there.
                if let (Some(next), None) = (tabs.get(ti + 1), &self.card) {
                    let ny = bottom + 34.0 * s;
                    let nr = p.text(Pos2::new(screen.left() + margin, ny), Align2::LEFT_CENTER, self.tab_name(*next), FontId::new(26.0 * s, FontFamily::Name(BOLD.into())), theme::text_muted());
                    let c = Pos2::new(nr.right() + 22.0 * s, ny + 1.0 * s);
                    let st = Stroke::new(2.5 * s, theme::text_muted());
                    p.line_segment([c + Vec2::new(-8.0 * s, -4.0 * s), c + Vec2::new(0.0, 4.0 * s)], st);
                    p.line_segment([c + Vec2::new(8.0 * s, -4.0 * s), c + Vec2::new(0.0, 4.0 * s)], st);
                    if self.m.click(nr.expand(8.0 * s)) {
                        self.click_navs.push(Nav::Down);
                    }
                }

                }

                // Track the card closing too, so the next one fades in from nothing.
                let card_t = ctx.animate_bool_m(Id::unique("card-open"), self.card.is_some(), 0.18);
                if self.card.is_none() {
                    if card_t > 0.01 && self.card_last.is_some() {
                        // Closing: the card fades away; the mouse doesn't act on it.
                        let m = self.m;
                        self.m = Mouse { pos: None, moved: false, clicked: false };
                        self.card = self.card_last.take();
                        self.ghost = true;
                        self.card_frame(&p, screen, s);
                        self.ghost = false;
                        self.card_last = self.card.take();
                        self.m = m;
                    } else {
                        self.card_last = None;
                    }
                }
                if self.card.is_some() {
                    self.card_frame(&p, screen, s);
                }
            }

            // Quick access menu (in the overlay's window while that is open).
            if !self.overlay {
                self.draw_menu(ui, &p, screen, s);
            }

            // Hints.
            let hy = screen.bottom() - 60.0 * s;
            let gr = 17.0 * s;
            let mut hx = screen.right() - theme::MARGIN * s;
            let on_value = self.menu.as_ref().is_some_and(|m| page_items(m.page, &self.qs, &self.netui, &self.settings).get(m.sel).is_some_and(|i| i.action.adjustable()));
            let hints: Vec<(&str, &str, Color32)> = if on_value {
                vec![("B", "Back", Color32::from_rgb(232, 72, 72)), ("\u{2194}", "Change", theme::text_soft())]
            } else if self.viewer.as_ref().is_some_and(|v| !v.showing_info()) {
                vec![]
            } else if self.viewer.is_some() {
                vec![("B", "Back", Color32::from_rgb(232, 72, 72)), ("\u{2261}", "Open in app", theme::text_soft()), ("A", "Hide details", theme::text_soft()), ("\u{2194}", "Next", theme::text_soft())]
            } else if self.view == View::Files && self.menu.is_none() {
                let places = self.files.as_ref().is_some_and(|f| f.on_places);
                vec![("B", if places { "Close" } else { "Back" }, Color32::from_rgb(232, 72, 72)), ("\u{2261}", "Options", theme::text_soft()), ("A", "Open", Color32::from_rgb(92, 196, 92))]
            } else if self.view == View::Store && self.menu.is_none() {
                let st = self.stores.get(&self.shop);
                if st.is_some_and(|x| x.full_screen()) {
                    vec![("B", "Back", Color32::from_rgb(232, 72, 72)), ("\u{2194}", "Next", theme::text_soft())]
                } else if st.is_some_and(|x| x.on_page()) {
                    vec![("B", "Back", Color32::from_rgb(232, 72, 72)), ("X", "Search", Color32::from_rgb(64, 128, 255)), ("A", "Select", Color32::from_rgb(92, 196, 92))]
                } else if st.is_some_and(|x| x.in_browse()) {
                    vec![("B", "Back", Color32::from_rgb(232, 72, 72)), ("\u{2261}", "Menu", theme::text_soft()), ("X", "Search", Color32::from_rgb(64, 128, 255)), ("A", "Select", Color32::from_rgb(92, 196, 92))]
                } else {
                    vec![("B", "Close", Color32::from_rgb(232, 72, 72)), ("\u{2261}", "Menu", theme::text_soft()), ("X", "Search", Color32::from_rgb(64, 128, 255)), ("A", "Details", Color32::from_rgb(92, 196, 92))]
                }
            } else if self.view == View::Apps && self.menu.is_none() {
                if self.apps.as_ref().is_some_and(|a| a.in_open) {
                    vec![("B", "Close", Color32::from_rgb(232, 72, 72)), ("\u{2261}", "Options", theme::text_soft()), ("A", "Switch to", Color32::from_rgb(92, 196, 92))]
                } else {
                    vec![("B", "Close", Color32::from_rgb(232, 72, 72)), ("\u{2261}", "Menu", theme::text_soft()), ("A", "Open", Color32::from_rgb(92, 196, 92))]
                }
            } else if self.top.is_some() && self.menu.is_none() {
                vec![("B", "Back", Color32::from_rgb(232, 72, 72)), ("A", "Open", Color32::from_rgb(92, 196, 92))]
            } else if self.menu.is_some() {
                vec![("B", "Back", Color32::from_rgb(232, 72, 72)), ("A", "Select", Color32::from_rgb(92, 196, 92))]
            } else if let Some(c) = &self.card {
                let fav = if self.favs.contains(&c.appid) { "Unfavourite" } else { "Favourite" };
                let mut v = vec![("B", "Close", Color32::from_rgb(232, 72, 72)), ("\u{2261}", "Options", theme::text_soft()), ("X", fav, Color32::from_rgb(64, 128, 255))];
                if c.sel == 0 {
                    let g = self.card_game();
                    v.push(("A", if g.as_ref().is_some_and(|g| g.appid == self.running.load(Ordering::Relaxed)) { "Resume" } else if g.as_ref().is_some_and(|g| !g.installed) { "Install" } else { "Play" }, Color32::from_rgb(92, 196, 92)));
                }
                v
            } else if self.sections.section != sections::Section::Games {
                let app = self.sections.selected_app().cloned();
                let mut v = vec![("\u{2261}", if app.is_some() { "Options" } else { "Menu" }, theme::text_soft()), ("", "Quick settings", theme::text_soft())];
                if let Some(a) = &app {
                    v.push(("X", if self.sections.pinned(a) { "Unpin" } else { "Pin" }, Color32::from_rgb(64, 128, 255)));
                }
                let is_open = app.as_ref().is_some_and(|a| self.sections.window_of(a).is_some());
                v.push(("A", if is_open { "Switch to" } else { "Open" }, Color32::from_rgb(92, 196, 92)));

                v
            } else {
                let fav = if self.games.get(self.sel).is_some_and(|g| self.favs.contains(&g.appid)) { "Unfavourite" } else { "Favourite" };
                let mut v = vec![("≡", "Menu", theme::text_soft()), ("", "Quick settings", theme::text_soft())];
                if self.find.searching() {
                    v.push(("B", "Clear search", theme::text_soft()));
                }
                v.push(("Y", "Find", theme::text_soft()));
                if !self.games.is_empty() {
                    v.extend([("X", fav, Color32::from_rgb(64, 128, 255)), ("A", "Open", Color32::from_rgb(92, 196, 92))]);
                }
                v
            };
            let style = self.prompt_style();
            // Narrow windows: keep the hints clear of the row's name at the bottom left,
            // dropping labels (except A and B), then the least needed hints.
            let hint_w = |glyph: &str, label: &str| prompts::width(&p, glyph, gr, style) + 12.0 * s + if label.is_empty() { 0.0 } else { p.layout_no_wrap(label.to_string(), FontId::proportional(26.0 * s), Color32::WHITE).size().x } + 40.0 * s;
            let games_home = self.view == View::Home && self.menu.is_none() && self.card.is_none() && self.sections.section == sections::Section::Games;
            let left_limit = screen.left() + theme::MARGIN * s + if games_home { 300.0 * s } else { 0.0 };
            let mut hints = hints;
            let mut short = false;
            if screen.width() / s < COMPACT_UNITS {
                let total = |h: &[(&str, &str, Color32)], short: bool| h.iter().map(|(g, l, _)| hint_w(g, if short && !matches!(*g, "A" | "B") { "" } else { l })).sum::<f32>();
                let room = hx - left_limit + 40.0 * s;
                if total(&hints, false) > room {
                    short = true;
                    while hints.len() > 2 && total(&hints, true) > room {
                        hints.remove(0); // the first is the rightmost
                    }
                }
            }
            for (glyph, label, _) in hints {
                let label = if short && !matches!(glyph, "A" | "B") { "" } else { label };
                let r = p.text(Pos2::new(hx, hy), Align2::RIGHT_CENTER, label, FontId::proportional(26.0 * s), Color32::WHITE);
                let w = prompts::width(&p, glyph, gr, style);
                let g = prompts::draw(&p, Pos2::new(r.left() - 12.0 * s - w / 2.0, hy), gr, glyph, style);
                if self.m.click(Rect::from_min_max(Pos2::new(g.left(), hy - gr), Pos2::new(r.right(), hy + gr))) {
                    self.click_navs.extend(hint_nav(glyph));
                }
                hx = g.left() - 40.0 * s;
            }

            // Steam chat: a conversation or the sign-in code.
            if self.chat_open() && !self.overlay {
                self.chat_frame(&p, screen, s);
            }

            // Toast.
            if let Some((text, at)) = &self.toast {
                let age = at.elapsed();
                if age < Duration::from_secs(5) {
                    let font = FontId::proportional(28.0 * s);
                    let galley = p.layout_no_wrap(text.clone(), font, Color32::WHITE);
                    let size = galley.size() + Vec2::new(64.0 * s, 32.0 * s);
                    let r = Rect::from_center_size(Pos2::new(screen.center().x, screen.bottom() - 150.0 * s), size);
                    p.rect_filled(r, CornerRadius::same((size.y / 2.0) as u8), theme::RAISED_HI);
                    p.rect_stroke(r, CornerRadius::same((size.y / 2.0) as u8), Stroke::new(1.5 * s, theme::fade(theme::accent(), 0.6)), StrokeKind::Inside);
                    p.galley(r.center() - galley.size() / 2.0, galley, Color32::WHITE);
                    ctx.request_repaint_after(Duration::from_secs(5) - age);
                }
            }
            if self.toast.as_ref().is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(5)) {
                self.toast = None;
            }

            if self.menu.is_none() && self.card.is_none() && self.prompt.is_none() {
                self.pick_frame(&p, screen, s);
            }

            // A name for a file or folder.
            if self.prompt.is_some() {
                self.prompt_frame(ui, screen, s);
            }

            // Wi-Fi password.
            if self.entry.is_some() {
                self.entry_frame(ui, screen, s);
            }

            // Splash on top until the library and the first artwork are in
            // (at most 4 s), then a short fade into the home screen.
            if !self.splash_done {
                let since_start = system::START.get().map_or(Duration::ZERO, |s| s.elapsed());
                let art_in = match self.games.get(self.sel).cloned() {
                    None => true,
                    Some(g) => g.hero.is_none() || self.art.get(g.appid, Kind::Hero, g.hero.as_ref()).is_some(),
                };
                let ready = (self.loaded && art_in) || since_start > Duration::from_secs(4);
                let shown = 1.0 - ctx.animate_bool_m(Id::unique("splash"), ready, 0.4);
                splash::draw(&p, screen, shown, self.splash_style);
                if ready && shown <= 0.0 {
                    self.splash_done = true;
                    system::log("splash done");
                } else {
                    ctx.request_repaint_after(Duration::from_millis(33));
                }
            }
            // A preview from Settings: the chosen splash for 3 s, faded in and out.
            if let Some(t) = self.splash_preview {
                let s = t.elapsed().as_secs_f32();
                if s > 3.0 {
                    self.splash_preview = None;
                } else {
                    let a = (s / 0.25).min(1.0).min((3.0 - s) / 0.4);
                    splash::draw(&p, screen, a, self.splash_style);
                    ctx.request_repaint_after(Duration::from_millis(33));
                }
            }
        }

        // The running game's live picture, in its Resume card: only while
        // nothing is drawn over it (Windows puts it on top of everything here).
        self.fx_tick(ctx);
        self.live_tick(ctx);

        // Clock: wake up at the next minute, otherwise stay idle.
        let secs = 60 - (system::unix_now() % 60);
        ctx.request_repaint_after(Duration::from_secs(secs));
    }
}
