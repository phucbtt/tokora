#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod keys;
mod pip_window;
mod settings;
mod settings_window;
mod sleep;
mod tray;
mod state;
mod webview;
mod window;

#[tauri::command]
fn ping(webview: tauri::Webview, from: String) -> &'static str {
    println!("[ipc] ping allowed webview={} from={from}", webview.label());
    "pong"
}

fn main() {
    let mut builder = tauri::Builder::default();
    // A second start brings back the running app, which may be in the tray.
    // Test runs have their own profile and must stay separate.
    if std::env::var_os("TOKORA_M0_TEST_URL").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| tray::show_main(app)));
    }
    builder
        .invoke_handler(tauri::generate_handler![
            ping,
            webview::navigate,
            webview::toggle_pip,
            window::set_mode,
            window::toggle_fullscreen,
            settings_window::open_settings,
            settings_window::get_settings,
            settings_window::save_settings,
            settings_window::reset_pip_placement,
            sleep::set_sleep_timer,
            sleep::get_sleep_timer
        ])
        .manage(state::Mode(std::sync::Mutex::new("standard")))
        .setup(|app| {
            window::create(app.handle())?;
            Ok(tray::create(app.handle())?)
        })
        .run(tauri::generate_context!())
        .expect("failed to run TOKORA M0");
}
