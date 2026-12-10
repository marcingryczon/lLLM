//! Computer control for the agent (version 1.4.0, off by default): tools that look at the screen
//! and drive other programs. Every call asks the user (`approval::decide`); "in this session"
//! covers one program only ([`grant_scope`]). Plan: docs/DEVELOPMENT.md, "Wersja 1.4.0".
//!
//! The agent first picks a window (`focus_window`) — the **controlled window** of this run. Clicks,
//! typing, keys and scrolling go only to it: it is brought to the front before every action, and a
//! point outside it is refused. Coordinates are pixels of the last screenshot of that window.
//! The system itself sits behind [`Desktop`] (Win32 in `desktop_win.rs`, a fake in tests).

use crate::client::{ToolFunctionSpec, ToolSpec};
use crate::sync::LockExt;
use crate::tools::ToolOutcome;
use base64::Engine;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

pub const LIST_TOOL: &str = "list_windows";
pub const FOCUS_TOOL: &str = "focus_window";
pub const SHOT_TOOL: &str = "screenshot";
pub const ELEMENTS_TOOL: &str = "ui_elements";
pub const CLICK_TOOL: &str = "click";
pub const TYPE_TOOL: &str = "type_text";
pub const KEYS_TOOL: &str = "press_keys";
pub const SCROLL_TOOL: &str = "scroll";
pub const TOOLS: [&str; 8] =
    [LIST_TOOL, FOCUS_TOOL, SHOT_TOOL, ELEMENTS_TOOL, CLICK_TOOL, TYPE_TOOL, KEYS_TOOL, SCROLL_TOOL];

/// Longer side of a screenshot sent to the model (pixels): readable text, a moderate token cost.
pub const SHOT_SIDE: u32 = 1280;
/// Most UI elements listed by `ui_elements`.
pub const MAX_ELEMENTS: usize = 150;
/// Longest text typed in one call.
pub const MAX_TYPE_CHARS: usize = 4000;
/// Most mouse-wheel notches in one `scroll`.
pub const MAX_SCROLL: i64 = 20;
/// The tool part of every desktop grant scope (`desktop@<program>`).
pub const SCOPE_TOOL: &str = "desktop";
/// Grant scope of `list_windows` (no program yet).
const WINDOWS_SCOPE: &str = "desktop@:windows";
/// Grant scope of a whole-screen screenshot (no window chosen).
const SCREEN_SCOPE: &str = "desktop@:screen";

/// Programs the agent never touches unless the user changes the list (password managers).
pub const DEFAULT_BLOCKED_APPS: &[&str] =
    &["keepass.exe", "keepassxc.exe", "1password.exe", "bitwarden.exe", "lastpass.exe", "dashlane.exe", "enpass.exe"];

pub fn is_desktop_tool(name: &str) -> bool {
    TOOLS.contains(&name)
}

/// The blocked list as stored: program file names, trimmed, lower case, without repeats.
pub fn normalize_apps(list: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for app in list.into_iter().map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()) {
        if !out.contains(&app) {
            out.push(app);
        }
    }
    out
}

/// A screen area in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && y >= self.top && x < self.left + self.width && y < self.top + self.height
    }
    pub fn center(&self) -> (i32, i32) {
        (self.left + self.width / 2, self.top + self.height / 2)
    }
    fn overlaps(&self, other: &Rect) -> bool {
        self.left < other.left + other.width
            && other.left < self.left + self.width
            && self.top < other.top + other.height
            && other.top < self.top + self.height
    }
}

/// A top-level window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: isize,
    pub title: String,
    /// Program file name, lower case (`notepad.exe`).
    pub app: String,
    pub rect: Rect,
}

/// A control read through UI Automation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    /// `button`, `edit`, … (see [`role_name`]).
    pub role: String,
    pub name: String,
    pub rect: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// The operating system: windows, pictures and input. Calls block (COM, `SendInput`).
pub trait Desktop: Send + Sync {
    /// Visible top-level windows with a title.
    fn windows(&self) -> Result<Vec<WindowInfo>, String>;
    /// Restores and brings the window to the front.
    fn focus(&self, id: isize) -> Result<(), String>;
    /// A picture of the window (even when covered), or of the primary screen for `None`,
    /// with the screen area it shows.
    fn capture(&self, window: Option<isize>) -> Result<(image::RgbaImage, Rect), String>;
    /// Controls of the window that are on screen.
    fn elements(&self, id: isize) -> Result<Vec<Element>, String>;
    fn click(&self, x: i32, y: i32, button: Button, double: bool) -> Result<(), String>;
    fn type_text(&self, text: &str) -> Result<(), String>;
    /// Virtual-key codes pressed together (in order), released in reverse.
    fn keys(&self, keys: &[u16]) -> Result<(), String>;
    /// Mouse-wheel notches at a point; positive = down.
    fn scroll(&self, x: i32, y: i32, notches: i32) -> Result<(), String>;
}

/// The last screenshot: what area it shows and its size in pixels (the model's coordinates).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    pub window: Option<isize>,
    pub area: Rect,
    pub width: u32,
    pub height: u32,
}

/// A point of the screenshot on screen, measured from the window's current position (it may have
/// moved since the shot). `None` = outside the picture.
pub fn to_screen(shot: &Shot, now: &Rect, x: f64, y: f64) -> Option<(i32, i32)> {
    if !(x >= 0.0 && y >= 0.0 && x < f64::from(shot.width) && y < f64::from(shot.height)) {
        return None;
    }
    let sx = now.left + (x * f64::from(shot.area.width) / f64::from(shot.width)) as i32;
    let sy = now.top + (y * f64::from(shot.area.height) / f64::from(shot.height)) as i32;
    Some((sx, sy))
}

/// A screen point in screenshot pixels (to tell the model where an element is).
pub fn to_picture(shot: &Shot, x: i32, y: i32) -> (i64, i64) {
    let px = i64::from(x - shot.area.left) * i64::from(shot.width) / i64::from(shot.area.width.max(1));
    let py = i64::from(y - shot.area.top) * i64::from(shot.height) / i64::from(shot.area.height.max(1));
    (px, py)
}

/// Picture size with the longer side at most `max` (never enlarged).
pub fn fit(width: u32, height: u32, max: u32) -> (u32, u32) {
    let longer = width.max(height);
    if longer <= max || longer == 0 {
        return (width, height);
    }
    let scale = f64::from(max) / f64::from(longer);
    (((f64::from(width) * scale).round() as u32).max(1), ((f64::from(height) * scale).round() as u32).max(1))
}

/// `ctrl+shift+s` → virtual-key codes. Names are case-insensitive; `+` or spaces separate them.
pub fn parse_keys(text: &str) -> Result<Vec<u16>, String> {
    let names: Vec<String> =
        text.split(['+', ' ']).map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()).collect();
    if names.is_empty() {
        return Err(tr!("desktop.no-keys"));
    }
    names.iter().map(|n| key_code(n).ok_or_else(|| tr!("desktop.unknown-key", key = n))).collect()
}

fn key_code(name: &str) -> Option<u16> {
    let code = match name {
        "ctrl" | "control" => 0x11,
        "shift" => 0x10,
        "alt" => 0x12,
        "win" | "windows" | "meta" | "super" | "cmd" => 0x5B,
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "space" => 0x20,
        "printscreen" => 0x2C,
        _ => {
            let chars: Vec<char> = name.chars().collect();
            return match chars.as_slice() {
                [c] if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase() as u16),
                ['f', rest @ ..] if !rest.is_empty() => {
                    let n: u16 = rest.iter().collect::<String>().parse().ok()?;
                    (1..=24).contains(&n).then_some(0x6F + n)
                }
                _ => None,
            };
        }
    };
    Some(code)
}

/// UI Automation control type id → role shown to the model; `None` = not worth listing.
#[cfg_attr(not(windows), allow(dead_code, reason = "called by the Win32 code; tested everywhere"))]
pub fn role_name(control_type: i32) -> Option<&'static str> {
    Some(match control_type {
        50000 => "button",
        50002 => "checkbox",
        50003 => "combobox",
        50004 => "edit",
        50005 => "link",
        50007 => "list item",
        50011 => "menu item",
        50013 => "radio button",
        50015 => "slider",
        50016 => "spinner",
        50019 => "tab",
        50020 => "text",
        50024 => "tree item",
        50029 => "data item",
        50030 => "document",
        50031 => "split button",
        50035 => "header item",
        _ => return None,
    })
}

/// The window the query names: same program file name, the same title, or a title containing it.
fn find_window(list: &[WindowInfo], query: &str) -> Result<WindowInfo, String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Err(tr!("desktop.no-window-query"));
    }
    let exact: Vec<&WindowInfo> = list.iter().filter(|w| w.title.to_lowercase() == q || w.app == q).collect();
    let found: Vec<&WindowInfo> =
        if exact.is_empty() { list.iter().filter(|w| w.title.to_lowercase().contains(&q)).collect() } else { exact };
    match found.as_slice() {
        [] => Err(tr!("desktop.window-not-found", query)),
        [one] => Ok((*one).clone()),
        many => {
            let names: Vec<String> = many.iter().map(|w| format!(r#""{}" ({})"#, w.title, w.app)).collect();
            Err(tr!("desktop.window-ambiguous", query, names = names.join(", ")))
        }
    }
}

/// Program file name of this app (it is always blocked: the agent must not click its own approvals).
fn own_app() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .unwrap_or_else(|| "lllm.exe".into())
}

/// Picture scaled so its longer side is at most `max` → JPEG `data:` URL (screenshots, image files).
pub fn picture_url(picture: &image::RgbaImage, max: u32) -> Result<String, String> {
    let (width, height) = fit(picture.width(), picture.height(), max);
    if (width, height) == picture.dimensions() {
        return encode(picture);
    }
    encode(&image::imageops::resize(picture, width, height, image::imageops::FilterType::Triangle))
}

/// Picture → JPEG `data:` URL.
fn encode(picture: &image::RgbaImage) -> Result<String, String> {
    let rgb = image::DynamicImage::ImageRgba8(picture.clone()).to_rgb8();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 80)
        .encode_image(&rgb)
        .map_err(|e| tr!("desktop.shot-failed", e))?;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[derive(Default)]
struct State {
    /// The controlled window (`focus_window`).
    target: Option<WindowInfo>,
    shot: Option<Shot>,
    /// Last `ui_elements` list (numbered from 1).
    elements: Vec<Element>,
}

/// The desktop tools of one agent run (the controlled window lives as long as the run).
#[derive(Clone)]
pub struct DesktopTools {
    desktop: Arc<dyn Desktop>,
    state: Arc<Mutex<State>>,
    blocked: Vec<String>,
}

impl DesktopTools {
    pub fn new(desktop: Arc<dyn Desktop>, blocked: &[String]) -> Self {
        let mut blocked = normalize_apps(blocked.to_vec());
        blocked.push(own_app());
        Self { desktop, state: Arc::default(), blocked }
    }

    /// This computer's desktop.
    pub fn system(blocked: &[String]) -> Self {
        Self::new(crate::desktop_win::system(), blocked)
    }

    fn is_blocked(&self, app: &str) -> bool {
        self.blocked.iter().any(|b| b == &app.to_lowercase())
    }

    /// The arguments with the program they concern (`_app`, `_title`), for the approval card and
    /// the grant scope. Only the approval gate uses them; `run` ignores them.
    pub fn annotate(&self, name: &str, args: &Value) -> Value {
        let mut args = if args.is_object() { args.clone() } else { json!({}) };
        let window = if name == FOCUS_TOOL {
            self.desktop.windows().ok().and_then(|list| find_window(&list, args["window"].as_str()?).ok())
        } else {
            self.state.lock_ok().target.clone()
        };
        if let Some(w) = window {
            args["_app"] = json!(w.app);
            args["_title"] = json!(w.title);
        }
        args
    }

    /// Runs one desktop tool (blocking: call it from `spawn_blocking`).
    pub fn run(&self, name: &str, args: &Value) -> ToolOutcome {
        let result = match name {
            LIST_TOOL => self.list(),
            FOCUS_TOOL => self.focus(args),
            SHOT_TOOL => return self.screenshot().unwrap_or_else(ToolOutcome::err),
            ELEMENTS_TOOL => self.elements(),
            CLICK_TOOL => self.click(args),
            TYPE_TOOL => self.type_text(args),
            KEYS_TOOL => self.keys(args),
            SCROLL_TOOL => self.scroll(args),
            _ => Err(tr!("desktop.unknown-tool", name)),
        };
        match result {
            Ok(message) => ToolOutcome::ok(message),
            Err(message) => ToolOutcome::err(message),
        }
    }

    fn list(&self) -> Result<String, String> {
        let windows: Vec<String> = self
            .desktop
            .windows()?
            .into_iter()
            .filter(|w| !self.is_blocked(&w.app))
            .map(|w| format!(r#"- "{}" ({})"#, w.title, w.app))
            .collect();
        if windows.is_empty() {
            return Ok(tr!("desktop.no-windows"));
        }
        Ok(format!("{}\n{}", tr!("desktop.windows"), windows.join("\n")))
    }

    fn focus(&self, args: &Value) -> Result<String, String> {
        let window = find_window(&self.desktop.windows()?, args["window"].as_str().unwrap_or_default())?;
        if self.is_blocked(&window.app) {
            return Err(tr!("desktop.blocked", app = window.app));
        }
        self.desktop.focus(window.id)?;
        let message = tr!("desktop.focused", title = window.title, app = window.app);
        *self.state.lock_ok() = State { target: Some(window), ..State::default() };
        Ok(message)
    }

    /// The controlled window as it is now (moved, resized), refusing a closed or blocked one.
    fn current(&self) -> Result<WindowInfo, String> {
        let Some(target) = self.state.lock_ok().target.clone() else {
            return Err(tr!("desktop.no-window"));
        };
        let now = self.desktop.windows()?.into_iter().find(|w| w.id == target.id);
        let now = now.ok_or_else(|| tr!("desktop.window-gone", title = target.title))?;
        if self.is_blocked(&now.app) {
            return Err(tr!("desktop.blocked", app = now.app));
        }
        self.state.lock_ok().target = Some(now.clone());
        Ok(now)
    }

    fn screenshot(&self) -> Result<ToolOutcome, String> {
        let has_target = self.state.lock_ok().target.is_some();
        let window = if has_target { Some(self.current()?) } else { None };
        let (picture, area) = self.desktop.capture(window.as_ref().map(|w| w.id))?;
        let (width, height) = fit(picture.width(), picture.height(), SHOT_SIDE);
        let url = picture_url(&picture, SHOT_SIDE)?;
        self.state.lock_ok().shot = Some(Shot { window: window.as_ref().map(|w| w.id), area, width, height });
        let message = match &window {
            Some(w) => tr!("desktop.shot-window", title = w.title, app = w.app, width, height),
            None => tr!("desktop.shot-screen", width, height),
        };
        Ok(ToolOutcome::ok(message).with_image(url))
    }

    fn elements(&self) -> Result<String, String> {
        let window = self.current()?;
        let elements: Vec<Element> = self
            .desktop
            .elements(window.id)?
            .into_iter()
            .filter(|e| e.rect.width > 0 && e.rect.height > 0 && e.rect.overlaps(&window.rect))
            .take(MAX_ELEMENTS)
            .collect();
        let shot = self.state.lock_ok().shot.filter(|s| s.window == Some(window.id));
        let lines: Vec<String> = elements
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let mut line = format!(r#"[{}] {} "{}""#, i + 1, e.role, e.name);
                if let Some(shot) = &shot {
                    let (cx, cy) = e.rect.center();
                    let (x, y) = to_picture(shot, cx, cy);
                    line.push_str(&format!(" (x {x}, y {y})"));
                }
                line
            })
            .collect();
        let empty = elements.is_empty();
        self.state.lock_ok().elements = elements;
        if empty {
            return Ok(tr!("desktop.no-elements", app = window.app));
        }
        Ok(format!("{}\n{}", tr!("desktop.elements", app = window.app), lines.join("\n")))
    }

    /// Screen point of a call: `element` (number from `ui_elements`) or `x`, `y` of the screenshot.
    fn point(&self, window: &WindowInfo, args: &Value) -> Result<(i32, i32), String> {
        let state = self.state.lock_ok();
        if let Some(n) = args["element"].as_u64() {
            let element = state.elements.get((n as usize).wrapping_sub(1));
            return element.map(|e| e.rect.center()).ok_or_else(|| tr!("desktop.no-element", n));
        }
        let (Some(x), Some(y)) = (args["x"].as_f64(), args["y"].as_f64()) else {
            return Err(tr!("desktop.no-point"));
        };
        let shot = state.shot.filter(|s| s.window == Some(window.id)).ok_or_else(|| tr!("desktop.need-shot"))?;
        to_screen(&shot, &window.rect, x, y)
            .ok_or_else(|| tr!("desktop.outside-shot", x, y, width = shot.width, height = shot.height))
    }

    fn click(&self, args: &Value) -> Result<String, String> {
        let window = self.current()?;
        let (x, y) = self.point(&window, args)?;
        if !window.rect.contains(x, y) {
            return Err(tr!("desktop.outside-window", app = window.app));
        }
        let button = match args["button"].as_str() {
            Some("right") => Button::Right,
            Some("middle") => Button::Middle,
            _ => Button::Left,
        };
        self.desktop.focus(window.id)?;
        self.desktop.click(x, y, button, args["double"].as_bool().unwrap_or(false))?;
        Ok(tr!("desktop.clicked", app = window.app))
    }

    fn type_text(&self, args: &Value) -> Result<String, String> {
        let text = args["text"].as_str().unwrap_or_default();
        if text.is_empty() {
            return Err(tr!("desktop.no-text"));
        }
        let count = text.chars().count();
        if count > MAX_TYPE_CHARS {
            return Err(tr!("desktop.text-too-long", max = MAX_TYPE_CHARS));
        }
        let window = self.current()?;
        self.desktop.focus(window.id)?;
        self.desktop.type_text(text)?;
        Ok(tr!("desktop.typed", count, app = window.app))
    }

    fn keys(&self, args: &Value) -> Result<String, String> {
        let names = args["keys"].as_str().unwrap_or_default();
        let keys = parse_keys(names)?;
        let window = self.current()?;
        self.desktop.focus(window.id)?;
        self.desktop.keys(&keys)?;
        Ok(tr!("desktop.pressed", keys = names.trim(), app = window.app))
    }

    fn scroll(&self, args: &Value) -> Result<String, String> {
        let window = self.current()?;
        let (x, y) = if args.get("x").is_some() || args.get("element").is_some() {
            self.point(&window, args)?
        } else {
            window.rect.center()
        };
        let amount = args["amount"].as_i64().unwrap_or(3).clamp(1, MAX_SCROLL) as i32;
        let notches = if args["direction"].as_str() == Some("up") { -amount } else { amount };
        self.desktop.focus(window.id)?;
        self.desktop.scroll(x, y, notches)?;
        Ok(tr!("desktop.scrolled", app = window.app))
    }
}

/// Why the user is asked (the approval card): the action and the program it concerns
/// (`_app`/`_title` from [`DesktopTools::annotate`]).
pub fn approval_reason(name: &str, args: &Value) -> String {
    let app = args["_app"].as_str().map(str::to_string).unwrap_or_else(|| tr!("desktop.no-app"));
    let short = |s: &str| {
        let cut: String = s.chars().take(200).collect();
        if cut.len() < s.len() {
            format!("{cut}…")
        } else {
            cut
        }
    };
    match name {
        LIST_TOOL => tr!("desktop.ask-list"),
        FOCUS_TOOL => match args["_title"].as_str() {
            Some(title) => tr!("desktop.ask-focus", title, app),
            None => tr!("desktop.ask-focus-query", query = args["window"].as_str().unwrap_or("?")),
        },
        SHOT_TOOL if args["_app"].is_string() => tr!("desktop.ask-shot", app),
        SHOT_TOOL => tr!("desktop.ask-shot-screen"),
        ELEMENTS_TOOL => tr!("desktop.ask-elements", app),
        CLICK_TOOL => {
            let place = match (args["element"].as_u64(), args["x"].as_f64(), args["y"].as_f64()) {
                (Some(n), ..) => tr!("desktop.place-element", n),
                (None, Some(x), Some(y)) => tr!("desktop.place-point", x, y),
                _ => "?".into(),
            };
            let key = match (args["button"].as_str(), args["double"].as_bool()) {
                (Some("right"), _) => "desktop.ask-right-click",
                (_, Some(true)) => "desktop.ask-double-click",
                _ => "desktop.ask-click",
            };
            tr!(key, app, place)
        }
        TYPE_TOOL => tr!("desktop.ask-type", app, text = short(args["text"].as_str().unwrap_or_default())),
        KEYS_TOOL => tr!("desktop.ask-keys", app, keys = args["keys"].as_str().unwrap_or("?")),
        SCROLL_TOOL => tr!("desktop.ask-scroll", app),
        _ => tr!("approval.always-asks", name),
    }
}

/// "Always in this session" for a desktop tool covers every desktop action in one program —
/// never the whole computer.
pub fn grant_scope(name: &str, args: &Value) -> String {
    if name == LIST_TOOL {
        return WINDOWS_SCOPE.into();
    }
    match args["_app"].as_str() {
        Some(app) => format!("{SCOPE_TOOL}@{app}"),
        None => SCREEN_SCOPE.into(),
    }
}

fn spec(name: &str, description: String, parameters: Value) -> ToolSpec {
    ToolSpec {
        r#type: "function".into(),
        function: ToolFunctionSpec { name: name.into(), description: Some(description), parameters },
    }
}

pub fn tool_specs() -> Vec<ToolSpec> {
    let x = json!({ "type": "number", "description": tr!("desktop.arg-x") });
    let y = json!({ "type": "number", "description": tr!("desktop.arg-y") });
    let element = json!({ "type": "integer", "description": tr!("desktop.arg-element") });
    vec![
        spec(LIST_TOOL, tr!("desktop.list-description"), json!({ "type": "object", "properties": {} })),
        spec(
            FOCUS_TOOL,
            tr!("desktop.focus-description"),
            json!({
                "type": "object",
                "properties": { "window": { "type": "string", "description": tr!("desktop.arg-window") } },
                "required": ["window"]
            }),
        ),
        spec(SHOT_TOOL, tr!("desktop.shot-description"), json!({ "type": "object", "properties": {} })),
        spec(ELEMENTS_TOOL, tr!("desktop.elements-description"), json!({ "type": "object", "properties": {} })),
        spec(
            CLICK_TOOL,
            tr!("desktop.click-description"),
            json!({
                "type": "object",
                "properties": {
                    "x": x, "y": y, "element": element,
                    "button": { "type": "string", "enum": ["left", "right", "middle"] },
                    "double": { "type": "boolean", "description": tr!("desktop.arg-double") }
                }
            }),
        ),
        spec(
            TYPE_TOOL,
            tr!("desktop.type-description"),
            json!({
                "type": "object",
                "properties": { "text": { "type": "string", "description": tr!("desktop.arg-text") } },
                "required": ["text"]
            }),
        ),
        spec(
            KEYS_TOOL,
            tr!("desktop.keys-description"),
            json!({
                "type": "object",
                "properties": { "keys": { "type": "string", "description": tr!("desktop.arg-keys") } },
                "required": ["keys"]
            }),
        ),
        spec(
            SCROLL_TOOL,
            tr!("desktop.scroll-description"),
            json!({
                "type": "object",
                "properties": {
                    "direction": { "type": "string", "enum": ["up", "down"] },
                    "amount": { "type": "integer", "description": tr!("desktop.arg-amount") },
                    "x": x, "y": y, "element": element
                }
            }),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A desktop with fixed windows that records what the agent did.
    #[derive(Default)]
    struct FakeDesktop {
        windows: Mutex<Vec<WindowInfo>>,
        elements: Vec<Element>,
        done: Mutex<Vec<String>>,
    }

    impl Desktop for FakeDesktop {
        fn windows(&self) -> Result<Vec<WindowInfo>, String> {
            Ok(self.windows.lock_ok().clone())
        }
        fn focus(&self, id: isize) -> Result<(), String> {
            self.done.lock_ok().push(format!("focus {id}"));
            Ok(())
        }
        fn capture(&self, window: Option<isize>) -> Result<(image::RgbaImage, Rect), String> {
            let area = match window {
                Some(id) => self.windows.lock_ok().iter().find(|w| w.id == id).unwrap().rect,
                None => Rect { left: 0, top: 0, width: 3840, height: 2160 },
            };
            Ok((image::RgbaImage::new(area.width as u32, area.height as u32), area))
        }
        fn elements(&self, _id: isize) -> Result<Vec<Element>, String> {
            Ok(self.elements.clone())
        }
        fn click(&self, x: i32, y: i32, button: Button, double: bool) -> Result<(), String> {
            self.done.lock_ok().push(format!("click {x},{y} {button:?} {double}"));
            Ok(())
        }
        fn type_text(&self, text: &str) -> Result<(), String> {
            self.done.lock_ok().push(format!("type {text}"));
            Ok(())
        }
        fn keys(&self, keys: &[u16]) -> Result<(), String> {
            self.done.lock_ok().push(format!("keys {keys:?}"));
            Ok(())
        }
        fn scroll(&self, x: i32, y: i32, notches: i32) -> Result<(), String> {
            self.done.lock_ok().push(format!("scroll {x},{y} {notches}"));
            Ok(())
        }
    }

    fn window(id: isize, title: &str, app: &str, rect: Rect) -> WindowInfo {
        WindowInfo { id, title: title.into(), app: app.into(), rect }
    }

    /// Notepad 2560×1600 at (100, 50) — its screenshot is scaled down to 1280×800.
    fn desk() -> (Arc<FakeDesktop>, DesktopTools) {
        let fake = Arc::new(FakeDesktop {
            windows: Mutex::new(vec![
                window(
                    1,
                    "Bez tytułu — Notatnik",
                    "notepad.exe",
                    Rect { left: 100, top: 50, width: 2560, height: 1600 },
                ),
                window(2, "Sejf — KeePass", "keepass.exe", Rect { left: 0, top: 0, width: 800, height: 600 }),
                window(3, "Raport.docx — Word", "winword.exe", Rect { left: 0, top: 0, width: 800, height: 600 }),
                window(4, "Raport.xlsx — Excel", "excel.exe", Rect { left: 0, top: 0, width: 800, height: 600 }),
            ]),
            elements: vec![
                Element {
                    role: "button".into(),
                    name: "Zapisz".into(),
                    rect: Rect { left: 300, top: 250, width: 40, height: 20 },
                },
                Element {
                    role: "edit".into(),
                    name: "Treść".into(),
                    rect: Rect { left: 0, top: 0, width: 0, height: 0 },
                },
            ],
            ..Default::default()
        });
        let tools = DesktopTools::new(fake.clone(), &["KeePass.exe".to_string()]);
        (fake, tools)
    }

    #[test]
    fn the_list_hides_blocked_programs() {
        let (_, tools) = desk();
        let out = tools.run(LIST_TOOL, &json!({}));
        assert!(out.ok && out.message.contains("Notatnik") && out.message.contains("winword.exe"));
        assert!(!out.message.contains("KeePass"), "{}", out.message);
    }

    #[test]
    fn a_window_is_found_by_program_or_title_and_blocked_ones_are_refused() {
        let (fake, tools) = desk();
        let out = tools.run(FOCUS_TOOL, &json!({"window": "notatnik"}));
        assert!(out.ok, "{}", out.message);
        assert_eq!(fake.done.lock_ok().as_slice(), ["focus 1"]);
        assert!(!tools.run(FOCUS_TOOL, &json!({"window": "keepass.exe"})).ok);
        let many = tools.run(FOCUS_TOOL, &json!({"window": "raport"}));
        assert!(!many.ok && many.message.contains("Word") && many.message.contains("Excel"), "{}", many.message);
        assert!(!tools.run(FOCUS_TOOL, &json!({"window": "paint"})).ok);
        assert!(tools.run(FOCUS_TOOL, &json!({"window": "EXCEL.EXE"})).ok);
    }

    #[test]
    fn actions_need_a_chosen_window() {
        let (fake, tools) = desk();
        for (tool, args) in [
            (CLICK_TOOL, json!({"x": 1, "y": 1})),
            (TYPE_TOOL, json!({"text": "a"})),
            (KEYS_TOOL, json!({"keys": "enter"})),
            (SCROLL_TOOL, json!({})),
            (ELEMENTS_TOOL, json!({})),
        ] {
            let out = tools.run(tool, &args);
            assert!(!out.ok, "{tool}");
        }
        assert!(fake.done.lock_ok().is_empty());
    }

    #[test]
    fn a_screenshot_is_scaled_and_clicks_map_back_to_the_screen() {
        let (fake, tools) = desk();
        assert!(!tools.run(CLICK_TOOL, &json!({"x": 10, "y": 10})).ok, "focus first");
        tools.run(FOCUS_TOOL, &json!({"window": "notepad.exe"}));
        assert!(!tools.run(CLICK_TOOL, &json!({"x": 10, "y": 10})).ok, "a screenshot first");
        let shot = tools.run(SHOT_TOOL, &json!({}));
        assert!(shot.ok && shot.message.contains("1280") && shot.message.contains("800"), "{}", shot.message);
        assert!(shot.image.as_deref().unwrap().starts_with("data:image/jpeg;base64,"));

        let out = tools.run(CLICK_TOOL, &json!({"x": 100, "y": 40, "double": true}));
        assert!(out.ok, "{}", out.message);
        assert_eq!(fake.done.lock_ok().last().unwrap(), "click 300,130 Left true", "100*2+100, 40*2+50");
        assert!(!tools.run(CLICK_TOOL, &json!({"x": 1280, "y": 10})).ok, "outside the picture");

        // The window moved: the same picture point follows it.
        fake.windows.lock_ok()[0].rect.left = 600;
        tools.run(CLICK_TOOL, &json!({"x": 100, "y": 40, "button": "right"}));
        assert_eq!(fake.done.lock_ok().last().unwrap(), "click 800,130 Right false");
        assert!(fake.done.lock_ok().iter().filter(|d| *d == "focus 1").count() >= 3, "front before every action");
    }

    #[test]
    fn without_a_window_the_whole_screen_is_shot() {
        let (_, tools) = desk();
        let out = tools.run(SHOT_TOOL, &json!({}));
        assert!(out.ok && out.message.contains("1280") && out.message.contains("720"), "{}", out.message);
    }

    #[test]
    fn elements_are_numbered_with_their_place_on_the_screenshot_and_can_be_clicked() {
        let (fake, tools) = desk();
        tools.run(FOCUS_TOOL, &json!({"window": "notepad.exe"}));
        tools.run(SHOT_TOOL, &json!({}));
        let out = tools.run(ELEMENTS_TOOL, &json!({}));
        assert!(out.ok, "{}", out.message);
        assert!(out.message.contains(r#"[1] button "Zapisz" (x 110, y 105)"#), "{}", out.message);
        assert!(!out.message.contains("Treść"), "elements without a size are left out");
        tools.run(CLICK_TOOL, &json!({"element": 1}));
        assert_eq!(fake.done.lock_ok().last().unwrap(), "click 320,260 Left false");
        assert!(!tools.run(CLICK_TOOL, &json!({"element": 7})).ok);
        assert!(!tools.run(CLICK_TOOL, &json!({"element": 0})).ok);
    }

    #[test]
    fn typing_keys_and_scrolling_go_to_the_chosen_window() {
        let (fake, tools) = desk();
        tools.run(FOCUS_TOOL, &json!({"window": "notepad.exe"}));
        assert!(tools.run(TYPE_TOOL, &json!({"text": "Zażółć gęślą jaźń"})).ok);
        assert!(!tools.run(TYPE_TOOL, &json!({"text": ""})).ok);
        assert!(!tools.run(TYPE_TOOL, &json!({"text": "a".repeat(MAX_TYPE_CHARS + 1)})).ok);
        assert!(tools.run(KEYS_TOOL, &json!({"keys": "Ctrl+S"})).ok);
        assert!(!tools.run(KEYS_TOOL, &json!({"keys": "ctrl+ą"})).ok);
        assert!(tools.run(SCROLL_TOOL, &json!({"direction": "up", "amount": 99})).ok);
        let done = fake.done.lock_ok();
        assert!(done.contains(&"type Zażółć gęślą jaźń".to_string()));
        assert!(done.contains(&"keys [17, 83]".to_string()));
        assert_eq!(done.last().unwrap(), &format!("scroll 1380,850 {}", -MAX_SCROLL));
    }

    #[test]
    fn a_window_that_closed_or_became_blocked_is_refused() {
        let (fake, tools) = desk();
        tools.run(FOCUS_TOOL, &json!({"window": "notepad.exe"}));
        fake.windows.lock_ok()[0].app = "keepass.exe".into();
        assert!(!tools.run(TYPE_TOOL, &json!({"text": "x"})).ok);
        fake.windows.lock_ok().remove(0);
        let out = tools.run(TYPE_TOOL, &json!({"text": "x"}));
        assert!(!out.ok && out.message.contains("Notatnik"), "{}", out.message);
        assert!(!fake.done.lock_ok().iter().any(|d| d.starts_with("type")));
    }

    #[test]
    fn this_app_is_always_blocked() {
        let own = own_app();
        let fake = Arc::new(FakeDesktop {
            windows: Mutex::new(vec![window(9, "lLLM", &own, Rect { left: 0, top: 0, width: 10, height: 10 })]),
            ..Default::default()
        });
        let tools = DesktopTools::new(fake, &[]);
        assert!(!tools.run(FOCUS_TOOL, &json!({"window": "lLLM"})).ok);
    }

    #[test]
    fn approvals_name_the_program_and_grants_cover_one_program() {
        let (_, tools) = desk();
        let focus = tools.annotate(FOCUS_TOOL, &json!({"window": "notatnik"}));
        assert_eq!(focus["_app"], "notepad.exe");
        assert!(approval_reason(FOCUS_TOOL, &focus).contains("notepad.exe"));
        assert_eq!(grant_scope(FOCUS_TOOL, &focus), "desktop@notepad.exe");
        tools.run(FOCUS_TOOL, &json!({"window": "notatnik"}));

        let click = tools.annotate(CLICK_TOOL, &json!({"x": 5, "y": 6}));
        let reason = approval_reason(CLICK_TOOL, &click);
        assert!(reason.contains("notepad.exe") && reason.contains("(5, 6)"), "{reason}");
        assert_eq!(grant_scope(TYPE_TOOL, &tools.annotate(TYPE_TOOL, &json!({"text": "x"}))), "desktop@notepad.exe");
        assert!(approval_reason(TYPE_TOOL, &tools.annotate(TYPE_TOOL, &json!({"text": "tajne"}))).contains("tajne"));

        let fresh = desk().1;
        assert_eq!(grant_scope(SHOT_TOOL, &fresh.annotate(SHOT_TOOL, &json!({}))), "desktop@:screen");
        assert_eq!(grant_scope(LIST_TOOL, &json!({})), "desktop@:windows");
    }

    #[test]
    fn keys_pictures_and_roles() {
        assert_eq!(parse_keys("ctrl+shift+s").unwrap(), vec![0x11, 0x10, 0x53]);
        assert_eq!(parse_keys("Alt F4").unwrap(), vec![0x12, 0x73]);
        assert_eq!(parse_keys("enter").unwrap(), vec![0x0D]);
        assert_eq!(parse_keys("f12").unwrap(), vec![0x7B]);
        assert!(parse_keys("f25").is_err() && parse_keys("").is_err() && parse_keys("ctrl+klucz").is_err());
        assert_eq!(fit(2560, 1600, 1280), (1280, 800));
        assert_eq!(fit(800, 600, 1280), (800, 600));
        assert_eq!(role_name(50000), Some("button"));
        assert_eq!(role_name(50033), None, "panes are not listed");
        assert_eq!(normalize_apps(vec![" A.exe".into(), "a.EXE".into(), " ".into()]), vec!["a.exe".to_string()]);
        for spec in tool_specs() {
            assert_eq!(spec.function.parameters["type"], "object", "{}", spec.function.name);
        }
        assert_eq!(tool_specs().len(), TOOLS.len());
    }
}
