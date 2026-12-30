fn main() {
    // Declaring the app commands makes every one of them require an explicit
    // capability grant, so a webview without a capability can call none.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "ping",
            "navigate",
            "toggle_pip",
            "set_mode",
            "toggle_fullscreen",
            "open_settings",
            "get_settings",
            "save_settings",
            "reset_pip_placement",
            "set_sleep_timer",
            "get_sleep_timer",
        ]),
    ))
    .expect("failed to run tauri-build");
}
