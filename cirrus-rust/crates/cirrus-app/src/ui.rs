//! The bridge between Rust and the `.uix` page.
//!
//! Two directions, exactly as documented in `docs/uix-guide.md`:
//!
//! * **Rust → UI** — `ui_page_set_*`. Facts are pushed as flat, display-ready
//!   values; lists are pushed as JSON arrays and rendered with `v-for`.
//! * **UI → Rust** — `ui_page_watch`. The template only writes to a reactive
//!   `command` variable; this module parses it into a [`Command`] and calls the
//!   matching method on the core. Every command carries a `seq` so identical
//!   payloads (play/pause twice) still fire — core-ui does not re-fire a
//!   watcher when the value is unchanged.

use core_ui::{Page, Window};
use serde_json::Value;

#[derive(Debug, Clone)]
pub enum Command {
    Navigate(String),
    OpenDetail { kind: String, id: u64 },
    OpenSelf,
    PlayFrom { source: String, index: usize },
    PlayId(u64),
    Toggle,
    Next,
    Prev,
    Seek(f64),
    Volume(f64),
    Search(String),
    SearchTab(String),
    ToggleLike,
    LoginQr,
    Logout,
    SetQuality(i32),
    SetRepeat(String),
    ToggleTheme,
    SetLocale(String),
    Refresh,
    ToggleDrawer(bool),
    PlayAll,
    Scrobble { id: u64, seconds: u64 },
}

impl Command {
    pub fn parse(raw: &str) -> Option<Command> {
        let v: Value = serde_json::from_str(raw).ok()?;
        let op = v.get("op")?.as_str()?;
        let id = || v.get("id").and_then(Value::as_u64).unwrap_or_default();
        let f = |key: &str| v.get(key).and_then(Value::as_f64).unwrap_or_default();
        let s = |key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default().to_string();

        Some(match op {
            "navigate" => Command::Navigate(s("page")),
            "openDetail" => Command::OpenDetail {
                kind: s("kind"),
                id: id(),
            },
            "playFrom" => Command::PlayFrom {
                source: s("source"),
                index: v.get("index").and_then(Value::as_u64).unwrap_or(0) as usize,
            },
            "playId" => Command::PlayId(id()),
            "toggle" => Command::Toggle,
            "next" => Command::Next,
            "prev" => Command::Prev,
            "seek" => Command::Seek(f("ratio")),
            "volume" => Command::Volume(f("value")),
            "search" => Command::Search(s("keyword")),
            "searchTab" => Command::SearchTab(s("tab")),
            "toggleLike" => Command::ToggleLike,
            "openSelf" => Command::OpenSelf,
            "loginQr" => Command::LoginQr,
            "logout" => Command::Logout,
            "setQuality" => Command::SetQuality(
                v.get("value").and_then(Value::as_i64).unwrap_or(1) as i32,
            ),
            "setRepeat" => Command::SetRepeat(s("value")),
            "toggleTheme" => Command::ToggleTheme,
            "setLocale" => Command::SetLocale(s("value")),
            "refresh" => Command::Refresh,
            "drawer" => Command::ToggleDrawer(v.get("open").and_then(Value::as_bool).unwrap_or(false)),
            "playAll" => Command::PlayAll,
            "scrobble" => Command::Scrobble {
                id: id(),
                seconds: v.get("seconds").and_then(Value::as_u64).unwrap_or_default(),
            },
            _ => return None,
        })
    }
}

/// Media keys only — binding plain keys would steal keystrokes from the search
/// box, which the C API does not expose focus information for.
pub fn media_key(vk: i32) -> Option<Command> {
    match vk {
        0xB3 => Some(Command::Toggle),      // VK_MEDIA_PLAY_PAUSE
        0xB0 => Some(Command::Next),        // VK_MEDIA_NEXT_TRACK
        0xB1 => Some(Command::Prev),        // VK_MEDIA_PREV_TRACK
        0xB2 => Some(Command::ToggleDrawer(true)), // VK_MEDIA_STOP → show lyrics
        _ => None,
    }
}

/// Copyable handle bundle. Cheap to capture in closures.
#[derive(Debug, Clone, Copy)]
pub struct Ui {
    pub page: Page,
    pub window: Window,
}

impl Ui {
    pub fn new(page: Page, window: Window) -> Self {
        Self { page, window }
    }

    pub fn text(&self, key: &str, value: &str) {
        self.page.set_text(key, value);
    }

    pub fn boolean(&self, key: &str, value: bool) {
        self.page.set_bool(key, value);
    }

    pub fn integer(&self, key: &str, value: i32) {
        self.page.set_int(key, value);
    }

    pub fn float(&self, key: &str, value: f64) {
        self.page.set_float(key, value);
    }

    pub fn json(&self, key: &str, value: &Value) {
        self.page.set_json(key, value);
    }

    pub fn toast(&self, message: &str) {
        self.window.toast(message, 2400);
    }

    /// Marshals `f` onto the UI thread. Blocks until it ran, so callers must not
    /// hold a lock that `f` also takes.
    pub fn invoke<F>(&self, f: F)
    where
        F: FnOnce() + Send + 'static,
    {
        self.window.invoke(f);
    }
}
