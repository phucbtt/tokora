//! What the Picture-in-Picture window of WebView2 does not do itself: stay where
//! the user put it (it takes the shape of every new video), and change video
//! with the mouse wheel (it receives no scroll events) or from the keyboard while
//! another application has the focus.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering},
    thread,
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use crate::settings::{self, parse_combo};
use windows::core::BOOL;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    },
    UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, EnumWindows, GetAncestor, GetClassNameW, GetGUIThreadInfo, GetWindowLongW, GetWindowRect,
        GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, SetWindowPos, GUITHREADINFO,
        PeekMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WindowFromPoint, GA_ROOT,
        GUI_INMOVESIZE, GWL_EXSTYLE, MSG, MSLLHOOKSTRUCT, PM_REMOVE, SWP_NOACTIVATE,
        SWP_NOZORDER, WH_MOUSE_LL, WM_HOTKEY, WM_MOUSEWHEEL, WS_EX_TOPMOST,
    },
};

/// Also how long a wheel event can wait, so keep it short.
const POLL: Duration = Duration::from_millis(15);
/// One video per flick: a touchpad sends a long run of small wheel events.
const STEP_PAUSE: Duration = Duration::from_millis(600);
/// One notch of a mouse wheel.
const NOTCH: i32 = 120;
/// How often the window's buttons are claimed again.
const CLAIM: Duration = Duration::from_secs(2);
/// The actions held system-wide, with their hotkey ids.
const HOTKEYS: [(i32, &str); 2] = [(1, "next"), (2, "previous")];
/// Polls without a window before giving up: it is briefly gone between videos.
const GRACE: u32 = 200;

static WATCHING: AtomicBool = AtomicBool::new(false);
/// The small window, for the mouse hook.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Wheel movement over it that has not been acted on.
static WHEEL: AtomicI32 = AtomicI32::new(0);
/// Whether the wheel over the window is taken at all.
static WHEEL_ON: AtomicBool = AtomicBool::new(true);
/// Set when the saved placement has been thrown away.
static FORGET: AtomicBool = AtomicBool::new(false);

/// x, y, width, height in physical pixels.
type Placement = [i32; 4];

fn file() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(base.join("TOKORA-M0").join("state").join("pip.json"))
}

/// A missing or damaged file gives `None`, which keeps the default placement.
fn parse(text: &str) -> Option<Placement> {
    let value: Value = serde_json::from_str(text).ok()?;
    let number = |key: &str| i32::try_from(value[key].as_i64()?).ok();
    let placement = [number("x")?, number("y")?, number("width")?, number("height")?];
    (placement[2] >= 100 && placement[3] >= 100).then_some(placement)
}

fn save([x, y, width, height]: Placement) {
    let Some(path) = file() else { return };
    let text = json!({ "x": x, "y": y, "width": width, "height": height }).to_string();
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, text));
    if let Err(error) = written {
        eprintln!("[pip] placement not saved: {error}");
    }
}

/// Appends one line about a video change, to diagnose a site that does not move.
pub fn log(line: &str) {
    let Some(path) = file().map(|path| path.with_file_name("pip.log")) else {
        return;
    };
    // Start over rather than grow without limit.
    let small = std::fs::metadata(&path).is_ok_and(|meta| meta.len() < 64 * 1024);
    let written = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(small)
        .truncate(!small)
        .open(path)
        .and_then(|mut file| std::io::Write::write_all(&mut file, format!("{line}\n").as_bytes()));
    if let Err(error) = written {
        eprintln!("[pip] log not written: {error}");
    }
}

struct Search {
    process: u32,
    found: Option<HWND>,
}

/// The browser process's only titled, always-on-top window is the small one.
unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
    let search = unsafe { &mut *(data.0 as *mut Search) };
    let mut process = 0;
    let mut class = [0u16; 64];
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
        if process != search.process
            || !IsWindowVisible(window).as_bool()
            || GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0
            || GetWindowTextLengthW(window) == 0
        {
            return true.into();
        }
        let length = GetClassNameW(window, &mut class).max(0) as usize;
        if !String::from_utf16_lossy(&class[..length]).starts_with("Chrome_WidgetWin") {
            return true.into();
        }
    }
    search.found = Some(window);
    false.into()
}

fn find(process: u32) -> Option<HWND> {
    let mut search = Search { process, found: None };
    // Stopping the enumeration early is reported as an error; `found` decides.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize)) };
    search.found
}

fn placement(window: HWND) -> Option<Placement> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(window, &mut rect) }.ok()?;
    Some([rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top])
}

/// Whether the user is dragging or resizing the window right now.
fn held_by_user(window: HWND) -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let thread = GetWindowThreadProcessId(window, None);
        GetGUIThreadInfo(thread, &mut info).is_ok() && info.flags.contains(GUI_INMOVESIZE)
    }
}

/// Sees every mouse event while the small window is open, and takes only the
/// wheel turned over that window.
unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 && message.0 as u32 == WM_MOUSEWHEEL && WHEEL_ON.load(Ordering::Relaxed) {
        let event = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
        let under = unsafe { GetAncestor(WindowFromPoint(event.pt), GA_ROOT) };
        if !under.is_invalid() && under.0 as isize == WINDOW.load(Ordering::Relaxed) {
            let delta = i32::from((event.mouseData >> 16) as u16 as i16);
            WHEEL.fetch_add(delta, Ordering::Relaxed);
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, message, data) }
}

/// The hook is called through this thread's message queue, which also receives
/// the hotkeys. Returns the direction of a hotkey pressed (`true` is next).
fn pump_messages() -> Option<bool> {
    let mut message = MSG::default();
    let mut pressed = None;
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        if message.message == WM_HOTKEY {
            pressed = Some(message.wParam.0 == HOTKEYS[0].0 as usize);
        } else {
            unsafe { DispatchMessageW(&message) };
        }
    }
    pressed
}

/// System-wide, so held only while the small window is open. A combination that
/// another application owns stays with it. Replaces what was held before.
fn apply_settings() {
    let settings = settings::current();
    WHEEL_ON.store(settings.pip_wheel, Ordering::Relaxed);
    release_hotkeys();
    if !settings.pip_hotkeys {
        return;
    }
    for (id, action) in HOTKEYS {
        let Some(combo) = settings.shortcuts.get(action).and_then(|keys| parse_combo(keys)) else {
            continue;
        };
        let mut modifiers = MOD_NOREPEAT;
        for (held, modifier) in [(combo.ctrl, MOD_CONTROL), (combo.alt, MOD_ALT), (combo.shift, MOD_SHIFT)] {
            if held {
                modifiers |= modifier;
            }
        }
        if let Err(error) = unsafe { RegisterHotKey(None, id, modifiers, combo.key) } {
            eprintln!("[pip] hotkey unavailable: {error}");
        }
    }
}

fn release_hotkeys() {
    for (id, _) in HOTKEYS {
        let _ = unsafe { UnregisterHotKey(None, id) };
    }
}

/// Drops the remembered placement, also from a watcher that is still running.
pub fn forget() {
    if let Some(path) = file() {
        let _ = std::fs::remove_file(path);
    }
    FORGET.store(true, Ordering::Relaxed);
}

/// Follows the small window of this browser process until it is closed.
/// `step` moves the feed (`Some(true)` is the next video) or, with `None`,
/// claims the window's buttons again.
pub fn watch(process: u32, step: impl Fn(Option<bool>) + Send + 'static) {
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(move || {
        let mut chosen = file()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| parse(&text));
        let mut saved = chosen;
        let mut missing = 0;
        let mut dragged = false;
        let mut stepped = Instant::now();
        let mut claimed = Instant::now();
        WHEEL.store(0, Ordering::Relaxed);
        let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0) };
        if let Err(error) = &hook {
            eprintln!("[pip] wheel unavailable: {error}");
        }
        let mut revision = settings::revision();
        apply_settings();
        FORGET.store(false, Ordering::Relaxed);
        while missing < GRACE {
            thread::sleep(POLL);
            if revision != settings::revision() {
                revision = settings::revision();
                apply_settings();
            }
            if FORGET.swap(false, Ordering::Relaxed) {
                (chosen, saved) = (None, None);
                // The window on screen is closing; do not adopt its placement.
                missing = 0;
                while find(process).is_some() && missing < GRACE {
                    thread::sleep(POLL);
                    missing += 1;
                }
                continue;
            }
            if let Some(forward) = pump_messages() {
                step(Some(forward));
            }
            if claimed.elapsed() >= CLAIM {
                claimed = Instant::now();
                step(None);
            }
            let turned = WHEEL.load(Ordering::Relaxed);
            if turned.abs() >= NOTCH {
                WHEEL.store(0, Ordering::Relaxed);
                if stepped.elapsed() >= STEP_PAUSE {
                    stepped = Instant::now();
                    step(Some(turned < 0)); // wheel toward the user: next
                }
            }
            let Some((window, now)) = find(process).and_then(|w| Some((w, placement(w)?))) else {
                missing += 1;
                continue;
            };
            missing = 0;
            WINDOW.store(window.0 as isize, Ordering::Relaxed);
            if held_by_user(window) {
                dragged = true;
                continue;
            }
            match chosen {
                // What the user just left it at, or the first placement ever.
                _ if dragged => chosen = Some(now),
                None => chosen = Some(now),
                Some([x, y, width, height]) if chosen != Some(now) => {
                    let flags = SWP_NOACTIVATE | SWP_NOZORDER;
                    let _ = unsafe { SetWindowPos(window, None, x, y, width, height, flags) };
                }
                Some(_) => {}
            }
            dragged = false;
            if chosen != saved {
                saved = chosen;
                chosen.inspect(|&placement| save(placement));
            }
        }
        release_hotkeys();
        if let Ok(hook) = hook {
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
        WINDOW.store(0, Ordering::Relaxed);
        WATCHING.store(false, Ordering::SeqCst);
    });
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn reads_a_saved_placement_and_ignores_damaged_files() {
        let text = r#"{"x":-10,"y":20,"width":300,"height":500}"#;
        assert_eq!(parse(text), Some([-10, 20, 300, 500]));
        assert_eq!(parse(""), None);
        assert_eq!(parse("{}"), None);
        assert_eq!(parse(&text.replace("300", "0")), None);
    }
}
