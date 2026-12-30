//! App shortcuts, read natively from WebView2 so that nothing is injected into
//! the page and no global hook is registered.

use tauri::{AppHandle, Manager, Webview};
use webview2_com::{
    AcceleratorKeyPressedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    },
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};

use crate::{
    settings::{self, Combo},
    settings_window, webview,
    window::{apply_mode, flip_fullscreen, MAIN},
};

/// The action bound to the keys held together with `key`.
fn shortcut(key: u32) -> Option<&'static str> {
    let down = |vk: u16| unsafe { GetKeyState(i32::from(vk)) < 0 };
    settings::action(Combo {
        ctrl: down(VK_CONTROL.0),
        alt: down(VK_MENU.0),
        shift: down(VK_SHIFT.0),
        key,
    })
}

/// Next and previous act on the small window; `pip_window` holds them
/// system-wide, so inside the app they only matter when that is turned off.
fn run(app: &AppHandle, action: &str) -> tauri::Result<()> {
    let Some(window) = app.get_window(MAIN) else {
        return Ok(());
    };
    let remote = app.get_webview(webview::REMOTE);
    match action {
        "fullscreen" => flip_fullscreen(&window),
        "standard" | "compact" | "floating" => apply_mode(&window, action),
        "settings" => settings_window::open(app),
        "pip" => remote.map_or(Ok(()), |view| webview::toggle_picture_in_picture(&view)),
        "next" | "previous" => {
            remote.map_or(Ok(()), |view| webview::step_feed(&view, Some(action == "next")))
        }
        _ => Ok(()),
    }
}

pub fn install(webview: &Webview) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |platform| {
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            let mut key = 0u32;
            unsafe {
                args.KeyEventKind(&mut kind)?;
                args.VirtualKey(&mut key)?;
            }
            // Combinations with Alt arrive as system keys.
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }
            let Some(action) = shortcut(key) else {
                return Ok(());
            };
            unsafe { args.SetHandled(true)? };
            // Run after this callback returns: resizing from inside it re-enters WebView2.
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(error) = run(&app, action) {
                    eprintln!("[keys] {action} failed: {error}");
                }
            });
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            if let Err(error) = platform
                .controller()
                .add_AcceleratorKeyPressed(&handler, &mut token)
            {
                eprintln!("[keys] shortcuts unavailable: {error}");
            }
        }
    })
}
