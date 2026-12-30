//! Remembers the viewing mode and window placement between runs.

use std::{path::PathBuf, sync::Mutex};

use serde_json::{json, Value};
use tauri::{LogicalSize, Manager, PhysicalPosition, Window};

use crate::window::apply_mode;

/// The current viewing mode.
pub struct Mode(pub Mutex<&'static str>);

#[derive(Debug, PartialEq)]
struct Saved {
    mode: &'static str,
    x: i32,
    y: i32,
    width: f64,
    height: f64,
    maximized: bool,
}

/// A missing or damaged file gives `None`, which means the default window.
fn parse(text: &str) -> Option<Saved> {
    let value: Value = serde_json::from_str(text).ok()?;
    let mode = match value["mode"].as_str()? {
        "standard" => "standard",
        "compact" => "compact",
        "floating" => "floating",
        _ => return None,
    };
    Some(Saved {
        mode,
        x: i32::try_from(value["x"].as_i64()?).ok()?,
        y: i32::try_from(value["y"].as_i64()?).ok()?,
        width: value["width"].as_f64()?,
        height: value["height"].as_f64()?,
        maximized: value["maximized"].as_bool()?,
    })
}

/// Whether enough of the title bar would be inside the area to grab it.
fn reachable(x: i32, y: i32, width: i32, area: (i32, i32, i32, i32)) -> bool {
    let (left, top, area_width, area_height) = area;
    let overlap = (x.saturating_add(width)).min(left + area_width) - x.max(left);
    overlap >= 100 && y >= top - 10 && y < top + area_height - 50
}

fn file() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(base.join("TOKORA-M0").join("state").join("window.json"))
}

fn load() -> Option<Saved> {
    parse(&std::fs::read_to_string(file()?).ok()?)
}

pub fn save(window: &Window) {
    // A minimized window reports a placeholder position; keep what was saved.
    if window.is_minimized().unwrap_or(true) || window.is_fullscreen().unwrap_or(true) {
        return;
    }
    let (Ok(position), Ok(size), Ok(scale)) = (
        window.outer_position(),
        window.inner_size(),
        window.scale_factor(),
    ) else {
        return;
    };
    let size = size.to_logical::<f64>(scale);
    let mode = *window.state::<Mode>().0.lock().expect("mode lock");
    let maximized = window.is_maximized().unwrap_or(false);

    let mut saved = Saved {
        mode,
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        maximized,
    };
    // Keep the normal placement behind a maximized window.
    if let (true, Some(previous)) = (maximized, load()) {
        saved = Saved {
            mode,
            maximized,
            ..previous
        };
    }

    let text = json!({
        "mode": saved.mode,
        "x": saved.x,
        "y": saved.y,
        "width": saved.width,
        "height": saved.height,
        "maximized": saved.maximized,
    })
    .to_string();
    let Some(path) = file() else { return };
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, text));
    if let Err(error) = written {
        eprintln!("[state] not saved: {error}");
    }
}

pub fn restore(window: &Window) -> tauri::Result<()> {
    let Some(saved) = load() else { return Ok(()) };
    let on_screen = window.available_monitors()?.iter().any(|monitor| {
        let area = monitor.work_area();
        reachable(
            saved.x,
            saved.y,
            (saved.width * monitor.scale_factor()) as i32,
            (
                area.position.x,
                area.position.y,
                area.size.width as i32,
                area.size.height as i32,
            ),
        )
    });
    let position = PhysicalPosition::new(saved.x, saved.y);

    // Compact sizes itself from the monitor it is on, so move there first.
    if on_screen && saved.mode == "compact" {
        window.set_position(position)?;
    }
    apply_mode(window, saved.mode)?;
    if saved.mode == "standard" {
        window.set_size(LogicalSize::new(
            saved.width.max(800.0),
            saved.height.max(480.0),
        ))?;
    }
    if on_screen && saved.mode != "compact" {
        window.set_position(position)?;
    }
    if saved.maximized {
        window.maximize()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_saved_window_and_ignores_damaged_files() {
        let text = r#"{"mode":"compact","x":-5,"y":0,"width":570,"height":1000,"maximized":false}"#;
        assert_eq!(parse(text).unwrap().mode, "compact");
        assert_eq!(parse(""), None);
        assert_eq!(parse("{}"), None);
        assert_eq!(parse(&text.replace("compact", "huge")), None);
        assert_eq!(parse(&text.replace("-5", "99999999999")), None);
    }

    #[test]
    fn rejects_positions_off_the_screen() {
        let area = (0, 0, 1920, 1032);
        assert!(reachable(0, 0, 570, area));
        assert!(reachable(-400, 100, 570, area));
        assert!(!reachable(-500, 100, 570, area));
        assert!(!reachable(2500, 100, 570, area)); // unplugged second screen
        assert!(!reachable(100, 1020, 570, area));
        assert!(!reachable(100, -200, 570, area));
    }
}
