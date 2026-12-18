//! The built-in web browser: an Edge WebView2 view inside the home screen's
//! own window, below a slim bar drawn by egui (title, address, button hints).
//!
//! The controller drives it through remote.rs (pointer, clicks, scrolling,
//! keyboard); the commands that need the view itself (back, forward, close,
//! address) come here through `remote::take_browser_cmds`.
//!
//! Sign-ins and cookies are kept in %LOCALAPPDATA%\Hearth\WebView, apart
//! from the user's own browsers.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use std::rc::Rc;

use raw_window_handle::HasWindowHandle;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

pub const HOME_PAGE: &str = "https://www.google.com";

/// A sign-in in progress (GOG's): the address its page sends you back to when
/// done. That navigation is stopped and kept, before any redirect can follow it.
static WATCH: std::sync::Mutex<Option<(String, Option<String>)>> = std::sync::Mutex::new(None);

/// Watch for a navigation to an address starting with `prefix` (None: stop).
pub fn watch(prefix: Option<&str>) {
    *WATCH.lock().unwrap() = prefix.map(|p| (p.to_string(), None));
}

/// The watched-for address, once the page went there.
pub fn take_watched() -> Option<String> {
    WATCH.lock().unwrap().as_mut().and_then(|(_, hit)| hit.take())
}

pub struct Web {
    view: WebView,
    _context: WebContext,
    title: Rc<RefCell<String>>,
    url: Rc<RefCell<String>>,
    /// Links that asked for a new window: opened here instead.
    popups: Rc<RefCell<Vec<String>>>,
    bounds: (i32, i32, u32, u32),
    zoom: f64,
    /// The page view starts hidden: until it has drawn something it is
    /// transparent, and the desktop would show through it.
    loaded: Rc<Cell<bool>>,
    opened: Instant,
    shown: bool,
}

/// Is the WebView2 runtime installed (it comes with Windows 11)?
pub fn available() -> bool {
    wry::webview_version().is_ok()
}

impl Web {
    pub fn open(window: &impl HasWindowHandle, bounds: (i32, i32, u32, u32), zoom: f64, start: &str) -> Result<Web, String> {
        let dir = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("Hearth").join("WebView"));
        let mut context = WebContext::new(dir);
        let title = Rc::new(RefCell::new(String::new()));
        let url = Rc::new(RefCell::new(start.to_string()));
        let popups = Rc::new(RefCell::new(Vec::new()));
        let loaded = Rc::new(Cell::new(false));
        let (t, u, p, l) = (title.clone(), url.clone(), popups.clone(), loaded.clone());
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(start)
            .with_bounds(rect(bounds))
            .with_visible(false)
            .with_background_color((16, 18, 24, 255))
            .with_document_title_changed_handler(move |s| *t.borrow_mut() = s)
            .with_on_page_load_handler(move |ev, s| {
                if matches!(ev, PageLoadEvent::Finished) {
                    l.set(true);
                }
                *u.borrow_mut() = s;
            })
            .with_navigation_handler(|u| {
                let mut w = WATCH.lock().unwrap();
                let Some((prefix, hit)) = w.as_mut() else { return true };
                // The host only: the address can hold a sign-in code.
                let host = u.split("://").nth(1).and_then(|r| r.split(['/', '?']).next()).unwrap_or("");
                crate::system::log(&format!("webview: sign-in page at {host}"));
                if u.starts_with(prefix.as_str()) {
                    *hit = Some(u);
                    return false;
                }
                true
            })
            .with_new_window_req_handler(move |s, _| {
                p.borrow_mut().push(s);
                NewWindowResponse::Deny
            })
            .build_as_child(window)
            .map_err(|e| e.to_string())?;
        let _ = view.zoom(zoom);
        crate::system::log("webview: opened");
        Ok(Web { view, _context: context, title, url, popups, bounds, zoom, loaded, opened: Instant::now(), shown: false })
    }

    /// Called every frame: follow the window size, and open new-window links here.
    pub fn update(&mut self, bounds: (i32, i32, u32, u32), zoom: f64) {
        // Show the page once it has loaded (2 s at most), then give it the keyboard.
        if !self.shown && (self.loaded.get() || self.opened.elapsed() > Duration::from_secs(2)) {
            self.shown = true;
            let _ = self.view.set_visible(true);
            let _ = self.view.focus();
            crate::system::log(&format!("webview: shown after {} ms", self.opened.elapsed().as_millis()));
        }
        if bounds != self.bounds {
            self.bounds = bounds;
            let _ = self.view.set_bounds(rect(bounds));
        }
        if (zoom - self.zoom).abs() > 0.001 {
            self.zoom = zoom;
            let _ = self.view.zoom(zoom);
        }
        let next = self.popups.borrow_mut().pop();
        if let Some(u) = next {
            self.popups.borrow_mut().clear();
            self.go(&u);
        }
    }

    pub fn title(&self) -> String {
        self.title.borrow().clone()
    }

    pub fn url(&self) -> String {
        self.url.borrow().clone()
    }

    /// Open what was typed: an address, or a Google search.
    pub fn go(&self, typed: &str) {
        let u = to_url(typed);
        *self.url.borrow_mut() = u.clone();
        let _ = self.view.load_url(&u);
    }

    pub fn back(&self) {
        let _ = self.view.evaluate_script("history.back()");
    }

    pub fn forward(&self) {
        let _ = self.view.evaluate_script("history.forward()");
    }

    /// Keyboard focus to the page, or back to the home screen's own bar.
    pub fn focus_page(&self) {
        let _ = self.view.focus();
    }

    pub fn focus_bar(&self) {
        let _ = self.view.focus_parent();
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        crate::system::log("webview: closed");
    }
}

fn rect((x, y, w, h): (i32, i32, u32, u32)) -> Rect {
    Rect { position: PhysicalPosition::new(x, y).into(), size: PhysicalSize::new(w.max(1), h.max(1)).into() }
}

/// "bbc.co.uk" -> https://bbc.co.uk; "weather today" -> a Google search.
pub fn to_url(typed: &str) -> String {
    let t = typed.trim();
    if t.is_empty() {
        return HOME_PAGE.into();
    }
    if t.contains("://") {
        return t.into();
    }
    let host = t.split('/').next().unwrap_or("");
    if !t.contains(' ') && (host.contains('.') || host.starts_with("localhost")) {
        return format!("https://{t}");
    }
    let q: String = t
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("https://www.google.com/search?q={q}")
}

#[cfg(test)]
mod tests {
    use super::to_url;
    #[test]
    fn typed_text_becomes_a_url() {
        assert_eq!(to_url("bbc.co.uk"), "https://bbc.co.uk");
        assert_eq!(to_url("http://x.y/z"), "http://x.y/z");
        assert_eq!(to_url("weather today"), "https://www.google.com/search?q=weather+today");
        assert_eq!(to_url("c++"), "https://www.google.com/search?q=c%2B%2B");
        assert_eq!(to_url(""), super::HOME_PAGE);
    }
}

