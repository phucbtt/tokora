//! Sleep timer: pauses whatever is playing after a chosen time. Not saved.

use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Manager};

use crate::webview;

/// When to pause, if a timer is running.
static DEADLINE: Mutex<Option<Instant>> = Mutex::new(None);
/// A day; anything longer is a mistake.
const LIMIT: f64 = 24.0 * 60.0;

/// Seconds left, or 0 when no timer is running.
pub fn remaining() -> u64 {
    DEADLINE
        .lock()
        .expect("timer lock")
        .map_or(0, |end| end.saturating_duration_since(Instant::now()).as_secs_f64().ceil() as u64)
}

/// Starts, replaces or (with 0) cancels the timer.
pub fn set(app: &AppHandle, minutes: f64) -> Result<(), String> {
    if !(0.0..=LIMIT).contains(&minutes) {
        return Err("invalid time".into());
    }
    let end = (minutes > 0.0).then(|| Instant::now() + Duration::from_secs_f64(minutes * 60.0));
    *DEADLINE.lock().expect("timer lock") = end;
    let Some(end) = end else { return Ok(()) };
    let app = app.clone();
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(500));
        let mut deadline = DEADLINE.lock().expect("timer lock");
        if *deadline != Some(end) {
            return; // cancelled or replaced
        }
        if Instant::now() >= end {
            *deadline = None;
            drop(deadline);
            if let Some(remote) = app.get_webview(webview::REMOTE) {
                webview::stop_media(&remote);
            }
            return;
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn set_sleep_timer(app: AppHandle, minutes: f64) -> Result<(), String> {
    set(&app, minutes)
}

#[tauri::command]
pub async fn get_sleep_timer() -> u64 {
    remaining()
}
