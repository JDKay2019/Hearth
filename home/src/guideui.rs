//! The in-game overlay's Guide section (guide.rs does the asking), and the
//! API key rows of Settings › AI guide.

use super::*;
use crate::theme::Motion;

/// The questions offered before a conversation starts; then the last row turns
/// the screenshot on or off.
const PRESETS: [&str; 4] = ["I'm stuck here", "What should I do next?", "Tips for this game", "Ask a question\u{2026}"];
const STUCK: usize = 0;
const OWN: usize = 3;
/// Under a conversation: follow up, screenshot, new chat.
const BUTTONS: usize = 3;
/// How far one press of Up / Down scrolls a reply.
const STEP: f32 = 140.0;

pub(crate) struct Turn {
    question: String,
    answer: String,
    error: Option<String>,
}

pub(crate) struct Guide {
    pub(crate) cfg: guide::Config,
    /// The key's last characters, for the provider chosen.
    pub(crate) key_tail: Option<String>,
    /// The game the conversation is about.
    game: u32,
    turns: Vec<Turn>,
    request: Option<guide::Request>,
    status: &'static str,
    sel: usize,
    shot: bool,
    scroll: f32,
    max_scroll: f32,
    /// Keep the newest question in view (until Up / Down).
    anchor: bool,
}

impl Guide {
    pub(crate) fn new() -> Guide {
        let mut cfg = guide::Config::load();
        // Windowed test runs: --guide=anthropic shows it set up, with a made-up key.
        let test = std::env::args().any(|a| a == "--windowed");
        let sample = std::env::args().find_map(|a| a.strip_prefix("--guide=").and_then(guide::Provider::from_id)).filter(|_| test);
        if test {
            cfg = guide::Config::blank();
        }
        let mut key_tail = None;
        if let Some(p) = sample {
            cfg.provider = Some(p);
            if p == guide::Provider::Local {
                cfg.local_list = vec!["llama3.2:3b".into(), "qwen3:4b".into()];
            }
            cfg.step_model(1);
            key_tail = Some(guide::key_tail("sample-key-ab12"));
        } else if !test {
            key_tail = cfg.provider.and_then(guide::key).map(|k| guide::key_tail(&k));
        }
        guide::read_hardware();
        Guide { cfg, key_tail, game: 0, turns: Vec::new(), request: None, status: "", sel: 0, shot: false, scroll: 0.0, max_scroll: 0.0, anchor: true }
    }

    pub(crate) fn ready(&self) -> bool {
        self.cfg.model().is_some() && (self.key_tail.is_some() || self.cfg.provider.is_some_and(|p| !p.needs_key()))
    }

    fn clear(&mut self) {
        self.turns.clear();
        self.request = None;
        self.sel = 0;
        self.scroll = 0.0;
        self.anchor = true;
    }

    fn poll(&mut self) {
        let Some(r) = &self.request else { return };
        let mut over = false;
        while let Ok(e) = r.events.try_recv() {
            let Some(t) = self.turns.last_mut() else { break };
            match e {
                guide::Event::Status(s) => self.status = s,
                guide::Event::Delta(d) => t.answer.push_str(&d),
                guide::Event::Done => {
                    if t.answer.trim().is_empty() {
                        t.error = Some("No answer came back.".into());
                    }
                    over = true;
                }
                guide::Event::Failed(why) => {
                    t.error = Some(why);
                    over = true;
                }
            }
        }
        if over {
            self.request = None;
        }
    }
}

impl App {
    /// Another game: another conversation.
    fn guide_sync(&mut self) {
        let running = self.running.load(Ordering::Relaxed);
        if self.guide.game != running {
            self.guide.clear();
            self.guide.game = running;
        }
        self.guide.poll();
    }

    pub(crate) fn guide_nav(&mut self, n: Nav) {
        self.guide_sync();
        if matches!(n, Nav::Home | Nav::Menu) {
            self.menu = None;
            return;
        }
        if n == Nav::Quick {
            self.open_page(Page::Quick);
            return;
        }
        if !self.guide.ready() {
            if n == Nav::Back {
                self.menu = None;
            }
            return;
        }
        let chatting = !self.guide.turns.is_empty();
        let count = if chatting { BUTTONS } else { PRESETS.len() + 1 };
        let g = &mut self.guide;
        g.sel = g.sel.min(count - 1);
        match n {
            Nav::Back if g.request.is_some() => {
                g.request = None;
                if let Some(t) = g.turns.last_mut() {
                    t.error = Some("Stopped.".into());
                }
            }
            Nav::Back => self.menu = None,
            Nav::Up | Nav::Down if chatting => {
                g.anchor = false;
                let by = if n == Nav::Up { -STEP } else { STEP };
                g.scroll = (g.scroll + by).clamp(0.0, g.max_scroll);
            }
            Nav::Up => g.sel = (g.sel + count - 1) % count,
            Nav::Down => g.sel = (g.sel + 1) % count,
            Nav::Left if chatting => g.sel = g.sel.saturating_sub(1),
            Nav::Right if chatting => g.sel = (g.sel + 1).min(count - 1),
            // One question at a time.
            Nav::Accept if chatting => match g.sel {
                0 if g.request.is_none() => self.open_prompt(PromptKind::GuideAsk, String::new()),
                1 => g.shot = !g.shot,
                2 => g.clear(),
                _ => {}
            },
            Nav::Accept => match g.sel {
                OWN => self.open_prompt(PromptKind::GuideAsk, String::new()),
                i if i < PRESETS.len() => {
                    let shot = g.shot || i == STUCK;
                    let text = match i {
                        STUCK => "I'm stuck at this point (see the screenshot). What do I do here?",
                        1 => "What should I do next?",
                        _ => "Give me a few useful tips for this game at the stage I'm at.",
                    };
                    self.guide_ask(PRESETS[i].to_string(), text.to_string(), shot);
                }
                _ => g.shot = !g.shot,
            },
            _ => {}
        }
    }

    /// A question typed with the controller keyboard.
    pub(crate) fn guide_typed(&mut self, text: String) {
        let text = text.trim().to_string();
        if !text.is_empty() {
            let shot = self.guide.shot;
            self.guide_ask(text.clone(), text, shot);
        }
    }

    /// Ask `text`, shown as `question`.
    fn guide_ask(&mut self, question: String, text: String, shot: bool) {
        self.guide_sync();
        let (Some(provider), Some(model)) = (self.guide.cfg.provider, self.guide.cfg.model()) else { return };
        if self.guide.request.is_some() {
            return;
        }
        let running = self.guide.game;
        let dir = if self.running.load(Ordering::Relaxed) == running { self.running_dir() } else { None };
        let game = self.all_games.iter().find(|g| g.appid == running);
        let name = game.map_or_else(|| "an unknown game".to_string(), |g| g.name.clone());
        let launcher = game.map(|g| launchers::Launcher::of(g.source).name()).unwrap_or_default();
        let mut unlocked: Vec<(u64, String)> = self.ov_ach.as_ref().filter(|c| c.appid == running).and_then(|c| c.info.as_ref()).map(|i| i.achs.iter().filter_map(|a| a.unlocked.map(|t| (t, a.name.clone()))).collect()).unwrap_or_default();
        unlocked.sort_by(|a, b| b.0.cmp(&a.0));
        let unlocked: Vec<String> = unlocked.into_iter().take(8).map(|(_, n)| n).collect();
        let window = if shot && !self.dry_run {
            let found = live::game_window(dir.as_deref().or(game.and_then(|g| g.dir.as_deref())), remote::GAME_WINDOW.load(Ordering::Relaxed));
            // Without a window the whole screen would be sent: rather not.
            let Some(w) = found.filter(|w| *w != 0) else {
                self.toast("The game has no window to take a screenshot of".into());
                return;
            };
            Some(w)
        } else {
            None
        };
        let ctx = self.ctx.clone();
        let wake = move || ctx.request_repaint();
        let request = if self.dry_run {
            guide::sample(wake)
        } else {
            let Some(key) = (if provider.needs_key() { guide::key(provider) } else { Some(String::new()) }) else {
                self.guide.key_tail = None;
                return;
            };
            let past = self.guide.turns.iter().filter(|t| !t.answer.is_empty()).map(|t| guide::Past { question: t.question.clone(), answer: t.answer.clone() }).collect();
            let system = guide::system_prompt(&name, launcher, &unlocked, self.guide.cfg.spoilers_avoided);
            guide::ask(guide::Question { provider, model, base: self.guide.cfg.local_url(), web: self.guide.cfg.web && provider.needs_key(), system, past, text, window }, key, wake)
        };
        let g = &mut self.guide;
        g.turns.push(Turn { question: if shot { format!("{question}  (with screenshot)") } else { question }, answer: String::new(), error: None });
        g.request = Some(request);
        g.status = "Thinking\u{2026}";
        g.sel = 0;
        g.anchor = true;
    }

    /// The Guide section of the overlay's panel.
    pub(crate) fn draw_guide(&mut self, p: &Painter, panel: Rect, s: f32) {
        self.guide_sync();
        let inner = panel.shrink2(Vec2::new(28.0 * s, 0.0));
        p.text(Pos2::new(inner.left(), panel.top() + 80.0 * s), Align2::LEFT_CENTER, "Guide", FontId::new(40.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
        let web = self.guide.cfg.web && self.guide.cfg.provider.is_some_and(|p| p.needs_key());
        let who = match (self.guide.cfg.model_name(), web) {
            (Some(m), true) => format!("{m}  \u{b7}  web search"),
            (Some(m), false) => m,
            (None, _) => "Not set up".to_string(),
        };
        p.text(Pos2::new(inner.left(), panel.top() + 122.0 * s), Align2::LEFT_CENTER, who, FontId::proportional(22.0 * s), theme::text_muted());
        let top = panel.top() + 160.0 * s;
        let bottom = panel.bottom() - 100.0 * s;
        let font = FontId::proportional(24.0 * s);
        if !self.guide.ready() {
            let text = "To use the guide, open Menu \u{203A} Settings \u{203A} AI guide on the home screen, then choose a provider and a model and add your API key.";
            let g = p.layout(text.into(), font, theme::text_soft(), inner.width());
            p.galley(Pos2::new(inner.left(), top + 10.0 * s), g, theme::text_soft());
            return;
        }
        let shot = if self.guide.shot { "On" } else { "Off" };
        let mut chosen = None;
        if self.guide.turns.is_empty() {
            let mut y = top;
            for i in 0..=PRESETS.len() {
                let r = Rect::from_min_size(Pos2::new(panel.left() + 24.0 * s, y + 4.0 * s), Vec2::new(panel.width() - 48.0 * s, 68.0 * s));
                let on = i == self.guide.sel;
                if on {
                    theme::selection(p, r, 12.0 * s, s);
                }
                let label = PRESETS.get(i).map_or_else(|| format!("Send a screenshot: {shot}"), |t| t.to_string());
                p.text(Pos2::new(r.left() + 28.0 * s, r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(29.0 * s), if on { theme::TEXT } else { theme::text_soft() });
                if self.m.hover(r) {
                    self.guide.sel = i;
                }
                if self.m.click(r) {
                    chosen = Some(i);
                }
                y += 76.0 * s;
            }
            let note = p.layout("\u{201C}I'm stuck here\u{201D} always sends a screenshot of the game.".into(), FontId::proportional(19.0 * s), theme::text_muted(), inner.width());
            p.galley(Pos2::new(inner.left(), y + 12.0 * s), note, theme::text_muted());
        } else {
            let row = 56.0 * s;
            let view = Rect::from_min_max(Pos2::new(inner.left(), top), Pos2::new(inner.right(), bottom - row - 20.0 * s));
            // Every question and reply, stacked.
            let mut blocks = Vec::new();
            let (mut y, mut newest) = (0.0, 0.0);
            let waiting = self.guide.request.is_some();
            for (i, t) in self.guide.turns.iter().enumerate() {
                newest = y;
                let last = i + 1 == self.guide.turns.len();
                let mut add = |text: String, color: Color32, font: FontId, gap: f32| {
                    let g = p.layout(text, font, color, view.width());
                    let h = g.size().y;
                    blocks.push((y, g, color));
                    y += h + gap;
                };
                add(t.question.clone(), theme::accent(), FontId::new(23.0 * s, FontFamily::Name(BOLD.into())), 10.0 * s);
                let answer = t.answer.replace("**", "");
                if !answer.trim().is_empty() {
                    add(answer.trim().to_string(), theme::TEXT, font.clone(), 12.0 * s);
                } else if last && waiting {
                    add(self.guide.status.to_string(), theme::text_muted(), font.clone(), 12.0 * s);
                }
                if let Some(e) = &t.error {
                    add(e.clone(), theme::WARN, FontId::proportional(21.0 * s), 12.0 * s);
                }
                y += 14.0 * s;
            }
            let g = &mut self.guide;
            // Scroll is kept in 1080p pixels, so it survives a change of UI scale.
            g.max_scroll = ((y - view.height()) / s).max(0.0);
            if g.anchor {
                g.scroll = (newest / s).min(g.max_scroll);
            }
            g.scroll = g.scroll.min(g.max_scroll);
            let at = self.ctx.animate_value_m(Id::unique("guide-scroll"), g.scroll, 0.12) * s;
            let clip = p.with_clip_rect(view);
            for (top_of, galley, color) in blocks {
                clip.galley(Pos2::new(view.left(), view.top() + top_of - at), galley, color);
            }
            let chevron = |y: f32, dir: f32| {
                let c = Pos2::new(panel.center().x, y);
                let (dx, dy) = (10.0 * s, 5.0 * s * dir);
                let stroke = Stroke::new(2.5 * s, theme::text_muted());
                p.line_segment([c + Vec2::new(-dx, -dy), c + Vec2::new(0.0, dy)], stroke);
                p.line_segment([c + Vec2::new(0.0, dy), c + Vec2::new(dx, -dy)], stroke);
            };
            if g.scroll > 1.0 {
                chevron(view.top() - 8.0 * s, -1.0);
            }
            if g.scroll < g.max_scroll - 1.0 {
                chevron(view.bottom() + 8.0 * s, 1.0);
            }
            let labels = [if waiting { "B  Stop".to_string() } else { "Follow up\u{2026}".to_string() }, format!("Screenshot: {shot}"), "New chat".to_string()];
            let w = inner.width() / BUTTONS as f32;
            for (i, label) in labels.into_iter().enumerate() {
                let r = Rect::from_min_size(Pos2::new(inner.left() + w * i as f32, bottom - row), Vec2::new(w, row)).shrink(4.0 * s);
                let on = i == self.guide.sel.min(BUTTONS - 1);
                p.rect_filled(r, theme::radius(12.0 * s), theme::RAISED_HI);
                if on {
                    theme::selection(p, r, 12.0 * s, s);
                }
                p.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(21.0 * s), if on { theme::TEXT } else { theme::text_soft() });
                if self.m.hover(r) {
                    self.guide.sel = i;
                }
                if self.m.click(r) {
                    chosen = Some(i);
                }
            }
        }
        if let Some(i) = chosen {
            self.guide.sel = i;
            self.click_navs.push(Nav::Accept);
        }
    }

    // ----- Settings › AI guide -----

    /// The key in `text`, saved for the chosen provider.
    pub(crate) fn guide_set_key(&mut self, text: &str) -> bool {
        let Some(p) = self.guide.cfg.provider else { return false };
        let key = text.trim();
        if !guide::valid_key(key) {
            self.toast(format!("That doesn't look like an {} API key", p.name()));
            return false;
        }
        if self.dry_run {
            self.toast("Test run: key not saved".into());
        } else if guide::set_key(p, key) {
            self.guide.key_tail = Some(guide::key_tail(key));
            self.toast(format!("{} key saved", p.name()));
        } else {
            self.toast("The key couldn\u{2019}t be saved".into());
        }
        true
    }

    /// A key row of Settings › AI guide.
    pub(crate) fn guide_key_action(&mut self, a: Action) {
        let Some(p) = self.guide.cfg.provider else {
            self.toast("Choose a provider first".into());
            return;
        };
        if !p.needs_key() {
            self.toast("The local server needs no key".into());
            return;
        }
        match a {
            Action::GuideKeyType => self.open_prompt(PromptKind::GuideKey, String::new()),
            Action::GuideKeyPaste if self.dry_run => self.toast("Test run: the clipboard isn't read".into()),
            Action::GuideKeyPaste => match shell::clipboard_text() {
                Some(t) => {
                    self.guide_set_key(&t);
                }
                None => self.toast("Copy the key first, then choose Paste key".into()),
            },
            Action::GuideKeyRemove if self.dry_run => self.toast("Test run: the key stays".into()),
            Action::GuideKeyRemove => {
                guide::remove_key(p);
                self.guide.key_tail = None;
                self.toast(format!("{} key removed", p.name()));
            }
            _ => {}
        }
    }

    /// Settings › AI guide opens: the Local server is asked what it has.
    pub(crate) fn guide_open_setup(&mut self) {
        let local = self.guide.cfg.provider == Some(guide::Provider::Local);
        self.settings.guide_local = local;
        if local && !self.dry_run {
            self.guide.cfg.refresh_local();
        }
    }

    /// The Model row's value.
    pub(crate) fn guide_model_text(&self) -> String {
        let c = &self.guide.cfg;
        match c.model_name() {
            Some(m) => m,
            None if c.provider == Some(guide::Provider::Local) && !c.local_note.is_empty() => c.local_note.clone(),
            None => "Choose\u{2026}".into(),
        }
    }

    /// Left / Right on a setting of the guide.
    pub(crate) fn guide_adjust(&mut self, a: Action, dir: i32) {
        match a {
            Action::GuideProvider => {
                self.guide.cfg.step_provider(dir);
                let p = self.guide.cfg.provider;
                if p == Some(guide::Provider::Local) {
                    self.guide.cfg.refresh_local();
                }
                self.settings.guide_local = p == Some(guide::Provider::Local);
                self.guide.key_tail = p.filter(|_| !self.dry_run).and_then(guide::key).map(|k| guide::key_tail(&k));
            }
            Action::GuideModel => {
                if self.guide.cfg.provider == Some(guide::Provider::Local) && self.guide.cfg.local_list.is_empty() && !self.dry_run {
                    self.guide.cfg.refresh_local();
                }
                if !self.guide.cfg.step_model(dir) {
                    self.toast("Choose a provider first".into());
                } else if self.guide.cfg.provider == Some(guide::Provider::Local) && self.guide.cfg.local_list.is_empty() {
                    let note = self.guide.cfg.local_note.clone();
                    self.toast(if note.is_empty() { "Server not running: start Ollama or LM Studio".into() } else { note });
                }
            }
            Action::GuideServer => {
                self.guide.cfg.step_server(dir);
                if !self.dry_run {
                    self.guide.cfg.refresh_local();
                }
            }
            Action::GuideWeb => self.guide.cfg.web = !self.guide.cfg.web,
            Action::GuideSpoilers => self.guide.cfg.spoilers_avoided = !self.guide.cfg.spoilers_avoided,
            _ => return,
        }
        if !self.dry_run {
            self.guide.cfg.save();
        }
    }
}
