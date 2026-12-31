//! Tasks: tasks with subtasks for WinRust. An icon in the bar opens a card; a desktop widget is optional.
#![windows_subsystem = "windows"]
mod icon;
mod store;
mod texts;
mod win;

use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use store::Store;
use texts::Texts;
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{ResizeDirection, Window, WindowBuilder};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

const PAGE: &str = include_str!("../ui/index.html");
const CARD: (f64, f64) = (380.0, 620.0);
const WIDGET: (f64, f64) = (360.0, 520.0);
const GAP: f64 = 12.0;

#[derive(Debug)]
enum Msg {
    Page { widget: bool, body: String },
    Tray { more: bool },
    Signal(usize),
    Foreground,
}

struct View {
    // the page goes before its window
    page: WebView,
    window: Window,
}

impl View {
    fn hwnd(&self) -> isize {
        self.window.hwnd()
    }
    fn call(&self, function: &str, arg: &Value) {
        let _ = self.page.evaluate_script(&format!("window.{function}?.({})", for_script(arg)));
    }
}

/// JSON that is safe inside a script.
fn for_script(v: &Value) -> String {
    v.to_string().replace('<', "\\u003c").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

struct App {
    store: Store,
    colors: Colors,
    texts: Texts,
    web: WebContext,
    proxy: EventLoopProxy<Msg>,
    card: Option<View>,
    widget: Option<View>,
    tray: Option<TrayIcon>,
    toggled_at: Option<Instant>,
}

impl App {
    fn view(&mut self, target: &EventLoopWindowTarget<Msg>, widget: bool, size: PhysicalSize<u32>, pos: PhysicalPosition<i32>) -> Result<View, Box<dyn std::error::Error>> {
        let window = WindowBuilder::new()
            .with_title(self.texts.get(if widget { "widget" } else { "title" }))
            .with_decorations(false)
            .with_resizable(widget)
            .with_maximizable(false)
            .with_visible(false)
            .with_focused(!widget)
            .with_always_on_top(!widget)
            .with_skip_taskbar(true)
            .with_undecorated_shadow(true)
            .with_inner_size(size)
            .with_position(pos)
            .with_background_color(self.colors.bg())
            .build(target)?;
        if widget {
            window.set_min_inner_size(Some(LogicalSize::new(280.0, 220.0)));
        }
        win::dress(window.hwnd(), self.colors.border());
        let boot = json!({
            "view": if widget { "widget" } else { "card" },
            "data": self.store.data, "settings": self.settings(), "colors": self.colors.css(), "texts": self.texts.page(),
        });
        let proxy = self.proxy.clone();
        let page = WebViewBuilder::new_with_web_context(&mut self.web)
            .with_background_color(self.colors.bg())
            .with_initialization_script(format!("window.BOOT={};", for_script(&boot)))
            // the page is part of the program; nothing is ever fetched, and no other page can be opened
            .with_additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-background-networking --disable-component-update --disable-sync --host-resolver-rules=\"MAP * ~NOTFOUND\"")
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:text/html"))
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(Msg::Page { widget, body: req.into_body() });
            })
            .with_html(PAGE)
            .build(&window)?;
        Ok(View { page, window })
    }

    fn settings(&self) -> Value {
        json!({"widget": self.store.flag("widget"), "lock": self.store.flag("lock")})
    }

    fn make_card(&mut self, target: &EventLoopWindowTarget<Msg>) {
        match self.view(target, false, PhysicalSize::new(400, 600), PhysicalPosition::new(0, 0)) {
            Ok(v) => self.card = Some(v),
            Err(e) => self.fail("errWindow", &*e),
        }
    }

    fn show_card(&mut self, more: bool) {
        self.follow_language();
        let Some(v) = &self.card else { return };
        let scale = v.window.scale_factor();
        let (l, t, r, b) = win::work_area();
        let gap = (GAP * scale) as i32;
        let (w, h) = (((CARD.0 * scale) as i32).min(r - l - 2 * gap), ((CARD.1 * scale) as i32).min(b - t - 2 * gap));
        v.window.set_inner_size(PhysicalSize::new(w.max(200) as u32, h.max(200) as u32));
        // Windows counts an invisible resize frame around the window as part of it
        let frame = (v.window.outer_size().width as i32 - v.window.inner_size().width as i32).max(0) / 2;
        v.window.set_outer_position(PhysicalPosition::new(r - w - gap - frame, b - h - gap));
        v.window.set_visible(true);
        win::raise(v.hwnd());
        v.window.set_focus();
        let _ = v.page.focus();
        v.call("onShow", &json!(more));
    }

    fn hide_card(&mut self) {
        if let Some(v) = self.card.as_ref().filter(|v| v.window.is_visible()) {
            v.window.set_visible(false);
        }
    }

    fn toggle_card(&mut self, more: bool) {
        // a double click is one click: it must not open the card and close it again
        if self.toggled_at.is_some_and(|t| t.elapsed() < Duration::from_millis(350)) {
            return;
        }
        self.toggled_at = Some(Instant::now());
        if self.card.as_ref().is_some_and(|v| v.window.is_visible()) {
            self.hide_card();
        } else {
            self.show_card(more);
        }
    }

    fn set_widget(&mut self, target: &EventLoopWindowTarget<Msg>, on: bool) {
        self.store.set("widget", json!(on));
        if !on {
            self.widget = None;
        } else if self.widget.is_none() {
            let scale = target.primary_monitor().map_or(1.0, |m| m.scale_factor());
            let get = |k: &str| self.store.settings[k].as_i64().map(|v| v as i32);
            let (w, h) = match (get("w"), get("h")) {
                (Some(w), Some(h)) => (w.max(200), h.max(150)),
                _ => ((WIDGET.0 * scale) as i32, (WIDGET.1 * scale) as i32),
            };
            let (_, t, r, _) = win::work_area();
            let gap = (2.0 * GAP * scale) as i32;
            let (x, y) = match (get("x"), get("y")) {
                (Some(x), Some(y)) if win::on_screen(x, y, w) => (x, y),
                _ => (r - w - gap, t + gap),
            };
            match self.view(target, true, PhysicalSize::new(w as u32, h as u32), PhysicalPosition::new(x, y)) {
                Ok(v) => {
                    win::pin_to_desktop(v.hwnd());
                    self.widget = Some(v);
                }
                Err(e) => {
                    self.store.set("widget", json!(false));
                    self.fail("errWindow", &*e);
                }
            }
        }
        self.tell_settings();
    }

    fn tell_settings(&self) {
        let s = self.settings();
        for v in [&self.card, &self.widget].into_iter().flatten() {
            v.call("onSettings", &s);
        }
    }

    fn fail(&self, key: &str, e: &dyn std::error::Error) {
        fail(self.texts.get("title"), &format!("{}\n{e}", self.texts.get(key)));
    }

    /// Follows a language switched in WinRust while we run.
    fn follow_language(&mut self) {
        if texts::current_code() == self.texts.code {
            return;
        }
        self.texts = Texts::current();
        for (v, title) in [(&self.card, "title"), (&self.widget, "widget")] {
            if let Some(v) = v {
                v.window.set_title(self.texts.get(title));
                v.call("onTexts", &self.texts.page());
            }
        }
        self.tooltip();
    }

    fn tooltip(&self) {
        if let Some(t) = &self.tray {
            let n = self.store.open_count();
            let state = if n == 0 { self.texts.get("allDone").to_string() } else { self.texts.get("open").replace("{0}", &n.to_string()) };
            let _ = t.set_tooltip(Some(format!("{} · {state}", self.texts.get("title"))));
        }
    }

    /// A message from the page. Returns true to quit.
    fn page(&mut self, target: &EventLoopWindowTarget<Msg>, widget: bool, body: &str) -> bool {
        let Ok(mut m) = serde_json::from_str::<Value>(body) else { return false };
        let on = m["on"].as_bool().unwrap_or(false);
        let from = if widget { &self.widget } else { &self.card };
        match m["cmd"].as_str().unwrap_or_default() {
            "ready" => {
                if let Some(v) = from.as_ref().filter(|_| widget) {
                    win::sink(v.hwnd());
                }
            }
            "save" => {
                if self.store.set_data(m["data"].take()) {
                    if let Some(v) = if widget { &self.card } else { &self.widget } {
                        v.call("onData", &self.store.data);
                    }
                    self.tooltip();
                }
            }
            "drag" => {
                if let Some(v) = from {
                    let _ = v.window.drag_window();
                }
            }
            "resize" => {
                let dir = match m["edge"].as_str() {
                    Some("e") => ResizeDirection::East,
                    Some("s") => ResizeDirection::South,
                    _ => ResizeDirection::SouthEast,
                };
                if let Some(v) = from {
                    let _ = v.window.drag_resize_window(dir);
                }
            }
            "widget" => self.set_widget(target, on),
            "lock" => {
                self.store.set("lock", json!(on));
                self.tell_settings();
            }
            "hide" => self.hide_card(),
            "quit" => return true,
            _ => {}
        }
        false
    }

    fn remember_place(&mut self) {
        let Some(v) = self.widget.as_ref().filter(|v| v.window.is_visible() && !v.window.is_minimized()) else { return };
        let (Ok(p), s) = (v.window.outer_position(), v.window.inner_size()) else { return };
        for (k, n) in [("x", p.x), ("y", p.y), ("w", s.width as i32), ("h", s.height as i32)] {
            self.store.set(k, json!(n));
        }
    }
}

// ---------- WinRust's colours ----------

/// The colours the user gave WinRust (C:\ProgramData\WinRust\colors.txt), on top of its default dark look.
struct Colors(Vec<(&'static str, [u8; 3])>);

impl Colors {
    fn load() -> Self {
        let dir = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_default().join("WinRust");
        Self::parse(&std::fs::read_to_string(dir.join("colors.txt")).unwrap_or_default())
    }
    fn parse(text: &str) -> Self {
        let mut v = Vec::new();
        for (k, c) in text.split(['\n', ';']).filter_map(|l| l.split_once('=')) {
            let name = match k.trim() {
                "bg" => "bg",
                "line" => "line",
                "accent" => "acc",
                "text" => "ink",
                "dim" => "dim",
                _ => continue,
            };
            if let Ok(n) = u32::from_str_radix(c.trim(), 16) {
                if n <= 0xFF_FFFF {
                    v.push((name, [(n >> 16) as u8, (n >> 8) as u8, n as u8]));
                }
            }
        }
        Self(v)
    }
    fn get(&self, name: &str, default: [u8; 3]) -> [u8; 3] {
        self.0.iter().find(|c| c.0 == name).map_or(default, |c| c.1)
    }
    fn bg(&self) -> (u8, u8, u8, u8) {
        let [r, g, b] = self.get("bg", [0x16, 0x16, 0x18]);
        (r, g, b, 255)
    }
    /// COLORREF
    fn border(&self) -> u32 {
        let [r, g, b] = self.get("line", [0x3A, 0x3A, 0x3E]);
        u32::from_le_bytes([r, g, b, 0])
    }
    fn css(&self) -> Value {
        let hex = |c: [u8; 3]| json!(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
        let mut m: serde_json::Map<String, Value> = self.0.iter().map(|(k, c)| (k.to_string(), hex(*c))).collect();
        if self.0.iter().any(|c| c.0 == "bg" || c.0 == "ink") {
            // cards and tiles follow a changed background
            let (bg, ink) = (self.get("bg", [0x16, 0x16, 0x18]), self.get("ink", [0xF5, 0xF5, 0xF7]));
            let mix = |t: f32| hex(std::array::from_fn(|i| (bg[i] as f32 + (ink[i] as f32 - bg[i] as f32) * t).round() as u8));
            for (k, t) in [("card", 0.06), ("tile", 0.13), ("line", 0.11), ("edge", 0.16)] {
                m.entry(k).or_insert_with(|| mix(t));
            }
        }
        Value::Object(m)
    }
}

fn fail(title: &str, text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // SAFETY: two NUL-terminated strings
    unsafe { MessageBoxW(std::ptr::null_mut(), w(text).as_ptr(), w(title).as_ptr(), MB_ICONERROR) };
}

fn folder(var: &str, sub: &str) -> PathBuf {
    match std::env::var_os("TASKS_DIR") {
        Some(d) => PathBuf::from(d).join(sub),
        None => PathBuf::from(std::env::var_os(var).unwrap_or_default()).join("WinRust Tasks").join(sub),
    }
}

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    let texts = Texts::current();
    if arg == "--register" {
        // the installer: adds the mod with its commands in the user's language
        let file = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"WinRust\mods\tasks.txt");
        std::process::exit(std::fs::write(file, texts.mod_file()).is_err() as i32);
    }
    let asked = win::SIGNALS.iter().position(|s| arg == format!("--{s}"));
    if !win::first_instance() {
        if arg == "--start" {
            return; // WinRust starts it at logon: nothing to do when it is already there
        }
        // a plain second start opens the card, as a double click on the program would be expected to
        win::signal(win::SIGNALS[asked.unwrap_or(0)]);
        return;
    }
    if asked == Some(2) {
        return;
    }
    let store = match Store::open(folder("APPDATA", "")) {
        Ok(s) => s,
        Err(e) => return fail(texts.get("title"), &format!("{}\n{e}", texts.get("errFolder"))),
    };

    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let p = proxy.clone();
    win::listen(move |i| drop(p.send_event(Msg::Signal(i))));
    let p = proxy.clone();
    win::watch_foreground(move || drop(p.send_event(Msg::Foreground)));
    let p = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |e| {
        if let TrayIconEvent::Click { button, button_state: MouseButtonState::Up, .. } = e {
            if button != MouseButton::Middle {
                let _ = p.send_event(Msg::Tray { more: button == MouseButton::Right });
            }
        }
    }));

    let mut app = App {
        store,
        colors: Colors::load(),
        texts,
        web: WebContext::new(Some(folder("LOCALAPPDATA", "WebView"))),
        proxy,
        card: None,
        widget: None,
        tray: None,
        toggled_at: None,
    };

    event_loop.run(move |event, target, flow| {
        let mut quit = false;
        match event {
            Event::NewEvents(StartCause::Init) => {
                let image = tray_icon::Icon::from_rgba(icon::rgba(32), 32, 32).expect("32x32 RGBA");
                match TrayIconBuilder::new().with_icon(image).with_tooltip(app.texts.get("title")).build() {
                    Ok(t) => app.tray = Some(t),
                    Err(e) => app.fail("errWindow", &e),
                }
                app.tooltip();
                app.make_card(target);
                if app.store.flag("widget") || asked == Some(1) {
                    app.set_widget(target, true);
                }
                if asked == Some(0) {
                    app.show_card(false);
                }
            }
            Event::UserEvent(Msg::Page { widget, body }) => quit = app.page(target, widget, &body),
            Event::UserEvent(Msg::Tray { more }) => app.toggle_card(more),
            Event::UserEvent(Msg::Signal(0)) => app.show_card(false),
            Event::UserEvent(Msg::Signal(1)) => app.set_widget(target, app.widget.is_none()),
            Event::UserEvent(Msg::Signal(_)) => quit = true,
            Event::UserEvent(Msg::Foreground) => {
                app.follow_language();
                if let Some(v) = app.widget.as_ref().filter(|v| v.window.is_visible()) {
                    win::sink(v.hwnd());
                }
            }
            Event::WindowEvent { event: WindowEvent::Moved(_) | WindowEvent::Resized(_), window_id, .. } if app.widget.as_ref().is_some_and(|v| v.window.id() == window_id) => app.remember_place(),
            Event::WindowEvent { event: WindowEvent::CloseRequested, window_id, .. } => {
                if app.widget.as_ref().is_some_and(|v| v.window.id() == window_id) {
                    app.set_widget(target, false);
                } else {
                    app.hide_card();
                }
            }
            Event::LoopDestroyed => drop(app.store.flush()),
            _ => {}
        }
        *flow = app.store.tick().map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        if quit {
            if let Err(e) = app.store.flush() {
                app.fail("errSave", &e);
            }
            *flow = ControlFlow::Exit;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_winrust_colours() {
        let c = Colors::parse("bg=101010\naccent=FF8800;text=zz\nother=123456");
        assert_eq!(c.bg(), (16, 16, 16, 255));
        assert_eq!(c.css()["acc"], "#ff8800");
        assert!(c.css()["ink"].is_null() && c.css()["card"].is_string());
        assert_eq!(Colors::parse("").css(), json!({}));
    }

    #[test]
    fn task_text_cannot_end_the_script() {
        assert_eq!(for_script(&json!("</script>\u{2028}")), "\"\\u003c/script>\\u2028\"");
    }
}
