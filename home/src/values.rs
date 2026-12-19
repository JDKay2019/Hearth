//! Settings values: the text and slider of each setting, adjusting it, applying and reverting video, HDR, audio, AMD and CPU settings, per-game profiles.

use super::*;

/// A click with the mouse on `r`. egui also reports a click when Enter or
/// Space is pressed on the item that has keyboard focus; that would double
/// every Enter press (our own key handling plus the click), so those are
/// ignored and focus is never kept.
/// A brightness without its unit ("0.01", "1499").
pub(crate) fn trim_nits(v: f32) -> String {
    hdrcal::nits(v).trim_end_matches(" nits").to_string()
}

/// HDR calibration slider: 0 black, 1 peak, 2 full screen.
pub(crate) fn hdr_slider(a: Action) -> Option<u8> {
    match a {
        Action::HdrMin => Some(0),
        Action::HdrPeak => Some(1),
        Action::HdrFull => Some(2),
        _ => None,
    }
}

/// Frame-rate limit steps (FPS; 0 = off), filtered to what the driver allows.
pub(crate) const FPS_STEPS: &[i32] = &[0, 30, 40, 45, 50, 60, 72, 75, 90, 100, 120, 144, 165, 180, 200, 240, 280, 300, 360];

pub(crate) fn amd_value_text(s: &amd::Snapshot, k: amd::Knob) -> String {
    use amd::Knob::*;
    if !s.available {
        return "No AMD GPU".into();
    }
    let st = s.knob(k);
    if !st.supported {
        return if matches!(k, Afmf | AfmfAlgorithm | AfmfSearch | AfmfPerformance | AfmfFastMotion) { "Not available".into() } else { "Not supported".into() };
    }
    let v = st.value;
    let on_off = |b: bool| if b { "On" } else { "Off" }.to_string();
    match k {
        FpsLimit => if v <= 0 { "Off".into() } else { format!("{v} FPS") },
        ChillMin | ChillMax => format!("{v} FPS"),
        Chill | Rsr | Sharpening | AntiLag | EnhancedSync | Fsr | FsrFrameGen | Afmf | Boost => on_off(v != 0),
        AfmfAlgorithm => ["Auto", "Enhanced", "Standard"].get(v.clamp(0, 2) as usize).copied().unwrap_or("\u{2013}").into(),
        AfmfSearch => ["Auto", "Standard", "High"].get(v.clamp(0, 2) as usize).copied().unwrap_or("\u{2013}").into(),
        AfmfPerformance => ["Auto", "Quality", "Performance"].get(v.clamp(0, 2) as usize).copied().unwrap_or("\u{2013}").into(),
        AfmfFastMotion => if v == 0 { "Repeat" } else { "Blend" }.into(),
        BoostRes => format!("{v}%"),
        SharpeningAmount | RsrSharpness => format!("{v}%"),
        VSync => ["Always off", "Off unless game asks", "On unless game asks", "Always on"]
            .get(v.clamp(0, 3) as usize)
            .copied()
            .unwrap_or("–")
            .into(),
        PowerLimit => format!("{v:+}%"),
        MaxClock => format!("{v:+} MHz"),
    }
}

/// The value one step left (-1) or right (+1) of the current one.
pub(crate) fn amd_step(k: amd::Knob, st: amd::KnobState, dir: i32, s: &amd::Snapshot) -> i32 {
    use amd::Knob::*;
    let v = st.value;
    match k {
        Chill | Rsr | Sharpening | AntiLag | EnhancedSync | Fsr | FsrFrameGen | Afmf | Boost => (v == 0) as i32,
        AfmfAlgorithm | AfmfSearch | AfmfPerformance | AfmfFastMotion => (v + dir).rem_euclid(st.max + 1),
        FpsLimit => {
            let steps: Vec<i32> = FPS_STEPS.iter().copied().filter(|f| *f == 0 || (*f >= st.min && *f <= st.max)).collect();
            // Where the current value sits (it may be one set in Adrenalin, between steps).
            let i = steps.iter().position(|f| *f >= v).unwrap_or(steps.len() - 1) as i32;
            let i = if dir < 0 || steps.get(i as usize) == Some(&v) { i + dir } else { i };
            steps[i.clamp(0, steps.len() as i32 - 1) as usize]
        }
        ChillMin => (v + 5 * dir).clamp(st.min, s.knob(ChillMax).value.min(st.max)),
        ChillMax => (v + 5 * dir).clamp(s.knob(ChillMin).value.max(st.min), st.max),
        VSync => (v + dir).clamp(0, 3),
        MaxClock => (v + 25 * dir).clamp(st.min, st.max),
        _ => (v + st.step.max(1) * dir).clamp(st.min, st.max),
    }
}

pub(crate) fn perf_subtitle(s: &amd::Snapshot) -> String {
    if !s.available {
        return "No AMD GPU found".into();
    }
    let m = &s.metrics;
    let mut parts = vec![s.gpu.trim_start_matches("AMD ").to_string()];
    if let Some(u) = m.usage {
        parts.push(format!("{u:.0}%"));
    }
    if let Some(t) = m.temp {
        parts.push(format!("{t:.0}°C"));
    }
    if let Some(p) = m.power {
        parts.push(format!("{p:.0} W"));
    }
    parts.join("  ·  ")
}

/// The next (dir > 0) or previous value round "Usual" (None) followed by `all`.
pub(crate) fn cycle<T: Clone + PartialEq>(all: &[T], cur: Option<T>, dir: i32) -> Option<T> {
    let at = cur.and_then(|c| all.iter().position(|x| *x == c)).map_or(0, |i| i + 1) as i32;
    let j = (at + dir).rem_euclid(all.len() as i32 + 1);
    (j > 0).then(|| all[(j - 1) as usize].clone())
}

pub(crate) fn cpu_setting(i: u8) -> cpu::Setting {
    if i == 0 { cpu::Setting::Co } else { cpu::Setting::Ppt }
}

impl App {
    pub(crate) fn hdr_apply(&mut self) {
        let Some(c) = self.settings.cal else { return };
        if self.settings.cal == self.settings.reported {
            return;
        }
        if self.dry_run {
            self.toast(format!("Dry run: would set HDR to {} \u{00B7} {} \u{00B7} {}", hdrcal::nits(c.min), hdrcal::nits(c.peak), hdrcal::nits(c.full)));
            return;
        }
        match hdrcal::apply(c) {
            Ok(()) => {
                self.settings.reported = hdrcal::reported().map(|r| r.0).or(Some(c));
                if self.running.load(Ordering::Relaxed) != 0 && !self.hdr_noted {
                    self.hdr_noted = true;
                    self.toast("Games read this when they start, and their own HDR settings come first".into());
                }
            }
            Err(e) => self.toast(e),
        }
    }

    /// The AMD settings as a game's settings would make them.
    pub(crate) fn profile_view(&self, game: u32) -> amd::Snapshot {
        let mut s = self.amd.snapshot();
        for (k, v) in profiles::get(game).knobs {
            if let Some((_, st)) = s.knobs.iter_mut().find(|(x, _)| *x == k) {
                st.value = v;
            }
        }
        s
    }

    /// The AMD settings as shown: the driver's, with the changes not applied yet.
    pub(crate) fn amd_view(&self) -> amd::Snapshot {
        let mut s = self.amd.snapshot();
        for (k, v) in &self.amd_pending {
            if let Some((_, st)) = s.knobs.iter_mut().find(|(x, _)| x == k) {
                st.value = *v;
            }
        }
        s
    }

    pub(crate) fn amd_apply(&mut self) {
        if self.amd_pending.is_empty() {
            return;
        }
        let n = self.amd_pending.len();
        let changes = std::mem::take(&mut self.amd_pending);
        if self.dry_run {
            self.toast(format!("Dry run: would apply {n} change(s)"));
            return;
        }
        for (k, v) in changes {
            self.amd.set(k, v);
        }
        // The driver reads most of these (the frame rate limit included) when a game starts.
        self.toast(if self.running.load(Ordering::Relaxed) != 0 {
            "Applied. Restart the game for most of these to take effect".into()
        } else {
            "Applied. Games started from now on use them".into()
        });
    }

    pub(crate) fn hdr_reset(&mut self) {
        if self.settings.cal.is_none() {
            return;
        }
        if self.dry_run {
            self.toast("Dry run: would go back to Windows' HDR default".into());
            return;
        }
        match hdrcal::reset() {
            Ok(()) => {
                self.settings.reported = hdrcal::reported().map(|r| r.0);
                self.settings.cal = self.settings.reported;
                self.toast("Back to Windows' HDR default".into());
            }
            Err(e) => self.toast(e),
        }
    }

    pub(crate) fn read_audio(&mut self) {
        let st = &mut self.settings;
        st.volume = audio::volume();
        st.outputs = audio::outputs();
        let id = audio::default_output_id();
        st.output = st.outputs.iter().position(|d| Some(&d.id) == id.as_ref());
        st.spatial = audio::spatial();
    }

    /// Where a numeric setting sits in its range (0–1), for its slider.
    pub(crate) fn value_fraction(&self, a: Action, amd: &amd::Snapshot) -> Option<f32> {
        match a {
            Action::Volume => self.settings.volume.map(|(v, _)| v),
            Action::UiScale => {
                let i = UI_SCALES.iter().position(|x| (*x - self.ui_scale).abs() < 0.01)?;
                Some(i as f32 / (UI_SCALES.len() - 1) as f32)
            }
            Action::Amd(k) => {
                let st = amd.knob(k);
                (st.max - st.min > 3 && st.value > 0 && st.value >= st.min).then(|| (st.value - st.min) as f32 / (st.max - st.min) as f32)
            }
            _ => None,
        }
    }

    /// The value shown on the right of a settings row.
    pub(crate) fn value_text(&self, a: Action) -> String {
        let st = &self.settings;
        let on_off = |b: bool| if b { "On" } else { "Off" }.to_string();
        match a {
            Action::FileHidden => on_off(self.files.as_ref().is_some_and(|f| f.hidden)),
            Action::Volume => st.volume.map_or("–".into(), |(v, _)| format!("{:.0}%", v * 100.0)),
            Action::Mute => st.volume.map_or("–".into(), |(_, m)| on_off(m)),
            Action::Output => st.output.and_then(|i| st.outputs.get(i)).map_or("–".into(), |d| d.name.clone()),
            Action::Spatial => st.spatial.as_ref().map_or("Not available".into(), |sp| audio::SPATIAL[sp.current].1.to_string()),
            Action::LibSearch => if self.find.searching() { self.find.search.trim().to_string() } else { "\u{2013}".into() },
            Action::LibShow => self.find.show.name().into(),
            Action::GuideProvider => self.guide.cfg.provider.map_or("Choose\u{2026}", |p| p.name()).into(),
            Action::GuideModel => self.guide_model_text(),
            Action::GuideServer => self.guide.cfg.server_name().into(),
            Action::GuideSize => { let (v, r) = guide::hardware(); guide::size_hint(v, r) }
            Action::GuideKeyState => if self.guide.cfg.provider.is_some_and(|p| !p.needs_key()) { "Not needed".into() } else { self.guide.key_tail.clone().unwrap_or_else(|| "Not set".into()) },
            Action::GuideWeb => on_off(self.guide.cfg.web),
            Action::GuideSpoilers => on_off(self.guide.cfg.spoilers_avoided),
            Action::PerfScope => self.perf_tabs().into_iter().find(|(t, _)| *t == self.perf_tab).map(|(_, n)| n).unwrap_or_default(),
            Action::CpuSet(i) => {
                let s = cpu_setting(i);
                let st = cpu::state();
                match self.cpu_pending.iter().find(|(x, _)| *x == s).map(|(_, v)| *v).or(st.get(s)) {
                    _ if !cpu::available() => "Not available".into(),
                    _ if s == cpu::Setting::Co && st.per_core => "Per core".into(),
                    Some(v) => cpu::text(s, v),
                    None if st.busy || !st.read => "Reading\u{2026}".into(),
                    None => "Unknown".into(),
                }
            }
            Action::ProfCpu(i) => {
                let s = cpu_setting(i);
                let p = profiles::get(self.settings.game_pick);
                match if s == cpu::Setting::Co { p.co } else { p.ppt } {
                    Some(v) => cpu::text(s, v),
                    None => "Usual".into(),
                }
            }
            Action::ProfPower => match profiles::get(self.settings.game_pick).power {
                None => "Usual".into(),
                Some(i) => ["Best efficiency", "Balanced", "Best performance"][i.min(2)].into(),
            },
            Action::ProfRes => match profiles::get(self.settings.game_pick).res {
                None => "Usual".into(),
                Some((w, h)) => format!("{w} \u{00D7} {h}"),
            },
            Action::ProfHz => match profiles::get(self.settings.game_pick).hz {
                None => "Usual".into(),
                Some(hz) => format!("{hz} Hz"),
            },
            Action::ProfHdr => match (profiles::get(self.settings.game_pick).hdr, self.settings.prof_hdr) {
                (None, None) => "Not supported".into(),
                (None, _) => "Usual".into(),
                (Some(v), _) => on_off(v),
            },
            Action::ProfAudio => match profiles::get(self.settings.game_pick).audio {
                None => "Usual".into(),
                Some(id) => st.prof_outputs.iter().find(|d| d.id == id).map_or("Not connected".into(), |d| d.name.clone()),
            },
            Action::ProfVol => profiles::get(self.settings.game_pick).vol.map_or("Usual".into(), |v| format!("{v}%")),
            Action::ProfKnob(i) => {
                let k = profiles::KNOBS[i as usize].0;
                let snap = self.profile_view(self.settings.game_pick);
                match profiles::get(self.settings.game_pick).knob(k) {
                    _ if !snap.knob(k).supported => "Not supported".into(),
                    None => "Usual".into(),
                    Some(_) => amd_value_text(&snap, k),
                }
            }
            Action::LibSort => self.find.sort.name().into(),
            Action::GogAccount => gog::user().unwrap_or_else(|| if gog::signed_in() { "Signed in".into() } else { "Sign in".into() }),
            Action::GogDir => self.settings.gog_dir_test.clone().unwrap_or_else(|| gog::library_root().display().to_string()),
            Action::SteamVia => if steamcmd::installs_here() { "SteamCMD".into() } else { "Steam".into() },
            Action::SteamAccount => match (steamcmd::signed_in(), library::steam_account()) {
                (true, Some(a)) => a,
                (true, None) => "Signed in".into(),
                _ => "Sign in".into(),
            },
            Action::SteamDir => self.settings.steam_dir_test.clone().or_else(|| steamcmd::library_root().map(|p| p.display().to_string())).map(|p| short_path(&p)).unwrap_or_else(|| "No Steam library".into()),
            Action::OpenItem(i) => self.settings.open_now.get(i as usize).map(|o| o.kind.clone()).unwrap_or_default(),
            Action::FriendItem(i) => friend_list().get(i as usize).map(|f| if f.unread > 0 { format!("{} new", f.unread) } else { f.status(system::unix_now()) }).unwrap_or_default(),
            Action::TilePin => on_off(self.sections.selected_app().is_some_and(|a| self.sections.pinned(a))),
            Action::TileCat(i) => {
                let cur = self.sections.selected_app().map(|a| self.sections.category(a).to_string());
                if cur.as_deref() == sections::CATEGORIES.get(i as usize).copied() { "Current".into() } else { String::new() }
            }
            Action::Screen => st.selected().map_or("\u{2013}".into(), |s| if s.primary { format!("{} (main)", s.name) } else { s.name.clone() }),
            Action::Scale => st.scale.as_ref().map_or("\u{2013}".into(), |(c, r, _)| if c == r { format!("{c}% (recommended)") } else { format!("{c}%") }),
            Action::Project => st.project_pending.map_or("Custom".into(), |p| p.name().to_string()),
            Action::Resolution => st.pending.map_or("–".into(), |m| format!("{} \u{00D7} {}", m.w, m.h)),
            Action::RefreshRate => st.pending.map_or("–".into(), |m| format!("{} Hz", m.hz)),
            Action::Hdr => st.hdr.map_or("Not supported".into(), on_off),
            Action::HdrMin => st.cal.map_or("\u{2013}".into(), |c| hdrcal::nits(c.min)),
            Action::HdrPeak => st.cal.map_or("\u{2013}".into(), |c| hdrcal::nits(c.peak)),
            Action::HdrFull => st.cal.map_or("\u{2013}".into(), |c| hdrcal::nits(c.full)),
            Action::UiScale => format!("{:.0}%", self.ui_scale * 100.0),
            Action::Info => match &self.qs.link {
                Some(net::Link::Ethernet) => "Ethernet".into(),
                Some(net::Link::Wifi(n)) if !n.is_empty() => format!("Wi-Fi \u{00B7} {n}"),
                Some(net::Link::Wifi(_)) => "Wi-Fi".into(),
                Some(net::Link::None) => "Not connected".into(),
                None => "\u{2026}".into(),
            },
            Action::Wifi => self.qs.wifi_on.map_or("\u{2013}".into(), on_off),
            Action::NetAdapter(i) => self.qs.adapters.get(i as usize).map(|a| netui::summary(a, &self.qs)).unwrap_or_default(),
            Action::NetRow(i) => netui::adapter(&self.qs, self.netui.adapter).and_then(|a| netui::details(a, &self.qs).into_iter().nth(i as usize)).map(|(_, v)| v).unwrap_or_default(),
            Action::NetField(f) => match &self.netui.draft {
                Some(d) if f == netui::F_MODE => if d.dhcp { "Automatic (DHCP)" } else { "Manual" }.into(),
                Some(d) if f == netui::F_DNS_MODE => if d.dns_auto { "Automatic" } else { "Manual" }.into(),
                Some(d) if d.field(f).is_empty() => if f == netui::F_GATEWAY || f == netui::F_DNS2 { "None" } else { "Choose" }.into(),
                Some(d) => d.field(f).to_string(),
                None => String::new(),
            },
            Action::NetSaved(i) => self.qs.saved.get(i as usize).map_or(String::new(), |s| if s.auto { "Joins automatically" } else { "Manual" }.into()),
            Action::NetAuto => on_off(self.qs.saved.iter().find(|s| s.name == self.netui.saved).is_some_and(|s| s.auto)),
            Action::Bluetooth => self.qs.bt_on.map_or("\u{2013}".into(), on_off),
            Action::WifiNet(i) => self.qs.networks.get(i as usize).map_or(String::new(), |n| {
                let what = if n.connected {
                    "Connected"
                } else if n.profile.is_some() {
                    "Saved"
                } else if n.secured {
                    "Secured"
                } else {
                    "Open"
                };
                format!("{what}  {}%", n.signal)
            }),
            Action::BtDevice(i) => self.qs.paired.get(i as usize).map_or(String::new(), |d| if d.connected { "Connected" } else { "Paired" }.into()),
            Action::BtFound(_) => "Pair".into(),
            Action::VirtualDesktop => if self.vdesk_on { "Slide" } else { "Minimize" }.into(),
            Action::Prompts => if self.prompt_setting.is_empty() { "Automatic".into() } else { self.prompt_setting.clone().into() },
            Action::DlItem(i) => st.dl_rows.get(i as usize).map(|r| match downloads::hold() {
                Some(h) if r.active && r.source != downloads::Source::Steam => downloads::held_note(h, &st.dl),
                _ => r.status.clone(),
            }).unwrap_or_default(),
            Action::DlPausePlay => on_off(st.dl.pause_playing),
            Action::ListOpen(i) => st.list_rows.get(i as usize).map(|r| r.1.to_string()).unwrap_or_default(),
            Action::ColToggle(i) => st.col_rows.get(i as usize).map(|r| if r.1 { "In" } else { "" }.to_string()).unwrap_or_default(),
            Action::StatRow(i) => st.stat_rows.get(i as usize).map(|r| r.1.clone()).unwrap_or_default(),
            Action::NotifItem(i) => st.notif_rows.get(i as usize).map(|e| notifs::ago_now(e.at)).unwrap_or_default(),
            Action::AchPopup => on_off(self.ach_popup),
            Action::HighContrast => on_off(self.high_contrast),
            Action::ReduceMotion => on_off(self.reduce_motion),
            Action::IdleSleep => power::IDLE_CHOICES[power::nearest(power::IDLE_CHOICES, power::idle_limit())].0.into(),
            Action::SleepIn => power::sleep_in_text(power::sleep_in_deadline(), system::unix_now()),
            Action::Hibernate => if st.hib_ok { String::new() } else { "Turned off in Windows".into() },
            Action::RpSunshine => remoteplay::sunshine_text(&st.rp).into(),
            Action::RpMoonlight => remoteplay::moonlight_text(&st.rp).into(),
            Action::DlWindow => downloads::WINDOWS[st.dl.window as usize].0.into(),
            Action::DlLimit => downloads::LIMITS[st.dl.limit as usize].0.into(),
            Action::Sounds => if self.sounds_on { "On" } else { "Off" }.into(),
            Action::LaunchAnim => launchfx::STYLES[self.launch_style as usize].into(),
            Action::SplashStyle => splash::STYLES[self.splash_style as usize % splash::STYLES.len()].into(),
            Action::LivePicture => if self.live_on { "On" } else { "Off" }.into(),
            Action::Accent => if self.accent_name.is_empty() { "From the game".into() } else { self.accent_name.clone() },
            Action::DefaultBrowser => {
                match self.browser_id.as_str() {
                    "" => "Built-in".into(),
                    "windows" => "Windows default".into(),
                    id => self.browsers.iter().find(|b| b.id == id).map_or("Windows default".into(), |b| b.name.clone()),
                }
            }
            Action::Preload(l) => {
                if !l.installed() {
                    "Not installed".into()
                } else {
                    on_off(prefs::preload(l.name(), self.has_games(l)))
                }
            }
            Action::PowerMode => self.power_mode.map_or("Not supported".into(), |i| ["Best efficiency", "Balanced", "Best performance"][i].into()),
            Action::Overlay => overlay::LEVELS[self.overlay_level.min(4) as usize].into(),
            Action::OvLayout => overlay::LAYOUTS[overlay::config().layout].into(),
            Action::OvPos => overlay::POSITIONS[overlay::config().pos].into(),
            Action::OvSize => overlay::SIZES[overlay::config().size].into(),
            Action::OvOpacity => overlay::OPACITIES[overlay::config().opacity].into(),
            Action::OvTint => overlay::TINTS[overlay::config().tint].into(),
            Action::OvColor(i) => overlay::PALETTE[overlay::config().colors[i as usize] as usize].0.into(),
            Action::OvMetric(i) => if overlay::config().shows(self.overlay_level, overlay::METRICS[i as usize].0) { "On".into() } else { "Off".into() },
            Action::Amd(k) => amd_value_text(&self.amd_view(), k),
            _ => String::new(),
        }
    }

    /// Left (-1) / Right (+1) on a settings row. A acts as +1 (or a toggle).
    pub(crate) fn adjust(&mut self, a: Action, dir: i32) {
        // A screen or sound setting the running game holds says so instead of changing.
        let held: Option<fn(&profiles::Profile) -> bool> = match a {
            Action::Volume => Some(|g| g.vol.is_some()),
            Action::Output => Some(|g| g.audio.is_some()),
            Action::Hdr => Some(|g| g.hdr.is_some()),
            _ => None,
        };
        if let Some(f) = held {
            if self.overridden_sys(f) {
                return;
            }
        }
        let dry = self.dry_run;
        if matches!(a, Action::GuideProvider | Action::GuideModel | Action::GuideServer | Action::GuideWeb | Action::GuideSpoilers) {
            self.guide_adjust(a, dir);
            return;
        }
        let st = &mut self.settings;
        if let Some(w) = hdr_slider(a) {
            st.cal = st.cal.map(|c| c.step(w, dir));
            if st.cal != st.reported {
                st.cal_moved = Some(Instant::now());
            }
            return;
        }
        match a {
            Action::FileHidden => {
                if let Some(f) = &mut self.files {
                    f.hidden = !f.hidden;
                    f.reload();
                }
            }
            Action::Volume => {
                if let Some((v, m)) = st.volume {
                    let nv = ((v * 20.0).round() + dir as f32).clamp(0.0, 20.0) / 20.0;
                    if dry || audio::set_volume(nv) {
                        st.volume = Some((nv, m));
                    }
                }
            }
            Action::Mute => {
                if let Some((v, m)) = st.volume {
                    if dry || audio::set_mute(!m) {
                        st.volume = Some((v, !m));
                    }
                }
            }
            Action::Output => {
                let n = st.outputs.len();
                if n < 2 {
                    return;
                }
                let i = (st.output.unwrap_or(0) as i32 + dir).rem_euclid(n as i32) as usize;
                if dry {
                    st.output = Some(i);
                } else if audio::set_default_output(&st.outputs[i].id) {
                    self.read_audio();
                } else {
                    self.toast("Couldn't change the output".into());
                }
            }
            Action::PerfScope => {
                let tabs = self.perf_tabs();
                let at = tabs.iter().position(|(t, _)| *t == self.perf_tab).unwrap_or(0) as i32;
                self.perf_tab = tabs[(at + dir).rem_euclid(tabs.len() as i32) as usize].0;
                self.open_page(Page::Performance);
                if let Some(m) = &mut self.menu {
                    m.sel = 0;
                }
            }
            Action::CpuSet(i) => {
                let s = cpu_setting(i);
                if self.overridden_cpu(s) {
                    return;
                }
                let st = cpu::state();
                if s == cpu::Setting::Co && st.per_core {
                    self.toast("Curve Optimizer is set per core: change it in Ryzen Master".into());
                    return;
                }
                let Some(now) = st.get(s) else { return };
                let cur = self.cpu_pending.iter().find(|(x, _)| *x == s).map_or(now, |(_, v)| *v);
                let v = cpu::step(s, cur, dir);
                self.cpu_pending.retain(|(x, _)| *x != s);
                if v != now {
                    self.cpu_pending.push((s, v));
                }
            }
            Action::ProfCpu(i) => {
                let s = cpu_setting(i);
                let id = self.settings.game_pick;
                let mut p = profiles::get(id);
                let field = if s == cpu::Setting::Co { &mut p.co } else { &mut p.ppt };
                *field = match *field {
                    // From Usual: a step from what the processor has now.
                    None => cpu::state().get(s).map(|v| cpu::step(s, v, dir)),
                    // Left past the lowest: Usual.
                    Some(v) => {
                        let n = cpu::step(s, v, dir);
                        if n == v && dir < 0 { None } else { Some(n) }
                    }
                };
                profiles::set(id, p);
                self.profile_live(id);
            }
            Action::ProfPower => {
                let id = self.settings.game_pick;
                let mut p = profiles::get(id);
                // Don't change, then each mode.
                let i = p.power.map_or(0, |m| m as i32 + 1);
                let j = (i + dir).rem_euclid(4);
                p.power = (j > 0).then(|| (j - 1) as usize);
                profiles::set(id, p);
                self.profile_live(id);
            }
            Action::ProfRes | Action::ProfHz | Action::ProfHdr | Action::ProfAudio | Action::ProfVol => {
                let id = self.settings.game_pick;
                let mut p = profiles::get(id);
                match a {
                    Action::ProfRes => {
                        let all: Vec<_> = display::resolutions(&self.settings.prof_modes);
                        p.res = cycle(&all, p.res, dir);
                    }
                    Action::ProfHz => {
                        let cur = self.settings.prof_cur.map_or((0, 0), |m| (m.w, m.h));
                        let (w, h) = p.res.unwrap_or(cur);
                        let all: Vec<_> = display::rates(&self.settings.prof_modes, w, h);
                        p.hz = cycle(&all, p.hz, dir);
                    }
                    Action::ProfHdr => {
                        if self.settings.prof_hdr.is_none() {
                            return;
                        }
                        p.hdr = cycle(&[true, false], p.hdr, dir);
                    }
                    Action::ProfAudio => {
                        let all: Vec<_> = self.settings.prof_outputs.iter().map(|d| d.id.clone()).collect();
                        p.audio = cycle(&all, p.audio.clone(), dir);
                    }
                    _ => {
                        p.vol = match p.vol {
                            // From Usual: a step from the volume now.
                            None => audio::volume().map(|(v, _)| (((v * 20.0).round() as i32 + dir).clamp(0, 20) * 5) as u32),
                            Some(v) => {
                                let n = (v as i32 + 5 * dir).clamp(0, 100) as u32;
                                // Left past silence: Usual.
                                if n == v && dir < 0 { None } else { Some(n) }
                            }
                        };
                    }
                }
                profiles::set(id, p);
                self.profile_live(id);
            }
            Action::ProfKnob(i) => {
                let id = self.settings.game_pick;
                let k = profiles::KNOBS[i as usize].0;
                let snap = self.profile_view(id);
                let st = snap.knob(k);
                if !st.supported {
                    return;
                }
                let mut p = profiles::get(id);
                let toggle = st.max - st.min <= 1;
                let next = match p.knob(k) {
                    // From Don't change: on (a switch), or a step from what the driver has now.
                    None if toggle => Some(if dir > 0 { st.max } else { st.min }),
                    None => Some(amd_step(k, st, dir, &snap)),
                    // A switch: on, off, Don't change, round.
                    Some(v) if toggle => {
                        let order = [None, Some(st.max), Some(st.min)];
                        let at = order.iter().position(|o| *o == Some(v)).unwrap_or(0) as i32;
                        order[(at + dir).rem_euclid(3) as usize]
                    }
                    // A number: Left past its lowest is Don't change.
                    Some(v) => {
                        let n = amd_step(k, st, dir, &snap);
                        if n == v && dir < 0 { None } else { Some(n) }
                    }
                };
                p.set_knob(k, next);
                profiles::set(id, p);
                self.profile_live(id);
            }
            Action::LibShow => {
                self.find.show = find::step(&find::Show::ALL, self.find.show, dir);
                if !dry {
                    prefs::set_library_show(self.find.show.key());
                }
                self.games.clear();
                self.sel = 0;
                self.apply_filter();
            }
            Action::LibSort => {
                self.find.sort = find::step(&find::Sort::ALL, self.find.sort, dir);
                if !dry {
                    prefs::set_library_sort(self.find.sort.key());
                }
                self.games.clear();
                self.sel = 0;
                self.apply_filter();
            }
            Action::Spatial => {
                let Some(sp) = st.spatial.clone() else { return };
                if sp.choices.len() < 2 {
                    return;
                }
                let at = sp.choices.iter().position(|&c| c == sp.current).unwrap_or(0);
                let next = sp.choices[(at as i32 + dir).rem_euclid(sp.choices.len() as i32) as usize];
                if dry {
                    if let Some(s) = st.spatial.as_mut() {
                        s.current = next;
                    }
                } else {
                    match audio::set_spatial(audio::SPATIAL[next].0) {
                        Ok(()) => self.read_audio(),
                        Err(e) => self.toast(e),
                    }
                }
            }
            Action::SteamVia => steamcmd::set_installs_here(!steamcmd::installs_here(), !dry),
            Action::SteamDir => {
                // Steam's own library folders, in turn.
                let libs = library::steam_libraries();
                if libs.is_empty() {
                    return;
                }
                let cur = st.steam_dir_test.clone().map(std::path::PathBuf::from).or_else(steamcmd::library_root);
                let i = cur.and_then(|c| libs.iter().position(|l| *l == c)).map_or(0, |i| (i as i32 + dir).rem_euclid(libs.len() as i32) as usize);
                if dry {
                    st.steam_dir_test = Some(libs[i].to_string_lossy().to_string());
                } else {
                    prefs::set_steam_dir(&libs[i].to_string_lossy());
                }
            }
            Action::GogDir => {
                // The fixed drives' Games\GOG folders, in turn.
                let roots: Vec<std::path::PathBuf> = shell::drives().into_iter().filter(|(_, l, _, _)| l != "USB drive").map(|(r, _, _, _)| r.join("Games").join("GOG")).collect();
                if roots.is_empty() {
                    return;
                }
                let cur = st.gog_dir_test.clone().map(std::path::PathBuf::from).unwrap_or_else(gog::library_root);
                let i = roots.iter().position(|r| *r == cur).map_or(0, |i| (i as i32 + dir).rem_euclid(roots.len() as i32) as usize);
                if dry {
                    st.gog_dir_test = Some(roots[i].to_string_lossy().to_string());
                } else {
                    prefs::set_gog_dir(&roots[i].to_string_lossy());
                }
            }
            Action::TilePin => {
                if let Some(id) = self.sections.selected_app().map(|a| a.id.clone()) {
                    self.sections.toggle_pin(&id);
                }
            }
            Action::Screen => {
                let n = st.screens.len();
                if n > 1 {
                    st.screen = (st.screen as i32 + dir).rem_euclid(n as i32) as usize;
                    self.read_screen();
                }
            }
            Action::Scale => {
                let Some((cur, rec, choices)) = st.scale.clone() else { return };
                let Some(i) = choices.iter().position(|c| *c == cur) else { return };
                let j = (i as i32 + dir).clamp(0, choices.len() as i32 - 1) as usize;
                if j == i {
                    return;
                }
                if dry {
                    st.scale = Some((choices[j], rec, choices));
                } else if st.selected().is_some_and(|s| display::set_scale(s, choices[j])) {
                    system::log(&format!("display: scale {}%", choices[j]));
                    st.scale = st.selected().and_then(display::scale);
                    self.refit = 2;
                } else {
                    self.toast("Couldn't change the scale".into());
                }
            }
            Action::Project => {
                let i = st.project_pending.and_then(|p| display::PROJECTS.iter().position(|x| *x == p)).unwrap_or(2);
                let j = (i as i32 + dir).rem_euclid(4) as usize;
                st.project_pending = Some(display::PROJECTS[j]);
            }
            Action::Resolution => {
                let Some(p) = st.pending else { return };
                let res = display::resolutions(&st.modes);
                let Some(i) = res.iter().position(|r| *r == (p.w, p.h)) else { return };
                // Right = next smaller (the list runs largest first).
                let j = (i as i32 + dir).clamp(0, res.len() as i32 - 1) as usize;
                let (w, h) = res[j];
                let rates = display::rates(&st.modes, w, h);
                // Keep the refresh rate if this resolution has it, else its highest.
                let hz = if rates.contains(&p.hz) { p.hz } else { rates.first().copied().unwrap_or(p.hz) };
                st.pending = Some(display::Mode { w, h, hz });
            }
            Action::RefreshRate => {
                let Some(p) = st.pending else { return };
                let rates = display::rates(&st.modes, p.w, p.h);
                let Some(i) = rates.iter().position(|r| *r == p.hz) else { return };
                // Right = next lower rate (highest first); stop at the ends.
                let j = (i as i32 + dir).clamp(0, rates.len() as i32 - 1) as usize;
                st.pending = Some(display::Mode { hz: rates[j], ..p });
            }
            Action::Hdr => {
                let Some(on) = st.hdr else { return };
                if dry {
                    st.hdr = Some(!on);
                } else if display::set_hdr(st.selected(), !on) {
                    st.hdr = display::hdr(st.selected());
                    // Tell Hearth too (for the main display, where games run), or
                    // it switches HDR back on at the next sign-in.
                    if st.selected().is_none_or(|s| s.primary) {
                        prefs::set_manager_hdr(!on);
                    }

                } else {
                    self.toast("Couldn't change HDR".into());
                }
            }
            Action::Preload(l) => {
                if l.installed() {
                    let on = prefs::preload(l.name(), self.has_games(l));
                    if !dry {
                        prefs::set_preload(l.name(), !on);
                    }
                }
            }
            Action::PowerMode => {
                let Some(i) = self.power_mode else { return };
                if self.overridden(None) {
                    return;
                }
                let j = (i as i32 + dir).clamp(0, 2) as usize;
                if dry || system::set_power_mode(j) {
                    self.power_mode = Some(j);
                } else {
                    self.toast("Couldn't change the power mode".into());
                }
            }
            Action::Overlay => {
                self.overlay_level = (self.overlay_level as i32 + dir).clamp(0, 4) as u8;
                overlay::LEVEL.store(self.overlay_level, Ordering::Relaxed);
                if !dry {
                    prefs::set_overlay(self.overlay_level);
                }
            }
            Action::OvLayout | Action::OvPos | Action::OvSize | Action::OvOpacity | Action::OvMetric(_) | Action::OvTint | Action::OvColor(_) => {
                let mut c = overlay::config();
                let step = |v: usize, n: usize| (v as i32 + dir).rem_euclid(n as i32) as usize;
                match a {
                    Action::OvLayout => c.layout = step(c.layout, overlay::LAYOUTS.len()),
                    Action::OvPos => c.pos = step(c.pos, overlay::POSITIONS.len()),
                    Action::OvTint => c.tint = step(c.tint, overlay::TINTS.len()),
                    Action::OvColor(i) => c.colors[i as usize] = step(c.colors[i as usize] as usize, overlay::PALETTE.len()) as u8,
                    Action::OvSize => c.size = (c.size as i32 + dir).clamp(0, overlay::SIZES.len() as i32 - 1) as usize,
                    Action::OvOpacity => c.opacity = (c.opacity as i32 + dir).clamp(0, overlay::OPACITIES.len() as i32 - 1) as usize,
                    Action::OvMetric(i) => {
                        // From whatever is shown now, this one on or off: Custom.
                        c.custom = overlay::preset(self.overlay_level, c.custom) ^ (1 << i);
                        self.overlay_level = 4;
                        overlay::LEVEL.store(4, Ordering::Relaxed);
                        if !dry {
                            prefs::set_overlay(4);
                        }
                    }
                    _ => {}
                }
                overlay::set_config(c);
                if !dry {
                    prefs::set_overlay_style(&c.text());
                }
            }
            Action::Amd(k) => {
                // Changed here, applied with "Apply changes".
                if self.overridden(Some(k)) {
                    return;
                }
                let snap = self.amd_view();
                let st = snap.knob(k);
                if !snap.usable(k) {
                    return;
                }
                let v = amd_step(k, st, dir, &snap);
                if v != st.value {
                    self.amd_pending.retain(|(x, _)| *x != k);
                    if v != self.amd.snapshot().knob(k).value {
                        self.amd_pending.push((k, v));
                    }
                }
            }
            Action::Prompts => {
                let i = prompts::CHOICES.iter().position(|c| *c == self.prompt_setting).unwrap_or(0) as i32;
                self.prompt_setting = prompts::CHOICES[(i + dir).rem_euclid(prompts::CHOICES.len() as i32) as usize].to_string();
                if !dry {
                    prefs::set_prompts(&self.prompt_setting);
                }
            }
            Action::LivePicture => {
                self.live_on = !self.live_on;
                if !dry {
                    prefs::set_live_picture(self.live_on);
                }
            }
            Action::SplashStyle => {
                self.splash_style = (self.splash_style as i32 + dir).rem_euclid(splash::STYLES.len() as i32) as u8;
                if !dry {
                    prefs::set_splash_style(self.splash_style);
                }
                // Show it for a moment.
                self.splash_preview = Some(Instant::now());
            }
            Action::LaunchAnim => {
                self.launch_style = (self.launch_style as i32 + dir).rem_euclid(launchfx::STYLES.len() as i32) as u8;
                if !dry {
                    prefs::set_launch_anim(self.launch_style);
                }
                // Show it, with the selected game.
                if let Some(g) = self.games.get(self.sel).cloned() {
                    self.start_fx(&g, true);
                }
            }
            Action::DlPausePlay | Action::DlWindow | Action::DlLimit => {
                let p = &mut self.settings.dl;
                match a {
                    Action::DlPausePlay => p.pause_playing = !p.pause_playing,
                    Action::DlWindow => p.window = downloads::step(p.window, dir, downloads::WINDOWS.len()),
                    _ => p.limit = downloads::step(p.limit, dir, downloads::LIMITS.len()),
                }
                downloads::set_limit_kbps(downloads::LIMITS[p.limit as usize].1);
                if !dry {
                    downloads::save(p);
                }
            }
            Action::IdleSleep => {
                let i = power::nearest(power::IDLE_CHOICES, power::idle_limit());
                let secs = power::IDLE_CHOICES[downloads::step(i as u8, dir, power::IDLE_CHOICES.len()) as usize].1;
                power::set_idle_limit(secs);
                if !dry {
                    prefs::set_idle_sleep_secs(secs);
                }
            }
            Action::SleepIn => {
                let left = power::sleep_in_deadline().saturating_sub(system::unix_now());
                // The nearest choice at or below what is left, then one step.
                let i = power::IN_CHOICES.iter().rposition(|c| c.1 <= left).unwrap_or(0);
                let secs = power::IN_CHOICES[downloads::step(i as u8, dir, power::IN_CHOICES.len()) as usize].1;
                power::set_sleep_in(secs, system::unix_now());
            }
            Action::HighContrast => {
                self.high_contrast = !self.high_contrast;
                theme::set_high_contrast(self.high_contrast);
                if !dry {
                    prefs::set_high_contrast(self.high_contrast);
                }
            }
            Action::ReduceMotion => {
                self.reduce_motion = !self.reduce_motion;
                theme::set_reduce_motion(self.reduce_motion);
                if !dry {
                    prefs::set_reduce_motion(self.reduce_motion);
                }
            }
            Action::AchPopup => {
                self.ach_popup = !self.ach_popup;
                if !dry {
                    prefs::set_ach_popup(self.ach_popup);
                }
            }
            Action::Sounds => {
                self.sounds_on = !self.sounds_on;
                sound::set_on(self.sounds_on);
                if !dry {
                    prefs::set_sounds(self.sounds_on);
                }
            }
            Action::Accent => {
                // From the game, then each named colour.
                let names: Vec<&str> = std::iter::once("").chain(theme::NAMED.iter().map(|(n, _)| *n)).collect();
                let i = names.iter().position(|n| n.eq_ignore_ascii_case(&self.accent_name)).unwrap_or(0) as i32;
                self.accent_name = names[(i + dir).rem_euclid(names.len() as i32) as usize].to_string();
                if !dry {
                    prefs::set_accent(&self.accent_name);
                }
            }
            Action::VirtualDesktop => {
                self.vdesk_on = !self.vdesk_on;
                if dry {
                    self.toast("Dry run: setting not saved".into());
                } else {
                    prefs::set_virtual_desktop(self.vdesk_on);
                }
            }
            Action::DefaultBrowser => {
                // Built-in (""), Windows default, then each installed browser.
                let ids: Vec<String> = [String::new(), "windows".to_string()].into_iter().chain(self.browsers.iter().map(|b| b.id.clone())).collect();
                let i = ids.iter().position(|id| *id == self.browser_id).unwrap_or(0) as i32;
                self.browser_id = ids[(i + dir).rem_euclid(ids.len() as i32) as usize].clone();
                if !dry {
                    prefs::set_browser(&self.browser_id);
                }
            }
            Action::NetField(f) => {
                if let Some(d) = &mut self.netui.draft {
                    if f == netui::F_MODE {
                        d.dhcp = !d.dhcp;
                        // Manual addresses need manual DNS (DHCP gives none).
                        if !d.dhcp {
                            d.dns_auto = false;
                        }
                    } else {
                        if d.dhcp {
                            d.dns_auto = !d.dns_auto;
                        } else {
                            self.toast("With a manual address, DNS servers are set by hand too".into());
                        }
                    }
                }
            }
            Action::NetAuto => {
                if let Some(s) = self.qs.saved.iter_mut().find(|s| s.name == self.netui.saved) {
                    s.auto = !s.auto;
                    let (ssid, auto) = (s.name.clone(), s.auto);
                    let what = format!("{} {ssid} automatically", if auto { "join" } else { "stop joining" });
                    self.quick.network_change(netreq::Request::AutoConnect { ssid, auto }, what);
                }
            }
            Action::Wifi => {
                if let Some(on) = self.qs.wifi_on {
                    self.quick.set_wifi(!on);
                    self.qs.wifi_on = Some(!on);
                }
            }
            Action::Bluetooth => {
                if let Some(on) = self.qs.bt_on {
                    self.quick.set_bluetooth(!on);
                    self.qs.bt_on = Some(!on);
                }
            }
            Action::UiScale => {
                let i = UI_SCALES.iter().position(|s| (s - self.ui_scale).abs() < 0.01).unwrap_or(2);
                let j = (i as i32 + dir).clamp(0, UI_SCALES.len() as i32 - 1) as usize;
                self.ui_scale = UI_SCALES[j];
                if !dry {
                    prefs::save_ui_scale(self.ui_scale);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn apply_video(&mut self) {
        if self.settings.pending != self.settings.current && self.overridden_sys(|g| g.res.is_some() || g.hz.is_some()) {
            return;
        }
        let st = &self.settings;
        let (Some(p), Some(c)) = (st.pending, st.current) else { return };
        if p == c {
            self.toast("Pick another resolution or refresh rate first".into());
            return;
        }
        if self.dry_run {
            self.toast(format!("Dry run: would try {} \u{00D7} {} at {} Hz", p.w, p.h, p.hz));
            return;
        }
        let dev = st.device();
        match display::try_mode(&dev, p) {
            Ok(()) => {
                system::log(&format!("display: trying {p:?} on {dev}"));
                self.settings.trial = Some((Trial::Mode(dev, p), Instant::now() + Duration::from_secs(KEEP_SECS)));
                self.refit = 2;
                self.menu = Some(Menu::at(Page::KeepVideo, 0));
            }
            Err(e) => self.toast(format!("The display refused that mode ({e})")),
        }
    }

    pub(crate) fn keep_video(&mut self) {
        let mut back_to = Action::ApplyVideo;
        match self.settings.trial.take() {
            Some((Trial::Mode(dev, m), _)) => match display::keep_mode(&dev, m) {
                Ok(()) => {
                    system::log(&format!("display: kept {m:?} on {dev}"));
                    self.settings.current = Some(m);
                }
                Err(e) => self.toast(format!("Couldn't save the display settings ({e})")),
            },
            Some((Trial::Project(_, new), _)) => {
                // Windows saved it already (as Win+P does).
                system::log(&format!("display: kept {new:?}"));
                back_to = Action::ApplyProject;
            }
            None => {}
        }
        self.read_video();
        let at = page_items(Page::Video, &self.qs, &self.netui, &self.settings).iter().position(|i| i.action == back_to).unwrap_or(0);
        self.menu = Some(Menu::at(Page::Video, at));
    }

    /// Projection: try it, with "Keep these settings?" and a countdown (the
    /// screen showing the home screen may go dark).
    pub(crate) fn apply_project(&mut self) {
        let st = &self.settings;
        let Some(p) = st.project_pending else { return };
        if Some(p) == st.project {
            self.toast("Pick another projection first".into());
            return;
        }
        if self.dry_run {
            self.toast(format!("Dry run: would switch to {}", p.name()));
            return;
        }
        let old = st.project.unwrap_or(display::Project::Extend);
        match display::set_project(p) {
            Ok(()) => {
                system::log(&format!("display: trying {p:?} (was {old:?})"));
                self.settings.trial = Some((Trial::Project(old, p), Instant::now() + Duration::from_secs(KEEP_SECS)));
                self.refit = 2;
                self.menu = Some(Menu::at(Page::KeepVideo, 0));
            }
            Err(e) => self.toast(format!("Windows couldn't switch to {} ({e})", p.name())),
        }
    }

    pub(crate) fn make_primary(&mut self) {
        let Some(s) = self.settings.selected().cloned() else { return };
        if self.dry_run {
            self.toast(format!("Dry run: would make {} the main display", s.name));
            return;
        }
        match display::set_primary(&s.device) {
            Ok(()) => {
                system::log(&format!("display: main display now {} ({})", s.name, s.device));
                self.refit = 2;
                self.read_video();
                self.toast(format!("{} is now the main display", s.name));
            }
            Err(e) => self.toast(format!("Couldn't change the main display ({e})")),
        }
    }

    /// Everything the Video page shows, for the screen it was on (if it's still there).
    pub(crate) fn read_video(&mut self) {
        let st = &mut self.settings;
        let was = st.device();
        st.screens = display::screens();
        st.screen = st.screens.iter().position(|s| s.device == was).unwrap_or(0);
        st.project = display::project();
        st.project_pending = st.project;
        st.connected = display::connected();
        self.read_screen();
    }

    pub(crate) fn read_screen(&mut self) {
        let st = &mut self.settings;
        let dev = st.device();
        st.modes = display::modes(&dev);
        st.current = display::current(&dev);
        st.pending = st.current;
        st.hdr = display::hdr(st.selected());
        st.scale = st.selected().and_then(display::scale);
    }

    pub(crate) fn revert_video(&mut self) {
        match self.settings.trial.take() {
            Some((Trial::Mode(dev, _), _)) => {
                display::revert_mode(&dev);
                system::log("display: reverted");
                self.refit = 2;
            }
            Some((Trial::Project(old, _), _)) => {
                let r = display::set_project(old);
                system::log(&format!("display: back to {old:?} ({r:?})"));
                self.refit = 2;
            }
            None => {}
        }
        self.read_video();
        self.menu = Some(Menu::at(Page::Video, 0));
    }

    /// Game settings: put back what a game changed once it has ended (or never
    /// showed up within the launch wait), and anything left from before a restart.
    pub(crate) fn profile_tick(&mut self, running: u32) {
        if self.dry_run {
            return;
        }
        if let Some((id, at, seen)) = self.profile_on {
            let seen = seen || running == id;
            self.profile_on = Some((id, at, seen));
            if (seen && running != id) || (!seen && at.elapsed() > Duration::from_secs(200)) {
                if profiles::pending().is_none() {
                    self.profile_on = None;
                } else if profiles::restore(&self.amd) {
                    self.profile_on = None;
                    self.toast("Your usual settings are back".into());
                }
            }
            return;
        }
        if self.restore_due && running == 0 {
            if profiles::pending().is_none() || profiles::restore(&self.amd) {
                self.restore_due = false;
            }
        }
        // A game started some other way (from Steam, say) gets its overrides once it shows up.
        if !self.restore_due && running != 0 && running != self.profile_checked {
            self.profile_checked = running;
            if !profiles::get(running).is_empty() && profiles::apply_with(&self.amd, &profiles::get(running), false) > 0 {
                self.profile_on = Some((running, Instant::now(), true));
                self.toast(format!("{}: its overrides are on", self.game_name(running)));
            }
        }
        if running == 0 {
            self.profile_checked = 0;
        }
    }

    pub(crate) fn game_name(&self, id: u32) -> String {
        self.all_games.iter().find(|g| g.appid == id).map_or_else(|| "This game".to_string(), |g| g.name.clone())
    }

    /// A game's overrides changed while it runs: make them live now.
    pub(crate) fn profile_live(&mut self, id: u32) {
        if self.dry_run || id == 0 || self.running.load(Ordering::Relaxed) != id {
            return;
        }
        // The screen mode stays as it is while the game runs.
        profiles::apply_with(&self.amd, &profiles::get(id), false);
        self.profile_on = profiles::pending().map(|_| (id, Instant::now(), true));
    }

    /// Is this usual setting (None: the power mode) held by the running
    /// game's override? Then it says so instead of changing it.
    pub(crate) fn overridden(&mut self, k: Option<amd::Knob>) -> bool {
        let Some((id, _, _)) = self.profile_on else { return false };
        let on = if self.dry_run { profiles::get(id) } else { profiles::pending().unwrap_or_default() };
        let held = match k {
            Some(k) => on.knob(k).is_some(),
            None => on.power.is_some(),
        };
        if held {
            let name = self.game_name(id);
            self.toast(format!("{name} overrides this while it runs: change it with Settings for: {name}"));
        }
        held
    }

    /// The row's tag: a game override (on Game overrides), or a usual setting
    /// the running game overrides (on Performance).
    pub(crate) fn override_tag(&self, a: Action) -> Option<&'static str> {
        match a {
            Action::ProfCpu(i) => {
                let p = profiles::get(self.settings.game_pick);
                if i == 0 { p.co } else { p.ppt }.map(|_| "OVERRIDE")
            }
            Action::CpuSet(i) => {
                let (id, _, _) = self.profile_on?;
                let on = if self.dry_run { profiles::get(id) } else { profiles::pending()? };
                if i == 0 { on.co } else { on.ppt }.map(|_| "GAME OVERRIDE")
            }
            Action::ProfPower => profiles::get(self.settings.game_pick).power.map(|_| "OVERRIDE"),
            Action::ProfRes | Action::ProfHz | Action::ProfHdr | Action::ProfAudio | Action::ProfVol => {
                let p = profiles::get(self.settings.game_pick);
                match a {
                    Action::ProfRes => p.res.is_some(),
                    Action::ProfHz => p.hz.is_some(),
                    Action::ProfHdr => p.hdr.is_some(),
                    Action::ProfAudio => p.audio.is_some(),
                    _ => p.vol.is_some(),
                }
                .then_some("OVERRIDE")
            }
            Action::Resolution | Action::RefreshRate | Action::Hdr | Action::Output | Action::Volume => {
                let on = self.held_by_game()?;
                match a {
                    Action::Resolution => on.res.is_some(),
                    Action::RefreshRate => on.hz.is_some(),
                    Action::Hdr => on.hdr.is_some(),
                    Action::Output => on.audio.is_some(),
                    _ => on.vol.is_some(),
                }
                .then_some("GAME OVERRIDE")
            }
            Action::ProfKnob(i) => profiles::get(self.settings.game_pick).knob(profiles::KNOBS[i as usize].0).map(|_| "OVERRIDE"),
            Action::PowerMode | Action::Amd(_) => {
                let (id, _, _) = self.profile_on?;
                let on = if self.dry_run { profiles::get(id) } else { profiles::pending()? };
                let held = match a {
                    Action::Amd(k) => on.knob(k).is_some(),
                    _ => on.power.is_some(),
                };
                held.then_some("GAME OVERRIDE")
            }
            _ => None,
        }
    }

    /// What the running game's settings hold now (a test run: what it would hold).
    fn held_by_game(&self) -> Option<profiles::Profile> {
        let (id, _, _) = self.profile_on?;
        if self.dry_run { Some(profiles::get(id)) } else { profiles::pending() }
    }

    /// Is this screen or sound setting held by the running game's override?
    /// Then it says so instead of changing it (the game's value comes back
    /// with the usual one when it ends).
    pub(crate) fn overridden_sys(&mut self, held: impl Fn(&profiles::Profile) -> bool) -> bool {
        let Some(on) = self.held_by_game() else { return false };
        if !held(&on) {
            return false;
        }
        let name = self.game_name(self.profile_on.map_or(0, |p| p.0));
        self.toast(format!("{name} overrides this while it runs: change it with Settings for: {name}"));
        true
    }

    /// Read what Game settings offers: the main display's modes and HDR, the
    /// outputs, and whether a game's settings are waiting to be put back.
    pub(crate) fn read_prof_env(&mut self) {
        let st = &mut self.settings;
        let sys = profsys::Real::new();
        st.prof_modes = profsys::Sys::modes(&sys);
        st.prof_cur = profsys::Sys::mode(&sys);
        st.prof_hdr = profsys::Sys::hdr(&sys);
        st.prof_outputs = audio::outputs();
        st.prof_waiting = profiles::pending().is_some_and(|p| !p.is_empty());
    }

    /// "Put usual settings back now": what a game's settings changed, and when
    /// nothing is noted and no game runs, the display's saved mode (the way out
    /// if a note was ever lost).
    pub(crate) fn put_usual_back(&mut self) {
        let running = self.running.load(Ordering::Relaxed);
        if self.dry_run {
            self.toast("Test run: nothing was changed, so nothing to put back".into());
        } else if profiles::pending().is_some() {
            if profiles::restore(&self.amd) {
                self.profile_on = None;
                self.refit = 2;
                self.toast("Your usual settings are back".into());
            } else {
                self.toast("Not ready yet: try again in a moment".into());
            }
        } else if running == 0 {
            profsys::Sys::revert_mode(&profsys::Real::new());
            system::log("game settings: display back to its saved mode (asked for)");
            self.refit = 2;
            self.toast("The screen is back to its saved mode".into());
        } else {
            self.toast("Nothing to put back: the game has no overrides on now".into());
        }
        self.read_prof_env();
        self.menu = Some(Menu::at(if running != 0 && self.overlay { Page::GameSettings } else { Page::Video }, 0));
    }

    pub(crate) fn cpu_subtitle(&self) -> (String, Color32) {
        let st = cpu::state();
        if !cpu::available() {
            return ("Needs AMD's Ryzen Master SDK and the installed version of Hearth".into(), theme::WARN);
        }
        if st.busy {
            return ("Ryzen Master is working\u{2026}".into(), theme::WARN);
        }
        if let Some(e) = &st.error {
            return (format!("Ryzen Master: {e}"), theme::WARN);
        }
        let stock = st.ppt_stock.map(|w| format!(" \u{00B7} stock {w} W")).unwrap_or_default();
        (format!("Usual \u{00B7} until the PC restarts{stock}"), theme::text_muted())
    }

    pub(crate) fn cpu_apply(&mut self) {
        if self.cpu_pending.is_empty() {
            return;
        }
        for (s, v) in std::mem::take(&mut self.cpu_pending) {
            let c = self.ctx.clone();
            cpu::set(s, v, move || c.request_repaint());
        }
        self.toast(if self.dry_run { "Test run: processor settings not changed".into() } else { "Applying with Ryzen Master\u{2026}".into() });
    }

    /// Like `overridden`, for the processor settings.
    pub(crate) fn overridden_cpu(&mut self, s: cpu::Setting) -> bool {
        let Some((id, _, _)) = self.profile_on else { return false };
        let on = if self.dry_run { profiles::get(id) } else { profiles::pending().unwrap_or_default() };
        let held = if s == cpu::Setting::Co { on.co.is_some() } else { on.ppt.is_some() };
        if held {
            let name = self.game_name(id);
            self.toast(format!("{name} overrides this while it runs: change it with Settings for: {name}"));
        }
        held
    }

    /// The overlay's Performance tabs: the running game (if any), All games, Stats overlay.
    pub(crate) fn perf_tabs(&self) -> Vec<(u8, String)> {
        let running = self.running.load(Ordering::Relaxed);
        let mut v = Vec::new();
        if running != 0 {
            v.push((0, if self.all_games.iter().any(|g| g.appid == running) { self.game_name(running) } else { "This game".into() }));
        }
        v.push((1, "All games".into()));
        v.push((2, "Stats overlay".into()));
        v
    }
}

#[cfg(test)]
mod prof_tests {
    use super::cycle;

    #[test]
    fn cycle_runs_round_usual() {
        let all = [1, 2, 3];
        assert_eq!(cycle(&all, None, 1), Some(1));
        assert_eq!(cycle(&all, Some(1), 1), Some(2));
        assert_eq!(cycle(&all, Some(3), 1), None);
        assert_eq!(cycle(&all, None, -1), Some(3));
        assert_eq!(cycle(&all, Some(1), -1), None);
        // A value that is no longer offered counts as Usual.
        assert_eq!(cycle(&all, Some(9), 1), Some(1));
        assert_eq!(cycle::<i32>(&[], None, 1), None);
    }
}
