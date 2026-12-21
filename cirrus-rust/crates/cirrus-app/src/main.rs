//! Cirrus — a NetEase Cloud Music client.
//!
//! Original app: <https://github.com/brandonw3612/Cirrus> (C# / .NET NativeAOT,
//! WinUI 3 on Windows + SwiftUI on macOS). This build replaces both UI stacks
//! with <https://github.com/ghboke/core-ui> (C ABI, Direct2D, `.uix` pages) and
//! the managed core with Rust.
//!
//! Process layout:
//! ```text
//! main (UI thread)          worker threads                audio thread
//! ├─ core-ui message loop   ├─ NetEase HTTP calls          ├─ rodio sink
//! ├─ .uix reactive state  ← ├─ Window::invoke (marshal)    ├─ position atomics
//! └─ Core state machine    └─ cover downloads              └─ event callback
//! ```

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assets;
mod paths;
mod ui;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use cirrus_net::Api;
use cirrus_player::Player;

use app::Core;

/// Compiled-in copies of the UI, so a single .exe always has something to show
/// even when the `ui/` folder is missing. The folder wins when present, which
/// keeps iteration on the `.uix` file fast.
const UI_SOURCE: &str = include_str!("../ui/cirrus.uix");
const LANG_ZH: &str = include_str!("../ui/lang/zh-CN.lang");
const LANG_EN: &str = include_str!("../ui/lang/en-US.lang");

fn main() {
    let settings = app::Settings::load();

    if core_ui::init(settings.theme()) != 0 {
        eprintln!("core-ui 初始化失败（{0}）", core_ui::version());
        std::process::exit(1);
    }
    // Same font pairing as the WinUI build: Segoe UI + Microsoft YaHei UI.
    core_ui::set_fonts("Segoe UI", "Microsoft YaHei UI");
    core_ui::set_accent_hex("#5B7CFA");

    let Some(page) = load_page() else {
        eprintln!("无法加载 cirrus.uix");
        core_ui::shutdown();
        std::process::exit(1);
    };

    load_languages(page);
    page.set_locale(&settings.locale);

    let Some(window) = page.open_window() else {
        eprintln!("无法创建窗口：{}", page.last_error());
        page.destroy();
        core_ui::shutdown();
        std::process::exit(1);
    };
    window.set_min_size(900, 600);

    let ui = ui::Ui::new(page, window);
    let assets = assets::AssetCache::new();
    let api = Arc::new(Api::with_session(cirrus_net::Session::load(
        &paths::session_file(),
    )));

    let alive = Arc::new(AtomicBool::new(true));
    let core_slot: Arc<Mutex<Weak<Mutex<Core>>>> = Arc::new(Mutex::new(Weak::new()));

    // The player exists before the Core (the Core owns the Player), so its event
    // callback resolves the Core through this slot once it has been built.
    let events_ui = ui;
    let events_slot = Arc::clone(&core_slot);
    let player = Player::spawn(settings.volume, move |event| {
        let slot = Arc::clone(&events_slot);
        events_ui.invoke(move || {
            if let Some(shared) = slot.lock().map(|g| g.clone()).ok().and_then(|w| w.upgrade()) {
                if let Ok(mut core) = shared.lock() {
                    core.on_player_event(event);
                }
            }
        });
    });
    let status = player.status();

    let core = Arc::new(Mutex::new(Core::new(
        ui,
        Arc::clone(&api),
        player,
        status,
        assets,
        Arc::clone(&alive),
    )));
    Core::attach(&core);
    if let Ok(mut slot) = core_slot.lock() {
        *slot = Arc::downgrade(&core);
    }

    install_watchers(page, Arc::downgrade(&core), ui);
    start_ticker(ui, Arc::downgrade(&core), Arc::clone(&alive));

    core.lock().unwrap().bootstrap();

    let exit_code = core_ui::run();

    alive.store(false, Ordering::Relaxed);
    window.destroy();
    page.destroy();
    core_ui::shutdown();
    std::process::exit(exit_code);
}

fn load_page() -> Option<core_ui::Page> {
    match paths::ui_asset("cirrus.uix") {
        Some(path) => core_ui::Page::load_file(path).or_else(||{
            eprintln!("ui/cirrus.uix 解析失败，改用内嵌副本");
            core_ui::Page::load_str(UI_SOURCE)
        }),
        None => core_ui::Page::load_str(UI_SOURCE),
    }
}

fn load_languages(page: core_ui::Page) {
    match (
        paths::ui_asset("lang/zh-CN.lang"),
        paths::ui_asset("lang/en-US.lang"),
    ) {
        (Some(zh), Some(en)) => {
            page.load_language_file("zh-CN", zh);
            page.load_language_file("en-US", en);
        }
        _ => {
            page.load_language_str("zh-CN", LANG_ZH);
            page.load_language_str("en-US", LANG_EN);
        }
    }
}

/// UI → Rust wiring. Both callbacks run on the UI thread.
fn install_watchers(
    page: core_ui::Page,
    shared: Weak<Mutex<Core>>,
    ui: ui::Ui,
) {
    let command_shared = shared.clone();
    page.watch("command", move |raw| {
        let Some(command) = ui::Command::parse(raw) else {
            return;
        };
        if let Some(shared) = command_shared.upgrade() {
            if let Ok(mut core) = shared.lock() {
                core.handle(command);
            }
        }
    });

    // Global media keys (VK_MEDIA_*) — plain keys would fight the search box.
    let key_shared = shared.clone();
    ui.window.on_key(move |vk| {
        let Some(command) = ui::media_key(vk) else { return };
        if let Some(shared) = key_shared.upgrade() {
            if let Ok(mut core) = shared.lock() {
                core.handle(command);
            }
        }
    });
}

/// 4 Hz progress pump. Reads lock-free atomics on the worker side and pushes the
/// values into the page from inside `invoke`.
fn start_ticker(ui: ui::Ui, shared: Weak<Mutex<Core>>, alive: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("cirrus-ticker".into())
        .spawn(move || {
            while alive.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(250));
                if !alive.load(Ordering::Relaxed) {
                    break;
                }
                let shared = shared.clone();
                ui.invoke(move || {
                    if let Some(shared) = shared.upgrade() {
                        if let Ok(mut core) = shared.lock() {
                            core.on_tick();
                        }
                    }
                });
            }
        })
        .ok();
}
