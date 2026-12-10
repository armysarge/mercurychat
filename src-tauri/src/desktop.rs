//! This computer (A1, docs/superpowers/specs/2026-12-09-start-with-computer-and-tray-design.md):
//! the window's behaviour that belongs to the desktop, not the station:
//! starting in the background after an autostart, and closing to the tray.
//! Whether MercuryChat starts at sign-in is the OS's own record (the autostart
//! plugin), not kept here.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE: &str = "desktop.json";
/// A larger file is not ours: it is ignored (the defaults apply).
const MAX_BYTES: u64 = 4096;
/// The argument an autostart launch carries (tauri-plugin-autostart).
pub const AUTOSTART_ARG: &str = "--autostart";
/// The longest tray text accepted, in characters.
const MAX_TEXT: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DesktopPrefs {
    /// After an autostart, stay in the tray with no window.
    pub background: bool,
    /// The close button hides the window instead of quitting.
    pub close_to_tray: bool,
    /// The one "still running in the tray" notice has been given.
    pub told_hidden: bool,
    /// Look for a new version once a day (U1): on unless turned off, also in
    /// a file saved before updates existed.
    pub check_updates: bool,
}

impl Default for DesktopPrefs {
    fn default() -> DesktopPrefs {
        DesktopPrefs { background: false, close_to_tray: false, told_hidden: false, check_updates: true }
    }
}

/// The saved preferences; a missing, oversized or corrupt file is the defaults.
pub fn load(dir: &Path) -> DesktopPrefs {
    let path = dir.join(FILE);
    let fits = std::fs::metadata(&path).map(|m| m.len() <= MAX_BYTES).unwrap_or(false);
    let read = fits.then(|| std::fs::read_to_string(&path).ok()).flatten();
    read.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Write atomically (temp file, then rename).
pub fn save(dir: &Path, prefs: &DesktopPrefs) -> Result<(), String> {
    let text = serde_json::to_string(prefs).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| format!("cannot save the settings for this computer: {e}"))?;
    std::fs::rename(&tmp, dir.join(FILE)).map_err(|e| format!("cannot save the settings for this computer: {e}"))
}

/// Start with no window: only an autostart launch, and only when asked to.
/// A launch by hand always shows the window.
pub fn start_hidden(args: &[String], prefs: &DesktopPrefs) -> bool {
    prefs.background && args.iter().any(|a| a == AUTOSTART_ARG)
}

#[derive(Debug, PartialEq)]
pub enum CloseAction {
    Quit,
    Hide,
}

/// What the window's close button (or Alt+F4) does.
pub fn on_close(prefs: &DesktopPrefs) -> CloseAction {
    if prefs.close_to_tray {
        CloseAction::Hide
    } else {
        CloseAction::Quit
    }
}

/// The tray's words, in the window's language (the window sends them).
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TrayText {
    pub tooltip: String,
    pub show: String,
    pub quit: String,
    /// The one notice when the window first goes to the tray.
    pub hidden_title: String,
    pub hidden_body: String,
}

/// The tray text the window last sent, for the hidden notice.
#[derive(Default)]
pub struct TrayTextState(std::sync::Mutex<Option<TrayText>>);

impl TrayTextState {
    pub fn get(&self) -> Option<TrayText> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn set(&self, text: TrayText) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
    }
}

impl TrayText {
    pub fn check(&self) -> Result<(), String> {
        for (name, v) in [
            ("tooltip", &self.tooltip),
            ("show", &self.show),
            ("quit", &self.quit),
            ("hiddenTitle", &self.hidden_title),
            ("hiddenBody", &self.hidden_body),
        ] {
            if v.trim().is_empty() {
                return Err(format!("the tray's {name} is empty"));
            }
            if v.chars().count() > MAX_TEXT {
                return Err(format!("the tray's {name} is longer than {MAX_TEXT} characters"));
            }
            if v.chars().any(char::is_control) {
                return Err(format!("the tray's {name} has a control character"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefs(background: bool, close_to_tray: bool) -> DesktopPrefs {
        DesktopPrefs { background, close_to_tray, ..DesktopPrefs::default() }
    }

    #[test]
    fn update_checks_are_on_by_default() {
        assert!(DesktopPrefs::default().check_updates);
        // A file saved before updates existed (A1) has no such key: on.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), r#"{"background":false,"closeToTray":true,"toldHidden":true}"#).unwrap();
        let p = load(dir.path());
        assert!(p.check_updates && p.close_to_tray && p.told_hidden);
        // Turned off, it stays off.
        save(dir.path(), &DesktopPrefs { check_updates: false, ..p }).unwrap();
        assert!(!load(dir.path()).check_updates);
    }

    #[test]
    fn defaults_are_all_off() {
        let d = DesktopPrefs::default();
        assert!(!d.background && !d.close_to_tray && !d.told_hidden);
        assert_eq!(on_close(&d), CloseAction::Quit);
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let p = prefs(true, true);
        save(dir.path(), &p).unwrap();
        assert_eq!(load(dir.path()), p);
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(text.contains("\"closeToTray\":true"), "{text}");
    }

    #[test]
    fn bad_or_huge_file_is_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), DesktopPrefs::default());
        std::fs::write(dir.path().join(FILE), "{not json").unwrap();
        assert_eq!(load(dir.path()), DesktopPrefs::default());
        std::fs::write(dir.path().join(FILE), format!("{{\"background\":true,\"x\":\"{}\"}}", "a".repeat(5000)))
            .unwrap();
        assert_eq!(load(dir.path()), DesktopPrefs::default());
        std::fs::write(dir.path().join(FILE), "{\"background\":true}").unwrap();
        assert_eq!(load(dir.path()), prefs(true, false));
    }

    #[test]
    fn hidden_only_on_autostart_with_background() {
        let auto: Vec<String> = vec!["mc".into(), AUTOSTART_ARG.into()];
        let plain: Vec<String> = vec!["mc".into()];
        assert!(start_hidden(&auto, &prefs(true, false)));
        assert!(!start_hidden(&auto, &prefs(false, false)));
        assert!(!start_hidden(&plain, &prefs(true, false)));
    }

    #[test]
    fn close_to_tray_hides() {
        assert_eq!(on_close(&prefs(false, true)), CloseAction::Hide);
    }

    #[test]
    fn tray_text_is_checked() {
        let ok = TrayText {
            tooltip: "MercuryChat · ZS6ABC · Answering calls".into(),
            show: "Show MercuryChat".into(),
            quit: "Quit MercuryChat".into(),
            hidden_title: "MercuryChat is still running".into(),
            hidden_body: "It is in the tray.".into(),
        };
        assert!(ok.check().is_ok());
        assert!(TrayText { quit: "  ".into(), ..ok.clone() }.check().is_err());
        assert!(TrayText { tooltip: "x".repeat(201), ..ok.clone() }.check().is_err());
        assert!(TrayText { tooltip: "é".repeat(200), ..ok.clone() }.check().is_ok());
        assert!(TrayText { show: "Show\nit".into(), ..ok.clone() }.check().is_err());
    }
}
