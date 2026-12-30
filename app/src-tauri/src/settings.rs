//! What the user can change: shortcuts, Picture-in-Picture and what happens on
//! minimize. Kept in `config/settings.json`; a damaged file means the defaults.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{
        atomic::{AtomicU32, Ordering},
        RwLock,
    },
};

use serde::{Deserialize, Serialize};

/// Every action that can have a shortcut, with its default.
pub const DEFAULTS: [(&str, &str); 8] = [
    ("fullscreen", "F11"),
    ("standard", "Ctrl+Shift+T"),
    ("compact", "Ctrl+Shift+M"),
    ("floating", "Ctrl+Shift+F"),
    ("pip", "Ctrl+Shift+P"),
    ("settings", "Ctrl+Comma"),
    ("next", "Ctrl+Alt+PageDown"),
    ("previous", "Ctrl+Alt+PageUp"),
];

/// Editing and closing keys, which must keep their meaning in the page.
const RESERVED: [&str; 7] = [
    "Ctrl+A", "Ctrl+C", "Ctrl+V", "Ctrl+X", "Ctrl+Z", "Ctrl+Y", "Alt+F4",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnMinimize {
    #[default]
    Pause,
    Play,
}

/// Language of the app's own screens; TikTok keeps its own setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Follows the language of Windows.
    #[default]
    System,
    Vi,
    En,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Action to combination; an empty string means no shortcut.
    pub shortcuts: BTreeMap<String, String>,
    /// Change video with the wheel over the Picture-in-Picture window.
    pub pip_wheel: bool,
    /// Hold the "next" and "previous" combinations system-wide while it is open.
    pub pip_hotkeys: bool,
    pub on_minimize: OnMinimize,
    pub language: Language,
    /// Move to the next video when one has played through.
    pub auto_next: bool,
    /// Closing the window hides it in the tray instead of quitting.
    pub close_to_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcuts: DEFAULTS
                .iter()
                .map(|(action, keys)| (action.to_string(), keys.to_string()))
                .collect(),
            pip_wheel: true,
            pip_hotkeys: true,
            on_minimize: OnMinimize::Pause,
            language: Language::System,
            auto_next: false,
            close_to_tray: false,
        }
    }
}

/// A combination as Windows sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Virtual key code.
    pub key: u32,
}

fn key_code(name: &str) -> Option<u32> {
    let named = match name {
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "Insert" => 0x2D,
        "Comma" => 0xBC,
        "Period" => 0xBE,
        _ => 0,
    };
    if named != 0 {
        return Some(named);
    }
    match name.as_bytes() {
        [c @ (b'A'..=b'Z' | b'0'..=b'9')] => Some(u32::from(*c)),
        [b'F', ..] => {
            let number: u32 = name[1..].parse().ok()?;
            (1..=24).contains(&number).then_some(0x6F + number)
        }
        _ => None,
    }
}

/// Reads "Ctrl+Shift+P". A combination needs Ctrl or Alt unless it is a
/// function key, so that a shortcut never swallows ordinary typing.
pub fn parse_combo(text: &str) -> Option<Combo> {
    let mut parts = text.split('+').rev();
    let name = parts.next()?;
    let mut combo = Combo {
        ctrl: false,
        alt: false,
        shift: false,
        key: key_code(name)?,
    };
    for part in parts {
        match part {
            "Ctrl" => combo.ctrl = true,
            "Alt" => combo.alt = true,
            "Shift" => combo.shift = true,
            _ => return None,
        }
    }
    let function_key = (0x70..=0x87).contains(&combo.key);
    (function_key || combo.ctrl || combo.alt).then_some(combo)
}

/// The reason a set of shortcuts cannot be used, as `code:action[:other]`.
pub fn check(settings: &Settings) -> Result<(), String> {
    let mut used: HashMap<Combo, &str> = HashMap::new();
    for (action, keys) in &settings.shortcuts {
        if !DEFAULTS.iter().any(|(known, _)| known == action) {
            return Err(format!("unknown:{action}"));
        }
        if keys.is_empty() {
            continue;
        }
        if RESERVED.contains(&keys.as_str()) {
            return Err(format!("reserved:{action}"));
        }
        let Some(combo) = parse_combo(keys) else {
            return Err(format!("invalid:{action}"));
        };
        if let Some(other) = used.insert(combo, action) {
            return Err(format!("duplicate:{action}:{other}"));
        }
    }
    Ok(())
}

/// Missing values take their defaults; shortcuts that cannot work are all reset.
fn parse(text: &str) -> Settings {
    let mut settings: Settings = serde_json::from_str(text).unwrap_or_default();
    for (action, keys) in Settings::default().shortcuts {
        // A default that the user has given to another action stays unassigned.
        let taken = settings.shortcuts.values().any(|used| *used == keys);
        settings
            .shortcuts
            .entry(action)
            .or_insert(if taken { String::new() } else { keys });
    }
    if check(&settings).is_err() {
        settings.shortcuts = Settings::default().shortcuts;
    }
    settings
}

static CURRENT: RwLock<Option<Settings>> = RwLock::new(None);
/// Counts changes, so that a running watcher knows to read them again.
static REVISION: AtomicU32 = AtomicU32::new(0);

fn file() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(base.join("TOKORA-M0").join("config").join("settings.json"))
}

pub fn current() -> Settings {
    if let Some(settings) = CURRENT.read().expect("settings lock").as_ref() {
        return settings.clone();
    }
    let loaded = file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map_or_else(Settings::default, |text| parse(&text));
    CURRENT
        .write()
        .expect("settings lock")
        .get_or_insert(loaded)
        .clone()
}

pub fn revision() -> u32 {
    REVISION.load(Ordering::Relaxed)
}

/// Checks, writes and applies new settings.
pub fn store(settings: Settings) -> Result<(), String> {
    check(&settings)?;
    let path = file().ok_or("io:LOCALAPPDATA is not set")?;
    let text = serde_json::to_string_pretty(&settings).map_err(|e| format!("io:{e}"))?;
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, text))
        .map_err(|e| format!("io:{e}"))?;
    *CURRENT.write().expect("settings lock") = Some(settings);
    REVISION.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

/// The action bound to a combination.
pub fn action(combo: Combo) -> Option<&'static str> {
    let settings = current();
    DEFAULTS.iter().map(|(action, _)| *action).find(|action| {
        settings
            .shortcuts
            .get(*action)
            .and_then(|keys| parse_combo(keys))
            == Some(combo)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(action: &str, keys: &str) -> Settings {
        let mut settings = Settings::default();
        settings.shortcuts.insert(action.into(), keys.into());
        settings
    }

    #[test]
    fn reads_combinations_and_refuses_plain_typing_keys() {
        let combo = parse_combo("Ctrl+Alt+PageDown").unwrap();
        assert_eq!((combo.ctrl, combo.alt, combo.shift, combo.key), (true, true, false, 0x22));
        assert_eq!(parse_combo("F11").unwrap().key, 0x7A);
        assert_eq!(parse_combo("P"), None);
        assert_eq!(parse_combo("Shift+P"), None);
        assert_eq!(parse_combo("Ctrl+F99"), None);
        assert_eq!(parse_combo("Win+P"), None);
        assert_eq!(parse_combo(""), None);
    }

    #[test]
    fn refuses_duplicates_reserved_and_unknown_actions() {
        assert_eq!(check(&Settings::default()), Ok(()));
        assert_eq!(check(&with("pip", "")), Ok(()));
        assert_eq!(check(&with("pip", "F11")), Err("duplicate:pip:fullscreen".into()));
        assert_eq!(check(&with("pip", "Ctrl+C")), Err("reserved:pip".into()));
        assert_eq!(check(&with("pip", "Q")), Err("invalid:pip".into()));
        assert_eq!(check(&with("quit", "F2")), Err("unknown:quit".into()));
    }

    #[test]
    fn damaged_or_partial_files_give_defaults() {
        assert_eq!(parse(""), Settings::default());
        assert_eq!(parse("{}"), Settings::default());
        let partial = parse(r#"{"pipWheel":false,"onMinimize":"play","shortcuts":{"pip":"F11"}}"#);
        assert!(!partial.pip_wheel && partial.pip_hotkeys);
        assert_eq!(partial.on_minimize, OnMinimize::Play);
        assert_eq!(partial.language, Language::System);
        assert_eq!(parse(r#"{"language":"vi"}"#).language, Language::Vi);
        assert_eq!(partial.shortcuts["pip"], "F11");
        assert_eq!(partial.shortcuts["fullscreen"], "");
        let broken = parse(r#"{"shortcuts":{"pip":"nonsense"}}"#);
        assert_eq!(broken.shortcuts, Settings::default().shortcuts);
    }
}
