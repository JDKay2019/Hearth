//! The AI game guide: which provider and model answer (chosen in Settings ›
//! AI guide; there are no defaults), the owner's API keys (encrypted for this
//! Windows user), and one streamed question over curl.
//!
//! A key is never logged, never put on a command line and never in home.ini:
//! it reaches curl on its standard input.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::{gog, prefs, screenshot, system};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provider {
    Anthropic,
    OpenAi,
    Google,
    /// A server on this PC or the home network that speaks the OpenAI chat
    /// protocol (Ollama, LM Studio): no key, no web search.
    Local,
}

pub const PROVIDERS: [Provider; 4] = [Provider::Anthropic, Provider::OpenAi, Provider::Google, Provider::Local];

/// The servers offered for the Local provider (home.ini `guide_local_url`
/// overrides the address, e.g. for another PC).
pub const SERVERS: [(&str, &str); 2] = [("Ollama", "http://localhost:11434/v1"), ("LM Studio", "http://localhost:1234/v1")];

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::OpenAi => "openai",
            Provider::Google => "google",
            Provider::Local => "local",
        }
    }

    pub fn from_id(id: &str) -> Option<Provider> {
        PROVIDERS.into_iter().find(|p| p.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Provider::Anthropic => "Anthropic",
            Provider::OpenAi => "OpenAI",
            Provider::Google => "Google",
            Provider::Local => "Local",
        }
    }

    pub fn needs_key(self) -> bool {
        self != Provider::Local
    }

    /// Model ids and their names, strongest first.
    pub fn models(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Provider::Anthropic => &[("claude-opus-5-5", "Claude Opus 5.5"), ("claude-sonnet-5-5", "Claude Sonnet 5.5"), ("claude-haiku-5-5", "Claude Haiku 5.5")],
            Provider::OpenAi => &[("gpt-6.3-astra", "GPT-6.3 Astra"), ("gpt-6.2-sol", "GPT-6.2 Sol"), ("gpt-6-luna", "GPT-6 Luna")],
            Provider::Google => &[("gemini-4-carbon", "Gemini 4 Carbon"), ("gemini-4-hydrogen", "Gemini 4 Hydrogen"), ("gemini-3.5-flash-lite", "Gemini 3.5 Flash-Lite")],
            // Whatever the server has: see `Config::local_list`.
            Provider::Local => &[],
        }
    }
}

/// What Settings › AI guide holds. `models`: the one chosen for each provider.
#[derive(Clone)]
pub struct Config {
    pub provider: Option<Provider>,
    pub models: [Option<&'static str>; 4],
    pub web: bool,
    pub spoilers_avoided: bool,
    /// Local provider: the server (index into `SERVERS`), the model chosen
    /// there, the models it listed last, and why there are none.
    pub server: usize,
    pub local_model: Option<String>,
    pub local_list: Vec<String>,
    pub local_note: String,
}

impl Config {
    /// Nothing chosen (Settings starts like this in test runs).
    pub fn blank() -> Config {
        Config { provider: None, models: [None; 4], web: true, spoilers_avoided: true, server: 0, local_model: None, local_list: Vec::new(), local_note: String::new() }
    }

    /// The Local server's address (no trailing slash).
    pub fn local_url(&self) -> String {
        let custom = prefs::guide("guide_local_url");
        let custom = custom.trim().trim_end_matches('/');
        if custom.starts_with("http://") || custom.starts_with("https://") {
            return custom.to_string();
        }
        SERVERS[self.server.min(SERVERS.len() - 1)].1.to_string()
    }

    pub fn server_name(&self) -> &'static str {
        if prefs::guide("guide_local_url").trim().is_empty() { SERVERS[self.server.min(SERVERS.len() - 1)].0 } else { "Custom address" }
    }

    /// Ask the Local server what it has (a few seconds at most).
    pub fn refresh_local(&mut self) {
        match list_models(&self.local_url()) {
            Ok(list) => {
                self.local_note.clear();
                self.local_list = list;
                if self.local_model.as_ref().is_some_and(|m| !self.local_list.contains(m)) {
                    self.local_model = None;
                }
            }
            Err(why) => {
                self.local_list.clear();
                self.local_note = why;
            }
        }
    }

    pub fn load() -> Config {
        let model = |p: Provider| {
            let v = prefs::guide(&format!("guide_model_{}", p.id()));
            p.models().iter().find(|(id, _)| *id == v).map(|(id, _)| *id)
        };
        Config {
            provider: Provider::from_id(&prefs::guide("guide_provider")),
            models: PROVIDERS.map(model),
            web: prefs::guide("guide_web") != "0",
            spoilers_avoided: prefs::guide("guide_spoilers") != "0",
            server: prefs::guide("guide_local_server").parse().ok().filter(|i| *i < SERVERS.len()).unwrap_or(0),
            local_model: Some(prefs::guide("guide_model_local")).filter(|m| !m.is_empty()),
            ..Config::blank()
        }
    }

    pub fn save(&self) {
        if let Some(p) = self.provider {
            prefs::set_guide("guide_provider", p.id());
        }
        for (p, m) in PROVIDERS.iter().zip(self.models) {
            if let Some(m) = m {
                prefs::set_guide(&format!("guide_model_{}", p.id()), m);
            }
        }
        if let Some(m) = &self.local_model {
            prefs::set_guide("guide_model_local", m);
        }
        prefs::set_guide("guide_local_server", &self.server.to_string());
        prefs::set_guide("guide_web", if self.web { "1" } else { "0" });
        prefs::set_guide("guide_spoilers", if self.spoilers_avoided { "1" } else { "0" });
    }

    pub fn model(&self) -> Option<String> {
        match self.provider? {
            Provider::Local => self.local_model.clone(),
            p => self.models[p as usize].map(str::to_string),
        }
    }

    pub fn model_name(&self) -> Option<String> {
        let id = self.model()?;
        match self.provider? {
            Provider::Local => Some(id),
            p => p.models().iter().find(|(m, _)| *m == id).map(|(_, n)| n.to_string()),
        }
    }

    /// Left / Right on the Server row.
    pub fn step_server(&mut self, dir: i32) {
        self.server = (self.server as i32 + dir).rem_euclid(SERVERS.len() as i32) as usize;
        self.local_model = None;
        self.local_list.clear();
        self.local_note.clear();
    }

    /// Left (-1) / Right (+1) on the Provider row.
    pub fn step_provider(&mut self, dir: i32) {
        let n = PROVIDERS.len() as i32;
        let i = match self.provider {
            Some(p) => (p as i32 + dir).rem_euclid(n),
            None if dir > 0 => 0,
            None => n - 1,
        };
        self.provider = Some(PROVIDERS[i as usize]);
    }

    /// The same on the Model row; false without a provider.
    pub fn step_model(&mut self, dir: i32) -> bool {
        let Some(p) = self.provider else { return false };
        if p == Provider::Local {
            let n = self.local_list.len() as i32;
            if n > 0 {
                let i = match self.local_model.as_ref().and_then(|m| self.local_list.iter().position(|x| x == m)) {
                    Some(i) => (i as i32 + dir).rem_euclid(n),
                    None if dir > 0 => 0,
                    None => n - 1,
                };
                self.local_model = Some(self.local_list[i as usize].clone());
            }
            return true;
        }
        let models = p.models();
        let n = models.len() as i32;
        let i = match self.model().and_then(|m| models.iter().position(|(id, _)| *id == m)) {
            Some(i) => (i as i32 + dir).rem_euclid(n),
            None if dir > 0 => 0,
            None => n - 1,
        };
        self.models[p as usize] = Some(models[i as usize].0);
        true
    }
}

// ----- Keys -----

fn key_file(p: Provider) -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Hearth").join(format!("ai-{}.key", p.id())))
}

/// Looks like an API key: one run of plain characters (so it can't break out of
/// curl's settings), and not too short.
pub fn valid_key(k: &str) -> bool {
    (20..=400).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
}

pub fn set_key(p: Provider, key: &str) -> bool {
    let Some(path) = key_file(p) else { return false };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    gog::protect(key.as_bytes()).is_some_and(|b| std::fs::write(path, b).is_ok())
}

pub fn key(p: Provider) -> Option<String> {
    let bytes = std::fs::read(key_file(p)?).ok()?;
    String::from_utf8(gog::unprotect(&bytes)?).ok().filter(|k| valid_key(k))
}

pub fn remove_key(p: Provider) {
    if let Some(path) = key_file(p) {
        let _ = std::fs::remove_file(path);
    }
}

/// "…a1b2": all that is ever shown of a key.
pub fn key_tail(key: &str) -> String {
    let tail: String = key.chars().skip(key.chars().count().saturating_sub(4)).collect();
    format!("\u{2026}{tail}")
}

// ----- The Local provider -----

/// The model ids a local server lists at `base`/models, in words if it can't.
pub fn list_models(base: &str) -> Result<Vec<String>, String> {
    let out = Command::new("curl.exe")
        .args(["-s", "--max-time", "3", "-w", "\n%{http_code}", &format!("{base}/models")])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|_| "Couldn't start the request.".to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", "0"));
    if code.trim() != "200" {
        return Err("Server not running: start Ollama or LM Studio".into());
    }
    let v: Value = serde_json::from_str(body).map_err(|_| "Not an AI server".to_string())?;
    let mut ids: Vec<String> = v["data"].as_array().map(|a| a.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect()).unwrap_or_default();
    // Embedding models can't answer questions.
    ids.retain(|m| !m.contains("embed"));
    ids.sort();
    if ids.is_empty() {
        return Err("No models yet: download one first".into());
    }
    Ok(ids)
}

/// This PC's video memory and RAM in GB, read once in the background.
static HARDWARE: Mutex<Option<(Option<f64>, Option<f64>)>> = Mutex::new(None);

pub fn read_hardware() {
    std::thread::spawn(|| {
        let ram = {
            use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
            let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
            m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then(|| m.ullTotalPhys as f64 / 1024f64.powi(3))
        };
        // The graphics driver keeps each adapter's memory size in the registry
        // (a 32-bit field would cap it at 4 GB); the biggest one is the real GPU.
        let vram = Command::new("reg.exe")
            .args(["query", r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}", "/s", "/v", "HardwareInformation.qwMemorySize"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()
            .and_then(|o| {
                let text = String::from_utf8_lossy(&o.stdout).into_owned();
                text.split_whitespace().filter_map(|w| w.strip_prefix("0x")).filter_map(|h| u64::from_str_radix(h, 16).ok()).max()
            })
            .map(|b| b as f64 / 1024f64.powi(3));
        *HARDWARE.lock().unwrap() = Some((vram, ram));
    });
}

pub fn hardware() -> (Option<f64>, Option<f64>) {
    HARDWARE.lock().unwrap().unwrap_or((None, None))
}

/// Model sizes (billions of parameters) that suit this PC, while a game runs
/// and with nothing else running: they share the video memory with the game.
pub fn size_hint(vram: Option<f64>, ram: Option<f64>) -> String {
    let (game, idle) = match (vram, ram) {
        (Some(v), _) if v >= 22.0 => ("8B", "30B"),
        (Some(v), _) if v >= 14.0 => ("3-4B", "14B"),
        (Some(v), _) if v >= 10.0 => ("1-3B", "8B"),
        (Some(v), _) if v >= 6.0 => ("1-2B", "7B"),
        (_, Some(r)) if r >= 16.0 => ("1-3B", "8B (CPU)"),
        _ => ("1B", "3B (CPU)"),
    };
    format!("{game} / {idle}")
}

// ----- A question -----

/// One earlier exchange, sent along so follow-ups make sense.
#[derive(Clone)]
pub struct Past {
    pub question: String,
    pub answer: String,
}

pub struct Question {
    pub provider: Provider,
    pub model: String,
    /// The Local server's address.
    pub base: String,
    pub web: bool,
    pub system: String,
    pub past: Vec<Past>,
    pub text: String,
    /// Attach a picture of this window (the game's).
    pub window: Option<usize>,
}

pub enum Event {
    /// What is going on before the reply ("Searching the web…").
    Status(&'static str),
    Delta(String),
    Done,
    /// In words for the screen.
    Failed(String),
}

/// What the model is told about the game.
pub fn system_prompt(game: &str, launcher: &str, achievements: &[String], avoid_spoilers: bool) -> String {
    let mut s = format!(
        "You are a game guide shown in a narrow panel on a TV, over the game \"{game}\"{} on a Windows PC, while the player is playing it. \
         Answer in plain text without Markdown: short paragraphs or a short numbered list, under 150 words unless the player asks for more. \
         If you aren't sure, say so instead of guessing. A screenshot of the game may be attached.",
        if launcher.is_empty() { String::new() } else { format!(" (from {launcher})") }
    );
    if avoid_spoilers {
        s.push_str(" Avoid spoilers: don't reveal story events, twists, characters' fates or later bosses beyond what the question needs.");
    }
    if !achievements.is_empty() {
        s.push_str(" Achievements the player unlocked most recently, newest first (a hint of how far they are): ");
        s.push_str(&achievements.join("; "));
        s.push('.');
    }
    s
}

fn base64(data: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { SET[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

/// The address, headers (with the key) and body of a question.
fn request(q: &Question, key: &str, jpeg: Option<&[u8]>) -> (String, Vec<String>, Value) {
    let image = jpeg.map(base64);
    let mut messages: Vec<Value> = Vec::new();
    match q.provider {
        Provider::Anthropic => {
            for p in &q.past {
                messages.push(json!({"role": "user", "content": p.question}));
                messages.push(json!({"role": "assistant", "content": p.answer}));
            }
            let mut content = Vec::new();
            if let Some(data) = image {
                content.push(json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": data}}));
            }
            content.push(json!({"type": "text", "text": q.text}));
            messages.push(json!({"role": "user", "content": content}));
            let mut body = json!({
                "model": q.model, "max_tokens": 4000, "stream": true, "system": q.system,
                "output_config": {"effort": "low"}, "messages": messages,
            });
            let mut headers = vec![format!("x-api-key: {key}"), "anthropic-version: 2023-06-01".into()];
            if q.web {
                body["tools"] = json!([{"type": "web_search_20260318", "name": "web_search", "max_uses": 3}]);
            }
            // A question the model declines is answered by another one.
            if q.model != "claude-haiku-5-5" {
                body["fallbacks"] = json!("default");
                headers.push("anthropic-beta: server-side-fallback-2026-07-01".into());
            }
            ("https://api.anthropic.com/v1/messages".into(), headers, body)
        }
        Provider::OpenAi => {
            for p in &q.past {
                messages.push(json!({"role": "user", "content": p.question}));
                messages.push(json!({"role": "assistant", "content": p.answer}));
            }
            let mut content = vec![json!({"type": "input_text", "text": q.text})];
            if let Some(data) = image {
                content.push(json!({"type": "input_image", "image_url": format!("data:image/jpeg;base64,{data}")}));
            }
            messages.push(json!({"role": "user", "content": content}));
            let mut body = json!({
                "model": q.model, "stream": true, "store": false, "instructions": q.system,
                "reasoning": {"effort": "low"}, "max_output_tokens": 4000, "input": messages,
            });
            if q.web {
                body["tools"] = json!([{"type": "web_search"}]);
            }
            ("https://api.openai.com/v1/responses".into(), vec![format!("Authorization: Bearer {key}")], body)
        }
        Provider::Google => {
            for p in &q.past {
                messages.push(json!({"type": "user_input", "content": [{"type": "text", "text": p.question}]}));
                messages.push(json!({"type": "model_output", "content": [{"type": "text", "text": p.answer}]}));
            }
            let mut content = vec![json!({"type": "text", "text": q.text})];
            if let Some(data) = image {
                content.push(json!({"type": "image", "data": data, "mime_type": "image/jpeg"}));
            }
            messages.push(json!({"type": "user_input", "content": content}));
            let mut body = json!({
                "model": q.model, "stream": true, "store": false, "system_instruction": q.system,
                "generation_config": {"thinking_level": "low"}, "input": messages,
            });
            if q.web {
                body["tools"] = json!([{"type": "google_search"}]);
            }
            let headers = vec![format!("x-goog-api-key: {key}"), "Api-Revision: 2026-05-20".into()];
            ("https://generativelanguage.googleapis.com/v1beta/interactions?alt=sse".into(), headers, body)
        }
        Provider::Local => {
            messages.push(json!({"role": "system", "content": q.system}));
            for p in &q.past {
                messages.push(json!({"role": "user", "content": p.question}));
                messages.push(json!({"role": "assistant", "content": p.answer}));
            }
            // Thinking models would sit silent for many seconds; a guide answers at once.
            let content = match image {
                // Only a model that sees pictures can use this; others say so.
                Some(data) => json!([{"type": "text", "text": q.text}, {"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{data}")}}]),
                None => json!(q.text),
            };
            messages.push(json!({"role": "user", "content": content}));
            (format!("{}/chat/completions", q.base), Vec::new(), json!({"model": q.model, "stream": true, "reasoning_effort": "none", "messages": messages}))
        }
    }
}

const SEARCHING: &str = "Searching the web\u{2026}";
const DECLINED: &str = "The AI declined to answer that.";

/// One streamed event's data as what it means for the screen.
fn parse(provider: Provider, data: &str) -> Option<Event> {
    if data == "[DONE]" && provider == Provider::Local {
        return Some(Event::Done);
    }
    let v: Value = serde_json::from_str(data).ok()?;
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let failed = |m: &Value| Event::Failed(format!("{}: {}", provider.name(), m.as_str().unwrap_or("something went wrong")));
    match provider {
        Provider::Anthropic => match v["type"].as_str()? {
            "content_block_start" if v["content_block"]["type"] == "server_tool_use" => Some(Event::Status(SEARCHING)),
            "content_block_delta" if v["delta"]["type"] == "text_delta" => Some(Event::Delta(s(&v["delta"]["text"]))),
            "message_delta" if v["delta"]["stop_reason"] == "refusal" => Some(Event::Failed(DECLINED.into())),
            "message_stop" => Some(Event::Done),
            "error" => Some(failed(&v["error"]["message"])),
            _ => None,
        },
        Provider::OpenAi => match v["type"].as_str()? {
            "response.output_item.added" if v["item"]["type"] == "web_search_call" => Some(Event::Status(SEARCHING)),
            "response.output_text.delta" | "response.refusal.delta" => Some(Event::Delta(s(&v["delta"]))),
            "response.completed" | "response.incomplete" => Some(Event::Done),
            "response.failed" => Some(failed(&v["response"]["error"]["message"])),
            "error" => Some(failed(&v["message"])),
            _ => None,
        },
        Provider::Local => {
            if v["error"].is_object() {
                return Some(failed(&v["error"]["message"]));
            }
            // Thinking models send their reasoning in another field: skipped.
            let text = v["choices"][0]["delta"]["content"].as_str().filter(|t| !t.is_empty())?;
            Some(Event::Delta(text.to_string()))
        }
        Provider::Google => match v["event_type"].as_str()? {
            "step.start" if v["step"]["type"] == "google_search_call" => Some(Event::Status(SEARCHING)),
            "step.delta" if v["delta"]["type"] == "text" => Some(Event::Delta(s(&v["delta"]["text"]))),
            "interaction.completed" if v["interaction"]["status"] == "failed" => Some(failed(&Value::Null)),
            "interaction.completed" => Some(Event::Done),
            "error" => Some(failed(&v["error"]["message"])),
            _ => None,
        },
    }
}

/// Why a request that never streamed failed: the HTTP status, and the
/// provider's own words from `body`.
fn http_error(provider: Provider, web: bool, status: u16, body: &str) -> String {
    let v: Value = serde_json::from_str(body.trim()).unwrap_or(Value::Null);
    // Google sometimes wraps the error in a list.
    let v = if v.is_array() { v[0].clone() } else { v };
    let said: String = v["error"]["message"].as_str().unwrap_or_default().chars().take(220).collect();
    let name = provider.name();
    if provider == Provider::Local && status == 0 {
        return "The local AI server isn't running. Start Ollama or LM Studio, then ask again.".into();
    }
    let mut text = match status {
        0 => return format!("Couldn't reach {name}. Check the internet connection."),
        401 => format!("{name} rejected the API key."),
        429 => format!("{name}: rate limit reached, or no credit left."),
        _ => format!("{name} returned an error ({status})."),
    };
    if !said.is_empty() && status != 401 {
        text = format!("{text} {said}");
    }
    if provider == Provider::Google && web && matches!(status, 400 | 403 | 429) {
        text.push_str(" On the free tier, turn Web search off in Settings \u{203A} AI guide.");
    }
    text
}

/// A question on its way; dropping it stops it.
pub struct Request {
    pub events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Request {
    /// A reply that is already here (test runs).
    pub fn from_events(events: Receiver<Event>) -> Request {
        Request { events, stop: Arc::new(AtomicBool::new(false)), child: Arc::new(Mutex::new(None)) }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
}

/// Send `q` with `key`, on a thread; `wake` after each event.
pub fn ask(q: Question, key: String, wake: impl Fn() + Send + 'static) -> Request {
    let (tx, events) = std::sync::mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let child = Arc::new(Mutex::new(None));
    let (s, c) = (stop.clone(), child.clone());
    std::thread::spawn(move || run(q, &key, &tx, &s, &c, &wake));
    Request { events, stop, child }
}

/// A made-up reply, a few words at a time: test runs send nothing anywhere.
pub fn sample(wake: impl Fn() + Send + 'static) -> Request {
    let (tx, events) = std::sync::mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    std::thread::spawn(move || {
        let text = "This is a sample reply from a test run: nothing was sent.\n\n1. Look for the lever behind the waterfall on the left side of the room.\n2. Pull it, then cross the bridge before it rises again (about ten seconds).\n3. The chest on the far side holds the key to the gate you came past.\n\nIf the bridge won't come down, the lantern by the door needs lighting first. ".repeat(2);
        for word in text.split_inclusive(' ') {
            std::thread::sleep(Duration::from_millis(15));
            if s.load(Ordering::SeqCst) || tx.send(Event::Delta(word.into())).is_err() {
                return;
            }
            wake();
        }
        let _ = tx.send(Event::Done);
        wake();
    });
    Request { events, stop, child: Arc::new(Mutex::new(None)) }
}

fn run(q: Question, key: &str, tx: &Sender<Event>, stop: &AtomicBool, slot: &Mutex<Option<Child>>, wake: &dyn Fn()) {
    let send = |e: Event| {
        let _ = tx.send(e);
        wake();
    };
    let jpeg = match q.window.map(screenshot::jpeg) {
        None => None,
        Some(Ok(j)) => Some(j),
        Some(Err(e)) => {
            system::log(&format!("guide: screenshot failed: {e}"));
            return send(Event::Failed("Couldn't take a screenshot of the game. Turn Screenshot off and ask again.".into()));
        }
    };
    let (url, headers, body) = request(&q, key, jpeg.as_deref());
    // The body (no key in it) goes through a file, removed right after.
    static N: AtomicU32 = AtomicU32::new(0);
    let file = std::env::temp_dir().join(format!("hearth-guide-{}-{}.json", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    if std::fs::write(&file, body.to_string()).is_err() {
        return send(Event::Failed("Couldn't prepare the question.".into()));
    }
    let done = stream(&q, &url, &headers, &file, stop, slot, &send);
    let _ = std::fs::remove_file(&file);
    if let Err(why) = done {
        if !stop.load(Ordering::SeqCst) {
            send(Event::Failed(why));
        }
    }
}

fn stream(q: &Question, url: &str, headers: &[String], body: &std::path::Path, stop: &AtomicBool, slot: &Mutex<Option<Child>>, send: &dyn Fn(Event)) -> Result<(), String> {
    let cant = || "Couldn't start the request.".to_string();
    let quote = |v: &str| v.replace('\\', "\\\\").replace('"', "\\\"");
    let mut child = Command::new("curl.exe")
        .args(["-sN", "--max-time", "180", "-w", "%{stderr}%{http_code}", "-K", "-"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| cant())?;
    let mut cfg = format!("url = \"{}\"\nheader = \"Content-Type: application/json\"\n", quote(url));
    for h in headers {
        cfg.push_str(&format!("header = \"{}\"\n", quote(h)));
    }
    cfg.push_str(&format!("data-binary = \"@{}\"\n", quote(&body.to_string_lossy())));
    // Dropped at the end of the statement, so curl sees the end of its settings.
    child.stdin.take().ok_or_else(cant)?.write_all(cfg.as_bytes()).map_err(|_| cant())?;
    let out = child.stdout.take().ok_or_else(cant)?;
    let mut err = child.stderr.take().ok_or_else(cant)?;
    *slot.lock().unwrap() = Some(child);
    // Stopped while curl was starting.
    if stop.load(Ordering::SeqCst) {
        if let Some(c) = slot.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
    // Lines that aren't events: the body of an error.
    let mut plain = String::new();
    let mut finished = false;
    for line in BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        match line.strip_prefix("data:") {
            Some(data) => {
                if let Some(e) = parse(q.provider, data.trim()) {
                    let last = matches!(e, Event::Done | Event::Failed(_));
                    send(e);
                    if last {
                        finished = true;
                        break;
                    }
                }
            }
            None if !line.starts_with("event:") && plain.len() < 16_000 => plain.push_str(&line),
            None => {}
        }
    }
    let mut code = String::new();
    let _ = err.read_to_string(&mut code);
    if let Some(mut c) = slot.lock().unwrap().take() {
        let _ = c.wait();
    }
    if finished {
        return Ok(());
    }
    let status: u16 = code.trim().parse().unwrap_or(0);
    if !stop.load(Ordering::SeqCst) {
        // The status only: an error's words can quote part of the key.
        system::log(&format!("guide: {} {} failed (HTTP {status})", q.provider.id(), q.model));
    }
    Err(if status == 200 { "The reply was cut off.".into() } else { http_error(q.provider, q.web, status, &plain) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(provider: Provider) -> Question {
        let past = vec![Past { question: "a".into(), answer: "b".into() }];
        Question { provider, model: provider.models().first().map_or("m", |m| m.0).into(), base: "http://localhost:1/v1".into(), web: true, system: "s".into(), past, text: "c".into(), window: None }
    }

    #[test]
    fn no_defaults() {
        let mut c = Config::blank();
        assert_eq!(c.model(), None);
        assert!(!c.step_model(1));
        c.step_provider(1);
        assert_eq!(c.provider, Some(Provider::Anthropic));
        assert_eq!(c.model(), None);
        assert!(c.step_model(-1));
        assert_eq!(c.model(), Some("claude-haiku-5-5".to_string()));
        c.step_provider(-1);
        assert_eq!((c.provider, c.model()), (Some(Provider::Local), None));
    }

    #[test]
    fn keys() {
        assert!(valid_key("abcdefghij-0123456789_x"));
        assert!(!valid_key("short"));
        assert!(!valid_key("abcdefghij abcdefghij"));
        assert!(!valid_key("abcdefghij\"abcdefghij"));
        assert_eq!(key_tail("abcdefgh"), "\u{2026}efgh");
    }

    #[test]
    fn base64_text() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn requests_keep_the_key_out_of_the_body() {
        for p in PROVIDERS.into_iter().filter(|p| p.needs_key()) {
            let (url, headers, body) = request(&question(p), "THEKEY", Some(b"x"));
            assert!(url.starts_with("https://") && !url.contains("THEKEY"));
            assert!(headers.iter().any(|h| h.contains("THEKEY")));
            let body = body.to_string();
            assert!(!body.contains("THEKEY") && body.contains("search"));
        }
    }

    #[test]
    fn events() {
        let text = |p, d: &str| match parse(p, d) {
            Some(Event::Delta(t)) => t,
            _ => panic!("no text in {d}"),
        };
        assert_eq!(text(Provider::Anthropic, r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"hi"}}"#), "hi");
        assert_eq!(text(Provider::OpenAi, r#"{"type":"response.output_text.delta","delta":"hi"}"#), "hi");
        assert_eq!(text(Provider::Google, r#"{"event_type":"step.delta","delta":{"type":"text","text":"hi"}}"#), "hi");
        assert!(parse(Provider::Google, r#"{"event_type":"step.delta","delta":{"type":"thought_summary"}}"#).is_none());
        assert!(parse(Provider::Google, "[DONE]").is_none());
        assert!(matches!(parse(Provider::Anthropic, r#"{"type":"message_stop"}"#), Some(Event::Done)));
        assert!(matches!(parse(Provider::OpenAi, r#"{"type":"response.completed"}"#), Some(Event::Done)));
    }

    #[test]
    fn local_server() {
        let q = question(Provider::Local);
        let (url, headers, body) = request(&q, "", None);
        assert_eq!(url, "http://localhost:1/v1/chat/completions");
        assert!(headers.is_empty());
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"].as_array().unwrap().len(), 4);
        assert!(matches!(parse(Provider::Local, "[DONE]"), Some(Event::Done)));
        assert!(matches!(parse(Provider::Local, r#"{"choices":[{"delta":{"content":"hi"}}]}"#), Some(Event::Delta(t)) if t == "hi"));
        assert!(parse(Provider::Local, r#"{"choices":[{"delta":{"reasoning":"hm"}}]}"#).is_none());
        assert!(http_error(Provider::Local, false, 0, "").contains("isn't running"));
        assert!(size_hint(Some(16.0), Some(32.0)).starts_with("3-4B / 14B"));
    }

    /// A made-up local server on this PC answers the model list and one streamed reply.
    #[test]
    fn local_server_end_to_end() {
        use std::net::TcpListener;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten().take(2) {
                let mut buf = [0u8; 8192];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = if req.starts_with("GET") {
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{\"data\":[{\"id\":\"b-model\"},{\"id\":\"nomic-embed-text\"},{\"id\":\"a-model\"}]}".to_string()
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\ndata: [DONE]\n\n".to_string()
                };
                let _ = s.write_all(body.as_bytes());
            }
        });
        assert_eq!(list_models(&base).unwrap(), vec!["a-model", "b-model"]);
        assert!(list_models("http://127.0.0.1:1/v1").is_err());
        let mut q = question(Provider::Local);
        q.base = base;
        q.past.clear();
        let (tx, rx) = std::sync::mpsc::channel();
        let slot = Mutex::new(None);
        run(q, "", &tx, &AtomicBool::new(false), &slot, &|| {});
        let got: String = rx.try_iter().map(|e| match e { Event::Delta(t) => t, Event::Done => "|".into(), _ => "?".into() }).collect();
        assert_eq!(got, "Hello|");
    }

    /// Needs Ollama running with qwen3.5:4b: `cargo test --release live_local -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_local() {
        let cfg = Config::blank();
        let mut cfg = cfg;
        cfg.refresh_local();
        println!("models: {:?} note: {}", cfg.local_list, cfg.local_note);
        let mut q = question(Provider::Local);
        q.model = "qwen3.5:4b".into();
        q.base = cfg.local_url();
        q.past = vec![Past { question: "My name is Sam.".into(), answer: "Hello Sam.".into() }];
        q.text = "What is my name, and how do I beat a first boss? Under 40 words.".into();
        q.system = system_prompt("Elden Ring", "Steam", &["Rennala".into()], true);
        let (tx, rx) = std::sync::mpsc::channel();
        let t = std::time::Instant::now();
        run(q, "", &tx, &AtomicBool::new(false), &Mutex::new(None), &|| {});
        let mut text = String::new();
        for e in rx.try_iter() {
            match e { Event::Delta(d) => text += &d, Event::Done => println!("DONE after {:?}", t.elapsed()), Event::Failed(w) => println!("FAILED: {w}"), Event::Status(_) => {} }
        }
        println!("REPLY: {text}");
        assert!(!text.is_empty());
    }

    #[test]
    fn errors_in_words() {
        assert!(http_error(Provider::OpenAi, true, 401, r#"{"error":{"message":"Incorrect API key sk-..abcd"}}"#).ends_with("rejected the API key."));
        assert!(http_error(Provider::Google, true, 429, r#"[{"error":{"message":"Quota"}}]"#).contains("Quota"));
        assert!(http_error(Provider::Anthropic, false, 0, "").starts_with("Couldn't reach"));
    }
}
