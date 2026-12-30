//! The isolated remote webview: profile, navigation policy and history.

use std::path::PathBuf;

use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, ExecuteScriptCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    },
};
use windows::core::{w, Interface, HSTRING};

use tauri::{
    webview::{NewWindowResponse, PageLoadEvent}, AppHandle, Manager, Url, Webview, WebviewBuilder, WebviewUrl, Wry,
};

use crate::settings::{self, Language, OnMinimize};

pub const REMOTE: &str = "tiktok";
const HOME: &str = "https://www.tiktok.com/";

/// Hosts (and their subdomains) allowed to load inside the app: TikTok itself
/// plus the providers of its web login flows. Candidate list, pending evidence.
const TRUSTED_HOSTS: &[&str] = &[
    "tiktok.com",
    "accounts.google.com",
    "appleid.apple.com",
    "facebook.com",
    "api.twitter.com",
    "x.com",
    "access.line.me",
    "kauth.kakao.com",
    "accounts.kakao.com",
];

/// M0 profile, kept apart from any future production profile. Both webviews
/// share it so that WebView2 runs one browser and GPU process instead of two;
/// each still has its own renderer and IPC permissions.
pub fn profile_dir() -> tauri::Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| std::io::Error::other("LOCALAPPDATA is not set"))?;
    Ok(base.join("TOKORA-M0").join("webview").join("default"))
}

/// Override for the controlled IPC test page (M0-T08). Loopback only, so the
/// variable cannot point the app at an arbitrary site.
fn test_url() -> Option<Url> {
    let url = Url::parse(&std::env::var("TOKORA_M0_TEST_URL").ok()?).ok()?;
    (url.scheme() == "http" && url.host_str() == Some("127.0.0.1")).then_some(url)
}

fn is_trusted(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str().is_some_and(|host| {
            TRUSTED_HOSTS.iter().any(|trusted| {
                host == *trusted
                    || host
                        .strip_suffix(trusted)
                        .is_some_and(|rest| rest.ends_with('.'))
            })
        })
}

/// Hands a web link to the default browser. Other schemes are dropped.
fn open_external(url: &Url) {
    if matches!(url.scheme(), "http" | "https") {
        // Passed as a single argument; no command shell is involved.
        let _ = std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url.as_str()])
            .spawn();
    }
}

/// Asks TikTok for a language through the `lang` parameter of its own links.
fn with_language(mut url: Url, language: Language) -> Url {
    let code = match language {
        Language::System => return url, // TikTok decides
        Language::Vi => "vi-VN",
        Language::En => "en",
    };
    let others: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| key != "lang")
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(others)
        .append_pair("lang", code);
    url
}

/// Whether the page is one that takes the parameter: not, say, a login provider.
fn is_tiktok(url: &Url) -> bool {
    let tiktok = url
        .host_str()
        .is_some_and(|host| host == "tiktok.com" || host.ends_with(".tiktok.com"));
    tiktok || test_url().is_some_and(|test| test.origin() == url.origin())
}

/// Loads the current page again in another language.
pub fn set_language(webview: &Webview, language: Language) -> tauri::Result<()> {
    let url = webview.url()?;
    if is_tiktok(&url) {
        webview.navigate(with_language(url, language))?;
    }
    Ok(())
}

pub fn remote_builder(_app: &AppHandle) -> tauri::Result<WebviewBuilder<Wry>> {
    let test = test_url();
    let test_origin = test.as_ref().map(Url::origin);
    let start = test.unwrap_or_else(|| Url::parse(HOME).expect("valid home URL"));
    let start = with_language(start, settings::current().language);

    Ok(WebviewBuilder::new(REMOTE, WebviewUrl::External(start))
        .data_directory(profile_dir()?)
        .background_color(crate::window::BACKGROUND)
        .initialization_script(include_str!("narrow.js"))
        .initialization_script(include_str!("feed.js"))
        .on_page_load(|webview, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished) {
                apply_auto_next(&webview);
            }
        })
        .on_navigation(move |url| {
            let allowed = is_trusted(url)
                || url.as_str() == "about:blank"
                || test_origin.as_ref() == Some(&url.origin());
            if !allowed {
                // Host only: full URLs may carry identifiers or tokens.
                println!(
                    "[nav] blocked in app: {}://{}",
                    url.scheme(),
                    url.host_str().unwrap_or("")
                );
                open_external(url);
            }
            allowed
        })
        .on_new_window(|url, _features| {
            // Login popups need window.opener, so they stay in WebView2.
            if is_trusted(&url) || url.as_str() == "about:blank" {
                NewWindowResponse::Allow
            } else {
                open_external(&url);
                NewWindowResponse::Deny
            }
        }))
}

fn remote(app: &AppHandle) -> Result<Webview, String> {
    app.get_webview(REMOTE)
        .ok_or_else(|| "remote webview is missing".to_string())
}

/// Asks WebView2 to trim memory while nobody is looking. The page keeps running.
pub fn set_low_memory(webview: &Webview, low: bool) {
    let _ = webview.with_webview(move |platform| unsafe {
        if let Ok(core) = platform.controller().CoreWebView2() {
            apply_memory_level(&core, low);
        }
    });
}

fn apply_memory_level(core: &ICoreWebView2, low: bool) {
    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    // Older WebView2 runtimes lack this interface; then nothing changes.
    if let Ok(core) = core.cast::<ICoreWebView2_19>() {
        let _ = unsafe { core.SetMemoryUsageTargetLevel(level) };
    }
}

/// On minimize, pauses what is playing and trims memory, unless the user is
/// watching in Picture-in-Picture or chose to keep playing. On restore, resumes only what was paused here.
pub fn set_minimized(webview: &Webview, minimized: bool) {
    // The script's value says whether the page may now save memory.
    let keep_playing = settings::current().on_minimize == OnMinimize::Play;
    let script = if minimized && keep_playing {
        "false"
    } else if minimized {
        r#"(() => {
             if (document.pictureInPictureElement) return false;
             for (const m of document.querySelectorAll("video, audio"))
               if (!m.paused) { m.pause(); m.dataset.tokoraResume = "1"; }
             return true;
           })()"#
    } else {
        r#"(() => {
             for (const m of document.querySelectorAll("[data-tokora-resume]"))
               { delete m.dataset.tokoraResume; m.play().catch(() => {}); }
             return false;
           })()"#
    };
    let result = webview.with_webview(move |platform| unsafe {
        let Ok(core) = platform.controller().CoreWebView2() else {
            return;
        };
        let target = core.clone();
        let done = ExecuteScriptCompletedHandler::create(Box::new(move |_, value| {
            apply_memory_level(&target, value == "true");
            Ok(())
        }));
        if let Err(error) = core.ExecuteScript(&HSTRING::from(script), &done) {
            eprintln!("[media] pause state not applied: {error}");
        }
    });
    if let Err(error) = result {
        eprintln!("[media] pause state not applied: {error}");
    }
}

/// Evaluates a script through DevTools, with a user gesture, and hands over the
/// browser process id and the script's string result or error name.
fn evaluate(
    webview: &Webview,
    expression: &str,
    then: impl FnOnce(u32, Option<&str>) + Send + 'static,
) -> tauri::Result<()> {
    let params = serde_json::json!({
        "expression": expression,
        "userGesture": true,
        "awaitPromise": true,
        "returnByValue": true,
    })
    .to_string();
    webview.with_webview(move |platform| unsafe {
        let Ok(core) = platform.controller().CoreWebView2() else {
            return;
        };
        let mut browser = 0u32;
        let _ = core.BrowserProcessId(&mut browser);
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |_, reply| {
            // Only the script's own status or error name, never page content.
            let reply: serde_json::Value = serde_json::from_str(&reply).unwrap_or_default();
            let status = reply["result"]["value"]
                .as_str()
                .or_else(|| reply["exceptionDetails"]["exception"]["className"].as_str());
            then(browser, status);
            Ok(())
        }));
        if let Err(error) = core.CallDevToolsProtocolMethod(
            w!("Runtime.evaluate"),
            &HSTRING::from(params),
            &done,
        ) {
            eprintln!("[pip] unavailable: {error}");
        }
    })
}

/// Opens or closes Picture-in-Picture. It goes through DevTools because the page
/// only allows it on a user gesture, which a plain script call does not carry.
pub fn toggle_picture_in_picture(webview: &Webview) -> tauri::Result<()> {
    let page = webview.clone();
    evaluate(webview, include_str!("pip.js"), move |browser, status| {
        println!("[pip] {}", status.unwrap_or("failed"));
        if status == Some("opened") && browser != 0 {
            crate::pip_window::watch(browser, move |action| {
                let _ = step_feed(&page, action);
            });
        }
    })
}

/// Moves the feed for the small window: `Some(true)` is the next video. `None`
/// only puts its buttons back, in case the site has taken them over.
pub fn step_feed(page: &Webview, action: Option<bool>) -> tauri::Result<()> {
    let expression = match action {
        Some(forward) => format!("window.__tokoraPip?.step({forward})"),
        None => "window.__tokoraPip?.report()".into(),
    };
    let result = evaluate(page, &expression, |_, status| {
        if let Some(status) = status {
            crate::pip_window::log(status);
        }
    });
    result.inspect_err(|error| eprintln!("[pip] step failed: {error}"))
}

#[tauri::command]
pub async fn toggle_pip(app: AppHandle) -> Result<(), String> {
    toggle_picture_in_picture(&remote(&app)?).map_err(|e| e.to_string())
}

/// Tells the page whether to move on by itself.
pub fn apply_auto_next(webview: &Webview) {
    let on = settings::current().auto_next;
    run(webview, &format!("window.__tokoraFeed && (window.__tokoraFeed.autoNext = {on})"));
}

/// Pauses everything, for good: restoring the window does not resume it.
pub fn stop_media(webview: &Webview) {
    run(
        webview,
        r#"for (const m of document.querySelectorAll("video, audio"))
             { m.pause(); delete m.dataset.tokoraResume; }"#,
    );
}

/// Pauses what is playing; if nothing is, resumes it.
pub fn toggle_media(webview: &Webview) {
    run(
        webview,
        r#"(() => {
             const all = [...document.querySelectorAll("video, audio")];
             const playing = all.filter((m) => !m.paused);
             for (const m of playing) { m.pause(); m.dataset.tokoraPaused = "1"; }
             if (playing.length) return;
             const chosen = document.pictureInPictureElement
               ?? all.find((m) => m.dataset.tokoraPaused || m.dataset.tokoraResume);
             for (const m of all) { delete m.dataset.tokoraPaused; delete m.dataset.tokoraResume; }
             chosen?.play().catch(() => {});
           })()"#,
    );
}

fn run(webview: &Webview, script: &str) {
    if let Err(error) = webview.eval(script) {
        eprintln!("[page] script not run: {error}");
    }
}

pub fn history(webview: &Webview, back: bool) -> tauri::Result<()> {
    webview.with_webview(move |platform| unsafe {
        if let Ok(core) = platform.controller().CoreWebView2() {
            let _ = if back { core.GoBack() } else { core.GoForward() };
        }
    })
}

#[tauri::command]
pub async fn navigate(app: AppHandle, action: String) -> Result<(), String> {
    let webview = remote(&app)?;
    match action.as_str() {
        "back" => history(&webview, true),
        "forward" => history(&webview, false),
        "reload" => webview.reload(),
        "home" => webview.navigate(with_language(
            Url::parse(HOME).expect("valid home URL"),
            settings::current().language,
        )),
        _ => return Err("unknown action".into()),
    }
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trusted(url: &str) -> bool {
        is_trusted(&Url::parse(url).unwrap())
    }

    #[test]
    fn allows_tiktok_and_subdomains() {
        assert!(trusted("https://www.tiktok.com/@someone"));
        assert!(trusted("https://tiktok.com/"));
        assert!(trusted("https://accounts.google.com/o/oauth2/auth"));
    }

    #[test]
    fn adds_the_language_and_replaces_an_older_one() {
        let page = |url: &str, language| with_language(Url::parse(url).unwrap(), language).to_string();
        let home = "https://www.tiktok.com/";
        assert_eq!(page(home, Language::Vi), "https://www.tiktok.com/?lang=vi-VN");
        assert_eq!(page(home, Language::System), home);
        assert_eq!(
            page("https://www.tiktok.com/search?q=a+b&lang=vi-VN", Language::En),
            "https://www.tiktok.com/search?q=a+b&lang=en"
        );
    }

    #[test]
    fn rejects_lookalikes_and_bad_schemes() {
        assert!(!trusted("https://eviltiktok.com/"));
        assert!(!trusted("https://tiktok.com.evil.example/"));
        assert!(!trusted("https://tiktok.com@evil.example/"));
        assert!(!trusted("http://www.tiktok.com/"));
        assert!(!trusted("file:///C:/Windows/win.ini"));
        assert!(!trusted("https://www.google.com/"));
    }
}
