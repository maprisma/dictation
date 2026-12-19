//! The overlay's settings, `$XDG_CONFIG_HOME/maprisma-dictation/settings.json` (a JSON object;
//! a missing or broken file or value falls back to the default). The overlay only reads them;
//! Maprisma Settings' Voice page (step 2) and the applet's settings page (Language, F12, Corners)
//! write them, keeping keys they don't know.
//!
//! | key | default | meaning |
//! |---|---|---|
//! | `language` | `system` | `system`, `en`, `de`, `fr`, `es`, `it`, `pt`, `nl` or `pl` |
//! | `corners` | `desktop` | `desktop`, `slight`, `rounded` or `square` (pill radius clamped 12–26 unless square) |
//! | `skin` | `native` | `native`, `synthwave`, `cozy`, `terminal`, `disco` or `zen` |
//! | `motion` | `desktop` | `desktop` (follow the desktop's reduced-motion setting), `full` or `reduced` |
//! | `listen` | `true` | start listening when the overlay opens |
//! | `end` | `silence` | how a tapped (toggle) session ends: `silence` or `release` |
//! | `screenshot_key` | `true` | F12 saves a picture of the overlay to ~/Pictures/Maprisma Dictation/ |
//! | `keyboard` | `on_demand` | layer-shell keyboard mode: `on_demand`, or `exclusive` for a compositor that doesn't focus the overlay |
//! | `actions` | `true` | the helper may propose desktop actions (docs/overlay.md "Actions"); false: answers only |
//! | `confirm_all` | `false` | every action waits for Enter (read-only weather lookups excepted) |
//! | `weather_location` | `""` | the place for "how is the weather" without one (empty: the time zone's city) |
//! | `speak_answers` | `false` | read answers aloud through maprisma-voice's `Speak` |

use serde_json::Value;

const FILE_MAX: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub language: String,
    pub corners: String,
    pub skin: String,
    pub motion: Motion,
    pub listen: bool,
    pub end_silence: bool,
    pub screenshot_key: bool,
    pub keyboard_exclusive: bool,
    pub actions: bool,
    pub confirm_all: bool,
    pub weather_location: String,
    pub speak_answers: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Desktop,
    Full,
    Reduced,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: "system".into(),
            corners: "desktop".into(),
            skin: maprisma_kit::skin::FOLLOW.into(),
            motion: Motion::Desktop,
            listen: true,
            end_silence: true,
            screenshot_key: true,
            keyboard_exclusive: false,
            actions: true,
            confirm_all: false,
            weather_location: String::new(),
            speak_answers: false,
        }
    }
}

pub fn parse(bytes: &[u8]) -> Settings {
    let mut s = Settings::default();
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) else { return s };
    let text = |k: &str| map.get(k).and_then(Value::as_str);
    if let Some(l) = text("language").filter(|l| *l == "system" || maprisma_voice::i18n::LANGUAGES.iter().any(|(c, _)| c == l)) {
        s.language = l.into();
    }
    if let Some(c) = text("corners") {
        s.corners = maprisma_kit::corners::normalize(c).into();
    }
    s.skin = maprisma_kit::skin::normalize_app(text(maprisma_kit::skin::KEY)).into();
    s.motion = match text("motion") {
        Some("full") => Motion::Full,
        Some("reduced") => Motion::Reduced,
        _ => Motion::Desktop,
    };
    if let Some(b) = map.get("listen").and_then(Value::as_bool) {
        s.listen = b;
    }
    if let Some(e) = text("end") {
        s.end_silence = e != "release";
    }
    if let Some(b) = map.get("screenshot_key").and_then(Value::as_bool) {
        s.screenshot_key = b;
    }
    s.keyboard_exclusive = text("keyboard") == Some("exclusive");
    let flag = |k: &str, d: bool| map.get(k).and_then(Value::as_bool).unwrap_or(d);
    s.actions = flag("actions", s.actions);
    s.confirm_all = flag("confirm_all", s.confirm_all);
    s.speak_answers = flag("speak_answers", s.speak_answers);
    if let Some(place) = text("weather_location").map(str::trim).filter(|p| p.chars().count() <= 100 && !p.chars().any(char::is_control)) {
        s.weather_location = place.into();
    }
    s
}

pub fn read() -> Settings {
    use std::io::Read;
    let mut bytes = vec![];
    match std::fs::File::open(crate::paths::settings_file()).and_then(|f| f.take(FILE_MAX + 1).read_to_end(&mut bytes)) {
        Ok(_) if bytes.len() as u64 <= FILE_MAX => parse(&bytes),
        _ => Settings::default(),
    }
}

/// `object` with `key` set to `Some(value)` or removed on `None` (every other key kept; anything
/// but an object starts as `{}`).
pub fn with_key_opt(bytes: &[u8], key: &str, value: Option<Value>) -> Value {
    let mut object = match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(o)) => o,
        _ => serde_json::Map::new(),
    };
    match value {
        Some(v) => {
            object.insert(key.into(), v);
        }
        None => {
            object.remove(key);
        }
    }
    Value::Object(object)
}

/// `object` with `key` set to `value` (every other key kept; anything but an object starts as `{}`).
pub fn with_key(bytes: &[u8], key: &str, value: Value) -> Value {
    with_key_opt(bytes, key, Some(value))
}

/// Sets (`Some`) or removes (`None`) one key in the settings file (read–modify–write, atomic,
/// 0700 folder, 0600 file).
pub fn set_opt(key: &str, value: Option<Value>) -> std::io::Result<()> {
    use std::io::Read;
    let path = crate::paths::settings_file();
    let mut bytes = vec![];
    if let Ok(f) = std::fs::File::open(&path) {
        let _ = f.take(FILE_MAX + 1).read_to_end(&mut bytes);
    }
    // Never replace a file too big to read whole (its other keys would be lost).
    if bytes.len() as u64 > FILE_MAX {
        return Err(std::io::Error::other("the settings file is too large"));
    }
    maprisma_voice::paths::private_dir(path.parent().unwrap())?;
    let mut out = serde_json::to_vec_pretty(&with_key_opt(&bytes, key, value))?;
    out.push(b'\n');
    maprisma_voice::paths::write_atomic(&path, &out, 0o600)
}

/// Sets one key in the settings file (read–modify–write, atomic, 0700 folder, 0600 file).
pub fn set(key: &str, value: Value) -> std::io::Result<()> {
    set_opt(key, Some(value))
}

/// Whether the desktop asks for less motion: Plasma's animation speed at 0 (kdeglobals
/// `[KDE] AnimationDurationFactor=0`), Hyprland's `animations:enabled` off, GNOME/GTK's
/// `enable-animations` off (also read by COSMIC apps through gsettings when present).
pub fn desktop_reduces_motion(desktop: maprisma_kit::look::Desktop) -> bool {
    use maprisma_kit::look::Desktop;
    match desktop {
        Desktop::Kde => {
            let file = crate::paths::config_root().join("kdeglobals");
            std::fs::read_to_string(file).is_ok_and(|t| kde_reduces_motion(&t))
        }
        Desktop::Hyprland => {
            let out = std::process::Command::new("hyprctl")
                .args(["-j", "getoption", "animations:enabled"])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output();
            out.ok()
                .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
                .and_then(|v| v["int"].as_i64())
                .is_some_and(|v| v == 0)
        }
        Desktop::Cosmic | Desktop::Other => {
            let out = std::process::Command::new("gsettings")
                .args(["get", "org.gnome.desktop.interface", "enable-animations"])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output();
            out.ok().is_some_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "false")
        }
    }
}

pub fn kde_reduces_motion(kdeglobals: &str) -> bool {
    let mut group = "";
    for line in kdeglobals.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            group = &line[1..line.len() - 1];
        } else if group == "KDE" {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "AnimationDurationFactor" {
                    return v.trim().parse::<f32>().is_ok_and(|f| f <= 0.0);
                }
            }
        }
    }
    false
}

/// Reduced motion in effect.
pub fn reduced_motion(setting: Motion, desktop: impl FnOnce() -> bool) -> bool {
    match setting {
        Motion::Full => false,
        Motion::Reduced => true,
        Motion::Desktop => desktop(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_broken_values() {
        assert_eq!(parse(b""), Settings::default());
        assert_eq!(parse(b"[1]"), Settings::default());
        let s = parse(br#"{"language": "de", "corners": "square", "skin": "synthwave", "motion": "reduced", "listen": false, "end": "release", "screenshot_key": false, "keyboard": "exclusive", "other": 1,
            "actions": false, "confirm_all": true, "weather_location": " Hamburg ", "speak_answers": true}"#);
        assert_eq!(
            s,
            Settings {
                language: "de".into(),
                corners: "square".into(),
                skin: "synthwave".into(),
                motion: Motion::Reduced,
                listen: false,
                end_silence: false,
                screenshot_key: false,
                keyboard_exclusive: true,
                actions: false,
                confirm_all: true,
                weather_location: "Hamburg".into(),
                speak_answers: true
            }
        );
        let s = parse(br#"{"language": "xx", "corners": "bogus", "skin": "bogus", "motion": 3, "listen": "no", "actions": "no", "speak_answers": 1, "weather_location": 5}"#);
        assert_eq!(s, Settings { skin: "native".into(), ..Settings::default() });
    }

    #[test]
    fn one_key_changes_the_rest_stays() {
        let v = with_key(br#"{"corners": "square", "other": 1}"#, "language", Value::from("de"));
        assert_eq!(v, serde_json::json!({"corners": "square", "other": 1, "language": "de"}));
        assert_eq!(with_key(b"[1]", "screenshot_key", Value::from(false)), serde_json::json!({"screenshot_key": false}));
        assert_eq!(parse(&serde_json::to_vec(&v).unwrap()).language, "de");
        let cleared = with_key_opt(br#"{"skin": "disco", "other": 1}"#, "skin", None);
        assert_eq!(cleared, serde_json::json!({"other": 1}));
    }

    #[test]
    fn reduced_motion_choices() {
        assert!(kde_reduces_motion("[General]\nx=1\n[KDE]\nAnimationDurationFactor=0\n"));
        assert!(!kde_reduces_motion("[KDE]\nAnimationDurationFactor=0.5\n"));
        assert!(!kde_reduces_motion("[General]\nAnimationDurationFactor=0\n"));
        assert!(!kde_reduces_motion(""));
        assert!(reduced_motion(Motion::Desktop, || true));
        assert!(!reduced_motion(Motion::Full, || true));
        assert!(reduced_motion(Motion::Reduced, || false));
    }
}
