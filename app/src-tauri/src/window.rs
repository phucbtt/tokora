//! Single native window holding the trusted shell and the remote webview.

use tauri::{
    webview::Color, AppHandle, LogicalPosition, LogicalSize, Manager, PhysicalPosition, WebviewBuilder, WebviewUrl, Window,
    WindowBuilder, WindowEvent,
};

use std::sync::atomic::{AtomicBool, Ordering};

use crate::{keys, settings, settings_window::SETTINGS, state, tray, webview};

pub const MAIN: &str = "main";
pub const SHELL: &str = "shell";
const BAR_HEIGHT: f64 = 40.0;
/// Graphite, painted before any page has loaded so startup does not flash white.
pub const BACKGROUND: Color = Color(0x10, 0x11, 0x14, 0xff);
/// Narrowest CSS width at which TikTok's web layout does not overflow sideways.
const PAGE_MIN_WIDTH: f64 = 490.0;

/// Scales the page down to fit a narrow window instead of letting it be cut off.
/// The user agent and the page itself stay untouched.
fn page_zoom(window_width: f64) -> f64 {
    (window_width / PAGE_MIN_WIDTH).min(1.0)
}

/// Inner size of compact mode: as tall as the screen allows, and wide enough for
/// a 9:16 video at that height. The width stays in the range where the page is
/// narrow (see narrow.js).
fn compact_size(available_height: f64) -> (f64, f64) {
    let height = available_height.max(480.0);
    let video_width = (height - BAR_HEIGHT) * 9.0 / 16.0;
    ((video_width + 30.0).round().clamp(420.0, 700.0), height)
}

/// Sizes the window for compact mode and moves it so that it fits the work area.
fn fill_height(window: &Window) -> tauri::Result<()> {
    let Some(monitor) = window.current_monitor()? else {
        return window.set_size(LogicalSize::new(420.0, 800.0));
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let frame = window.outer_size()?.height - window.inner_size()?.height;
    let available = f64::from(area.size.height.saturating_sub(frame)) / scale;
    let (width, height) = compact_size(available);
    window.set_size(LogicalSize::new(width, height))?;

    let right = area.position.x + area.size.width as i32 - (width * scale) as i32;
    let x = window.outer_position()?.x.min(right).max(area.position.x);
    window.set_position(PhysicalPosition::new(x, area.position.y))
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let window = WindowBuilder::new(app, MAIN)
        .title("TOKORA M0")
        .inner_size(1280.0, 800.0)
        .min_inner_size(800.0, 480.0)
        .center()
        .visible(false) // shown once the saved placement is applied
        .background_color(BACKGROUND)
        .build()?;

    let shell = WebviewBuilder::new(SHELL, WebviewUrl::App("index.html".into()))
        .data_directory(webview::profile_dir()?)
        .background_color(BACKGROUND);
    window.add_child(
        shell,
        LogicalPosition::new(0.0, 0.0),
        LogicalSize::new(1280.0, BAR_HEIGHT),
    )?;

    let remote = window.add_child(
        webview::remote_builder(app)?,
        LogicalPosition::new(0.0, BAR_HEIGHT),
        LogicalSize::new(1280.0, 800.0 - BAR_HEIGHT),
    )?;
    keys::install(&remote)?;
    if let Some(shell) = app.get_webview(SHELL) {
        keys::install(&shell)?;
    }

    let handle = window.clone();
    let minimized = AtomicBool::new(false);
    window.on_window_event(move |event| match event {
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            let now = handle.is_minimized().unwrap_or(false);
            if minimized.swap(now, Ordering::Relaxed) != now {
                if let Some(remote) = handle.app_handle().get_webview(webview::REMOTE) {
                    webview::set_minimized(&remote, now);
                }
                if let Some(shell) = handle.app_handle().get_webview(SHELL) {
                    webview::set_low_memory(&shell, now);
                }
            }
            layout(&handle);
        }
        WindowEvent::CloseRequested { api, .. } if settings::current().close_to_tray => {
            api.prevent_close();
            tray::hide_main(handle.app_handle());
        }
        WindowEvent::CloseRequested { .. } => {
            state::save(&handle);
            // Otherwise an open settings window would keep the app running.
            if let Some(settings) = handle.app_handle().get_webview_window(SETTINGS) {
                let _ = settings.close();
            }
        }
        _ => {}
    });
    if let Err(error) = state::restore(&window) {
        eprintln!("[state] not restored: {error}");
    }
    layout(&window);
    window.show()?;
    window.set_focus()
}

/// Fits both webviews to the window. The toolbar is hidden in fullscreen.
fn layout(window: &Window) {
    let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) else {
        return;
    };
    let size = size.to_logical::<f64>(scale);
    if size.width <= 0.0 || size.height <= 0.0 {
        return; // minimized
    }
    let fullscreen = window.is_fullscreen().unwrap_or(false);
    let top = if fullscreen { 0.0 } else { BAR_HEIGHT };

    let app = window.app_handle();
    if let Some(shell) = app.get_webview(SHELL) {
        if fullscreen {
            let _ = shell.hide();
        } else {
            let _ = shell.show();
            let _ = shell.set_size(LogicalSize::new(size.width, BAR_HEIGHT));
        }
    }
    if let Some(remote) = app.get_webview(webview::REMOTE) {
        let _ = remote.set_position(LogicalPosition::new(0.0, top));
        let _ = remote.set_size(LogicalSize::new(size.width, size.height - top));
        let _ = remote.set_zoom(page_zoom(size.width));
    }
}

pub fn apply_mode(window: &Window, mode: &str) -> tauri::Result<()> {
    let (width, height, min_width, min_height, on_top) = match mode {
        "standard" => (1280.0, 800.0, 800.0, 480.0, false),
        "compact" => (420.0, 800.0, 360.0, 480.0, false),
        "floating" => (360.0, 640.0, 360.0, 480.0, true),
        _ => return Ok(()),
    };
    *window.state::<state::Mode>().0.lock().expect("mode lock") = match mode {
        "compact" => "compact",
        "floating" => "floating",
        _ => "standard",
    };
    window.set_fullscreen(false)?;
    window.unmaximize()?;
    window.set_min_size(Some(LogicalSize::new(min_width, min_height)))?;
    match mode {
        "compact" => fill_height(window)?,
        _ => window.set_size(LogicalSize::new(width, height))?,
    }
    if mode == "standard" {
        window.center()?; // compact leaves the window against the screen edge
    }
    window.set_always_on_top(on_top)?;
    layout(window);
    Ok(())
}

pub fn flip_fullscreen(window: &Window) -> tauri::Result<()> {
    window.set_fullscreen(!window.is_fullscreen()?)?;
    layout(window);
    Ok(())
}

// Async so that window and webview calls never run on the UI thread from
// inside the IPC handler, which deadlocks on Windows.
#[tauri::command]
pub async fn set_mode(window: Window, mode: String) -> Result<(), String> {
    apply_mode(&window, &mode).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn toggle_fullscreen(window: Window) -> Result<(), String> {
    flip_fullscreen(&window).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{compact_size, page_zoom};

    #[test]
    fn compact_fills_the_height_at_video_shape() {
        assert_eq!(compact_size(1000.0), (570.0, 1000.0));
        assert_eq!(compact_size(600.0), (420.0, 600.0));
        assert_eq!(compact_size(2000.0), (700.0, 2000.0));
    }

    #[test]
    fn narrow_windows_zoom_out_and_wide_ones_do_not_zoom() {
        assert_eq!(page_zoom(245.0), 0.5);
        assert_eq!(page_zoom(490.0), 1.0);
        assert_eq!(page_zoom(1280.0), 1.0);
    }
}
