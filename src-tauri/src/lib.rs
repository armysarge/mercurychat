//! MercuryChat desktop shell: typed commands only; the UI has no raw
//! sockets, shell or filesystem access (docs/02 §2, §7). Every UI action goes
//! through `app_call` to the core's service actor; its events arrive on
//! `mc://event`.

mod appearance;
mod desktop;
mod devserver;
mod links;
mod probe;
mod sounds;
mod spectrum;
mod startup;
mod updates;
mod window_state;
mod windows;

use mc_core::app::{spawn_app, AppCommand, AppError, AppHandle as Core, AppOptions, CommandOk, EventEnvelope, Since};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};
use tokio::sync::broadcast;

/// The one event channel the UI listens on.
pub const EVENT_CHANNEL: &str = "mc://event";

/// The built-in modem's manifest and build record, compiled in by build.rs
/// from `MC_BUNDLE_MANIFEST` (M5 G4); empty in a build without a bundle.
pub const BUNDLE_MANIFEST: &str = include_str!(concat!(env!("OUT_DIR"), "/bundle-manifest.txt"));
pub const BUNDLE_BUILD: &str = include_str!(concat!(env!("OUT_DIR"), "/bundle-build.txt"));

static STARTED: OnceLock<Instant> = OnceLock::new();

/// Where PSK Reporter reports go. The lab can point it at the service's test
/// listener (`MC_PSK_ENDPOINT=pskreporter.info:14739`) or turn it off (`off`).
fn psk_endpoint() -> Option<String> {
    match std::env::var("MC_PSK_ENDPOINT") {
        Ok(v) if v.eq_ignore_ascii_case("off") => None,
        Ok(v) if !v.trim().is_empty() => Some(v),
        _ => Some(format!("{}:{}", mc_core::psk::HOST, mc_core::psk::PORT)),
    }
}

fn since_start_ms() -> u128 {
    STARTED.get().map(|t| t.elapsed().as_millis()).unwrap_or(0)
}

/// What start-up produced: a running core, or the reason it could not start
/// (shown in the window; the app exits when the operator closes it).
enum Shell {
    Running(Box<Running>),
    Failed(String),
}

struct Running {
    core: Core,
    /// Whether the window shows the spectrum or waterfall (spectrum.rs).
    waterfall: tokio::sync::watch::Sender<bool>,
    data_root: PathBuf,
    db_path: PathBuf,
    /// Endpoint locks (MOD-02), shared by every instance on this machine.
    locks_dir: PathBuf,
    schema: i64,
    _log: Option<mc_core::logs::LogGuard>,
    _lock: mc_core::lock::LockFile,
}

impl Shell {
    fn core(&self) -> Result<Core, AppError> {
        match self {
            Shell::Running(r) => Ok(r.core.clone()),
            Shell::Failed(message) => Err(AppError::Internal { message: message.clone() }),
        }
    }
}

#[derive(Serialize)]
struct AppInfo {
    app_version: String,
    /// The build: profile, OS and CPU (About).
    build: String,
    protocol: String,
    os: String,
    arch: String,
    data_root: String,
    db_path: String,
    db_schema: i64,
    locks_dir: String,
    startup_ms: u128,
    /// Set when start-up failed; the UI then shows only this.
    startup_error: Option<String>,
    /// This build has the simulator (development builds; never a release).
    simulator: bool,
}

#[tauri::command]
fn app_info(shell: tauri::State<'_, Shell>) -> AppInfo {
    let (data_root, db_path, db_schema, locks_dir, startup_error) = match shell.inner() {
        Shell::Running(r) => (
            r.data_root.display().to_string(),
            r.db_path.display().to_string(),
            r.schema,
            r.locks_dir.display().to_string(),
            None,
        ),
        Shell::Failed(m) => (String::new(), String::new(), 0, String::new(), Some(m.clone())),
    };
    AppInfo {
        app_version: env!("CARGO_PKG_VERSION").into(),
        build: format!(
            "{} · {} {}",
            if cfg!(debug_assertions) { "debug" } else { "release" },
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
        protocol: format!("MCH/{}.{} draft", mch_protocol::MAJOR, mch_protocol::MINOR),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        data_root,
        db_path,
        db_schema,
        locks_dir,
        startup_ms: since_start_ms(),
        startup_error,
        simulator: cfg!(feature = "simulator"),
    }
}

/// The saved appearance (theme, density, font scale) as JSON, or null for defaults.
/// The splash reads it too, before the core has opened the station data.
#[tauri::command]
fn appearance_load(app: tauri::AppHandle) -> Option<String> {
    appearance::load(&data_root(&app).ok()?)
}

/// Save the appearance: validated and size-capped, written atomically.
#[tauri::command]
fn appearance_save(app: tauri::AppHandle, json: String) -> Result<(), String> {
    let root = data_root(&app).map_err(|e| e.to_string())?;
    appearance::save(&root, &json)
}

/// Every UI action (docs/02 §2): one typed command, one typed reply.
#[tauri::command]
async fn app_call(shell: tauri::State<'_, Shell>, cmd: AppCommand) -> Result<CommandOk, AppError> {
    let core = shell.core()?;
    core.call(cmd).await
}

/// Events after `seq`, or `snapshotNeeded` when the ring no longer holds them.
#[tauri::command]
async fn events_since(shell: tauri::State<'_, Shell>, seq: u64) -> Result<Since, AppError> {
    let core = shell.core()?;
    core.events_since(seq).await
}

/// Relay core events to the window. A lagging relay drops events; the UI
/// sees the gap in `seq` and asks `events_since`.
fn forward_events(app: tauri::AppHandle, mut rx: broadcast::Receiver<EventEnvelope>) {
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(env) => {
                    let _ = app.emit(EVENT_CHANNEL, &env);
                }
                Err(broadcast::error::RecvError::Lagged(n)) => tracing::warn!(missed = n, "UI event relay lagged"),
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

/// Called by the UI after its first data render. Prints a parseable line for
/// the Pi/CI smoke scripts and optionally exits (MC_EXIT_AFTER_READY_MS).
/// Returns true when MC_SELF_MEASURE is set: the UI then measures IPC
/// round trips and reports them through `report_ipc` (unattended Pi runs).
/// `attention`: the operator must see the window (first use, the wizard, or an
/// error), so a background start shows it too (A1).
#[tauri::command]
fn ui_ready(app: tauri::AppHandle, attention: Option<bool>) -> bool {
    let ms = since_start_ms();
    println!("MC_UI_READY_MS={ms}");
    let self_measure = std::env::var_os("MC_SELF_MEASURE").is_some();
    // The first snapshot is in: the splash gives way to the main window.
    windows::reveal_when_due(&app, attention.unwrap_or(true));
    if let Ok(v) = std::env::var("MC_EXIT_AFTER_READY_MS") {
        let delay = v.parse::<u64>().unwrap_or(0);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(delay));
            app.exit(0);
        });
    }
    self_measure
}

#[tauri::command]
fn report_ipc(p50: f64, p95: f64, max: f64, samples: u32) {
    println!("MC_IPC_MS p50={p50:.3} p95={p95:.3} max={max:.3} n={samples}");
}

#[tauri::command]
fn ping() {}

// ---- this computer (desktop.rs, A1)

/// Settings → This computer, as they stand now.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopView {
    /// The OS's own sign-in list, read back (not a saved wish).
    start_with_computer: bool,
    background: bool,
    close_to_tray: bool,
}

fn desktop_view(app: &tauri::AppHandle, root: &std::path::Path) -> Result<DesktopView, String> {
    use tauri_plugin_autostart::ManagerExt;
    let p = desktop::load(root);
    let start_with_computer = app.autolaunch().is_enabled().map_err(|e| e.to_string())?;
    Ok(DesktopView {
        start_with_computer,
        background: p.background && start_with_computer,
        close_to_tray: p.close_to_tray,
    })
}

#[tauri::command]
fn desktop_prefs_load(app: tauri::AppHandle) -> Result<DesktopView, String> {
    let root = data_root(&app).map_err(|e| e.to_string())?;
    desktop_view(&app, &root)
}

/// Turn the sign-in start on or off in the OS, save the rest, and say what is
/// now true. A background start needs the sign-in start.
#[tauri::command]
fn desktop_prefs_save(
    app: tauri::AppHandle,
    start_with_computer: bool,
    background: bool,
    close_to_tray: bool,
) -> Result<DesktopView, String> {
    use tauri_plugin_autostart::ManagerExt;
    let root = data_root(&app).map_err(|e| e.to_string())?;
    let auto = app.autolaunch();
    if auto.is_enabled().map_err(|e| e.to_string())? != start_with_computer {
        let done = if start_with_computer { auto.enable() } else { auto.disable() };
        done.map_err(|e| format!("cannot change the sign-in start: {e}"))?;
    }
    let kept = desktop::load(&root);
    let prefs = desktop::DesktopPrefs {
        background: background && start_with_computer,
        close_to_tray,
        told_hidden: kept.told_hidden,
        check_updates: kept.check_updates,
    };
    desktop::save(&root, &prefs)?;
    desktop_view(&app, &root)
}

// ---- updates (updates.rs, U1)

/// Why the core says an update must wait, as an i18n key; `None`: idle, and
/// then nothing new transmits until [`release_update_hold`] or the installer
/// stops the core, so no call starts between the check and the install (L30).
async fn hold_for_update(app: &tauri::AppHandle) -> Result<Option<String>, String> {
    let core = app.try_state::<Shell>().ok_or("the station is still starting")?.core().map_err(|e| e.to_string())?;
    match core.call(AppCommand::HoldForUpdate { on: true }).await {
        Ok(CommandOk::UpdateBlocker { reason }) => Ok(reason),
        Ok(other) => Err(format!("unexpected answer: {other:?}")),
        Err(e) => Err(e.to_string()),
    }
}

/// The installer did not take over: the station may transmit again. Nothing
/// to do when the core has already stopped.
async fn release_update_hold(app: &tauri::AppHandle) {
    let Some(core) = app.try_state::<Shell>().and_then(|s| s.core().ok()) else { return };
    let _ = core.call(AppCommand::HoldForUpdate { on: false }).await;
}

#[tauri::command]
fn update_status(updates: tauri::State<'_, updates::Updates>) -> updates::UpdateStatus {
    updates.status()
}

/// Check now; the result is the status (also sent as `update-status`).
#[tauri::command]
async fn update_check(app: tauri::AppHandle) -> Result<updates::UpdateStatus, String> {
    updates::check(&app).await;
    Ok(app.state::<updates::Updates>().status())
}

/// Turn the daily check on or off (kept with this computer's settings).
#[tauri::command]
fn update_set_enabled(app: tauri::AppHandle, enabled: bool) -> Result<updates::UpdateStatus, String> {
    let root = data_root(&app).map_err(|e| e.to_string())?;
    let prefs = desktop::DesktopPrefs { check_updates: enabled, ..desktop::load(&root) };
    desktop::save(&root, &prefs)?;
    let u = app.state::<updates::Updates>();
    u.set_enabled(&app, enabled);
    Ok(u.status())
}

/// Install the downloaded update now, if the station is idle: refused with
/// the core's reason (`updates.blocked.*`) or `updates.nothingToInstall`. On
/// success the app does not come back from this: the installer restarts it.
#[tauri::command]
async fn update_install(app: tauri::AppHandle) -> Result<(), String> {
    if !app.state::<updates::Updates>().has_ready() {
        return Err("updates.nothingToInstall".into());
    }
    if let Some(key) = hold_for_update(&app).await? {
        return Err(key);
    }
    // Off the runtime's threads: stopping the core first waits for it.
    let app2 = app.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || updates::install(&app2, true)).await.map_err(|e| e.to_string());
    let result = result.and_then(|r| r);
    if result.is_err() {
        release_update_hold(&app).await;
    }
    result
}

/// At quit, a downloaded update is installed if the station is idle; if not,
/// or if it fails, quitting goes on as usual. `true` when the installer took over.
fn install_at_quit(app: &tauri::AppHandle) -> bool {
    let Some(u) = app.try_state::<updates::Updates>() else { return false };
    if !u.has_ready() || !u.status().enabled {
        return false;
    }
    let blocker =
        tauri::async_runtime::block_on(async { tokio::time::timeout(SHUTDOWN_WITHIN, hold_for_update(app)).await });
    match blocker {
        Ok(Ok(None)) => match updates::install(app, false) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("the update was not installed at quit: {e}");
                false
            }
        },
        Ok(Ok(Some(key))) => {
            tracing::info!("the update waits for the next quit: {key}");
            false
        }
        Ok(Err(e)) => {
            tracing::warn!("the update was not installed at quit: {e}");
            false
        }
        Err(_) => false,
    }
}

/// The tray's tooltip and menu in the window's language, and the hidden notice.
#[tauri::command]
fn tray_text(app: tauri::AppHandle, text: desktop::TrayText) -> Result<(), String> {
    text.check()?;
    if let Some(tray) = app.tray_by_id(TRAY) {
        tray.set_tooltip(Some(&text.tooltip)).map_err(|e| e.to_string())?;
    }
    if let Some(items) = app.try_state::<TrayItems>() {
        items.show.set_text(&text.show).map_err(|e| e.to_string())?;
        items.quit.set_text(&text.quit).map_err(|e| e.to_string())?;
    }
    if let Some(state) = app.try_state::<desktop::TrayTextState>() {
        state.set(text);
    }
    Ok(())
}

const TRAY: &str = "main";

/// The tray menu's two items, kept to relabel them in the window's language.
struct TrayItems {
    show: tauri::menu::MenuItem<tauri::Wry>,
    quit: tauri::menu::MenuItem<tauri::Wry>,
}

/// The tray icon (A1): shown while MercuryChat runs. A click or Show brings the
/// window back; Quit ends the app as the close button does.
fn build_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let show = MenuItem::with_id(app, "show", "Show MercuryChat", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit MercuryChat", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("MercuryChat")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => windows::show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                windows::show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    app.manage(TrayItems { show, quit });
    Ok(())
}

/// One running copy, except in the lab (MC_DATA_DIR), which runs several stations.
fn want_single_instance(mc_data_dir: Option<&std::ffi::OsStr>) -> bool {
    mc_data_dir.is_none()
}

/// The sign-in entry's name: the lab's never takes the installed app's.
fn autostart_name(mc_data_dir: Option<&std::ffi::OsStr>) -> &'static str {
    if mc_data_dir.is_some() {
        "MercuryChat lab"
    } else {
        "MercuryChat"
    }
}

// ---- app sounds (sounds.rs)

/// The sound settings (the defaults when none were saved).
#[tauri::command]
fn sound_prefs_load(app: tauri::AppHandle) -> Result<sounds::SoundPrefs, String> {
    Ok(sounds::load(&data_root(&app).map_err(|e| e.to_string())?))
}

/// Save the sound settings; the radio devices last seen are kept, not the page's.
#[tauri::command]
fn sound_prefs_save(app: tauri::AppHandle, prefs: sounds::SoundPrefs) -> Result<(), String> {
    let root = data_root(&app).map_err(|e| e.to_string())?;
    let kept = sounds::load(&root).radio_devices;
    sounds::save(&root, &sounds::SoundPrefs { radio_devices: kept, ..prefs })
}

/// Mercury's devices now (its input and output, by name), or none when it cannot say.
async fn radio_devices(core: &Core) -> Vec<String> {
    let Ok(CommandOk::Audio(v)) = core.call(AppCommand::AudioSettings).await else { return Vec::new() };
    let named = |id: &str, list: &[mc_core::app::AudioDeviceView]| -> Option<String> {
        if id.is_empty() {
            return None;
        }
        Some(list.iter().find(|d| d.id == id).map(|d| d.name.clone()).unwrap_or_else(|| id.to_string()))
    };
    [named(&v.input, &v.inputs), named(&v.output, &v.outputs)].into_iter().flatten().collect()
}

/// When Mercury's devices were last asked for: a burst of chimes asks once.
static RADIO_ASKED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
/// How long a reading of Mercury's devices stands (the settings card asks afresh).
const RADIO_FRESH: Duration = Duration::from_secs(30);

/// Mercury's devices now, remembered for when it cannot say; else as last seen.
/// `fresh`: ask now (the settings card), else at most every 30 s.
async fn radio_now(app: &tauri::AppHandle, core: Option<&Core>, fresh: bool) -> Vec<String> {
    let Ok(root) = data_root(app) else { return Vec::new() };
    let mut prefs = sounds::load(&root);
    let due = {
        let mut asked = RADIO_ASKED.lock().unwrap_or_else(|e| e.into_inner());
        let due = fresh || prefs.radio_devices.is_empty() || asked.is_none_or(|t| t.elapsed() >= RADIO_FRESH);
        if due {
            *asked = Some(Instant::now());
        }
        due
    };
    let now = match core {
        Some(c) if due => radio_devices(c).await,
        _ => Vec::new(),
    };
    if now.is_empty() {
        return prefs.radio_devices;
    }
    // Read again: a sound setting saved while Mercury was being asked must
    // not be put back to what it was before (audit L27).
    prefs = sounds::load(&root);
    if prefs.radio_devices != now {
        prefs.radio_devices = now.clone();
        let _ = sounds::save(&root, &prefs);
    }
    now
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Speaker {
    name: String,
    /// One of the radio's devices: never offered for sounds.
    radio: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Speakers {
    speakers: Vec<Speaker>,
    default: Option<String>,
    /// Mercury's devices, now or as last seen; empty when never seen.
    radio: Vec<String>,
}

/// The speakers to choose from, each marked when it is the radio's.
#[tauri::command]
async fn sound_speakers(app: tauri::AppHandle, shell: tauri::State<'_, Shell>) -> Result<Speakers, String> {
    let core = shell.core().ok();
    let radio = radio_now(&app, core.as_ref(), true).await;
    let (names, default) = tauri::async_runtime::spawn_blocking(sounds::speakers).await.map_err(|e| e.to_string())?;
    let speakers = names
        .into_iter()
        .map(|name| Speaker {
            radio: radio.iter().any(|r| sounds::same_device(r, &name)) || sounds::generic(&name),
            name,
        })
        .collect();
    Ok(Speakers { speakers, default, radio })
}

/// Play a sound for `kind`, or say why not (sounds.rs): `played`, `busy`, or
/// a reason. `transmitting`: what the window knows (a broadcast or key-up on
/// air); the rig's PTT and the tuning carrier are checked here too.
#[tauri::command]
async fn play_sound(
    app: tauri::AppHandle,
    shell: tauri::State<'_, Shell>,
    kind: String,
    transmitting: bool,
    test: bool,
) -> Result<String, String> {
    let root = data_root(&app).map_err(|e| e.to_string())?;
    let prefs = sounds::load(&root);
    if !test && (!prefs.enabled || !sounds::KINDS.contains(&kind.as_str())) {
        return Ok("off".into());
    }
    let core = shell.core().ok();
    let keyed = match &core {
        Some(c) => match c.call(AppCommand::Snapshot).await {
            Ok(CommandOk::Snapshot(s)) => s.rig.ptt == mc_core::app::RigPttView::On || s.tune.active,
            _ => false,
        },
        None => false,
    };
    let radio = radio_now(&app, core.as_ref(), test).await;
    let (names, default) = tauri::async_runtime::spawn_blocking(sounds::speakers).await.map_err(|e| e.to_string())?;
    let situation = sounds::Situation {
        test,
        transmitting: transmitting || keyed,
        speakers: &names,
        default: default.as_deref(),
        radio: &radio,
    };
    Ok(match sounds::decide(&prefs, &kind, &situation) {
        sounds::Verdict::Play(target) => {
            if sounds::play(target, &kind, prefs.volume) { "played" } else { "busy" }.into()
        }
        sounds::Verdict::Skip(why) => why.into(),
    })
}

/// The window shows (true) or hides (false) the spectrum and waterfall: only
/// while shown does the shell forward spectra, at most 5 a second.
#[tauri::command]
fn set_waterfall_visible(shell: tauri::State<'_, Shell>, visible: bool) -> Result<(), AppError> {
    match shell.inner() {
        Shell::Running(r) => {
            r.waterfall.send_replace(visible);
            Ok(())
        }
        Shell::Failed(message) => Err(AppError::Internal { message: message.clone() }),
    }
}

/// Open one of About's named web pages in the system browser (links.rs).
#[tauri::command]
fn open_link(link: String) -> Result<(), String> {
    let url = links::url_for(&link).ok_or_else(|| format!("no link named {link:?}"))?;
    links::open(&url).map_err(|e| format!("the browser could not be started: {e}"))
}

#[derive(Serialize)]
struct ProbeResult {
    ok: bool,
    summary: String,
    lines: Vec<String>,
}

/// Read-only modem probe: attach the control/data pair, ask VERSION and
/// BUFFER, record 3 s of status lines, detach. Sends no MYCALL/LISTEN, so it
/// does not change the modem's configuration. Only this computer or an
/// endpoint a profile names, under that endpoint's lock (probe.rs).
#[tauri::command]
async fn modem_probe(shell: tauri::State<'_, Shell>, host: String, port: u16) -> Result<ProbeResult, AppError> {
    use mercury_adapter::{AdapterEvent, Endpoint, MercuryClient, Timeouts};
    let refuse = |summary: String| Ok(ProbeResult { ok: false, summary, lines: vec![] });
    if port == 0 || port == u16::MAX || host.trim().is_empty() || host.len() > 253 {
        return refuse("invalid host or port".into());
    }
    let host = host.trim();
    let Shell::Running(running) = shell.inner() else { return Err(shell.core().err().unwrap_or(stopped_err())) };
    let profiles = match running.core.call(AppCommand::Snapshot).await? {
        CommandOk::Snapshot(s) => s.profiles,
        _ => Vec::new(),
    };
    let _guard = match probe::probe_guard(&running.locks_dir, host, port, &profiles) {
        Ok(g) => g,
        Err(e) => return refuse(e),
    };
    let ep = Endpoint::base(host, port);
    let mut att = match MercuryClient::attach(&ep, Timeouts::default()).await {
        Ok(a) => a,
        Err(e) => return refuse(e.to_string()),
    };
    let _ = att.client.query("VERSION").await;
    let _ = att.client.query("BUFFER").await;
    let mut lines = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, att.events.recv()).await {
        match ev {
            AdapterEvent::RawLine(l) => lines.push(l),
            AdapterEvent::ControlClosed => {
                lines.push("(control connection closed by modem)".into());
                break;
            }
            _ => {}
        }
    }
    let vara = lines.iter().any(|l| l.starts_with("VARA"));
    Ok(ProbeResult {
        ok: true,
        summary: format!(
            "Attached control {} + data {}. {}",
            ep.control_port,
            ep.data_port,
            if vara {
                "VERSION answered with the VARA compatibility string (not Mercury's identity)."
            } else {
                "No VERSION answer within 3 s."
            }
        ),
        lines,
    })
}

fn stopped_err() -> AppError {
    AppError::Internal { message: "the application service is not running".into() }
}

/// The built-in modem's programs (M5 §5.2): beside the app in `modem\` on
/// Windows, in /usr/lib/mercurychat on Linux, checked against the manifest
/// compiled in. A debug build without one may use a lab bundle named by
/// `MC_BUNDLE_DIR` (its own manifest). `None`: no built-in modem.
fn builtin_bundle() -> Option<mc_core::bundle::Bundle> {
    let dir = if cfg!(windows) {
        std::env::current_exe().ok()?.parent()?.join("modem")
    } else {
        std::path::PathBuf::from("/usr/lib/mercurychat")
    };
    if let Some(b) = mc_core::bundle::Bundle::shipped(dir, BUNDLE_MANIFEST, BUNDLE_BUILD) {
        return Some(b);
    }
    if cfg!(debug_assertions) {
        let lab = std::env::var_os("MC_BUNDLE_DIR")?;
        return mc_core::bundle::Bundle::from_dir(lab.into()).map_err(|e| eprintln!("MC_BUNDLE_DIR: {e}")).ok();
    }
    None
}

/// Start-up order (docs/02 §6): data-root lock, logging, log pruning, crash
/// report, store (all in `startup::prepare`), then the service actor.
fn start(app: &tauri::AppHandle) -> Result<Shell, Box<dyn std::error::Error>> {
    let root = data_root(app)?;
    let p = match startup::prepare(&root) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("MercuryChat cannot start: {e}");
            return Ok(Shell::Failed(e.to_string()));
        }
    };
    // Endpoint locks ignore MC_DATA_DIR so lab instances on one machine share them.
    let locks_dir = app.path().app_local_data_dir()?.join("locks");
    std::fs::create_dir_all(&locks_dir)?;
    let startup::Prepared { root, db_path, schema, store, log, lock } = p;
    let bundle = builtin_bundle();
    let opts = AppOptions {
        bundle,
        sim_root: Some(root.clone()),
        stations_root: Some(root.join("stations")),
        logs_dir: Some(root.join("logs")),
        locks_dir: Some(locks_dir.clone()),
        // The simulator's SIM1 calls CQ and beacons, so Heard has stations without RF.
        sim_peer_broadcasts: true,
        sim_rig: true,
        psk_endpoint: psk_endpoint(),
        ..AppOptions::default()
    };
    // spawn_app needs a runtime context; Tauri's runtime keeps the actor alive.
    let core = tauri::async_runtime::block_on(async move { spawn_app(store, opts) });
    forward_events(app.clone(), core.subscribe());
    let (waterfall, visible) = tokio::sync::watch::channel(false);
    let window = app.clone();
    tauri::async_runtime::spawn(spectrum::forward(core.spectrum(), visible, move |frame| {
        let _ = window.emit(spectrum::CHANNEL, frame);
    }));
    Ok(Shell::Running(Box::new(Running {
        core,
        waterfall,
        data_root: root,
        db_path,
        locks_dir,
        schema,
        _log: log,
        _lock: lock,
    })))
}

/// The data root. Lab mode (MOD-02): MC_DATA_DIR gives each instance its own.
fn data_root(app: &tauri::AppHandle) -> Result<PathBuf, Box<dyn std::error::Error>> {
    Ok(match std::env::var_os("MC_DATA_DIR") {
        Some(d) => PathBuf::from(d),
        None => app.path().app_data_dir()?,
    })
}

/// Start the core on a thread of its own so the splash is painted meanwhile,
/// then open the (hidden) main window; the UI's first snapshot reveals it.
fn boot(app: tauri::AppHandle) {
    // A panic must not leave the splash spinning: it becomes a start-up failure.
    let guarded = app.clone();
    if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| boot_steps(app))) {
        let message =
            panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()));
        windows::set_stage(
            &guarded,
            windows::Stage::Failed { message: message.unwrap_or_else(|| "internal error".into()) },
        );
    }
}

fn boot_steps(app: tauri::AppHandle) {
    // Lab only: stall start-up to prove the splash gives up (MC_BOOT_STALL_MS).
    if let Some(ms) = std::env::var("MC_BOOT_STALL_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    windows::set_stage(&app, windows::Stage::Opening);
    let shell = start(&app).unwrap_or_else(|e| Shell::Failed(e.to_string()));
    let failure = match &shell {
        Shell::Failed(m) => Some(m.clone()),
        Shell::Running(_) => None,
    };
    app.manage(shell);
    // Updates (U1): checked by the shell once the core is up.
    let current = app.package_info().version.to_string();
    let enabled = data_root(&app).map(|root| desktop::load(&root).check_updates).unwrap_or(true);
    let dir = data_root(&app).unwrap_or_default();
    app.manage(updates::Updates::new(dir, current, enabled));
    if failure.is_none() {
        updates::spawn(app.clone());
    }
    if let Some(message) = failure {
        windows::set_stage(&app, windows::Stage::Failed { message });
        return;
    }
    windows::set_stage(&app, windows::Stage::Modem);
    let opened = data_root(&app)
        .map_err(|e| e.to_string())
        .and_then(|root| windows::create_main(&app, &root).map_err(|e| e.to_string()));
    if let Err(message) = opened {
        windows::set_stage(&app, windows::Stage::Failed { message });
    }
}

/// `mercurychat --version` (M5 Task 12): the app's version, the built-in
/// modem's Mercury and Hamlib versions and whether every shipped file is as
/// built. Headless: it runs before any window or display is touched, so a
/// clean-install check can call it. `false`: the bundle failed its check.
fn version_text(bundle: Option<&mc_core::bundle::Bundle>) -> (String, bool) {
    let mut out = format!(
        "MercuryChat {}
",
        env!("CARGO_PKG_VERSION")
    );
    let Some(b) = bundle else {
        out.push_str(
            "bundle: none
",
        );
        return (out, true);
    };
    let v = b.versions();
    out.push_str(&format!(
        "Mercury {}
Hamlib {}
",
        v.mercury, v.hamlib
    ));
    let files = b.manifest_names().count();
    match b.verify_all() {
        Ok(()) => (
            out + &format!(
                "bundle: verified ({files} files)
"
            ),
            true,
        ),
        Err(e) => {
            use mc_core::bundle::BundleError::{Changed, Missing, NotInManifest};
            let (Changed(name) | Missing(name) | NotInManifest(name)) = &e;
            (
                out + &format!(
                    "bundle: FAILED {name}: {e}
"
                ),
                false,
            )
        }
    }
}

pub fn run() {
    if std::env::args().skip(1).any(|a| a == "--version" || a == "-V") {
        let (text, ok) = version_text(builtin_bundle().as_ref());
        print!("{text}");
        std::process::exit(if ok { 0 } else { 1 });
    }
    STARTED.get_or_init(Instant::now);
    let lab = std::env::var_os("MC_DATA_DIR");
    let mut builder = tauri::Builder::default();
    // First, as the plugin asks: a second launch shows this copy and exits (A1).
    if want_single_instance(lab.as_deref()) {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| windows::show_main(app)));
    }
    builder
        // Start with the computer (A1): an autostart launch carries --autostart.
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args([desktop::AUTOSTART_ARG])
                .app_name(autostart_name(lab.as_deref()))
                .build(),
        )
        // Desktop notifications (M3a Task 12b): the window may only send one,
        // ask whether it may, and ask the operator once (capabilities/default.json).
        .plugin(tauri_plugin_notification::init())
        // The file picker for Send file (M4): `open` only (capabilities/default.json).
        .plugin(tauri_plugin_dialog::init())
        // Updates (U1): the owner's public key and the endpoint are in
        // tauri.conf.json; only the shell uses it (no window permission).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            // A development build loads its pages from devUrl: if nothing is
            // serving them, say so and start nothing else (devserver.rs).
            if tauri::is_dev() {
                if let Some(url) = app.config().build.dev_url.clone() {
                    if !devserver::reachable(&url, devserver::TIMEOUT) {
                        eprintln!("MercuryChat: no dev server at {url}; run `npm run tauri dev` or build with `npx tauri build --debug`");
                        if let Some(page) = devserver::page_file(&url) {
                            windows::open_dev_server_missing(app.handle(), page)?;
                            return Ok(());
                        }
                    }
                }
            }
            // After an autostart with "Start in the background", nothing is shown
            // unless the operator is needed (A1).
            let args: Vec<String> = std::env::args().collect();
            let prefs = data_root(app.handle()).map(|root| desktop::load(&root)).unwrap_or_default();
            windows::open_splash(app.handle(), desktop::start_hidden(&args, &prefs))?;
            app.manage(desktop::TrayTextState::default());
            build_tray(app.handle())?;
            windows::arm_startup_timeout(app.handle());
            let handle = app.handle().clone();
            std::thread::spawn(move || boot(handle));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            app_call,
            events_since,
            ui_ready,
            report_ipc,
            ping,
            open_link,
            set_waterfall_visible,
            modem_probe,
            appearance_load,
            appearance_save,
            sound_prefs_load,
            sound_prefs_save,
            sound_speakers,
            play_sound,
            desktop_prefs_load,
            desktop_prefs_save,
            tray_text,
            update_status,
            update_check,
            update_set_enabled,
            update_install,
            windows::splash_status,
            windows::quit_app
        ])
        .build(tauri::generate_context!())
        .expect("error while running MercuryChat")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // The installer, when it takes over, stops the core first.
                if !install_at_quit(app) {
                    shut_down(app);
                }
            }
        });
}

/// The app is exiting: let the core stop what it started (MercuryChat's own
/// rigctld, M3b.1 §5.3) before the process ends, as the runtime goes with it.
fn shut_down(app: &tauri::AppHandle) {
    let Some(shell) = app.try_state::<Shell>() else { return };
    let Ok(core) = shell.core() else { return };
    let done = tauri::async_runtime::block_on(async move {
        tokio::time::timeout(SHUTDOWN_WITHIN, core.call(AppCommand::Shutdown)).await
    });
    if done.is_err() {
        eprintln!("MercuryChat: shutdown took longer than {} s", SHUTDOWN_WITHIN.as_secs());
    }
}

/// How long exit waits for the core to stop what it started.
const SHUTDOWN_WITHIN: Duration = Duration::from_secs(3);

#[cfg(test)]
mod bundle_tests {
    /// The compiled-in text is exactly the bundle named at build time, or
    /// empty when none was (M5 G4).
    #[test]
    fn bundle_text_matches_the_build_time_files() {
        match option_env!("MC_BUNDLE_MANIFEST") {
            Some(p) if !p.is_empty() => {
                let p = std::path::Path::new(p);
                assert_eq!(super::BUNDLE_MANIFEST, std::fs::read_to_string(p).unwrap());
                assert_eq!(super::BUNDLE_BUILD, std::fs::read_to_string(p.with_file_name("BUILD.txt")).unwrap());
                assert!(!super::BUNDLE_MANIFEST.is_empty());
            }
            _ => assert!(super::BUNDLE_MANIFEST.is_empty() && super::BUNDLE_BUILD.is_empty()),
        }
    }
}

#[cfg(test)]
mod version_tests {
    use mc_core::bundle::Bundle;
    use sha2::{Digest, Sha256};

    fn lab_bundle(tamper: bool) -> (tempfile::TempDir, Bundle) {
        let dir = tempfile::tempdir().unwrap();
        let build = "mercury_version=v1.9.25\nhamlib_version=4.7.2\n";
        std::fs::write(dir.path().join("BUILD.txt"), build).unwrap();
        std::fs::write(dir.path().join("mercury"), b"modem").unwrap();
        let sha = |b: &[u8]| format!("{:x}", Sha256::digest(b));
        let manifest = format!("{}  BUILD.txt\n{}  mercury\n", sha(build.as_bytes()), sha(b"modem"));
        if tamper {
            std::fs::write(dir.path().join("mercury"), b"changed").unwrap();
        }
        let b = Bundle::for_tests(
            dir.path().into(),
            Box::leak(manifest.into_boxed_str()),
            Box::leak(build.to_string().into_boxed_str()),
        );
        (dir, b)
    }

    /// `mercurychat --version` without a built-in modem: the app's version and "none".
    #[test]
    fn version_without_a_bundle_says_none() {
        let (text, ok) = super::version_text(None);
        assert!(ok);
        assert!(text.starts_with(&format!("MercuryChat {}\n", env!("CARGO_PKG_VERSION"))), "{text}");
        assert!(text.contains("bundle: none"), "{text}");
    }

    /// With the bundle as built: its versions and "bundle: verified".
    #[test]
    fn version_names_the_bundle_and_verifies_it() {
        let (_d, b) = lab_bundle(false);
        let (text, ok) = super::version_text(Some(&b));
        assert!(ok, "{text}");
        assert!(text.contains("Mercury 1.9.25\n"), "{text}");
        assert!(text.contains("Hamlib 4.7.2\n"), "{text}");
        assert!(text.lines().any(|l| l == "bundle: verified (2 files)"), "{text}");
    }

    /// A changed file fails the check, and says which.
    #[test]
    fn version_reports_a_changed_file() {
        let (_d, b) = lab_bundle(true);
        let (text, ok) = super::version_text(Some(&b));
        assert!(!ok);
        assert!(text.lines().any(|l| l.starts_with("bundle: FAILED") && l.contains("mercury")), "{text}");
    }
}

#[cfg(test)]
mod instance_tests {
    use std::ffi::OsStr;

    /// The lab runs several stations on one machine (MC_DATA_DIR): no single-instance there.
    #[test]
    fn single_instance_is_off_in_the_lab() {
        assert!(super::want_single_instance(None));
        assert!(!super::want_single_instance(Some(OsStr::new("E:/lab/a"))));
    }

    /// The lab's sign-in entry never takes the installed app's name.
    #[test]
    fn autostart_name_differs_in_the_lab() {
        assert_eq!(super::autostart_name(None), "MercuryChat");
        assert_eq!(super::autostart_name(Some(OsStr::new("E:/lab/a"))), "MercuryChat lab");
    }
}
