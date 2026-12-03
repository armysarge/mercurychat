//! The private key stays in its file: not in the snapshot, an event, the app's
//! logs (captured here at the most detailed level), a diagnostics file or an
//! error text.

use mc_core::app::{spawn_app, AppCommand, AppOptions, CommandOk};
use mc_core::profile::StationProfile;
use mc_storage::Store;
use std::io::Read;
use std::sync::{Arc, Mutex};

/// Everything the tracing macros write, from any thread.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The zip's every entry, as bytes in one run.
fn zip_bytes(path: &std::path::Path) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut all = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        all.extend_from_slice(entry.name().map(|n| n.to_string()).unwrap().as_bytes());
        entry.read_to_end(&mut all).unwrap();
    }
    all
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_private_key_is_in_no_snapshot_event_log_diagnostics_file_or_error() {
    let captured = Captured::default();
    let sink = captured.clone();
    tracing::subscriber::set_global_default(
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || sink.clone())
            .with_ansi(false)
            .finish(),
    )
    .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let opts =
        AppOptions { logs_dir: Some(logs), stations_root: Some(dir.path().join("stations")), ..AppOptions::default() };
    let h = spawn_app(Store::open(&dir.path().join("mercurychat.db")).unwrap(), opts);
    let mut events = h.subscribe();
    let id = match h.call(AppCommand::SaveProfile { profile: StationProfile::new_builtin("ZS6ABC") }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    h.call(AppCommand::SelectProfile { id: Some(id.clone()) }).await.unwrap();
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    h.call(AppCommand::CreateStationKey).await.unwrap();
    let key_file = dir.path().join("stations").join(&id).join("mercury").join("crypto").join("station.key");
    let private = std::fs::read(&key_file).unwrap();
    assert_eq!(private.len(), 32);

    let mut outputs: Vec<(&str, Vec<u8>)> = Vec::new();
    let twice = h.call(AppCommand::CreateStationKey).await.unwrap_err();
    outputs.push(("an error", format!("{twice:?} {twice}").into_bytes()));
    let snapshot = h.call(AppCommand::Snapshot).await.unwrap();
    outputs.push(("the snapshot", format!("{snapshot:?} {}", serde_json::to_string(&snapshot).unwrap()).into_bytes()));
    let zip = dir.path().join("diag.zip");
    h.call(AppCommand::SaveDiagnostics { path: zip.to_string_lossy().into_owned() }).await.unwrap();
    outputs.push(("the diagnostics file", zip_bytes(&zip)));
    h.call(AppCommand::DeleteStationKey).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let mut seen = String::new();
    while let Ok(e) = events.try_recv() {
        seen.push_str(&serde_json::to_string(&e).unwrap());
    }
    outputs.push(("the events", seen.into_bytes()));
    // The capture works from another thread (the actor runs on others): a
    // marker logged from a spawned task is in it, so silence means silence.
    tokio::spawn(async { tracing::info!("capture-marker") }).await.unwrap();
    let log = captured.0.lock().unwrap().clone();
    assert!(contains(&log, b"capture-marker"), "the log capture saw nothing: the test would prove nothing");
    outputs.push(("the log", log));

    let hex: String = private.iter().map(|b| format!("{b:02x}")).collect();
    let list = private.iter().map(|b| b.to_string()).collect::<Vec<_>>();
    let forms: [(&str, Vec<u8>); 5] = [
        ("raw", private.clone()),
        ("hex", hex.clone().into_bytes()),
        ("upper hex", hex.to_uppercase().into_bytes()),
        ("a number list", list.join(",").into_bytes()),
        ("a debug list", list.join(", ").into_bytes()),
    ];
    for (what, out) in &outputs {
        for (form, secret) in &forms {
            assert!(!contains(out, secret), "the private key ({form}) is in {what}");
        }
    }
}
