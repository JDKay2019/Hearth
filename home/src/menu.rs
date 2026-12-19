//! Menu drawing and actions: draw the menu, run an action, open a page, go back, Quick Settings actions.

use super::*;
use crate::theme::Motion;

impl App {
    /// Quick Settings rows that act without closing the menu.
    pub(crate) fn quick_action(&mut self, a: Action) {
        let q = &self.qs;
        match a {
            Action::Info => self.open_page(Page::Network),
            Action::NetAdapter(i) => {
                if let Some(a) = q.adapters.get(i as usize) {
                    self.netui.adapter = a.index;
                    self.open_page(Page::NetAdapter);
                }
            }
            Action::NetSaved(i) => {
                if let Some(s) = q.saved.get(i as usize) {
                    self.netui.saved = s.name.clone();
                    self.open_page(Page::NetSavedOne);
                }
            }
            Action::NetField(f) => {
                if let Some(d) = &self.netui.draft {
                    let text = d.field(f).to_string();
                    self.open_prompt(PromptKind::Net(f), text);
                }
            }
            Action::NetApply => {
                if let Some(m) = &mut self.menu {
                    m.confirm = None;
                }
                let Some(d) = self.netui.draft.clone() else { return };
                let now = netui::adapter(q, d.index).map(netui::Draft::from);
                if now.as_ref() == Some(&d) {
                    self.toast("Nothing has changed".into());
                    return;
                }
                match d.request() {
                    Ok(r) if !q.helper && !self.dry_run => {
                        let _ = r;
                        self.toast("Changing IP settings needs the installed version of Hearth".into());
                    }
                    Ok(r) => {
                        self.quick.network_change(r, d.describe());
                        self.go_back();
                    }
                    Err(e) => self.toast(e.into()),
                }
            }
            Action::NetForget => {
                if let Some(m) = &mut self.menu {
                    m.confirm = None;
                }
                let ssid = self.netui.saved.clone();
                self.quick.network_change(netreq::Request::Forget { ssid: ssid.clone() }, format!("forget {ssid}"));
                self.qs.saved.retain(|s| s.name != ssid);
                self.go_back();
            }
            Action::WifiRescan => self.quick.wifi_scan(),
            Action::WifiNet(i) => {
                let Some(n) = q.networks.get(i as usize).cloned() else { return };
                if n.connected {
                    self.toast(format!("Connected to {}", n.ssid));
                } else if n.profile.is_some() || !n.secured {
                    self.quick.connect(n, None);
                } else {
                    // A new secured network: ask for its password.
                    self.entry = Some((n, String::new()));
                    osk::show();
                    self.entry_osk = osk::visible();
                    remote::TYPING.store(true, Ordering::Relaxed);
                }
            }
            Action::BtDevice(i) => {
                if let Some(d) = q.paired.get(i as usize).cloned() {
                    self.quick.unpair(&d);
                }
                if let Some(m) = &mut self.menu {
                    m.confirm = None;
                }
            }
            Action::BtFound(i) => {
                if let Some(d) = q.found.get(i as usize).cloned() {
                    self.quick.pair(&d);
                }
            }
            _ => {}
        }
    }

    /// The side menu: a panel on the right of `screen`, with its title, rows and values.
    pub(crate) fn draw_menu(&mut self, ui: &egui::Ui, p: &egui::Painter, screen: Rect, s: f32) {
        let open = theme::ease_out(ui.ctx().animate_bool_m(Id::unique("menu-open"), self.menu.is_some(), 0.2));
        if self.menu.is_some() {
            self.menu_last = self.menu.clone();
        } else if open > 0.01 && self.menu_last.is_some() {
            // Closing: the last page slides away; the mouse doesn't act on it.
            self.menu = self.menu_last.clone();
            self.ghost = true;
            self.draw_menu(ui, p, screen, s);
            self.ghost = false;
            self.menu = None;
            return;
        } else {
            self.menu_last = None;
        }
        if self.menu.is_some() {
            p.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_premultiplied(0, 0, 0, (120.0 * open) as u8));
            let shift = (1.0 - open) * 560.0 * s;
            let panel = Rect::from_min_max(Pos2::new(screen.right() - 560.0 * s + shift, screen.top()), Pos2::new(screen.right() + shift, screen.bottom()));
            theme::panel(p, panel, 0.0);
            theme::edge(p, panel.left(), panel.top(), panel.bottom(), s);
            self.draw_menu_in(ui, p, panel, panel.top() + 170.0 * s, true, s);
        }
    }

    /// The menu page's rows in `panel` from `rows_top` down, under its title
    /// and subtitle when `titled`.
    pub(crate) fn draw_menu_in(&mut self, ui: &egui::Ui, p: &egui::Painter, panel: Rect, rows_top: f32, titled: bool, s: f32) {
        if let Some(m) = &self.menu {
            if titled {
                p.text(
Pos2::new(panel.left() + 56.0 * s, panel.top() + 80.0 * s), Align2::LEFT_CENTER, match (m.page, &self.settings.friend) { (Page::Friend, Some(f)) => files::fit(p, &f.name, &FontId::new(40.0 * s, FontFamily::Name(BOLD.into())), panel.width() - 100.0 * s), _ => title(m.page).to_string() }, FontId::new(40.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
            }
            // Under the title: where you are, or the trial countdown.
            let sub = match (m.page, self.settings.trial.as_ref()) {
                (Page::KeepVideo, Some((t, deadline))) => {
                    let left = deadline.saturating_duration_since(Instant::now()).as_secs() + 1;
                    let what = match t {
                        Trial::Mode(_, mode) => format!("{} \u{00D7} {} at {} Hz", mode.w, mode.h, mode.hz),
                        Trial::Project(_, p) => p.name().to_string(),
                    };
                    Some((format!("{what}. Reverting in {left} s"), theme::WARN))
                }
                (Page::HdrCal, _) => Some(match self.settings.reported {
                    Some(c) => (format!("Windows now: {} \u{00B7} {} \u{00B7} {}", trim_nits(c.min), trim_nits(c.peak), hdrcal::nits(c.full)), theme::text_muted()),
                    None => ("Turn on HDR to calibrate".to_string(), theme::WARN),
                }),
                (Page::InGame, _) => {
                    let running = self.running.load(Ordering::Relaxed);
                    let name = self.all_games.iter().find(|g| g.appid == running).map(|g| g.name.clone()).unwrap_or_else(|| "Your game".into());
                    Some((format!("Playing {name}"), theme::text_muted()))
                }
                (Page::Performance, _) if self.profile_on.is_some_and(|(id, _, _)| !profiles::get(id).is_empty()) && (self.dry_run || profiles::pending().is_some()) => Some((format!("Your usual settings \u{00B7} {} overrides some while it runs", self.game_name(self.profile_on.map_or(0, |p| p.0))), theme::WARN)),
                (Page::Performance, _) => Some((perf_subtitle(&self.amd.snapshot()), theme::text_muted())),
                (Page::GpuTuning, _) => Some(("AMD's own tuning, as in Adrenalin".to_string(), theme::text_muted())),
            (Page::Scaling, _) => Some(("AMD's driver settings, for every game".to_string(), theme::text_muted())),
            (Page::Cpu, _) => Some(self.cpu_subtitle()),
            (Page::StatsOverlay, _) => Some(("Shown here while this page is open".to_string(), theme::text_muted())),
                (Page::Launchers, _) => Some(("Steam installs through Steam; SteamCMD is the fail-safe".to_string(), theme::text_muted())),
                (Page::GogAccount, _) => gog::user().map(|u| (format!("Signed in as {u}"), theme::text_muted())),
                (Page::SteamAccount, _) => library::steam_account().map(|a| (format!("Hearth's downloads sign in as {a}"), theme::text_muted())),
                (Page::SteamDownload, _) => self.settings.steam_pick.as_ref().map(|(id, name)| (format!("{name} \u{00B7} {}", steamcmd::status(*id).map(|p| steam_line(&p)).unwrap_or_default()), theme::text_muted())),
                (Page::GameSettings, _) if self.settings.game_pick == 0 => Some(("Start a game to give it its own settings".to_string(), theme::text_muted())),
                (Page::GameSettings, _) => Some((if self.all_games.iter().any(|g| g.appid == self.settings.game_pick) { format!("Only for {}, while it runs", self.game_name(self.settings.game_pick)) } else { "Only for this game, while it runs".into() }, theme::accent())),
                (Page::GameOptions, _) => self.all_games.iter().find(|g| g.appid == self.settings.game_pick).map(|g| (g.name.clone(), theme::text_muted())),
                (Page::Hidden, _) => Some(("A shows a game in the library again".to_string(), theme::text_muted())),
                (Page::Music, _) => media::current().map(|m| (now_line(&m), theme::text_muted())),
                (Page::GogDownload, _) => self.settings.gog_pick.as_ref().map(|(id, name)| {
                    let line = gog::status(id).map(|p| {
                        let mut t = p.label();
                        if p.speed > 0 {
                            t += &format!(" \u{00B7} {}/s", gog::size_text(p.speed));
                        }
                        t
                    });
                    (format!("{name} \u{00B7} {}", line.unwrap_or_default()), theme::text_muted())
                }),
                (Page::Notifications, _) => Some((self.settings.notif_rows.get(m.sel).map_or("What was shown over a game or as a toast".to_string(), |e| e.text.clone()), theme::text_muted())),
                (Page::Lists, _) => {
                    let item = page_items(m.page, &self.qs, &self.netui, &self.settings).get(m.sel).map(|i| i.action);
                    let hint = match item {
                        Some(Action::ListOpen(i)) => self.settings.list_rows.get(i as usize).map(|r| lists::Smart::of(r.3).map_or("Made by you: add games from a game's Options", |s| s.hint())),
                        _ => None,
                    };
                    Some((hint.unwrap_or("Rows on the home screen: smart lists fill themselves").to_string(), theme::text_muted()))
                }
                (Page::PlayTime, _) => Some(("Counted from the games started in Hearth; Steam's own total is used for the overall list".to_string(), theme::text_muted())),
                (Page::Downloads, _) => Some(match downloads::hold() {
                    Some(h) => (downloads::held_note(h, &self.settings.dl), theme::WARN),
                    None => ("Hearth's installs; Steam's own downloads are shown only".to_string(), theme::text_muted()),
                }),
                (Page::Audio | Page::Video | Page::Interface, _) => Some(("Settings".to_string(), theme::text_muted())),
                (Page::GuideSetup, _) => Some((if self.settings.guide_local { "Shares the GPU with the game; may err on facts" } else { "Your own API key, billed by the provider" }.to_string(), theme::text_muted())),
                (Page::Quick | Page::Wifi | Page::Bluetooth | Page::BtPair, _) => self.qs.busy.clone().map(|b| (b, theme::WARN)),
                (Page::Network | Page::NetAdapter | Page::NetIp | Page::NetSaved | Page::NetSavedOne, _) if self.qs.busy.is_some() => self.qs.busy.clone().map(|b| (b, theme::WARN)),
                (Page::NetAdapter, _) => netui::adapter(&self.qs, self.netui.adapter).map(|a| (format!("{} \u{00B7} {}", netui::kind(a), a.name), theme::text_muted())),
                (Page::NetIp, _) if !self.qs.helper && !self.dry_run => Some(("Changing these needs the installed version".to_string(), theme::WARN)),
                (Page::NetIp, _) => self.netui.draft.as_ref().map(|d| (format!("{} \u{00B7} nothing changes until Apply", d.name), theme::text_muted())),
                (Page::NetSavedOne, _) => Some((self.netui.saved.clone(), theme::text_muted())),
                (Page::OpenOne, _) => self.settings.open_now.get(self.settings.open_pick).map(|o| (o.label.clone(), theme::text_muted())),
                (Page::TileOptions | Page::TileMove, _) => self.sections.selected_app().map(|a| (a.name.clone(), theme::text_muted())),
                _ => None,
            };
            if let (true, Some((text, color))) = (titled, sub) {
                p.text(Pos2::new(panel.left() + 56.0 * s, panel.top() + 122.0 * s), Align2::LEFT_CENTER, text, FontId::proportional(22.0 * s), color);
            }
            let amd_snap = self.amd_view();
            let mut chosen = None;
            let mut hovered = None;
            // Long pages scroll: keep the selected row in view above the button hints.
            let list = page_items(m.page, &self.qs, &self.netui, &self.settings);
            // Rows are 76 high, headings 52; the first row shown is the earliest
            // that keeps the selected one in view.
            let row_h = |it: &Item| if it.action == Action::Caption { 52.0 * s } else { 76.0 * s };
            let avail = (panel.bottom() - 130.0 * s) - rows_top;
            let sel = m.sel.min(list.len().saturating_sub(1));
            let mut first = 0;
            while first < sel && list[first..=sel].iter().map(row_h).sum::<f32>() > avail + 0.5 {
                first += 1;
            }
            let (mut last, mut used) = (first, 0.0);
            while last < list.len() && used + row_h(&list[last]) <= avail + 0.5 {
                used += row_h(&list[last]);
                last += 1;
            }
            // A small chevron: up (-1) or down (+1).
            let arrow = |y: f32, dir: f32| {
                let c = Pos2::new(panel.center().x, y);
                let (dx, dy) = (10.0 * s, 5.0 * s * dir);
                let stroke = Stroke::new(2.5 * s, theme::text_muted());
                p.line_segment([c + Vec2::new(-dx, -dy), c + Vec2::new(0.0, dy)], stroke);
                p.line_segment([c + Vec2::new(0.0, dy), c + Vec2::new(dx, -dy)], stroke);
            };
            if first > 0 {
                arrow(rows_top - 14.0 * s, -1.0);
            }
            if last < list.len() {
                arrow(rows_top + used + 2.0 * s, 1.0);
            }
            if sel >= first && sel < last && list[sel].action != Action::Caption {
                let target = rows_top + list[first..sel].iter().map(row_h).sum::<f32>();
                let key = Id::unique(("menu-sel", format!("{:?}", m.page), panel.left().round() as i32));
                let at = ui.ctx().animate_value_m(key, target, 0.1);
                let r = Rect::from_min_size(Pos2::new(panel.left() + 24.0 * s, at + 4.0 * s), Vec2::new(panel.width() - 48.0 * s, row_h(&list[sel]) - 8.0 * s));
                theme::selection(p, r, 12.0 * s, s);
            }
            let mut pending_tab = false;
            let mut y = rows_top;
            for (i, item) in list.iter().enumerate().take(last).skip(first) {
                let h = row_h(item);
                if item.action == Action::Caption {
                    if i > first {
                        theme::divider(p, panel.left() + 24.0 * s, panel.right() - 24.0 * s, y + h * 0.12, s);
                    }
                    theme::caption(p, Pos2::new(panel.left() + 52.0 * s, y + h * 0.62), &item.label, s);
                    y += h;
                    continue;
                }
                let label = item.label.clone();
                let r = Rect::from_min_size(Pos2::new(panel.left() + 24.0 * s, y + 4.0 * s), Vec2::new(panel.width() - 48.0 * s, h - 8.0 * s));
                y += h;
                let selected = i == m.sel;
                if !selected {
                    theme::row(p, r, 12.0 * s, s);
                }
                // The overlay's Performance tabs: the game, All games, Stats overlay.
                if item.action == Action::PerfScope {
                    let tabs = self.perf_tabs();
                    let inner = r.shrink2(Vec2::new(10.0 * s, 8.0 * s));
                    let w = inner.width() / tabs.len() as f32;
                    let font = FontId::proportional(22.0 * s);
                    for (j, (t, name)) in tabs.iter().enumerate() {
                        let seg = Rect::from_min_size(Pos2::new(inner.left() + w * j as f32, inner.top()), Vec2::new(w, inner.height())).shrink(3.0 * s);
                        let on = *t == self.perf_tab;
                        if on {
                            p.rect_filled(seg, seg.height() / 2.0, theme::accent());
                        }
                        let name = files::fit(p, name, &font, seg.width() - 16.0 * s);
                        let col = if on { Color32::from_rgb(20, 20, 24) } else if selected { theme::TEXT } else { theme::text_soft() };
                        p.text(seg.center(), Align2::CENTER_CENTER, name, font.clone(), col);
                        if !self.ghost && mouse_clicked(ui, seg, Id::unique(("perf-tab", j))) && !on {
                            self.perf_tab = *t;
                            pending_tab = true;
                        }
                    }
                    continue;
                }
                // "Apply" is dimmed until a different mode is picked.
                // Greyed: nothing to apply yet, or an AMD setting that is unsupported
                // or whose master setting (e.g. Radeon Chill for its min/max) is off.
                let idle = (item.action == Action::ApplyVideo && self.settings.pending == self.settings.current)
                    || (item.action == Action::ApplyProject && self.settings.project_pending == self.settings.project)
                    || (matches!(item.action, Action::HdrMin | Action::HdrPeak | Action::HdrFull | Action::HdrReset) && self.settings.cal.is_none())
                    || (item.action == Action::AmdApply && self.amd_pending.is_empty())
                    || (item.action == Action::CpuApply && self.cpu_pending.is_empty())
                    || (matches!(item.action, Action::CpuSet(_) | Action::ProfCpu(_)) && !cpu::available())
                    || matches!(item.action, Action::Amd(k) if !amd_snap.usable(k));
                let (text, color) = if m.confirm.is_some_and(|(c, _)| c == i) {
                    let what = if matches!(item.action, Action::BtDevice(_)) { format!("remove {label}") } else if item.action == Action::Quit { "quit Hearth".into() } else { label.to_lowercase() };
                    (format!("Press A again to {what}"), theme::WARN)
                } else if idle {
                    (label.to_string(), theme::text_off())
                } else {
                    (label.to_string(), if selected { theme::TEXT } else { theme::text_soft() })
                };
                let name = p.text(Pos2::new(r.left() + 28.0 * s, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(29.0 * s), color);
                if item.action.shows_value() {
                    let mut value = self.value_text(item.action);
                    if value.chars().count() > 22 {
                        value = value.chars().take(21).collect::<String>() + "\u{2026}";
                    }
                    let vcolor = if idle { theme::text_off() } else if selected { theme::TEXT } else { theme::text_muted() };
                    // A reading's colour shows in its colour.
                    let vcolor = match item.action {
                        Action::OvColor(i) => {
                            let p = overlay::PALETTE[overlay::config().colors[i as usize] as usize];
                            Color32::from_rgb(p.1, p.2, p.3)
                        }
                        _ => vcolor,
                    };
                    let vfont = FontId::proportional(26.0 * s);
                    let right = r.right() - 24.0 * s;
                    // Long values fit beside the name (and the arrows, when shown).
                    let arrows = if selected && !idle && item.action.adjustable() { 2.0 * (14.0 + 12.0) * s } else { 0.0 };
                    let tag = self.override_tag(item.action);
                    let tag = tag.filter(|_| true);
                    let tag_w = tag.map_or(0.0, |t| p.layout_no_wrap(t.to_string(), FontId::proportional(15.0 * s), theme::TEXT).size().x + 30.0 * s);
                    let value = files::fit(p, &value, &vfont, (right - name.right() - 28.0 * s - arrows - tag_w).max(40.0 * s));
                    // On / off settings are switches (an AMD number that is off isn't).
                    let ranged = matches!(item.action, Action::Amd(k) if { let st = amd_snap.knob(k); st.max - st.min > 1 });
                    let vleft;
                    if (value == "On" || value == "Off") && !ranged && item.action != Action::Spatial {
                        theme::switch(p, Pos2::new(right, r.center().y), value == "On", s, !idle);
                        vleft = right - 56.0 * s;
                    } else {
                        let left = if selected && !idle && item.action.adjustable() {
                            let a = p.text(Pos2::new(right, r.center().y), Align2::RIGHT_CENTER, "\u{203A}", FontId::proportional(32.0 * s), theme::accent());
                            let v = p.text(Pos2::new(a.left() - 14.0 * s, r.center().y), Align2::RIGHT_CENTER, value, vfont, vcolor);
                            p.text(Pos2::new(v.left() - 14.0 * s, r.center().y), Align2::RIGHT_CENTER, "\u{2039}", FontId::proportional(32.0 * s), theme::accent()).left()
                        } else {
                            p.text(Pos2::new(right, r.center().y), Align2::RIGHT_CENTER, value, vfont, vcolor).left()
                        };
                        // Numbers with a range get a slider beside them.
                        if let Some(f) = self.value_fraction(item.action, &amd_snap) {
                            let w = 110.0 * s;
                            let track = Rect::from_min_size(Pos2::new(left - 20.0 * s - w, r.center().y - 2.5 * s), Vec2::new(w, 5.0 * s));
                            theme::slider(p, track, f, selected && !idle, s);
                        }
                        vleft = left;
                    }
                    // A game override says so beside its value.
                    if let Some(t) = tag {
                        let col = if t == "OVERRIDE" { theme::accent() } else { theme::WARN };
                        let g = p.layout_no_wrap(t.to_string(), FontId::proportional(15.0 * s), col);
                        let pill = Rect::from_min_size(Pos2::new(vleft - 16.0 * s - g.size().x - 16.0 * s, r.center().y - 12.0 * s), Vec2::new(g.size().x + 16.0 * s, 24.0 * s));
                        if pill.left() > name.right() + 8.0 * s {
                            p.rect_stroke(pill, 12.0 * s, egui::Stroke::new(1.5 * s, col), egui::StrokeKind::Inside);
                        p.galley(Pos2::new(pill.left() + 8.0 * s, pill.center().y - g.size().y / 2.0), g, col);
                        } else {
                            // No room: a dot instead.
                            p.circle_filled(Pos2::new(vleft - 14.0 * s, r.center().y), 5.0 * s, col);
                        }
                    }
                }
                if let (Some(w), Some(c)) = (hdr_slider(item.action), self.settings.cal) {
                    let track = Rect::from_min_size(Pos2::new(r.left() + 28.0 * s, r.bottom() - 11.0 * s), Vec2::new(r.width() - 56.0 * s, 4.0 * s));
                    theme::slider(p, track, c.fraction(w), selected, s);
                }
                if !self.ghost && mouse_clicked(ui, r, Id::unique(("menu", i))) {
                    chosen = Some(i);
                }
                if !self.ghost && self.m.hover(r) {
                    hovered = Some(i);
                }
            }
            if let (Some(i), Some(m)) = (hovered, &mut self.menu) {
                if m.sel != i {
                    m.sel = i;
                    m.confirm = None;
                }
            }
            if let Some(i) = chosen {
                if let Some(m) = &mut self.menu {
                    m.sel = i;
                }
                self.nav(Nav::Accept);
            }
            if pending_tab {
                self.open_page(Page::Performance);
                if let Some(m) = &mut self.menu {
                    m.sel = 0;
                }
            }
        }
    }

    pub(crate) fn run_action(&mut self, a: Action) {
        self.menu = None;
        match a {
            Action::LibSearch => self.open_search(),
            Action::Surprise => self.surprise_me(),
            Action::GuidePick => self.guide_pick(),
            Action::ProfRevert => self.put_usual_back(),
            Action::ProfClear => {
                let id = self.settings.game_pick;
                profiles::set(id, profiles::Profile::default());
                self.profile_live(id);
                self.menu = Some(Menu::at(Page::GameSettings, 0));
                self.toast("Overrides cleared: this game uses your usual settings".into());
            }
            Action::LibClear => self.clear_search(),
            Action::Desktop if self.overlay => {
                // From a game: straight to the desktop, the game keeps running.
                self.overlay = false;
                self.menu = None;
                if self.dry_run {
                    self.toast("Dry run: would switch to the desktop".into());
                    return;
                }
                // Minimize mode: the game would stay in front, so it goes down too
                // (with Slide it stays where it is, on the console desktop).
                if !prefs::virtual_desktop() {
                    let w = remote::GAME_WINDOW.load(Ordering::Relaxed);
                    if w != 0 {
                        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(w as _, windows_sys::Win32::UI::WindowsAndMessaging::SW_MINIMIZE) };
                    }
                }
                system::log("overlay: switch to the desktop");
                system::manager("--desktop");
            }
            Action::Quit => {
                if self.dry_run {
                    self.toast("Dry run: would close Hearth".into());
                } else {
                    system::log("portable: quit");
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Action::Desktop => {
                system::log("menu: switch to the desktop");
                if !system::manager("--desktop") {
                    self.toast("Hearth isn't running".into());
                }
            }
            Action::Browser => {
                if prefs::browser().is_empty() && webview::available() {
                    // Built in: opened on the next frame, which has the window.
                    self.want_web = true;
                    self.menu = None;
                } else if self.dry_run {
                    self.toast("Dry run: would open the web browser".into());
                } else if !system::open_browser() {
                    self.toast("Couldn't open a web browser".into());
                }
            }
            Action::Files => self.open_files(),
            Action::Apps => self.open_apps(),
            a @ (Action::FileOpen | Action::FileAddGame | Action::FileRename | Action::FileCopy | Action::FileCut | Action::FilePaste | Action::FileNewFolder | Action::FileDelete) => self.file_action(a),
            Action::AppSwitch | Action::AppClose => {
                let w = self.apps.as_ref().and_then(|x| x.selected_window().cloned());
                match w {
                    None => self.toast("Choose an open app first".into()),
                    Some(_) if self.dry_run => self.toast("Test run: no apps are switched or closed".into()),
                    Some(w) if a == Action::AppSwitch => shell::switch_to(w.hwnd),
                    Some(w) => {
                        shell::close_window(w.hwnd);
                        self.toast(format!("Closing {}", w.title));
                    }
                }
            }
            Action::Refresh => {
                self.refresh();
                self.toast(format!("{} games", self.games.len()));
            }
            Action::Sleep | Action::Hibernate | Action::Restart | Action::ShutDown if self.dry_run => {
                self.toast(format!("Dry run: would {}", match a {
                    Action::Sleep => "sleep",
                    Action::Hibernate => "hibernate",
                    Action::Restart => "restart",
                    _ => "shut down",
                }));
            }
            Action::ResetTuning => {
                if self.dry_run {
                    self.toast("Dry run: would reset GPU tuning".into());
                } else {
                    self.amd.reset_tuning();
                    self.toast("GPU tuning reset to AMD defaults".into());
                }
                self.menu = Some(Menu::at(Page::GpuTuning, 0));
            }
            Action::Hibernate if !self.settings.hib_ok => {
                self.toast("Hibernate is turned off in Windows (powercfg /hibernate on, as administrator)".into());
                self.menu = Some(Menu::at(Page::Power, 1));
            }
            Action::Sleep | Action::Hibernate | Action::Restart | Action::ShutDown if self.cloud_hold(match a { Action::Sleep => "Sleep", Action::Hibernate => "Hibernate", Action::Restart => "Restart", _ => "Shut down" }) => {}
            Action::Sleep => {
                power::perform(&power::Real, power::Act::Sleep, self.dry_run);
            }
            Action::Hibernate => {
                power::perform(&power::Real, power::Act::Hibernate, self.dry_run);
            }
            Action::RpSunshine | Action::RpMoonlight => self.remote_play_action(a),
            Action::CapSave | Action::CapToggle | Action::CapFolder | Action::CapClip(_) | Action::GameLayout => self.capture_action(a),
            Action::Restart => system::restart(),
            Action::ShutDown => system::shut_down(),
            // Menu-only actions are handled in nav().
            _ => {}
        }
    }

    pub(crate) fn open_page(&mut self, page: Page) {
        // Over a game, Performance opens on that game's settings unless "All games" was picked.
        let running = self.running.load(Ordering::Relaxed);
        self.settings.perf_scope = self.overlay;
        let page = match page {
            Page::Performance | Page::GameSettings | Page::StatsOverlay if self.overlay => {
                if running == 0 && self.perf_tab == 0 {
                    self.perf_tab = 1;
                }
                match (page, self.perf_tab) {
                    (Page::Performance, 0) => Page::GameSettings,
                    (Page::Performance, 2) => Page::StatsOverlay,
                    (p, _) => p,
                }
            }
            Page::GameSettings => Page::Performance,
            p => p,
        };
        match page {
            Page::Quick => {
                self.read_audio();
                self.quick.refresh();
            }
            Page::GuideSetup => self.guide_open_setup(),
            Page::Wifi => self.quick.wifi_scan(),
            Page::BtPair => self.quick.bt_scan(true),
            Page::Network | Page::NetSaved => self.quick.refresh(),
            Page::NetIp => self.netui.draft = netui::adapter(&self.qs, self.netui.adapter).map(netui::Draft::from),
            Page::Audio => self.read_audio(),
            Page::Power => self.settings.hib_ok = system::hibernate_enabled(),
            Page::Lists | Page::ListDelete | Page::GameCollections | Page::PlayTime => {
                // (the page is not open yet: the rows of Play time are read once it is)
                self.menu = Some(Menu::at(page, 0));
                self.refresh_list_pages();
            }
            Page::RemotePlay => self.settings.rp = remoteplay::detect(&remoteplay::Real),
            Page::Captures => self.load_clips(),
            Page::Cpu => {
                self.cpu_pending.clear();
                let c = self.ctx.clone();
                cpu::refresh(move || c.request_repaint());
            }
            Page::GameSettings => {
                self.settings.game_pick = self.running.load(Ordering::Relaxed);
                self.power_mode = system::power_mode();
                self.read_prof_env();
            }
            Page::Performance => {
                self.power_mode = system::power_mode();
                self.amd_pending.clear();
            }
            Page::HdrCal => {
                self.settings.reported = hdrcal::reported().map(|r| r.0);
                self.settings.cal = self.settings.reported;
            }
            Page::Video => {
                self.read_video();
                self.read_prof_env();
            }
            Page::OpenNow => self.read_open_now(),
            Page::Friends => {
                let c = self.ctx.clone();
                friends::refresh(false, move || c.request_repaint());
                self.want_chat_engine = true;
            }
            Page::Music => {
                let c = self.ctx.clone();
                media::watch(move || c.request_repaint());
            }
            Page::Hidden => {
                let mut v: Vec<(u32, String)> = self.hidden.iter().map(|id| (*id, self.all_games.iter().find(|g| g.appid == *id).map(|g| g.name.clone()).unwrap_or_else(|| "A game no longer listed".into()))).collect();
                v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
                self.settings.hidden_list = v;
            }
            _ => {}
        }
        // Performance pages: start below "Apply changes" (greyed until something changes).
        let mut first = usize::from(matches!(page, Page::Performance | Page::Scaling | Page::GpuTuning | Page::Cpu) && !(page == Page::Performance && self.settings.perf_scope) && !(page == Page::StatsOverlay && self.settings.perf_scope));
        if page == Page::TileMove {
            first = self.sections.selected_app().and_then(|a| sections::CATEGORIES.iter().position(|c| *c == self.sections.category(a))).unwrap_or(0);
        }
        let list = page_items(page, &self.qs, &self.netui, &self.settings);
        while list.get(first).is_some_and(|i| i.action == Action::Caption) {
            first += 1;
        }
        self.menu = Some(Menu::at(page, first));
    }

    pub(crate) fn go_back(&mut self) {
        let Some(m) = &self.menu else { return };
        if m.page == Page::Performance && !self.amd_pending.is_empty() {
            self.amd_pending.clear();
            self.toast("Changes not applied".into());
        }
        let Some(m) = &self.menu else { return };
        match (m.page, parent(m.page)) {
            (Page::KeepVideo, _) => self.revert_video(),
            (page, _) if self.overlay && (matches!(page, Page::GameSettings | Page::StatsOverlay) || OV_SECTIONS.iter().any(|(p, _, _)| *p == page)) => self.menu = None,
            (page, Some(up)) => {
                self.menu = Some(Menu::back_to(up, page));
            }
            (_, None) => self.menu = None,
        }
    }
}
