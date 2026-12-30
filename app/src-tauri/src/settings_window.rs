//! The local settings page, in its own window, and its commands.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::{
    pip_window,
    settings::{self, Language, Settings},
    tray, webview,
    window::{BACKGROUND, SHELL},
};

pub const SETTINGS: &str = "settings";

/// Opens the settings window, or brings the open one forward.
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(SETTINGS) {
        window.unminimize()?;
        return window.set_focus();
    }
    WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App("settings.html".into()))
        .title("TOKORA M0 — Settings")
        .inner_size(560.0, 680.0)
        .min_inner_size(420.0, 420.0)
        .center()
        // Above the main window even while floating mode keeps that on top.
        .always_on_top(true)
        .data_directory(webview::profile_dir()?)
        .background_color(BACKGROUND)
        .build()?;
    Ok(())
}

// Async: creating a window from inside a synchronous command deadlocks.
#[tauri::command]
pub async fn open_settings(app: AppHandle) -> Result<(), String> {
    open(&app).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_settings() -> Settings {
    settings::current()
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    mut settings: Settings,
    // What "system" stands for, as the settings page sees it.
    system_language: Option<Language>,
) -> Result<(), String> {
    if settings.shortcuts.is_empty() {
        settings.shortcuts = Settings::default().shortcuts;
    }
    let (before, chosen) = (settings::current().language, settings.language);
    crate::settings::store(settings)?;
    if let Some(remote) = app.get_webview(webview::REMOTE) {
        webview::apply_auto_next(&remote);
    }
    tray::refresh(&app);
    if chosen != before {
        // Back to "system" still has to replace the language asked for earlier.
        let language = match chosen {
            Language::System => system_language.unwrap_or_default(),
            other => other,
        };
        if let Some(remote) = app.get_webview(webview::REMOTE) {
            webview::set_language(&remote, language).map_err(|e| e.to_string())?;
        }
    }
    // The toolbar shows the shortcuts in its tooltips.
    if let Some(shell) = app.get_webview(SHELL) {
        let _ = shell.eval("window.refreshShortcuts?.()");
    }
    Ok(())
}

/// Closes Picture-in-Picture and forgets where its window was.
#[tauri::command]
pub async fn reset_pip_placement(app: AppHandle) -> Result<(), String> {
    if let Some(remote) = app.get_webview(webview::REMOTE) {
        remote
            .eval("document.pictureInPictureElement && document.exitPictureInPicture()")
            .map_err(|e| e.to_string())?;
    }
    pip_window::forget();
    Ok(())
}
