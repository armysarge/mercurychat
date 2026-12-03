//! The notice about encryption, one acknowledgement per station profile. Keys
//! and trusted stations are files (Mercury does the encryption).

use mc_core::app::encryption::ack_setting;
use mc_core::app::{spawn_app, AppCommand, AppError, AppHandle, AppOptions, AppSnapshot, CommandOk};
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
