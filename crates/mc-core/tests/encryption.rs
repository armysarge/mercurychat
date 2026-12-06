//! The notice about encryption, one acknowledgement per station profile. Keys
//! and trusted stations are files (Mercury does the encryption).

use mc_core::app::encryption::ack_setting;
use mc_core::app::{spawn_app, AppCommand, AppError, AppHandle, AppOptions, AppSnapshot, CommandOk};
use mc_core::crypto::keys;
use mc_core::profile::StationProfile;
use mc_storage::Store;
use std::path::Path;

async fn start(db: &Path) -> (AppHandle, String) {
    let h = spawn_app(Store::open(db).unwrap(), AppOptions::default());
    // The profile is saved once; a restart finds it in the database.
    let id = match h.call(AppCommand::Snapshot).await.unwrap() {
        CommandOk::Snapshot(s) if !s.profiles.is_empty() => s.profiles[0].id.clone(),
        _ => match h.call(AppCommand::SaveProfile { profile: StationProfile::new_existing("ZS6ABC") }).await.unwrap() {
            CommandOk::Profile(p) => p.id,
            other => panic!("{other:?}"),
        },
    };
    h.call(AppCommand::SelectProfile { id: Some(id.clone()) }).await.unwrap();
    (h, id)
}

async fn snapshot(h: &AppHandle) -> AppSnapshot {
    match h.call(AppCommand::Snapshot).await.unwrap() {
        CommandOk::Snapshot(s) => s,
        other => panic!("{other:?}"),
    }
}

fn field_error(e: AppError, field: &str) -> String {
    match e {
        AppError::Validation { errors } => {
            errors.into_iter().find(|f| f.field == field).unwrap_or_else(|| panic!("no error on {field}")).message
        }
        other => panic!("expected a validation error on {field}, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_selected_profile_there_is_nothing_to_set() {
    let dir = tempfile::tempdir().unwrap();
    let h = spawn_app(Store::open(&dir.path().join("mercurychat.db")).unwrap(), AppOptions::default());
    let msg = field_error(h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap_err(), "profile");
    assert!(!msg.is_empty());
    assert_eq!(snapshot(&h).await.encryption, Default::default());
}

/// Earlier builds stored a key derived from a passphrase. Nothing uses it any
/// more, so opening the station removes it; the acknowledgement stays.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_passphrase_key_is_deleted_at_open() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mercurychat.db");
    {
        let mut store = Store::open(&db).unwrap();
        store.set_setting("enc.key.p1", &"ab".repeat(32)).unwrap();
        store.set_setting(&ack_setting("p1"), "2026-12-01T00:00:00Z").unwrap();
    }
    let h = spawn_app(Store::open(&db).unwrap(), AppOptions::default());
    snapshot(&h).await;
    let store = Store::open(&db).unwrap();
    assert_eq!(store.setting("enc.key.p1").unwrap(), None, "the old key is still stored");
    assert!(store.setting(&ack_setting("p1")).unwrap().is_some(), "the acknowledgement went too");
}

/// The acknowledgement belongs to the station that gave it, and goes with it.
#[tokio::test(flavor = "multi_thread")]
async fn each_profile_acknowledges_for_itself_and_deleting_it_forgets() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mercurychat.db");
    let (h, first) = start(&db).await;
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    assert!(snapshot(&h).await.encryption.acknowledged);
    let second =
        match h.call(AppCommand::SaveProfile { profile: StationProfile::new_existing("ZS6XYZ") }).await.unwrap() {
            CommandOk::Profile(p) => p.id,
            other => panic!("{other:?}"),
        };
    h.call(AppCommand::SelectProfile { id: Some(second) }).await.unwrap();
    assert!(!snapshot(&h).await.encryption.acknowledged);
    h.call(AppCommand::DeleteProfile { id: first.clone() }).await.unwrap();
    assert_eq!(Store::open(&db).unwrap().setting(&ack_setting(&first)).unwrap(), None);
}

/// A station with a data folder and the built-in modem (no bundle here, so the
/// modem faults; keys are files and do not need it).
async fn builtin(dir: &Path, call: &str) -> (AppHandle, String) {
    let opts = AppOptions { stations_root: Some(dir.join("stations")), ..AppOptions::default() };
    let h = spawn_app(Store::open(&dir.join("mercurychat.db")).unwrap(), opts);
    let id = add(&h, StationProfile::new_builtin(call)).await;
    (h, id)
}

async fn add(h: &AppHandle, p: StationProfile) -> String {
    let id = match h.call(AppCommand::SaveProfile { profile: p }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    h.call(AppCommand::SelectProfile { id: Some(id.clone()) }).await.unwrap();
    id
}

async fn create_key(h: &AppHandle) {
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    h.call(AppCommand::CreateStationKey).await.unwrap();
}

fn refused(e: AppError, want: &str) -> String {
    match e {
        AppError::Refused { reason, message } => {
            assert_eq!(reason, want, "{message}");
            message
        }
        other => panic!("expected a refusal {want}, got {other:?}"),
    }
}

fn private_key(dir: &Path, id: &str) -> std::path::PathBuf {
    dir.join("stations").join(id).join("mercury").join("crypto").join("station.key")
}

fn pub_file(dir: &Path, name: &str, fill: u8) -> String {
    let p = dir.join(name);
    std::fs::write(&p, [fill; 32]).unwrap();
    p.to_string_lossy().into_owned()
}

async fn add_trusted(h: &AppHandle, path: &str, callsign: &str, replace: bool) -> Result<CommandOk, AppError> {
    // The fingerprint the operator was shown for this file.
    let key: [u8; 32] = std::fs::read(path).ok().and_then(|b| b.try_into().ok()).unwrap_or([0; 32]);
    let fingerprint = mc_core::crypto::keys::fingerprint(&key);
    h.call(AppCommand::AddTrustedStation { path: path.into(), callsign: callsign.into(), fingerprint, replace }).await
}

#[tokio::test(flavor = "multi_thread")]
async fn create_needs_the_notice() {
    let dir = tempfile::tempdir().unwrap();
    let (h, id) = builtin(dir.path(), "ZS6ABC").await;
    refused(h.call(AppCommand::CreateStationKey).await.unwrap_err(), "encryption.refused.notice");
    assert!(!private_key(dir.path(), &id).exists());
    let s = snapshot(&h).await.encryption;
    assert!(s.available && !s.has_key && !s.on && s.fingerprint.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_is_made_once_exported_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (h, id) = builtin(dir.path(), "ZS6ABC").await;
    create_key(&h).await;
    let private = std::fs::read(private_key(dir.path(), &id)).unwrap();
    assert_eq!(private.len(), 32);
    let s = snapshot(&h).await.encryption;
    assert!(s.has_key);
    refused(h.call(AppCommand::CreateStationKey).await.unwrap_err(), "encryption.refused.keyExists");
    assert_eq!(std::fs::read(private_key(dir.path(), &id)).unwrap(), private, "the key was overwritten");

    let out = dir.path().join("ZS6ABC.pub");
    h.call(AppCommand::ExportPublicKey { path: out.to_string_lossy().into_owned() }).await.unwrap();
    let public: [u8; 32] = std::fs::read(&out).unwrap().try_into().unwrap();
    assert_eq!(public, keys::public_of(&private.try_into().unwrap()));
    assert_eq!(s.fingerprint, Some(keys::fingerprint(&public)));

    h.call(AppCommand::SetEncryptionOn { on: true }).await.unwrap();
    assert!(snapshot(&h).await.encryption.on);
    h.call(AppCommand::DeleteStationKey).await.unwrap();
    assert!(!private_key(dir.path(), &id).exists());
    let s = snapshot(&h).await.encryption;
    assert!(!s.has_key && !s.on && s.fingerprint.is_none() && s.acknowledged);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_switch_needs_a_key_on_the_built_in_modem_and_only_the_notice_on_your_own() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _) = builtin(dir.path(), "ZS6ABC").await;
    let turn_on = AppCommand::SetEncryptionOn { on: true };
    refused(h.call(turn_on.clone()).await.unwrap_err(), "encryption.refused.notice");
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    refused(h.call(turn_on.clone()).await.unwrap_err(), "encryption.refused.noKey");
    h.call(AppCommand::SetEncryptionOn { on: false }).await.unwrap();

    add(&h, StationProfile::new_existing("ZS6OWN")).await;
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    h.call(turn_on).await.unwrap();
    let s = snapshot(&h).await.encryption;
    assert!(s.on && !s.available);
    refused(h.call(AppCommand::CreateStationKey).await.unwrap_err(), "encryption.refused.ownModem");
}

#[tokio::test(flavor = "multi_thread")]
async fn add_existing_callsign_without_replace_is_refused_with_both_fingerprints() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _) = builtin(dir.path(), "ZS6ABC").await;
    let first = pub_file(dir.path(), "zs6xyz-7.pub", 1);
    let second = pub_file(dir.path(), "new.pub", 2);
    match h.call(AppCommand::ReadPublicKey { path: first.clone() }).await.unwrap() {
        CommandOk::PeerKey { callsign, fingerprint, existing } => {
            assert_eq!((callsign.as_str(), existing), ("ZS6XYZ-7", None));
            assert_eq!(fingerprint, keys::fingerprint(&[1; 32]));
        }
        other => panic!("{other:?}"),
    }
    add_trusted(&h, &first, "zs6xyz-7", false).await.unwrap();
    // The same key again changes nothing and is not a replacement.
    add_trusted(&h, &first, "ZS6XYZ-7", false).await.unwrap();
    let message = refused(add_trusted(&h, &second, "ZS6XYZ-7", false).await.unwrap_err(), "encryption.refused.exists");
    for key in [[1; 32], [2; 32]] {
        assert!(message.contains(&keys::fingerprint(&key)), "{message}");
    }
    let trusted = snapshot(&h).await.encryption.trusted;
    assert_eq!(trusted.len(), 1);
    assert_eq!((trusted[0].callsign.as_str(), &trusted[0].fingerprint), ("ZS6XYZ-7", &keys::fingerprint(&[1; 32])));
    add_trusted(&h, &second, "ZS6XYZ-7", true).await.unwrap();
    assert_eq!(snapshot(&h).await.encryption.trusted[0].fingerprint, keys::fingerprint(&[2; 32]));
    h.call(AppCommand::RemoveTrustedStation { callsign: "ZS6XYZ-7".into() }).await.unwrap();
    assert!(snapshot(&h).await.encryption.trusted.is_empty());
}

/// A callsign becomes a file name, and a key file is 32 bytes: nothing else is
/// written, and nothing lands outside the trusted folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_bad_callsign_or_key_file_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _) = builtin(dir.path(), "ZS6ABC").await;
    let good = pub_file(dir.path(), "good.pub", 1);
    for call in ["ZS6ABC/P", "../ZS6ABC", "", "CON"] {
        field_error(add_trusted(&h, &good, call, true).await.unwrap_err(), "callsign");
        field_error(h.call(AppCommand::RemoveTrustedStation { callsign: call.into() }).await.unwrap_err(), "callsign");
    }
    for (name, len) in [("short.pub", 31), ("long.pub", 64)] {
        let p = dir.path().join(name);
        std::fs::write(&p, vec![1u8; len]).unwrap();
        let path = p.to_string_lossy().into_owned();
        field_error(add_trusted(&h, &path, "ZS6XYZ", true).await.unwrap_err(), "path");
        field_error(h.call(AppCommand::ReadPublicKey { path }).await.unwrap_err(), "path");
    }
    assert!(snapshot(&h).await.encryption.trusted.is_empty());
    let trusted = dir.path().join("stations").join("trusted");
    assert!(!trusted.exists() || std::fs::read_dir(trusted).unwrap().next().is_none());
}

/// The key saved is the one whose fingerprint the operator compared.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_file_changed_since_it_was_checked_is_not_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _) = builtin(dir.path(), "ZS6ABC").await;
    pub_file(dir.path(), "peer.pub", 1);
    let checked = mc_core::crypto::keys::fingerprint(&[1u8; 32]);
    // Swapped for another key after the operator looked at it.
    let path = pub_file(dir.path(), "peer.pub", 2);
    let cmd = AppCommand::AddTrustedStation { path, callsign: "ZS6XYZ".into(), fingerprint: checked, replace: false };
    refused(h.call(cmd).await.unwrap_err(), "encryption.refused.changed");
    assert!(snapshot(&h).await.encryption.trusted.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_profile_deletes_its_key_and_keeps_trusted() {
    let dir = tempfile::tempdir().unwrap();
    let (h, id) = builtin(dir.path(), "ZS6ABC").await;
    create_key(&h).await;
    add_trusted(&h, &pub_file(dir.path(), "x.pub", 1), "ZS6XYZ", false).await.unwrap();
    let second = add(&h, StationProfile::new_builtin("ZS6TWO")).await;
    let s = snapshot(&h).await.encryption;
    assert!(!s.has_key, "the second profile sees the first one's key");
    assert_eq!(s.trusted.len(), 1, "trusted stations are shared by all profiles");
    h.call(AppCommand::DeleteProfile { id: id.clone() }).await.unwrap();
    assert!(!private_key(dir.path(), &id).exists());
    assert_eq!(snapshot(&h).await.encryption.trusted.len(), 1);
    assert_ne!(id, second);
}

/// Contacts hold the public key under the callsign it was shared as: the
/// screen can say so after a change of callsign.
#[tokio::test(flavor = "multi_thread")]
async fn the_callsign_a_key_was_shared_under_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let (h, id) = builtin(dir.path(), "ZS6ABC").await;
    create_key(&h).await;
    assert_eq!(snapshot(&h).await.encryption.shared_as, None);
    let out = dir.path().join("ZS6ABC.pub").to_string_lossy().into_owned();
    h.call(AppCommand::ExportPublicKey { path: out }).await.unwrap();
    assert_eq!(snapshot(&h).await.encryption.shared_as.as_deref(), Some("ZS6ABC"));
    let mut changed = StationProfile::new_builtin("ZS6NEW");
    changed.id = id;
    h.call(AppCommand::SaveProfile { profile: changed }).await.unwrap();
    let s = snapshot(&h).await.encryption;
    assert!(s.has_key, "the key stays with the station");
    assert_eq!(s.shared_as.as_deref(), Some("ZS6ABC"));
    h.call(AppCommand::DeleteStationKey).await.unwrap();
    assert_eq!(snapshot(&h).await.encryption.shared_as, None);
}

/// Mercury finds a peer's key by file name, which cannot hold "/": a key for
/// such a callsign could never be used, so none is made or shared.
#[tokio::test(flavor = "multi_thread")]
async fn a_portable_callsign_gets_no_key() {
    let dir = tempfile::tempdir().unwrap();
    let (h, id) = builtin(dir.path(), "ZS6ABC").await;
    let mut portable = StationProfile::new_builtin("ZS6ABC/P");
    portable.id = id.clone();
    h.call(AppCommand::SaveProfile { profile: portable.clone() }).await.unwrap();
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    let err = h.call(AppCommand::CreateStationKey).await.unwrap_err();
    assert!(matches!(&err, AppError::Refused { reason: "encryption.refused.callsign", .. }), "{err:?}");
    assert!(!snapshot(&h).await.encryption.has_key);

    // A key made before the callsign became portable stays, but is not shared.
    let mut home = portable.clone();
    home.callsign = "ZS6ABC".into();
    h.call(AppCommand::SaveProfile { profile: home }).await.unwrap();
    create_key(&h).await;
    h.call(AppCommand::SaveProfile { profile: portable }).await.unwrap();
    let out = dir.path().join("ZS6ABC-P.pub");
    let err = h.call(AppCommand::ExportPublicKey { path: out.to_string_lossy().into_owned() }).await.unwrap_err();
    assert!(matches!(&err, AppError::Refused { reason: "encryption.refused.callsign", .. }), "{err:?}");
    assert!(!out.exists());
}

/// Where a profile's modem holds its copy of a trusted station's key.
fn peer_copy(dir: &Path, id: &str, call: &str) -> std::path::PathBuf {
    dir.join("stations").join(id).join("mercury").join("crypto").join("peers").join(format!("{call}.pub"))
}

/// Mercury trusts whatever is in its folder: removing a station must empty
/// every profile's folder of it, not only the selected one's.
#[tokio::test(flavor = "multi_thread")]
async fn removing_a_trusted_station_takes_its_key_from_every_modem_folder() {
    let dir = tempfile::tempdir().unwrap();
    let (h, first) = builtin(dir.path(), "ZS6ABC").await;
    add_trusted(&h, &pub_file(dir.path(), "peer.pub", 1), "ZS6XYZ", false).await.unwrap();
    assert!(peer_copy(dir.path(), &first, "ZS6XYZ").exists());
    add(&h, StationProfile::new_builtin("ZS6DEF")).await;
    h.call(AppCommand::RemoveTrustedStation { callsign: "ZS6XYZ".into() }).await.unwrap();
    assert!(!peer_copy(dir.path(), &first, "ZS6XYZ").exists(), "the other profile's modem still trusts it");
}

/// A copy that cannot be removed is still trusted: say so and keep the station
/// listed, so removing it can be tried again.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_the_modem_folder_keeps_is_not_reported_as_removed() {
    let dir = tempfile::tempdir().unwrap();
    let (h, id) = builtin(dir.path(), "ZS6ABC").await;
    let old = pub_file(dir.path(), "peer.pub", 1);
    add_trusted(&h, &old, "ZS6XYZ", false).await.unwrap();
    // A folder with something in it cannot be removed as a file, on any OS.
    let copy = peer_copy(dir.path(), &id, "ZS6XYZ");
    std::fs::remove_file(&copy).unwrap();
    std::fs::create_dir_all(copy.join("stuck")).unwrap();

    h.call(AppCommand::RemoveTrustedStation { callsign: "ZS6XYZ".into() }).await.unwrap_err();
    assert_eq!(snapshot(&h).await.encryption.trusted.len(), 1, "it was dropped from the list");
    let new = pub_file(dir.path(), "new.pub", 2);
    add_trusted(&h, &new, "ZS6XYZ", true).await.unwrap_err();
    assert_eq!(snapshot(&h).await.encryption.trusted[0].fingerprint, keys::fingerprint(&[1; 32]), "replaced anyway");

    std::fs::remove_dir_all(&copy).unwrap();
    h.call(AppCommand::RemoveTrustedStation { callsign: "ZS6XYZ".into() }).await.unwrap();
    assert!(snapshot(&h).await.encryption.trusted.is_empty());
}
