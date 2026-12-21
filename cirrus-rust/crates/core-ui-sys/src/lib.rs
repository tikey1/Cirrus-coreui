//! Raw `extern "C"` bindings for **Core UI** (`core-ui.dll`).
//!
//! Every declaration here is transcribed from `include/ui_core.h` of
//! <https://github.com/ghboke/core-ui>. Nothing is invented: the header is the
//! single source of truth, and the safe wrappers live in the `core-ui` crate.
//!
//! Threading contract (from `UI_CORE_API.md`): **all** functions must be called
//! on the thread that owns the window. Use
//! [`ui_window_invoke_sync`] to marshal work from worker threads.

#![allow(non_camel_case_types, non_snake_case, clippy::missing_safety_doc)]

use std::os::raw::{c_char, c_int, c_void};

// ---------------------------------------------------------------------------
// Opaque handles
// ---------------------------------------------------------------------------

pub type UiWidget = u64;
pub type UiWindow = u64;
pub type UiPage = u64;
pub type UiMenu = u64;
pub type UiLayout = u64;

pub const UI_INVALID: u64 = 0;

// ---------------------------------------------------------------------------
// Basic types
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct UiColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl UiColor {
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct UiRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct UiPoint {
    pub x: f32,
    pub y: f32,
}

pub const UI_THEME_DARK: c_int = 0;
pub const UI_THEME_LIGHT: c_int = 1;

// ---------------------------------------------------------------------------
// Window configuration
// ---------------------------------------------------------------------------

/// Mirrors `UiWindowConfig`. `x`/`y` are screen pixels, `width`/`height` are
/// DIP. `x == 0 && y == 0` means "center on screen".
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UiWindowConfig {
    pub title: *const u16,
    pub width: c_int,
    pub height: c_int,
    pub system_frame: c_int,
    pub resizable: c_int,
    pub accept_files: c_int,
    pub x: c_int,
    pub y: c_int,
    pub tool_window: c_int,
    pub skip_animation: c_int,
    pub icon_pixels: *const c_void,
    pub icon_width: c_int,
    pub icon_height: c_int,
    pub owner: UiWindow,
    pub start_maximized: c_int,
    pub copy_swap_chain: c_int,
    pub layered_canvas: c_int,
}

impl Default for UiWindowConfig {
    fn default() -> Self {
        Self {
            title: std::ptr::null(),
            width: 0,
            height: 0,
            system_frame: 0,
            resizable: 1,
            accept_files: 0,
            x: 0,
            y: 0,
            tool_window: 0,
            skip_animation: 0,
            icon_pixels: std::ptr::null(),
            icon_width: 0,
            icon_height: 0,
            owner: 0,
            start_maximized: 0,
            copy_swap_chain: 0,
            layered_canvas: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Callback types
// ---------------------------------------------------------------------------

pub type UiWidgetLifecycleCallback =
    Option<extern "C" fn(page: UiPage, widget: UiWidget, userdata: *mut c_void)>;
pub type UiPageWatchCallback =
    Option<extern "C" fn(page: UiPage, name: *const c_char, json: *const c_char, userdata: *mut c_void)>;
pub type UiWindowKeyCallback =
    Option<extern "C" fn(win: UiWindow, vk_code: c_int, userdata: *mut c_void)>;
pub type UiWindowCloseCallback = Option<extern "C" fn(win: UiWindow, userdata: *mut c_void)>;
pub type UiWindowResizeCallback =
    Option<extern "C" fn(win: UiWindow, w: c_int, h: c_int, userdata: *mut c_void)>;
pub type UiInvokeFn = Option<extern "C" fn(userdata: *mut c_void)>;

/// `int (*)(const char* name, const void** out_bytes, size_t* out_size, void* userdata)`
pub type UiAssetResolver = Option<
    extern "C" fn(
        name: *const c_char,
        out_bytes: *mut *const c_void,
        out_size: *mut usize,
        userdata: *mut c_void,
    ) -> c_int,
>;

pub type UiClickCallback = Option<extern "C" fn(widget: UiWidget, userdata: *mut c_void)>;
pub type UiValueCallback = Option<extern "C" fn(widget: UiWidget, value: c_int, userdata: *mut c_void)>;
pub type UiFloatCallback = Option<extern "C" fn(widget: UiWidget, value: f32, userdata: *mut c_void)>;

// ---------------------------------------------------------------------------
// Exports
// ---------------------------------------------------------------------------

extern "C" {
    // ---- version -----------------------------------------------------------
    pub fn ui_core_version(major: *mut c_int, minor: *mut c_int, patch: *mut c_int);
    pub fn ui_core_version_build() -> c_int;
    pub fn ui_core_version_string() -> *const c_char;

    // ---- init / shutdown / message loop -----------------------------------
    pub fn ui_init() -> c_int;
    pub fn ui_init_with_theme(mode: c_int) -> c_int;
    pub fn ui_shutdown();
    pub fn ui_run() -> c_int;
    pub fn ui_quit(exit_code: c_int);

    // ---- theme -------------------------------------------------------------
    pub fn ui_theme_set_mode(mode: c_int);
    pub fn ui_theme_set_default_font(family: *const u16);
    pub fn ui_theme_set_cjk_font(latin: *const u16, cjk: *const u16);
    pub fn ui_theme_set_text_locale(locale: *const u16);
    pub fn ui_theme_set_accent_hex(color: *const c_char) -> c_int;

    // ---- window ------------------------------------------------------------
    pub fn ui_window_create(config: *const UiWindowConfig) -> UiWindow;
    pub fn ui_window_destroy(win: UiWindow);
    pub fn ui_window_show(win: UiWindow);
    pub fn ui_window_show_immediate(win: UiWindow);
    pub fn ui_window_hide(win: UiWindow);
    pub fn ui_window_set_root(win: UiWindow, root: UiWidget);
    pub fn ui_window_set_title(win: UiWindow, title: *const u16);
    pub fn ui_window_set_resizable(win: UiWindow, resizable: c_int);
    pub fn ui_window_set_min_size(win: UiWindow, w_dip: c_int, h_dip: c_int);
    pub fn ui_window_invalidate(win: UiWindow);
    pub fn ui_window_relayout(win: UiWindow);
    pub fn ui_window_hwnd(win: UiWindow) -> *mut c_void;
    pub fn ui_window_dpi(win: UiWindow) -> c_int;
    pub fn ui_window_focus_widget(win: UiWindow, widget: UiWidget);
    pub fn ui_window_invoke_sync(win: UiWindow, f: UiInvokeFn, userdata: *mut c_void);
    pub fn ui_window_on_key(win: UiWindow, cb: UiWindowKeyCallback, userdata: *mut c_void);
    pub fn ui_window_on_close(win: UiWindow, cb: UiWindowCloseCallback, userdata: *mut c_void);
    pub fn ui_window_on_resize(win: UiWindow, cb: UiWindowResizeCallback, userdata: *mut c_void);

    // ---- page (.uix) -------------------------------------------------------
    pub fn ui_page_load_file(path: *const u16) -> UiPage;
    pub fn ui_page_load_string(html_source: *const c_char) -> UiPage;
    pub fn ui_page_destroy(page: UiPage);
    pub fn ui_page_reload(page: UiPage) -> c_int;
    pub fn ui_page_root(page: UiPage) -> UiWidget;
    pub fn ui_page_open_window(page: UiPage, override_defaults: *const UiWindowConfig) -> UiWindow;
    pub fn ui_page_prepare_window(page: UiPage, override_defaults: *const UiWindowConfig) -> UiWindow;

    pub fn ui_page_set_bool(page: UiPage, name: *const c_char, value: c_int);
    pub fn ui_page_set_int(page: UiPage, name: *const c_char, value: c_int);
    pub fn ui_page_set_float(page: UiPage, name: *const c_char, value: f64);
    pub fn ui_page_set_text(page: UiPage, name: *const c_char, value: *const u16);
    pub fn ui_page_set_text_list(page: UiPage, name: *const c_char, items: *const *const u16, count: c_int);
    pub fn ui_page_set_json(page: UiPage, name: *const c_char, utf8_json: *const c_char) -> c_int;
    pub fn ui_page_get_json(page: UiPage, name: *const c_char) -> *mut c_char;
    pub fn ui_page_free(ptr: *mut c_void);

    pub fn ui_page_set_locale(page: UiPage, locale: *const c_char);
    pub fn ui_page_load_language_string(page: UiPage, locale: *const c_char, utf8_content: *const c_char);
    pub fn ui_page_load_language_file(page: UiPage, locale: *const c_char, path: *const u16) -> c_int;
    pub fn ui_page_last_error(page: UiPage) -> *const c_char;

    pub fn ui_page_watch(
        page: UiPage,
        name: *const c_char,
        cb: UiPageWatchCallback,
        userdata: *mut c_void,
    );
    pub fn ui_page_on_widget_mount(
        page: UiPage,
        widget_id: *const c_char,
        cb: UiWidgetLifecycleCallback,
        userdata: *mut c_void,
    );
    pub fn ui_page_on_widget_unmount(
        page: UiPage,
        widget_id: *const c_char,
        cb: UiWidgetLifecycleCallback,
        userdata: *mut c_void,
    );
    pub fn ui_page_menu(page: UiPage, name: *const c_char) -> UiMenu;

    // ---- widgets (common) --------------------------------------------------
    pub fn ui_widget_add_child(parent: UiWidget, child: UiWidget);
    pub fn ui_widget_remove_child(parent: UiWidget, child: UiWidget);
    pub fn ui_widget_destroy(widget: UiWidget);
    pub fn ui_widget_find_by_id(root: UiWidget, id: *const c_char) -> UiWidget;
    pub fn ui_widget_set_id(widget: UiWidget, id: *const c_char);
    pub fn ui_widget_set_size(widget: UiWidget, width: f32, height: f32);
    pub fn ui_widget_set_visible(widget: UiWidget, visible: c_int);
    pub fn ui_widget_set_enabled(widget: UiWidget, enabled: c_int);
    pub fn ui_widget_set_opacity(widget: UiWidget, opacity: f32);
    pub fn ui_widget_set_tooltip(widget: UiWidget, text: *const u16);
    pub fn ui_widget_set_cursor(widget: UiWidget, cursor: c_int);
    pub fn ui_widget_get_rect(widget: UiWidget) -> UiRect;
    pub fn ui_widget_on_click(widget: UiWidget, cb: UiClickCallback, userdata: *mut c_void);

    // ---- widgets (typed) ---------------------------------------------------
    pub fn ui_label_set_text(widget: UiWidget, text: *const u16);
    pub fn ui_button_set_type(widget: UiWidget, kind: c_int);
    pub fn ui_slider_set_value(widget: UiWidget, value: f32);
    pub fn ui_slider_on_changed(widget: UiWidget, cb: UiFloatCallback, userdata: *mut c_void);
    pub fn ui_checkbox_get_checked(widget: UiWidget) -> c_int;
    pub fn ui_checkbox_set_checked(widget: UiWidget, checked: c_int);
    pub fn ui_combobox_get_selected(widget: UiWidget) -> c_int;
    pub fn ui_combobox_set_selected(widget: UiWidget, index: c_int);
    pub fn ui_toggle_get_on(widget: UiWidget) -> c_int;
    pub fn ui_toggle_set_on(widget: UiWidget, on: c_int);
    pub fn ui_text_input_get_text(widget: UiWidget) -> *const u16;
    pub fn ui_text_input_set_text(widget: UiWidget, text: *const u16);
    pub fn ui_progress_get_value(widget: UiWidget) -> f32;
    pub fn ui_progress_set_value(widget: UiWidget, value: f32);
    pub fn ui_scroll_set_content(scroll_view: UiWidget, content: UiWidget);

    // ---- image -------------------------------------------------------------
    pub fn ui_image_view() -> UiWidget;
    pub fn ui_image_load_file(widget: UiWidget, win: UiWindow, path: *const u16);
    pub fn ui_image_set_pixels(widget: UiWidget, win: UiWindow, pixels: *const c_void, w: c_int, h: c_int);
    pub fn ui_image_clear(widget: UiWidget);

    // ---- assets ------------------------------------------------------------
    pub fn ui_asset_register_dir(dir_utf8: *const c_char);
    pub fn ui_asset_register_blob(name: *const c_char, bytes: *const c_void, size: usize);
    pub fn ui_asset_register_resolver(resolver: UiAssetResolver, userdata: *mut c_void);
    pub fn ui_asset_invalidate(name: *const c_char);
    pub fn ui_asset_reset();

    // ---- menus / toast -----------------------------------------------------
    pub fn ui_menu_show(win: UiWindow, menu: UiMenu, x: f32, y: f32);
    pub fn ui_menu_close(win: UiWindow);
    pub fn ui_toast(win: UiWindow, text: *const u16, duration_ms: c_int);
}
