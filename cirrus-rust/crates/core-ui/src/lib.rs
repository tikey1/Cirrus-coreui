//! Thin, safe-ish Rust wrapper over [`core_ui_sys`].
//!
//! Design notes
//! ------------
//! * Handles are `u64` and therefore `Copy`; that keeps closures that push
//!   state into the UI cheap to write. Nothing implements `Drop`, so a page or
//!   window is destroyed only through the explicit `destroy` methods.
//! * All calls must happen on the UI thread. [`UiThread::invoke`] is the only
//!   supported way to touch the UI from a worker thread.

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;

pub use core_ui_sys as sys;

// ---------------------------------------------------------------------------
// String helpers
// ---------------------------------------------------------------------------

/// UTF-8 → NUL-terminated UTF-16 (what core-ui uses for `const wchar_t*`).
pub fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

fn cstr(s: &str) -> CString {
    // Interior NULs would truncate; replace them so the contract stays "sent".
    CString::new(s.replace('\0', " ")).unwrap_or_else(|_| CString::new("").unwrap())
}

fn take_string(ptr: *mut c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    unsafe { sys::ui_page_free(ptr as *mut c_void) };
    Some(s)
}

// ---------------------------------------------------------------------------
// Process level
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
}

impl Theme {
    fn raw(self) -> i32 {
        match self {
            Theme::Dark => sys::UI_THEME_DARK,
            Theme::Light => sys::UI_THEME_LIGHT,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Theme::Dark => "dark",
            Theme::Light => "light",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Theme::Dark => Theme::Light,
            Theme::Light => Theme::Dark,
        }
    }
}

pub fn init(theme: Theme) -> i32 {
    unsafe { sys::ui_init_with_theme(theme.raw()) }
}

pub fn set_theme(theme: Theme) {
    unsafe { sys::ui_theme_set_mode(theme.raw()) }
}

/// Segoe UI for latin, Microsoft YaHei UI for CJK — the same pairing WinUI uses
/// on a Chinese Windows install.
pub fn set_fonts(latin: &str, cjk: &str) {
    let latin = wide(latin);
    let cjk = wide(cjk);
    unsafe { sys::ui_theme_set_cjk_font(latin.as_ptr(), cjk.as_ptr()) };
}

pub fn set_default_font(family: &str) {
    let f = wide(family);
    unsafe { sys::ui_theme_set_default_font(f.as_ptr()) };
}

pub fn set_accent_hex(color: &str) -> bool {
    let c = cstr(color);
    unsafe { sys::ui_theme_set_accent_hex(c.as_ptr()) == 0 }
}

pub fn run() -> i32 {
    unsafe { sys::ui_run() }
}

pub fn quit(code: i32) {
    unsafe { sys::ui_quit(code) }
}

pub fn shutdown() {
    unsafe { sys::ui_shutdown() }
}

pub fn version() -> String {
    unsafe {
        let p = sys::ui_core_version_string();
        if p.is_null() {
            "unknown".into()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

// ---------------------------------------------------------------------------
// Page
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct Page(pub sys::UiPage);

impl Page {
    pub fn load_file(path: impl AsRef<Path>) -> Option<Page> {
        let p = wide(&path.as_ref().to_string_lossy());
        let h = unsafe { sys::ui_page_load_file(p.as_ptr()) };
        (h != sys::UI_INVALID).then_some(Page(h))
    }

    pub fn load_str(source: &str) -> Option<Page> {
        let s = cstr(source);
        let h = unsafe { sys::ui_page_load_string(s.as_ptr()) };
        (h != sys::UI_INVALID).then_some(Page(h))
    }

    pub fn handle(self) -> sys::UiPage {
        self.0
    }

    pub fn reload(self) -> bool {
        unsafe { sys::ui_page_reload(self.0) != 0 }
    }

    pub fn destroy(self) {
        unsafe { sys::ui_page_destroy(self.0) };
    }

    pub fn last_error(self) -> String {
        unsafe {
            let p = sys::ui_page_last_error(self.0);
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }

    /// Creates (and shows) the window described by the `<window>` tag.
    pub fn open_window(self) -> Option<Window> {
        let w = unsafe { sys::ui_page_open_window(self.0, std::ptr::null()) };
        (w != sys::UI_INVALID).then_some(Window(w))
    }

    pub fn set_bool(self, name: &str, value: bool) {
        let n = cstr(name);
        unsafe { sys::ui_page_set_bool(self.0, n.as_ptr(), i32::from(value)) };
    }

    pub fn set_int(self, name: &str, value: i32) {
        let n = cstr(name);
        unsafe { sys::ui_page_set_int(self.0, n.as_ptr(), value) };
    }

    pub fn set_float(self, name: &str, value: f64) {
        let n = cstr(name);
        unsafe { sys::ui_page_set_float(self.0, n.as_ptr(), value) };
    }

    pub fn set_text(self, name: &str, value: &str) {
        let n = cstr(name);
        let v = wide(value);
        unsafe { sys::ui_page_set_text(self.0, n.as_ptr(), v.as_ptr()) };
    }

    pub fn set_text_list(self, name: &str, items: &[String]) {
        let n = cstr(name);
        let buffers: Vec<Vec<u16>> = items.iter().map(|s| wide(s)).collect();
        let ptrs: Vec<*const u16> = buffers.iter().map(|b| b.as_ptr()).collect();
        unsafe { sys::ui_page_set_text_list(self.0, n.as_ptr(), ptrs.as_ptr(), ptrs.len() as i32) };
    }

    pub fn set_json(self, name: &str, value: &serde_json::Value) {
        let n = cstr(name);
        let payload = cstr(&value.to_string());
        let rc = unsafe { sys::ui_page_set_json(self.0, n.as_ptr(), payload.as_ptr()) };
        if rc != 0 {
            eprintln!("[core-ui] set_json({name}) failed: {}", self.last_error());
        }
    }

    pub fn set_json_raw(self, name: &str, json: &str) {
        let n = cstr(name);
        let payload = cstr(json);
        let rc = unsafe { sys::ui_page_set_json(self.0, n.as_ptr(), payload.as_ptr()) };
        if rc != 0 {
            eprintln!("[core-ui] set_json({name}) failed: {}", self.last_error());
        }
    }

    pub fn get_json(self, name: &str) -> Option<serde_json::Value> {
        let n = cstr(name);
        let raw = take_string(unsafe { sys::ui_page_get_json(self.0, n.as_ptr()) })?;
        serde_json::from_str(&raw).ok()
    }

    /// Vue-style `watch`: fires whenever the reactive variable `name` changes,
    /// from either side. The callback receives the new value as UTF-8 JSON.
    pub fn watch<F>(self, name: &str, callback: F)
    where
        F: Fn(&str) + Send + 'static,
    {
        let boxed: Box<dyn Fn(&str) + Send> = Box::new(callback);
        let raw = Box::into_raw(Box::new(boxed));
        let n = cstr(name);
        unsafe {
            sys::ui_page_watch(self.0, n.as_ptr(), Some(watch_trampoline), raw as *mut c_void);
        }
    }

    pub fn load_language_file(self, locale: &str, path: impl AsRef<Path>) {
        let l = cstr(locale);
        let p = wide(&path.as_ref().to_string_lossy());
        unsafe { sys::ui_page_load_language_file(self.0, l.as_ptr(), p.as_ptr()) };
    }

    pub fn load_language_str(self, locale: &str, content: &str) {
        let l = cstr(locale);
        let c = cstr(content);
        unsafe { sys::ui_page_load_language_string(self.0, l.as_ptr(), c.as_ptr()) };
    }

    pub fn set_locale(self, locale: &str) {
        let l = cstr(locale);
        unsafe { sys::ui_page_set_locale(self.0, l.as_ptr()) };
    }
}

extern "C" fn watch_trampoline(
    _page: sys::UiPage,
    _name: *const c_char,
    json: *const c_char,
    userdata: *mut c_void,
) {
    // SAFETY: `userdata` was produced by `Page::watch` and lives for the
    // process lifetime (registrations are never removed).
    unsafe {
        let cb = &*(userdata as *const Box<dyn Fn(&str) + Send>);
        let json = if json.is_null() {
            ""
        } else {
            CStr::from_ptr(json).to_str().unwrap_or("")
        };
        cb(json);
    }
}

// ---------------------------------------------------------------------------
// Window
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct Window(pub sys::UiWindow);

impl Window {
    pub fn handle(self) -> sys::UiWindow {
        self.0
    }

    pub fn set_min_size(self, w: i32, h: i32) {
        unsafe { sys::ui_window_set_min_size(self.0, w, h) };
    }

    pub fn set_title(self, title: &str) {
        let t = wide(title);
        unsafe { sys::ui_window_set_title(self.0, t.as_ptr()) };
    }

    pub fn invalidate(self) {
        unsafe { sys::ui_window_invalidate(self.0) };
    }

    pub fn dpi(self) -> i32 {
        unsafe { sys::ui_window_dpi(self.0) }
    }

    pub fn on_key<F>(self, callback: F)
    where
        F: Fn(i32) + Send + 'static,
    {
        let boxed: Box<dyn Fn(i32) + Send> = Box::new(callback);
        let raw = Box::into_raw(Box::new(boxed));
        unsafe {
            sys::ui_window_on_key(self.0, Some(key_trampoline), raw as *mut c_void);
        }
    }

    /// Runs `f` on the UI thread and blocks until it finished. Safe to call
    /// from worker threads.
    pub fn invoke<F>(self, f: F)
    where
        F: FnOnce() + Send + 'static,
    {
        let boxed: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(f));
        let raw = Box::into_raw(boxed);
        unsafe { sys::ui_window_invoke_sync(self.0, Some(invoke_trampoline), raw as *mut c_void) };
    }

    pub fn toast(self, text: &str, duration_ms: i32) {
        let t = wide(text);
        unsafe { sys::ui_toast(self.0, t.as_ptr(), duration_ms) };
    }

    pub fn destroy(self) {
        unsafe { sys::ui_window_destroy(self.0) };
    }
}

extern "C" fn key_trampoline(_win: sys::UiWindow, vk: i32, userdata: *mut c_void) {
    unsafe {
        let cb = &*(userdata as *const Box<dyn Fn(i32) + Send>);
        cb(vk);
    }
}

extern "C" fn invoke_trampoline(userdata: *mut c_void) {
    unsafe {
        let boxed: Box<Box<dyn FnOnce() + Send>> = Box::from_raw(userdata as *mut Box<dyn FnOnce() + Send>);
        boxed();
    }
}

// ---------------------------------------------------------------------------
// Assets
// ---------------------------------------------------------------------------

/// Owns image bytes handed to core-ui. The library does **not** copy the
/// buffer, so it must stay alive (and stable) for the life of the process.
#[derive(Default)]
pub struct AssetStore {
    blobs: std::sync::Mutex<Vec<Box<[u8]>>>,
}

impl AssetStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `bytes` under `name` (`<img src="name">`), then asks core-ui
    /// to retry any `<img>` that previously failed to resolve this name.
    pub fn register(&self, name: &str, bytes: Vec<u8>) {
        let boxed: Box<[u8]> = bytes.into_boxed_slice();
        let (ptr, len) = (boxed.as_ptr(), boxed.len());
        {
            let mut guard = self.blobs.lock().unwrap();
            guard.push(boxed);
        }
        let n = cstr(name);
        unsafe {
            sys::ui_asset_register_blob(n.as_ptr(), ptr as *const c_void, len);
            sys::ui_asset_invalidate(n.as_ptr());
        }
    }

    pub fn register_dir(dir: &Path) {
        let n = cstr(&dir.to_string_lossy());
        unsafe { sys::ui_asset_register_dir(n.as_ptr()) };
    }

    pub fn len(&self) -> usize {
        self.blobs.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// ---------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct Widget(pub sys::UiWidget);

impl Widget {
    pub fn find(root: Widget, id: &str) -> Option<Widget> {
        let i = cstr(id);
        let h = unsafe { sys::ui_widget_find_by_id(root.0, i.as_ptr()) };
        (h != sys::UI_INVALID).then_some(Widget(h))
    }

    pub fn set_text(self, text: &str) {
        let t = wide(text);
        unsafe { sys::ui_label_set_text(self.0, t.as_ptr()) };
    }

    pub fn set_visible(self, visible: bool) {
        unsafe { sys::ui_widget_set_visible(self.0, i32::from(visible)) };
    }

    pub fn set_enabled(self, enabled: bool) {
        unsafe { sys::ui_widget_set_enabled(self.0, i32::from(enabled)) };
    }

    pub fn set_opacity(self, opacity: f32) {
        unsafe { sys::ui_widget_set_opacity(self.0, opacity) };
    }

    pub fn rect(self) -> sys::UiRect {
        unsafe { sys::ui_widget_get_rect(self.0) }
    }
}
