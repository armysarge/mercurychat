//! E1a: the encryption key and the passphrase it came from never leave the
//! core by a side road: not in the app's logs (captured here at the most
//! detailed level), not in a diagnostics file, not in an error text.

use mc_core::app::{spawn_app, AppCommand, AppOptions, CommandOk};
use mc_core::crypto::{derive, Secret};
use mc_core::profile::StationProfile;
use mc_storage::Store;
use std::io::Read;
use std::sync::{Arc, Mutex};

const PHRASE: &str = "an unmistakable passphrase 4711";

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

/// The zip's every entry, as text.
fn zip_text(path: &std::path::Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut all = String::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        all.push_str(&format!("--- {:?}\n{}\n", entry.name(), String::from_utf8_lossy(&bytes)));
    }
    all
}

#[tokio::test(flavor = "multi_thread")]
async fn the_key_is_in_no_log_no_diagnostics_file_and_no_error() {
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
    let opts = AppOptions { logs_dir: Some(logs), ..AppOptions::default() };
    let h = spawn_app(Store::open(&dir.path().join("mercurychat.db")).unwrap(), opts);
    let id = match h.call(AppCommand::SaveProfile { profile: StationProfile::new_existing("ZS6ABC") }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    h.call(AppCommand::SelectProfile { id: Some(id) }).await.unwrap();
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();

    let mut texts = Vec::new();
    // A refused phrase (its error text), a hint, a set, a replace and a remove.
    let short = h.call(AppCommand::SetEncryptionKey { passphrase: Secret::new("4711abc") }).await.unwrap_err();
    texts.push(format!("{short:?} {short}"));
    h.call(AppCommand::EncryptionPassphraseHint { passphrase: Secret::new(PHRASE) }).await.unwrap();
    h.call(AppCommand::SetEncryptionKey { passphrase: Secret::new(PHRASE) }).await.unwrap();
    let key = derive(PHRASE).unwrap();
    let snapshot = h.call(AppCommand::Snapshot).await.unwrap();
    texts.push(format!("{snapshot:?}"));

    // The diagnostics file, with the key set.
    let zip = dir.path().join("diag.zip");
    h.call(AppCommand::SaveDiagnostics { path: zip.to_string_lossy().into_owned() }).await.unwrap();
    texts.push(zip_text(&zip));

    h.call(AppCommand::RemoveEncryptionKey).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    texts.push(String::from_utf8_lossy(&captured.0.lock().unwrap()).into_owned());

    for (name, secret) in
        [("the passphrase", PHRASE.to_string()), ("the key", key.to_hex()), ("the key check", key.check())]
    {
        for (i, text) in texts.iter().enumerate() {
            // The check is shown in the snapshot on purpose (to read to the other station).
            if name == "the key check" && i == 1 {
                continue;
            }
            assert!(!text.contains(&secret), "{name} appears in output {i}");
        }
    }
    // The capture works from another thread (the actor runs on others): a
    // marker logged from a spawned task is in it, so silence above means silence.
    tokio::spawn(async { tracing::info!("capture-marker") }).await.unwrap();
    let log = String::from_utf8_lossy(&captured.0.lock().unwrap()).into_owned();
    assert!(log.contains("capture-marker"), "the log capture saw nothing: the test would prove nothing");
}
