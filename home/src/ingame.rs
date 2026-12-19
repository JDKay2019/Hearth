//! The in-game overlay window: its frame, panel, achievements rows, slide animation.

use super::*;
use crate::theme::Motion;

/// A five-pointed star (favourite mark), drawn as convex pieces.
/// A rarity tier's name and its pill colours (text, background).
pub(crate) fn rarity_style(percent: f32) -> (&'static str, Color32, Color32) {
    let tier = achievements::rarity_tier(percent);
    let (fg, bg) = match tier {
        "Ultra rare" => (Color32::from_rgb(242, 192, 184), Color32::from_rgb(85, 48, 47)),
        "Rare" => (Color32::from_rgb(205, 184, 242), Color32::from_rgb(60, 47, 85)),
        "Uncommon" => (Color32::from_rgb(184, 205, 242), Color32::from_rgb(47, 59, 85)),
        _ => (theme::text_soft(), Color32::from_gray(52)),
    };
    (tier, fg, bg)
}

pub(crate) fn star(p: &Painter, c: Pos2, r: f32, color: Color32) {
    let pt = |i: usize, rad: f32| {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        c + Vec2::new(a.cos(), a.sin()) * rad
    };
    let inner = r * 0.45;
    let core: Vec<Pos2> = (0..5).map(|k| pt(2 * k + 1, inner)).collect();
    p.add(egui::Shape::convex_polygon(core, color, Stroke::NONE));
    for k in 0..5 {
        let tri = vec![pt(2 * k, r), pt(2 * k + 1, inner), pt((2 * k + 9) % 10, inner)];
        p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
    }
}

/// A small padlock.
pub(crate) fn lock(p: &Painter, c: Pos2, h: f32, color: Color32) {
    let body = Rect::from_center_size(c + Vec2::new(0.0, h * 0.18), Vec2::new(h * 0.8, h * 0.6));
    p.rect_filled(body, CornerRadius::same((h * 0.1) as u8), color);
    let st = Stroke::new(h * 0.12, color);
    let (l, rr, t) = (body.left() + h * 0.18, body.right() - h * 0.18, body.top() - h * 0.28);
    p.line_segment([Pos2::new(l, body.top()), Pos2::new(l, t + h * 0.12)], st);
    p.line_segment([Pos2::new(rr, body.top()), Pos2::new(rr, t + h * 0.12)], st);
    p.line_segment([Pos2::new(l, t + h * 0.12), Pos2::new(c.x, t - h * 0.02)], st);
    p.line_segment([Pos2::new(c.x, t - h * 0.02), Pos2::new(rr, t + h * 0.12)], st);
}

/// Live numbers under the Performance title.
/// The overlay menu's window: this process's top-level window titled
/// "Hearth overlay" (not the stats overlay, not another instance's).
pub(crate) fn ov_window() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
    let title: Vec<u16> = "Hearth overlay\0".encode_utf16().collect();
    let me = std::process::id();
    let mut h = std::ptr::null_mut();
    loop {
        h = unsafe { FindWindowExW(std::ptr::null_mut(), h, std::ptr::null(), title.as_ptr()) };
        if h.is_null() {
            return h;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        if pid == me {
            return h;
        }
    }
}

/// Put the overlay window `shown` (0..1) of its width in from the screen's left
/// edge at (left, top) in pixels; the part still off to the left is cut away
/// (it would show on a monitor there). False until the window exists.
pub(crate) fn ov_slide(left: f32, top: f32, shown: f32) -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER};
    let h = ov_window();
    if h.is_null() {
        return false;
    }
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetWindowRect(h, &mut r) };
    let (w, ht) = (r.right - r.left, r.bottom - r.top);
    let hidden = ((1.0 - shown.clamp(0.0, 1.0)) * w as f32).round() as i32;
    let x = left.round() as i32 - hidden;
    // The window's region changes only when it must: a region change makes
    // Windows redraw the window, a move doesn't. Off to the left it is cut
    // away only when a monitor there would show it.
    use std::sync::atomic::{AtomicI32, AtomicUsize};
    static RGN: AtomicI32 = AtomicI32::new(i32::MIN);
    static RGN_FOR: AtomicUsize = AtomicUsize::new(0);
    if RGN_FOR.swap(h as usize, Ordering::Relaxed) != h as usize {
        RGN.store(i32::MIN, Ordering::Relaxed); // a new window
    }
    let pt = windows_sys::Win32::Foundation::POINT { x: left.round() as i32 - 1, y: top.round() as i32 + 1 };
    let monitor_left = !unsafe { windows_sys::Win32::Graphics::Gdi::MonitorFromPoint(pt, windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTONULL) }.is_null();
    let want = if hidden >= w {
        -1 // nothing shown
    } else if hidden == 0 || !monitor_left {
        0 // all of it
    } else {
        hidden
    };
    unsafe {
        if RGN.swap(want, Ordering::Relaxed) != want {
            match want {
                -1 => SetWindowRgn(h, CreateRectRgn(0, 0, 0, 0), 1),
                0 => SetWindowRgn(h, std::ptr::null_mut(), 1),
                _ => SetWindowRgn(h, CreateRectRgn(hidden, 0, w, ht), 1),
            };
        }
        if r.left != x || r.top != top.round() as i32 {
            SetWindowPos(h, std::ptr::null_mut(), x, top.round() as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    true
}

impl App {
    /// One achievement: icon (greyed and locked until unlocked), name and
    /// description, and on the right the date and its rarity.
    pub(crate) fn ach_row(&mut self, lp: &Painter, ar: Rect, appid: u32, i: usize, a: &achievements::Ach, selected: bool, s: f32) {
        let unlocked = a.unlocked.is_some();
        if selected {
            theme::selection(lp, ar, 10.0 * s, s);
        } else {
            lp.rect_filled(ar, theme::radius(10.0 * s), theme::RAISED);
        }
        let pad = (ar.height() * 0.15).min(14.0 * s);
        let icon = Rect::from_min_size(ar.min + Vec2::splat(pad), Vec2::splat(ar.height() - pad * 2.0));
        let tex = a.icon.as_ref().and_then(|path| self.art.get(appid, Kind::Icon(i as u16), Some(path)));
        let secret = a.hidden && !unlocked;
        match &tex {
            Some(t) if !secret => {
                lp.image(t.id(), icon, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), if unlocked { Color32::WHITE } else { Color32::from_gray(70) });
            }
            _ if unlocked => {
                // Icon still on its way.
                lp.rect_filled(icon, CornerRadius::same((6.0 * s) as u8), Color32::from_rgb(74, 59, 28));
                star(lp, icon.center(), icon.height() * 0.3, theme::GOLD);
            }
            _ => {
                lp.rect_filled(icon, CornerRadius::same((6.0 * s) as u8), Color32::from_gray(44));
                lock(lp, icon.center(), icon.height() * 0.42, Color32::from_gray(120));
            }
        }
        if !unlocked && tex.is_some() && !secret {
            lock(lp, icon.right_bottom() - Vec2::splat(12.0 * s), 18.0 * s, theme::text_soft());
        }
        let (name, desc) = if secret { ("Hidden achievement".to_string(), "Keep playing to find out".to_string()) } else { (a.name.clone(), a.desc.clone()) };
        let tx = icon.right() + 18.0 * s;
        let date = a.unlocked.map(achievements::date_text).unwrap_or_default();
        // Right side: the rarity pill, with the date above it.
        let mut right_w = 0.0;
        let cy = ar.center().y;
        if let Some(r) = a.rarity {
            let (tier, fg, bg) = rarity_style(r);
            let pct = if r < 10.0 { format!("{r:.1}%") } else { format!("{r:.0}%") };
            let g = lp.layout_no_wrap(format!("{tier} \u{b7} {pct}"), FontId::proportional(16.0 * s), fg);
            let y = if date.is_empty() { cy } else { cy + 13.0 * s };
            let pill = Rect::from_min_size(Pos2::new(ar.right() - 16.0 * s - g.size().x - 20.0 * s, y - 13.0 * s), Vec2::new(g.size().x + 20.0 * s, 26.0 * s));
            lp.rect_filled(pill, CornerRadius::same((13.0 * s) as u8), bg);
            right_w = pill.width();
            lp.galley(pill.center() - g.size() / 2.0, g, fg);
        }
        if !date.is_empty() {
            let y = if a.rarity.is_some() { cy - 15.0 * s } else { cy };
            let r = lp.text(Pos2::new(ar.right() - 18.0 * s, y), Align2::RIGHT_CENTER, date, FontId::proportional(17.0 * s), theme::text_muted());
            right_w = f32::max(right_w, r.width());
        }
        let tw = ar.right() - tx - 16.0 * s - if right_w > 0.0 { right_w + 18.0 * s } else { 0.0 };
        let ink = if unlocked { Color32::WHITE } else { Color32::from_gray(175) };
        let ng = elide(lp, name, FontId::new(23.0 * s, FontFamily::Name(BOLD.into())), ink, tw);
        let dg = elide(lp, desc, FontId::proportional(18.0 * s), theme::text_muted(), tw);
        lp.galley(Pos2::new(tx, cy - ng.size().y - 1.0 * s), ng, ink);
        lp.galley(Pos2::new(tx, cy + 3.0 * s), dg, theme::text_muted());
    }

    /// The in-game overlay's panel: the running game (art, this session, live
    /// numbers), the page's rows, and the achievements; or a section's page.
    pub(crate) fn ov_panel(&mut self, ui: &egui::Ui, p: &Painter, panel: Rect, s: f32) {
        if self.chat_open() {
            let area = Rect::from_min_max(Pos2::new(panel.left() + 28.0 * s, panel.top() + 44.0 * s), Pos2::new(panel.right() - 28.0 * s, panel.bottom() - 96.0 * s));
            self.draw_chat(p, area, false, s);
            return;
        }
        let Some(page) = self.menu.as_ref().map(|m| m.page) else { return };
        let running = self.running.load(Ordering::Relaxed);
        let game = self.all_games.iter().find(|g| g.appid == running).cloned();
        if let Some(g) = game.as_ref().filter(|g| self.ov_ach.as_ref().is_none_or(|c| c.appid != g.appid)) {
            self.ov_ach = Some(Card { appid: g.appid, info: None, rx: achievements::load(g, self.ctx.clone()), sel: 0 });
        }
        if let Some(c) = &mut self.ov_ach {
            while let Ok(i) = c.rx.try_recv() {
                c.info = Some(i);
            }
        }
        let info = self.ov_ach.as_ref().filter(|c| c.appid == running).and_then(|c| c.info.clone());
        let inner = panel.shrink2(Vec2::new(28.0 * s, 0.0));
        let small = |t: &str| FontId::proportional(if t.is_empty() { 15.0 } else { 15.0 } * s);
        let mut y;
        match page {
            Page::InGame => {
                // The game: its art, name and this session.
                let head = Rect::from_min_size(Pos2::new(inner.left(), panel.top() + 28.0 * s), Vec2::new(inner.width(), 170.0 * s));
                let tex = game.as_ref().and_then(|g| g.hero.as_ref().and_then(|h| self.art.get(g.appid, Kind::Hero, Some(h))));
                match &tex {
                    Some(t) => {
                        let (ar, ai) = (head.width() / head.height(), t.resolution_vec2().x / t.resolution_vec2().y.max(1.0));
                        let uv = if ai > ar {
                            let u = (1.0 - ar / ai) / 2.0;
                            Rect::from_min_max(Pos2::new(u, 0.0), Pos2::new(1.0 - u, 1.0))
                        } else {
                            let v = (1.0 - ai / ar) / 2.0;
                            Rect::from_min_max(Pos2::new(0.0, v), Pos2::new(1.0, 1.0 - v))
                        };
                        p.image(t.id(), head, uv, Color32::WHITE);
                        // Darker towards the bottom, for the name.
                        let mut mesh = egui::Mesh::default();
                        let clear = Color32::from_black_alpha(20);
                        let dark = Color32::from_black_alpha(200);
                        mesh.colored_vertex(head.left_top(), clear);
                        mesh.colored_vertex(head.right_top(), clear);
                        mesh.colored_vertex(head.right_bottom(), dark);
                        mesh.colored_vertex(head.left_bottom(), dark);
                        mesh.add_triangle(0, 1, 2);
                        mesh.add_triangle(0, 2, 3);
                        p.add(mesh);
                    }
                    None => {
                        p.rect_filled(head, CornerRadius::same((10.0 * s) as u8), theme::RAISED_HI);
                    }
                }
                let name = game.as_ref().map_or_else(|| "Your game".to_string(), |g| g.name.clone());
                let ng = elide(p, name, FontId::new(30.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE, head.width() - 36.0 * s);
                p.galley(Pos2::new(head.left() + 18.0 * s, head.bottom() - 18.0 * s - ng.size().y), ng, Color32::WHITE);
                let mut sub = game.as_ref().map(|g| launchers::Launcher::of(g.source).name().to_string()).unwrap_or_default();
                if let Some((_, t)) = self.ov_since {
                    let m = t.elapsed().as_secs() / 60;
                    let played = if m < 1 { "just started".to_string() } else { format!("this session {}", achievements::play_text(m)) };
                    sub = if sub.is_empty() { played } else { format!("{sub}  \u{b7}  {played}") };
                }
                p.text(head.left_top() + Vec2::new(18.0 * s, 16.0 * s), Align2::LEFT_TOP, sub, FontId::proportional(17.0 * s), Color32::from_gray(230));

                // Live numbers.
                let m = self.amd.snapshot().metrics;
                let dash = || "\u{2013}".to_string();
                let stats = [
                    ("FPS", m.fps.map_or_else(dash, |f| f.to_string())),
                    ("GPU", m.usage.map_or_else(dash, |u| format!("{u:.0}%"))),
                    ("TEMP", m.temp.map_or_else(dash, |t| format!("{t:.0}\u{b0}C"))),
                    ("POWER", m.power.map_or_else(dash, |w| format!("{w:.0} W"))),
                    ("VRAM", m.vram_mb.map_or_else(dash, |v| format!("{:.1} GB", v as f32 / 1024.0))),
                ];
                let sy = head.bottom() + 22.0 * s;
                let cw = inner.width() / stats.len() as f32;
                for (k, (label, value)) in stats.iter().enumerate() {
                    let x = inner.left() + k as f32 * cw;
                    p.text(Pos2::new(x, sy), Align2::LEFT_TOP, *label, small(label), theme::text_muted());
                    p.text(Pos2::new(x, sy + 20.0 * s), Align2::LEFT_TOP, value, FontId::proportional(26.0 * s), Color32::WHITE);
                }
                // Resume, Home screen, Switch to desktop.
                let rows_top = sy + 76.0 * s;
                let n = page_items(page, &self.qs, &self.netui, &self.settings).len();
                self.draw_menu_in(ui, p, Rect::from_min_max(Pos2::new(panel.left(), panel.top()), Pos2::new(panel.right(), rows_top + n as f32 * 80.0 * s + 130.0 * s)), rows_top, false, s);
                y = rows_top + n as f32 * 80.0 * s + 16.0 * s;
            }
            Page::Achievements => {
                p.text(Pos2::new(inner.left(), panel.top() + 80.0 * s), Align2::LEFT_CENTER, "Achievements", FontId::new(40.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
                if let Some(g) = &game {
                    p.text(Pos2::new(inner.left(), panel.top() + 122.0 * s), Align2::LEFT_CENTER, &g.name, FontId::proportional(22.0 * s), theme::text_muted());
                }
                y = panel.top() + 160.0 * s;
            }
            Page::Guide => {
                self.draw_guide(p, panel, s);
                return;
            }
            _ => {
                self.draw_menu_in(ui, p, panel, panel.top() + 170.0 * s, true, s);
                return;
            }
        }

        // Achievements: a few on the Game page, all of them (scrolling) on their own.
        let full = page == Page::Achievements;
        let bottom = panel.bottom() - 100.0 * s;
        let note = match &info {
            None if game.is_none() => Some("No achievements for this game".to_string()),
            None => Some("Loading achievements\u{2026}".to_string()),
            Some(i) if !i.supported => Some("Achievements aren't shown for this launcher yet".to_string()),
            Some(i) if i.achs.is_empty() => Some("No achievements found".to_string()),
            _ => None,
        };
        let (got, total) = info.as_ref().map_or((0, 0), |i| (i.unlocked(), i.achs.len()));
        p.text(Pos2::new(inner.left(), y), Align2::LEFT_TOP, if total > 0 { format!("ACHIEVEMENTS  \u{b7}  {got} OF {total}") } else { "ACHIEVEMENTS".into() }, small(""), theme::text_muted());
        if total > 0 {
            let bar = Rect::from_min_size(Pos2::new(inner.right() - 120.0 * s, y + 6.0 * s), Vec2::new(120.0 * s, 6.0 * s));
            p.rect_filled(bar, CornerRadius::same(3), Color32::from_gray(50));
            p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * got as f32 / total as f32, bar.height())), CornerRadius::same(3), theme::GOLD);
        }
        y += 30.0 * s;
        if let Some(n) = note {
            p.text(Pos2::new(inner.left(), y + 6.0 * s), Align2::LEFT_TOP, n, FontId::proportional(22.0 * s), theme::text_soft());
            return;
        }
        let Some(info) = info else { return };
        let (ih, gap) = (84.0 * s, 10.0 * s);
        let visible = (((bottom - y) + gap) / (ih + gap)).floor().max(1.0) as usize;
        let appid = running;
        if full {
            self.ov_ach_sel = self.ov_ach_sel.min(info.achs.len().saturating_sub(1));
            let first = self.ov_ach_sel.saturating_sub(visible.saturating_sub(1));
            let scroll = self.ctx.animate_value_m(Id::unique("ov-ach-scroll"), first as f32 * (ih + gap), 0.15);
            let lp = p.with_clip_rect(Rect::from_min_max(Pos2::new(panel.left(), y), Pos2::new(panel.right(), bottom + 4.0 * s)));
            for (i, a) in info.achs.iter().enumerate() {
                let top = y + i as f32 * (ih + gap) - scroll;
                if top > bottom || top + ih < y {
                    continue;
                }
                self.ach_row(&lp, Rect::from_min_size(Pos2::new(inner.left(), top), Vec2::new(inner.width(), ih)), appid, i, a, i == self.ov_ach_sel, s);
                if self.m.hover(Rect::from_min_size(Pos2::new(inner.left(), top), Vec2::new(inner.width(), ih))) && top >= y && top + ih <= bottom + 4.0 * s {
                    self.ov_ach_sel = i;
                }
            }
        } else {
            for (i, a) in info.achs.iter().enumerate().take(visible) {
                self.ach_row(p, Rect::from_min_size(Pos2::new(inner.left(), y + i as f32 * (ih + gap)), Vec2::new(inner.width(), ih)), appid, i, a, false, s);
            }
        }
    }

    /// The in-game overlay: the side menu in its own window, on top of the game
    /// at the right of the screen. It takes the focus, so the game stops
    /// reading the controller (most pause) while it is open.
    pub(crate) fn overlay_frame(&mut self, ctx: &egui::Context) {
        let id = egui::ViewportId::from_hash_of("hearth-overlay");
        let area = ctx.input(|i| i.viewport().outer_rect).unwrap_or(Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 1080.0)));
        let s = layout_scale(area, self.ui_scale);
        let (rail_w, w) = (92.0 * s, 92.0 * s + 560.0 * s);
        let builder = egui::ViewportBuilder::default()
            .with_title("Hearth overlay")
            .with_decorations(false)
            .with_always_on_top()
            .with_active(false)
            .with_taskbar(false)
            .with_resizable(false)
            .with_position(Pos2::new(area.left() - w, area.top()))
            .with_inner_size(Vec2::new(w, area.height()));
        ctx.show_viewport_immediate(id, builder, |ctx, _| {
            let saved = self.m;
            self.m = Mouse::read(ctx);
            let mut keys = self.keyboard(ctx);
            if !keys.is_empty() {
                self.keys_last = true;
            }
            keys.extend(self.mouse_navs(ctx));
            self.click_navs.extend(keys);
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let screen = ui.max_rect();
                let p = ui.painter().clone();
                let rail = Rect::from_min_size(screen.min, Vec2::new(rail_w, screen.height()));
                let panel = Rect::from_min_max(Pos2::new(rail.right(), screen.top()), screen.max);
                p.rect_filled(rail, CornerRadius::ZERO, theme::BG);
                theme::panel(&p, panel, 0.0);
                theme::edge(&p, panel.left(), panel.top(), panel.bottom(), s);
                // The rail: one icon per section, the open one lit.
                let cur = self.menu.as_ref().map_or(0, |m| ov_section(m.page));
                let lbl = FontId::new(15.0 * s, FontFamily::Name(BOLD.into()));
                p.text(Pos2::new(rail.center().x, rail.top() + 36.0 * s), Align2::CENTER_CENTER, "LB", lbl.clone(), theme::text_off());
                let mut iy = rail.top() + 92.0 * s;
                let mut rail_click = None;
                for (i, (_, glyph, _)) in OV_SECTIONS.iter().enumerate() {
                    let r = Rect::from_center_size(Pos2::new(rail.center().x, iy), Vec2::splat(58.0 * s));
                    let on = i == cur;
                    if self.m.click(r) {
                        rail_click = Some(i);
                    }
                    if on {
                        theme::glow(&p, r, 12.0 * s, s, 0.8);
                        p.rect_filled(r, theme::radius(12.0 * s), theme::accent());
                    }
                    let ink = if on { theme::on_accent() } else { theme::text_muted() };
                    if glyph.is_empty() {
                        star(&p, r.center(), 14.0 * s, ink);
                    } else {
                        p.text(r.center(), Align2::CENTER_CENTER, *glyph, FontId::new(27.0 * s, FontFamily::Name(ICONS.into())), ink);
                    }
                    iy += 76.0 * s;
                }
                p.text(Pos2::new(rail.center().x, iy - 20.0 * s), Align2::CENTER_CENTER, "RB", lbl, theme::text_off());
                if let Some(i) = rail_click {
                    self.open_page(OV_SECTIONS[i].0);
                }
                let (h, m) = system::clock();
                p.text(Pos2::new(rail.center().x, rail.bottom() - 60.0 * s), Align2::CENTER_CENTER, format!("{h}:{m:02}"), FontId::proportional(20.0 * s), theme::text_soft());
                self.ov_panel(ui, &p, panel, s);
                // Hints.
                let y = screen.bottom() - 60.0 * s;
                let font = FontId::proportional(24.0 * s);
                let mut x = panel.left() + 28.0 * s;
                let style = self.prompt_style();
                let gr = 15.0 * s;
                let w = prompts::width(&p, "LB", gr, style);
                let a = prompts::draw(&p, Pos2::new(x + w / 2.0, y), gr, "LB", style);
                let w = prompts::width(&p, "RB", gr, style);
                let b = prompts::draw(&p, Pos2::new(a.right() + 6.0 * s + w / 2.0, y), gr, "RB", style);
                let r = p.text(Pos2::new(b.right() + 10.0 * s, y), Align2::LEFT_CENTER, "Sections", font.clone(), theme::text_soft());
                x = r.right() + 36.0 * s;
                let on_list = self.menu.as_ref().is_some_and(|m| m.page == Page::Achievements);
                let hints: &[(&str, &str, Color32)] = if on_list { &[("B", "Back", Color32::from_rgb(220, 80, 70))] } else { &[("A", "Select", Color32::from_rgb(92, 196, 92)), ("B", "Back", Color32::from_rgb(220, 80, 70))] };
                for &(b, label, _) in hints {
                    let w = prompts::width(&p, b, gr, style);
                    let g = prompts::draw(&p, Pos2::new(x + w / 2.0, y), gr, b, style);
                    let r = p.text(Pos2::new(g.right() + 10.0 * s, y), Align2::LEFT_CENTER, label, font.clone(), theme::text_soft());
                    if self.m.click(Rect::from_min_max(Pos2::new(x, y - 16.0 * s), Pos2::new(r.right(), y + 16.0 * s))) {
                        self.click_navs.extend(hint_nav(b));
                    }
                    x = r.right() + 36.0 * s;
                }
                // A text box (typed with the controller keyboard).
                if self.prompt.is_some() {
                    self.prompt_frame(ui, screen, s);
                }
            });
            self.m = saved;
            if !self.click_navs.is_empty() {
                self.ctx.request_repaint();
            }
        });
        if !self.overlay {
            // Parked: off the screen and invisible, ready for the Xbox button.
            self.ov_frames = 0;
            let ppp = ctx.pixels_per_point();
            ov_slide(area.left() * ppp, area.top() * ppp, 0.0);
            return;
        }
        // Hidden for its first frame (the new page drawn while still off
        // screen); the slide starts on the next. The window itself is kept
        // ready off screen, so nothing is created now.
        self.ov_frames = self.ov_frames.saturating_add(1);
        let ready = self.ov_frames > 1;
        if !ready {
            self.ov_opened = Instant::now();
        }
        // Slide: in after opening, out while closing (eased).
        let shown = match self.ov_closing {
            Some(t) => 1.0 - (t.elapsed().as_secs_f32() / OV_SLIDE_OUT.as_secs_f32()).min(1.0),
            None => (self.ov_opened.elapsed().as_secs_f32() / OV_SLIDE_IN.as_secs_f32()).min(1.0),
        };
        let eased = if ready { 1.0 - (1.0 - shown).powi(3) } else { 0.0 };
        let ppp = ctx.pixels_per_point();
        if ov_slide(area.left() * ppp, area.top() * ppp, eased) && (!ready || shown < 1.0 || self.ov_closing.is_some()) {
            ctx.request_repaint();
        } else if shown < 1.0 {
            ctx.request_repaint_after(Duration::from_millis(10));
        }
        // Bring it in front of the game once it exists (not in the test window).
        if self.overlay_focus > 0 {
            self.overlay_focus -= 1;
            if !self.windowed {
                let h = ov_window();
                if !h.is_null() {
                    if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } == h {
                        self.overlay_focus = 0;
                    } else {
                        shell::bring_to_front(h as usize);
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}
