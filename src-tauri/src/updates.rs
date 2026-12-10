//! Updates (U1, docs/superpowers/plans/2026-12-09-updater.md): MercuryChat
//! asks GitHub once a day whether a newer signed release is out, unless the
//! operator turned it off (Settings → Updates). The request carries nothing
//! about the station. On Windows a newer version is downloaded and checked
//! against the owner's key, then installed only on "Install now" or at quit,
//! and only when the core says the station is idle. On Linux it is a notice.
//!
//! The shell makes the request, so the window's CSP is unchanged. What the
//! window sees is an [`UpdateStatus`], also sent as the `update-status` event.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

pub const FILE: &str = "updates.json";
pub const EVENT: &str = "update-status";
/// A larger file is not ours: it is ignored.
const MAX_BYTES: u64 = 4096;
/// The least time between two automatic checks.
const EVERY_HOURS: i64 = 24;
/// The first automatic check waits for the station to settle after start-up.
const FIRST_AFTER: Duration = Duration::from_secs(30);
/// How often the background task looks whether a check is due.
const LOOK_EVERY: Duration = Duration::from_secs(60 * 60);
/// The check asks for a small latest.json.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// The download is the whole installer (11 MB for beta.3): the plugin's
/// timeout covers the full transfer, so it must suit a slow line too
/// (about 50 kbit/s here).
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// The start of Install now's error when the installer did not start after
/// the core stopped; the window words it (updates.ts `coreStoppedReason`).
pub const STOPPED_PREFIX: &str = "updates.coreStopped:";

/// Whether an automatic check is due: on, and none in the last 24 hours. A
/// last check in the future (the clock moved back) counts as long ago.
pub fn due(last: Option<DateTime<Utc>>, now: DateTime<Utc>, enabled: bool) -> bool {
    if !enabled {
        return false;
    }
    match last {
        None => true,
        Some(t) if t > now => true,
        Some(t) => now - t >= chrono::Duration::hours(EVERY_HOURS),
    }
}

/// Whether `offered` is a newer version than `current`, by semantic
/// versioning (a pre-release sorts before its release, beta.3 after beta.2).
/// Anything that is not a version is not newer.
pub fn newer(current: &str, offered: &str) -> bool {
    match (
        semver::Version::parse(current.trim_start_matches('v')),
        semver::Version::parse(offered.trim_start_matches('v')),
    ) {
        (Ok(c), Ok(o)) => o > c,
        _ => false,
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Ready,
    Failed,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    /// The running version.
    pub current: String,
    pub state: State,
    /// The version on offer (available, downloading, ready).
    pub version: Option<String>,
    pub last_check_utc: Option<String>,
    /// This build installs updates itself (Windows); elsewhere it is a notice.
    pub can_install: bool,
    /// Automatic checks are on (Settings → Updates).
    pub enabled: bool,
    /// Why the last check or download failed, in the plugin's words.
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    last_check_utc: Option<String>,
}

fn load_saved(dir: &Path) -> Saved {
    let path = dir.join(FILE);
    let fits = std::fs::metadata(&path).map(|m| m.len() <= MAX_BYTES).unwrap_or(false);
    let read = fits.then(|| std::fs::read_to_string(&path).ok()).flatten();
    read.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_saved(dir: &Path, saved: &Saved) {
    let Ok(text) = serde_json::to_string(saved) else { return };
    let tmp = dir.join(format!("{FILE}.tmp"));
    if std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, dir.join(FILE))).is_err() {
        tracing::warn!("could not save the last update check");
    }
}

fn parse_utc(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|t| t.with_timezone(&Utc))
}

/// The updater's state, managed by Tauri.
pub struct Updates {
    dir: PathBuf,
    inner: Mutex<Inner>,
    /// The installer's hook has stopped the core (set just before it starts).
    core_stopped: AtomicBool,
}

struct Inner {
    status: UpdateStatus,
    /// A downloaded, verified update waiting to be installed (Windows).
    ready: Option<(Update, Vec<u8>)>,
}

impl Updates {
    pub fn new(dir: PathBuf, current: String, enabled: bool) -> Updates {
        let saved = load_saved(&dir);
        let status = UpdateStatus {
            current,
            state: State::Idle,
            version: None,
            last_check_utc: saved.last_check_utc,
            can_install: cfg!(target_os = "windows"),
            enabled,
            error: None,
        };
        Updates { dir, inner: Mutex::new(Inner { status, ready: None }), core_stopped: AtomicBool::new(false) }
    }

    pub fn status(&self) -> UpdateStatus {
        self.inner.lock().unwrap().status.clone()
    }

    pub fn has_ready(&self) -> bool {
        self.inner.lock().unwrap().ready.is_some()
    }

    fn take_ready(&self) -> Option<(Update, Vec<u8>)> {
        self.inner.lock().unwrap().ready.take()
    }

    fn set_ready(&self, ready: Option<(Update, Vec<u8>)>) {
        self.inner.lock().unwrap().ready = ready;
    }

    /// Start a check unless one is running or an update is downloaded:
    /// tested and set under one lock, so two never run at once.
    fn begin_check(&self, app: &AppHandle) -> Option<UpdateStatus> {
        let status = {
            let mut inner = self.inner.lock().unwrap();
            if matches!(inner.status.state, State::Checking | State::Downloading | State::Ready) {
                return None;
            }
            inner.status.state = State::Checking;
            inner.status.error = None;
            inner.status.clone()
        };
        let _ = app.emit(EVENT, &status);
        Some(status)
    }

    fn due_now(&self) -> bool {
        let s = self.status();
        due(s.last_check_utc.as_deref().and_then(parse_utc), Utc::now(), s.enabled)
    }

    /// Change the status and tell the window.
    fn update(&self, app: &AppHandle, f: impl FnOnce(&mut UpdateStatus)) {
        let status = {
            let mut inner = self.inner.lock().unwrap();
            f(&mut inner.status);
            inner.status.clone()
        };
        let _ = app.emit(EVENT, &status);
    }

    pub fn set_enabled(&self, app: &AppHandle, enabled: bool) {
        self.update(app, |s| s.enabled = enabled);
    }
}

/// Check now (on demand, or when due). Never runs twice at once, and does
/// nothing more once an update is downloaded. Failures become the status.
pub async fn check(app: &AppHandle) {
    let u = app.state::<Updates>();
    let Some(s) = u.begin_check(app) else { return };
    let found = find(app).await;
    let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    match found {
        Err(e) => {
            u.update(app, |s| {
                s.state = State::Failed;
                s.error = Some(e);
            });
        }
        Ok(found) => {
            save_saved(&u.dir, &Saved { last_check_utc: Some(now.clone()) });
            let current = s.current.clone();
            match found.filter(|up| newer(&current, &up.version)) {
                None => u.update(app, |s| {
                    s.state = State::UpToDate;
                    s.version = None;
                    s.last_check_utc = Some(now);
                }),
                Some(up) => {
                    let version = up.version.clone();
                    u.update(app, |s| {
                        s.state = State::Available;
                        s.version = Some(version);
                        s.last_check_utc = Some(now);
                    });
                    if cfg!(target_os = "windows") {
                        download(app, up).await;
                    }
                }
            }
        }
    }
}

/// The updater as configured (tauri.conf.json: the owner's key and the
/// `updates` release's latest.json), asked once.
async fn find(app: &AppHandle) -> Result<Option<Update>, String> {
    let stop = app.clone();
    let mut builder = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        // Just before the installer takes over: stop what the core started
        // (its own rigctld), as a normal quit does.
        .on_before_exit(move || {
            stop.state::<Updates>().core_stopped.store(true, Ordering::SeqCst);
            crate::shut_down(&stop)
        });
    // Linux is only told (no package is installed from here): every Linux
    // build reads the one Linux entry, whatever its CPU.
    if cfg!(target_os = "linux") {
        builder = builder.target("linux-x86_64");
    }
    let updater = builder.build().map_err(|e| e.to_string())?;
    updater.check().await.map_err(|e| e.to_string())
}

async fn download(app: &AppHandle, mut up: Update) {
    up.timeout = Some(DOWNLOAD_TIMEOUT);
    let u = app.state::<Updates>();
    u.update(app, |s| s.state = State::Downloading);
    // The plugin checks the signature against the owner's key as it downloads.
    match up.download(|_, _| {}, || {}).await {
        Ok(bytes) => {
            u.set_ready(Some((up, bytes)));
            u.update(app, |s| s.state = State::Ready);
        }
        Err(e) => u.update(app, |s| {
            s.state = State::Failed;
            s.error = Some(e.to_string());
        }),
    }
}

/// Install the downloaded update. On Windows the process ends here and the
/// installer takes over, restarting MercuryChat unless this is the quit; the
/// core is stopped just before (the hook set in [`find`]). Call it off the
/// async runtime's threads: the hook waits for the core.
pub fn install(app: &AppHandle, restart: bool) -> Result<(), String> {
    let u = app.state::<Updates>();
    let (up, bytes) = u.take_ready().ok_or_else(|| "updates.nothingToInstall".to_string())?;
    let result = up.clone().restart_after_install(restart).install(&bytes).map_err(|e| {
        let e = e.to_string();
        if u.core_stopped.load(Ordering::SeqCst) {
            // The hook stopped the core (rigctld, CAT) but the installer did
            // not start: radio control is gone until MercuryChat restarts,
            // and the window says so. Not restarted from here: the
            // single-instance guard could hand the new copy to this one.
            tracing::warn!("the installer did not start after the core stopped: {e}");
            format!("{STOPPED_PREFIX}{e}")
        } else {
            e
        }
    });
    if result.is_err() {
        // Still there for another try.
        u.set_ready(Some((up, bytes)));
    }
    result
}

/// Look every hour whether a check is due, the first time 30 s after start.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if !auto_checks() {
            return;
        }
        tokio::time::sleep(first_after()).await;
        loop {
            if app.state::<Updates>().due_now() {
                check(&app).await;
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
    });
}

/// Development and lab builds check by themselves only when asked
/// (MC_UPDATE_AUTO), so test runs do not ask GitHub; "Check now" always works.
fn auto_checks() -> bool {
    !cfg!(debug_assertions) || std::env::var_os("MC_UPDATE_AUTO").is_some()
}

fn first_after() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("MC_UPDATE_FIRST_MS").ok().and_then(|v| v.parse().ok()) {
        return Duration::from_millis(ms);
    }
    FIRST_AFTER
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        parse_utc(s).unwrap()
    }

    #[test]
    fn first_check_is_due() {
        assert!(due(None, at("2026-12-10T08:00:00Z"), true));
    }

    #[test]
    fn a_check_is_due_after_a_day() {
        let now = at("2026-12-10T08:00:00Z");
        assert!(!due(Some(at("2026-12-09T08:00:01Z")), now, true));
        assert!(due(Some(at("2026-12-09T08:00:00Z")), now, true));
    }

    #[test]
    fn nothing_is_due_when_off() {
        assert!(!due(None, at("2026-12-10T08:00:00Z"), false));
        assert!(!due(Some(at("2026-01-01T00:00:00Z")), at("2026-12-10T08:00:00Z"), false));
    }

    #[test]
    fn a_check_in_the_future_counts_as_long_ago() {
        assert!(due(Some(at("2027-06-01T00:00:00Z")), at("2026-12-10T08:00:00Z"), true));
    }

    #[test]
    fn newer_follows_semver_with_pre_releases() {
        assert!(newer("0.5.0-beta.2", "0.5.0-beta.3"));
        assert!(newer("0.5.0-beta.1", "0.5.0-beta.2"));
        assert!(newer("0.5.0-beta.2", "0.5.0"));
        assert!(newer("0.5.0", "0.5.1"));
        assert!(newer("0.5.0-beta.9", "0.5.0-beta.10"), "numbers compare as numbers");
        assert!(newer("0.5.0-beta.2", "v0.5.0-beta.3"), "a tag's v is allowed");
    }

    #[test]
    fn equal_or_older_is_not_newer() {
        assert!(!newer("0.5.0-beta.2", "0.5.0-beta.2"));
        assert!(!newer("0.5.0-beta.2", "0.5.0-beta.1"));
        assert!(!newer("0.5.0", "0.5.0-beta.9"));
    }

    #[test]
    fn not_a_version_is_not_newer() {
        assert!(!newer("0.5.0-beta.2", "latest"));
        assert!(!newer("0.5.0-beta.2", ""));
        assert!(!newer("dev", "0.5.0"));
    }

    #[test]
    fn saved_state_survives_and_bad_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_saved(dir.path()), Saved::default());
        save_saved(dir.path(), &Saved { last_check_utc: Some("2026-12-10T08:00:00Z".into()) });
        assert_eq!(load_saved(dir.path()).last_check_utc.as_deref(), Some("2026-12-10T08:00:00Z"));
        std::fs::write(dir.path().join(FILE), "not json").unwrap();
        assert_eq!(load_saved(dir.path()), Saved::default());
    }

    #[test]
    fn the_download_may_take_far_longer_than_the_check() {
        assert_eq!(CHECK_TIMEOUT, Duration::from_secs(30));
        // 11.4 MB (beta.3's installer) fits at 64 kbit/s.
        assert!(DOWNLOAD_TIMEOUT.as_secs() * 64_000 / 8 > 11_420_705);
    }
}
