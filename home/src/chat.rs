//! Steam chat, drawn natively: open, close, tick, navigation and drawing.

use super::*;

/// Steam's QR code, black on the white card `r` (whole pixels a square, crisp).
pub(crate) fn draw_qr(p: &Painter, r: Rect, code: &steamchat::Qr) {
    let n = code.n;
    let cell = (r.width() / n as f32).floor().max(1.0);
    let origin = (r.center() - Vec2::splat(cell * n as f32 / 2.0)).round();
    for (i, dark) in code.dark.iter().enumerate() {
        if *dark {
            let at = origin + Vec2::new((i % n) as f32 * cell, (i / n) as f32 * cell);
            p.rect_filled(Rect::from_min_size(at, Vec2::splat(cell)), CornerRadius::ZERO, Color32::BLACK);
        }
    }
}

/// When a chat message was sent: "14:05" today, "Yesterday 14:05", or "3 days ago".
pub(crate) fn clock_text(t: u64, now: u64) -> String {
    let (h, m) = system::clock();
    let offset = ((h as i64 * 60 + m as i64) - ((now / 60) % 1440) as i64 + 1440 + 720) % 1440 - 720;
    let local = |u: u64| (u as i64 / 60 + offset).rem_euclid(1440 * 100_000);
    let (lt, ln) = (local(t), local(now));
    let (day_t, day_n) = (lt / 1440, ln / 1440);
    let hm = format!("{}:{:02}", (lt % 1440) / 60, lt % 60);
    match day_n - day_t {
        0 => hm,
        1 => format!("Yesterday {hm}"),
        d => format!("{d} days ago"),
    }
}

impl App {
    /// A Steam conversation or the sign-in code is on screen.
    pub(crate) fn chat_open(&self) -> bool {
        self.chat_view.is_some() || self.chat_signin
    }

    pub(crate) fn open_chat(&mut self, id: u32) {
        self.chat_view = Some(id);
        self.chat_signin = false;
        self.chat_scroll = 0;
        self.want_chat_engine = true;
        if let Some(e) = &self.chat_engine {
            e.open(Some(id), true);
        }
        if self.overlay {
            self.overlay_focus = 10; // the hidden page may take the focus
        }
        system::log(&format!("steam chat: conversation opened (in-game menu {})", self.overlay));
    }

    pub(crate) fn close_chat(&mut self) {
        self.chat_view = None;
        self.chat_signin = false;
        if let Some(e) = &self.chat_engine {
            e.open(None, false);
        }
    }

    /// Every frame: start the hidden chat page when wanted, pass on new
    /// messages, and close the sign-in code once signed in.
    pub(crate) fn chat_tick(&mut self, frame: &eframe::Frame) {
        let sample = std::env::args().find(|a| a.starts_with("--chat-sample"));
        if let Some(a) = sample {
            if self.chat_engine.is_none() && steamchat::status() == steamchat::Status::Off {
                steamchat::sample(a.ends_with("=signin"));
                if a.ends_with("=signin") {
                    self.chat_signin = true;
                } else if a.ends_with("=open") {
                    self.chat_view = Some(2);
                }
            }
        } else if self.chat_engine.is_none() && self.want_chat_engine && webview::available() {
            self.want_chat_engine = false;
            let c = self.ctx.clone();
            match steamchat::Engine::start(frame, move || c.request_repaint()) {
                Ok(e) => {
                    if let Some(id) = self.chat_view {
                        e.open(Some(id), true);
                    }
                    self.chat_engine = Some(e);
                }
                Err(e) => system::log(&format!("steam chat: couldn't start ({e})")),
            }
        }
        // The hidden page must never keep keyboard focus: while it has it, the
        // home screen stops reading the controller (it looks frozen).
        if let Some(e) = &self.chat_engine {
            let focused = self.ctx.input(|i| i.viewport().focused.unwrap_or(true));
            let ours = self.web.is_none() && !self.want_web && self.prompt.is_none() && self.entry.is_none() && !self.overlay;
            if !focused && ours && system::home_in_front() {
                e.give_back_focus();
                if !self.chat_focus_logged {
                    self.chat_focus_logged = true;
                    system::log("steam chat: took keyboard focus; given back");
                }
            }
        }
        for (name, text) in steamchat::take_news() {
            if !self.chat_open() {
                let text = if text.chars().count() > 60 { format!("{}\u{2026}", text.chars().take(58).collect::<String>()) } else { text };
                self.toast(if text.is_empty() { format!("New message from {name}") } else { format!("{name}: {text}") });
            }
        }
        if self.chat_signin && steamchat::status() == steamchat::Status::Ready && !steamchat::friends().is_empty() {
            self.chat_signin = false;
            self.toast("Signed in to Steam chat".into());
        }
    }

    /// Controller moves while a conversation or the sign-in code is on screen.
    pub(crate) fn chat_nav(&mut self, n: Nav) {
        match n {
            Nav::Back => self.close_chat(),
            Nav::Home | Nav::Menu => {
                self.close_chat();
                self.menu = None;
            }
            Nav::Up if self.chat_view.is_some() => self.chat_scroll += 1,
            Nav::Down => self.chat_scroll = self.chat_scroll.saturating_sub(1),
            Nav::Accept => match self.chat_view {
                Some(id) => self.open_prompt(PromptKind::ChatMessage(id), String::new()),
                None => {
                    if let Some(e) = &self.chat_engine {
                        e.reload();
                    }
                }
            },
            _ => {}
        }
    }

    /// Steam chat over the home screen: a large panel in the middle.
    pub(crate) fn chat_frame(&mut self, p: &Painter, screen: Rect, s: f32) {
        p.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_premultiplied(0, 0, 0, 190));
        let panel = Rect::from_center_size(screen.center(), Vec2::new((1240.0 * s).min(screen.width() - 80.0 * s), screen.height() - 120.0 * s));
        p.rect_filled(panel, theme::radius(22.0 * s), theme::SURFACE);
        p.rect_stroke(panel, theme::radius(22.0 * s), Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
        self.draw_chat(p, panel.shrink2(Vec2::new(56.0 * s, 44.0 * s)), true, s);
    }

    /// A conversation (or the sign-in code) inside `area`; `hints`: draw the
    /// button hints along its bottom (the overlay has its own).
    pub(crate) fn draw_chat(&mut self, p: &Painter, area: Rect, hints: bool, s: f32) {
        let style = self.prompt_style();
        let bold = |z: f32| FontId::new(z * s, FontFamily::Name(BOLD.into()));
        let wide = area.width() > 800.0 * s;
        let hint_y = area.bottom() - 16.0 * s;
        let mut x = area.left();
        let list: &[(&str, &str)] = match (self.chat_view.is_some(), hints) {
            (true, true) => &[("A", "Write a message"), ("B", "Back"), ("\u{2195}", "Scroll")],
            (true, false) => &[("A", "Write"), ("B", "Back")],
            (false, _) => &[("A", "New code"), ("B", "Back")],
        };
        for (b, label) in list.iter().filter(|_| hints) {
            if *b == "\u{2195}" {
                let r = p.text(Pos2::new(x, hint_y), Align2::LEFT_CENTER, format!("\u{2191}\u{2193}  {label}"), FontId::proportional(24.0 * s), theme::text_muted());
                x = r.right() + 36.0 * s;
                continue;
            }
            let w = prompts::width(p, b, 15.0 * s, style);
            let g = prompts::draw(p, Pos2::new(x + w / 2.0, hint_y), 15.0 * s, b, style);
            let r = p.text(Pos2::new(g.right() + 10.0 * s, hint_y), Align2::LEFT_CENTER, *label, FontId::proportional(24.0 * s), theme::text_soft());
            if self.m.click(Rect::from_min_max(Pos2::new(g.left(), hint_y - 16.0 * s), Pos2::new(r.right(), hint_y + 16.0 * s))) {
                self.click_navs.extend(hint_nav(b));
            }
            x = r.right() + 36.0 * s;
        }
        let wrap = |text: &str, size: f32, col: Color32, w: f32| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = w;
            job.append(text, 0.0, egui::TextFormat { font_id: FontId::proportional(size * s), color: col, line_height: Some(size * 1.35 * s), ..Default::default() });
            p.layout_job(job)
        };

        let Some(id) = self.chat_view else {
            // Signing in: Steam's QR code, drawn here.
            p.text(Pos2::new(area.left(), area.top() + 24.0 * s), Align2::LEFT_CENTER, "Sign in to Steam chat", bold(if wide { 44.0 } else { 34.0 }), Color32::WHITE);
            let side = (if wide { 400.0 } else { 300.0 }) * s;
            let (text_w, qr) = if wide {
                (area.width() - side - 80.0 * s, Rect::from_min_size(Pos2::new(area.right() - side, area.top() + 90.0 * s), Vec2::splat(side)))
            } else {
                (area.width(), Rect::from_min_size(Pos2::new(area.center().x - side / 2.0, area.top() + 330.0 * s), Vec2::splat(side)))
            };
            let mut y = area.top() + 96.0 * s;
            for (n, step) in ["Open the Steam app on your phone", "Tap the Steam Guard shield", "Choose Scan a QR code, and point your phone at this code"].iter().enumerate() {
                let c = Pos2::new(area.left() + 20.0 * s, y + 20.0 * s);
                p.circle_filled(c, 20.0 * s, theme::RAISED_HI);
                p.text(c, Align2::CENTER_CENTER, (n + 1).to_string(), bold(22.0), Color32::WHITE);
                let g = wrap(step, if wide { 28.0 } else { 23.0 }, theme::TEXT, text_w - 64.0 * s);
                let h = g.size().y;
                p.galley(Pos2::new(area.left() + 64.0 * s, c.y - (28.0 * 1.35 * s).min(h) / 2.0), g, Color32::WHITE);
                y += h.max(40.0 * s) + 24.0 * s;
            }
            if wide {
                let g = wrap("Steam signs you in on its own page, kept hidden behind this one: Hearth never sees your password. You stay signed in, and new messages show up here even when Friends is closed.", 21.0, theme::text_muted(), text_w - 64.0 * s);
                p.galley(Pos2::new(area.left() + 64.0 * s, y + 12.0 * s), g, Color32::WHITE);
            }
            p.rect_filled(qr, theme::radius(18.0 * s), Color32::WHITE);
            match steamchat::status() {
                steamchat::Status::SignIn(Some(code)) => draw_qr(p, qr.shrink(18.0 * s), &code),
                steamchat::Status::Ready | steamchat::Status::Offline => {
                    p.text(qr.center(), Align2::CENTER_CENTER, "Signed in", bold(28.0), theme::INK);
                }
                _ => {
                    p.text(qr.center(), Align2::CENTER_CENTER, "Getting a code\u{2026}", FontId::proportional(24.0 * s), theme::INK);
                    self.ctx.request_repaint_after(Duration::from_millis(500));
                }
            }
            return;
        };

        // The conversation: who, then messages from the bottom up.
        let f = steamchat::friend(id);
        let name = f.as_ref().map_or_else(|| "Steam friend".to_string(), |f| f.name.clone());
        let r = if wide { 32.0 } else { 26.0 } * s;
        let c = Pos2::new(area.left() + r, area.top() + r);
        p.circle_filled(c, r, theme::accent());
        p.text(c, Align2::CENTER_CENTER, name.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_default(), bold(if wide { 30.0 } else { 24.0 }), Color32::WHITE);
        let online = f.as_ref().is_some_and(|f| f.online());
        let dot = c + Vec2::splat(r * 0.72);
        p.circle_filled(dot, 8.0 * s, theme::SURFACE);
        p.circle_filled(dot, 5.5 * s, if online { theme::GOOD } else { theme::text_off() });
        let tx = area.left() + r * 2.0 + 20.0 * s;
        p.text(Pos2::new(tx, c.y - 14.0 * s), Align2::LEFT_CENTER, files::fit(p, &name, &bold(if wide { 34.0 } else { 28.0 }), area.right() - tx), bold(if wide { 34.0 } else { 28.0 }), Color32::WHITE);
        let status = f.as_ref().map_or_else(String::new, |f| f.status());
        p.text(Pos2::new(tx, c.y + 18.0 * s), Align2::LEFT_CENTER, status, FontId::proportional(21.0 * s), if online { theme::GOOD } else { theme::text_muted() });
        let line_y = area.top() + r * 2.0 + 22.0 * s;
        p.line_segment([Pos2::new(area.left(), line_y), Pos2::new(area.right(), line_y)], Stroke::new(1.0, theme::RAISED_HI));

        let top = line_y + 10.0 * s;
        let bottom = if hints { hint_y - 44.0 * s } else { area.bottom() - 8.0 * s };
        let msgs = steamchat::messages();
        let me = steamchat::me();
        self.chat_scroll = self.chat_scroll.min(msgs.len().saturating_sub(1));
        if msgs.is_empty() {
            let note = match steamchat::status() {
                steamchat::Status::Ready => "No messages yet. Press A to say hello.",
                steamchat::Status::Offline => "Reconnecting to Steam\u{2026}",
                _ => "Loading messages\u{2026}",
            };
            p.text(Pos2::new(area.center().x, (top + bottom) / 2.0), Align2::CENTER_CENTER, note, FontId::proportional(24.0 * s), theme::text_muted());
        }
        let accent = theme::accent();
        let light = accent.r() as f32 * 0.299 + accent.g() as f32 * 0.587 + accent.b() as f32 * 0.114 > 170.0;
        let max_w = area.width() * if wide { 0.62 } else { 0.84 };
        let clip = p.with_clip_rect(Rect::from_min_max(Pos2::new(area.left() - 4.0 * s, top), Pos2::new(area.right() + 4.0 * s, bottom)).intersect(p.clip_rect()));
        let pad = Vec2::new(18.0 * s, 11.0 * s);
        let now = system::unix_now();
        let mut y = bottom;
        let end = msgs.len().saturating_sub(self.chat_scroll);
        for i in (0..end).rev() {
            let m = &msgs[i];
            let mine = me != 0 && m.from == me;
            let next = msgs.get(i + 1);
            let last_of_run = next.is_none_or(|n| n.from != m.from || n.time > m.time + 300);
            if last_of_run {
                let mut when = clock_text(m.time, now);
                if m.sending {
                    when.push_str(" \u{00B7} Sending\u{2026}");
                }
                if m.failed {
                    when = "Not sent".into();
                }
                y -= 26.0 * s;
                let (pos, align) = if mine { (Pos2::new(area.right() - 6.0 * s, y + 12.0 * s), Align2::RIGHT_CENTER) } else { (Pos2::new(area.left() + 6.0 * s, y + 12.0 * s), Align2::LEFT_CENTER) };
                clip.text(pos, align, when, FontId::proportional(18.0 * s), if m.failed { theme::WARN } else { theme::text_off() });
            }
            let ink = if mine && light { theme::INK } else { Color32::WHITE };
            let g = wrap(&m.text, if wide { 25.0 } else { 22.0 }, ink, max_w - pad.x * 2.0);
            let size = g.size() + pad * 2.0;
            y -= size.y;
            let x0 = if mine { area.right() - size.x } else { area.left() };
            let bubble = Rect::from_min_size(Pos2::new(x0, y), size);
            let fill = if mine { if m.sending { theme::fade(accent, 0.55) } else { accent } } else { theme::RAISED_HI };
            clip.rect_filled(bubble, theme::radius(18.0 * s), fill);
            clip.galley(bubble.min + pad, g, ink);
            y -= if last_of_run { 14.0 } else { 6.0 } * s;
            if y < top {
                break;
            }
        }
        if self.chat_scroll > 0 {
            let c = Pos2::new(area.center().x, bottom + 22.0 * s);
            let label = "Newer messages below";
            let g = p.layout_no_wrap(label.into(), FontId::proportional(19.0 * s), theme::text_soft());
            let pill = Rect::from_center_size(c, g.size() + Vec2::new(32.0 * s, 12.0 * s));
            p.rect_filled(pill, CornerRadius::same((pill.height() / 2.0) as u8), theme::RAISED);
            p.galley(pill.center() - g.size() / 2.0, g, theme::text_soft());
        }
        // Mark as read while it's on screen.
        if let Some(e) = &self.chat_engine {
            if f.as_ref().is_some_and(|f| f.unread > 0) {
                e.open(Some(id), true);
            }
        }
    }
}
