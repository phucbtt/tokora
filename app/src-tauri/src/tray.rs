//! The tray icon, and hiding the window to it.

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Wry,
};
use windows::Win32::Globalization::GetUserDefaultUILanguage;

use crate::{
    settings::{self, Language},
    settings_window, sleep, state, webview,
    window::{MAIN, SHELL},
};

const TRAY: &str = "main";

fn vietnamese() -> bool {
    match settings::current().language {
        Language::Vi => true,
        Language::En => false,
        // The low ten bits are the primary language; 0x2A is Vietnamese.
        Language::System => unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x2a },
    }
}

fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let vi = vietnamese();
    let text = |en: &'static str, translated: &'static str| if vi { translated } else { en };
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
    let sleep = Submenu::with_items(
        app,
        text("Sleep timer", "Hẹn giờ tắt"),
        true,
        &[
            &item("sleep:0", text("Off", "Tắt hẹn giờ"))?,
            &item("sleep:15", text("15 minutes", "15 phút"))?,
            &item("sleep:30", text("30 minutes", "30 phút"))?,
            &item("sleep:60", text("60 minutes", "60 phút"))?,
        ],
    )?;
    Menu::with_items(
        app,
        &[
            &item("show", text("Open TOKORA", "Mở TOKORA"))?,
            &item("play", text("Play / pause", "Phát / dừng"))?,
            &sleep,
            &item("settings", text("Settings", "Cài đặt"))?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", text("Quit", "Thoát"))?,
        ],
    )
}

fn on_choice(app: &AppHandle, id: &str) {
    match id {
        "show" => show_main(app),
        "play" => {
            if let Some(remote) = app.get_webview(webview::REMOTE) {
                webview::toggle_media(&remote);
            }
        }
        "settings" => {
            if let Err(error) = settings_window::open(app) {
                eprintln!("[tray] settings not opened: {error}");
            }
        }
        "quit" => {
            if let Some(window) = app.get_window(MAIN) {
                state::save(&window);
            }
            app.exit(0);
        }
        _ => {
            if let Some(minutes) = id.strip_prefix("sleep:").and_then(|m| m.parse().ok()) {
                let _ = sleep::set(app, minutes);
            }
        }
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("TOKORA M0")
        .menu(&menu(app)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let (app, id) = (app.clone(), event.id().as_ref().to_string());
            // Off the UI thread: opening a window from here deadlocks on Windows.
            std::thread::spawn(move || on_choice(&app, &id));
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle().clone();
                std::thread::spawn(move || show_main(&app));
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Rebuilds the menu after the language changes.
pub fn refresh(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY), menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Puts the webviews to rest or wakes them, as minimizing does.
fn rest(app: &AppHandle, resting: bool) {
    if let Some(remote) = app.get_webview(webview::REMOTE) {
        webview::set_minimized(&remote, resting);
    }
    if let Some(shell) = app.get_webview(SHELL) {
        webview::set_low_memory(&shell, resting);
    }
}

pub fn hide_main(app: &AppHandle) {
    let Some(window) = app.get_window(MAIN) else {
        return;
    };
    state::save(&window);
    if let Some(settings) = app.get_webview_window(settings_window::SETTINGS) {
        let _ = settings.close();
    }
    let _ = window.hide();
    rest(app, true);
}

pub fn show_main(app: &AppHandle) {
    let Some(window) = app.get_window(MAIN) else {
        return;
    };
    let hidden = !window.is_visible().unwrap_or(true);
    let _ = window.show();
    let _ = window.unminimize(); // the resize event wakes a minimized window
    let _ = window.set_focus();
    if hidden {
        rest(app, false);
    }
}
