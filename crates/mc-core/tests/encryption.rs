//! E1a: one encryption key per station profile, behind an acknowledged legal
//! notice. The key is stored and reported, never sent anywhere: the snapshot
//! carries only that a key exists and its check.

use mc_core::app::encryption::{ack_setting, key_setting};
use mc_core::app::{spawn_app, AppCommand, AppError, AppHandle, AppOptions, AppSnapshot, CommandOk};
use mc_core::crypto::{derive, Secret, Strength};
use mc_core::profile::StationProfile;
use mc_storage::Store;
use std::path::Path;

const PHRASE: &str = "correct horse battery staple";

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

async fn set_key(h: &AppHandle, phrase: &str) -> Result<CommandOk, AppError> {
    h.call(AppCommand::SetEncryptionKey { passphrase: Secret::new(phrase) }).await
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
async fn a_key_cannot_be_set_before_the_notice_is_acknowledged() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _) = start(&dir.path().join("mercurychat.db")).await;
    let e = set_key(&h, PHRASE).await.unwrap_err();
    field_error(e, "ack");
    let s = snapshot(&h).await;
    assert!(!s.encryption.has_key);
    assert!(!s.encryption.acknowledged);
}

#[tokio::test(flavor = "multi_thread")]
async fn after_the_notice_a_key_is_set_and_only_its_presence_and_check_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _) = start(&dir.path().join("mercurychat.db")).await;
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    set_key(&h, PHRASE).await.unwrap();
    let s = snapshot(&h).await;
    assert!(s.encryption.acknowledged);
    assert!(s.encryption.has_key);
    let key = derive(PHRASE).unwrap();
    assert_eq!(s.encryption.key_check.as_deref(), Some(key.check().as_str()));
    // Nothing that could rebuild or reveal the key is in what the UI receives.
    let wire = serde_json::to_string(&s).unwrap();
    assert!(!wire.contains(&key.to_hex()), "the key is in the snapshot");
    assert!(!wire.contains(PHRASE), "the passphrase is in the snapshot");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_passphrase_under_eight_characters_is_refused_naming_the_minimum() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _) = start(&dir.path().join("mercurychat.db")).await;
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    let msg = field_error(set_key(&h, "short").await.unwrap_err(), "passphrase");
    assert!(msg.contains('8'), "{msg}");
    assert!(!msg.contains("short"), "the passphrase is echoed: {msg}");
    assert!(!snapshot(&h).await.encryption.has_key);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_key_replaces_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _) = start(&dir.path().join("mercurychat.db")).await;
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    set_key(&h, PHRASE).await.unwrap();
    let first = snapshot(&h).await.encryption.key_check;
    set_key(&h, "another phrase entirely").await.unwrap();
    let second = snapshot(&h).await.encryption.key_check;
    assert!(first.is_some() && second.is_some());
    assert_ne!(first, second);
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_the_key_deletes_every_copy_and_keeps_the_acknowledgement() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mercurychat.db");
    let (h, id) = start(&db).await;
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    set_key(&h, PHRASE).await.unwrap();
    assert!(Store::open(&db).unwrap().setting(&key_setting(&id)).unwrap().is_some(), "stored");
    h.call(AppCommand::RemoveEncryptionKey).await.unwrap();
    let store = Store::open(&db).unwrap();
    assert_eq!(store.setting(&key_setting(&id)).unwrap(), None, "the key is still in the database");
    assert!(store.setting(&ack_setting(&id)).unwrap().is_some(), "the acknowledgement went too");
    let s = snapshot(&h).await;
    assert!(!s.encryption.has_key && s.encryption.key_check.is_none() && s.encryption.acknowledged);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_key_and_the_acknowledgement_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mercurychat.db");
    let check = {
        let (h, _) = start(&db).await;
        h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
        set_key(&h, PHRASE).await.unwrap();
        snapshot(&h).await.encryption.key_check
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let (h, _) = start(&db).await;
    let s = snapshot(&h).await;
    assert!(s.encryption.has_key && s.encryption.acknowledged);
    assert_eq!(s.encryption.key_check, check);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_profile_has_its_own_key() {
    let dir = tempfile::tempdir().unwrap();
    let (h, first) = start(&dir.path().join("mercurychat.db")).await;
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    set_key(&h, PHRASE).await.unwrap();
    let second =
        match h.call(AppCommand::SaveProfile { profile: StationProfile::new_existing("ZS6XYZ") }).await.unwrap() {
            CommandOk::Profile(p) => p.id,
            other => panic!("{other:?}"),
        };
    h.call(AppCommand::SelectProfile { id: Some(second) }).await.unwrap();
    let s = snapshot(&h).await;
    assert!(!s.encryption.has_key && !s.encryption.acknowledged, "the second profile sees the first one's key");
    h.call(AppCommand::SelectProfile { id: Some(first) }).await.unwrap();
    assert!(snapshot(&h).await.encryption.has_key);
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_profile_deletes_its_key_and_acknowledgement() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mercurychat.db");
    let (h, id) = start(&db).await;
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    set_key(&h, PHRASE).await.unwrap();
    h.call(AppCommand::DeleteProfile { id: id.clone() }).await.unwrap();
    let store = Store::open(&db).unwrap();
    assert_eq!(store.setting(&key_setting(&id)).unwrap(), None);
    assert_eq!(store.setting(&ack_setting(&id)).unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_selected_profile_there_is_nothing_to_set() {
    let dir = tempfile::tempdir().unwrap();
    let h = spawn_app(Store::open(&dir.path().join("mercurychat.db")).unwrap(), AppOptions::default());
    let msg = field_error(h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap_err(), "profile");
    assert!(!msg.is_empty());
    assert_eq!(snapshot(&h).await.encryption, Default::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_hint_stores_nothing_and_names_the_minimum() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mercurychat.db");
    let (h, id) = start(&db).await;
    for (phrase, want) in
        [("short", None), ("abcd1234", Some(Strength::Weak)), ("a long sentence of many words", Some(Strength::Good))]
    {
        match h.call(AppCommand::EncryptionPassphraseHint { passphrase: Secret::new(phrase) }).await.unwrap() {
            CommandOk::EncryptionHint(hint) => {
                assert_eq!(hint.strength, want, "{phrase}");
                assert_eq!(hint.min, 8);
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(Store::open(&db).unwrap().setting(&key_setting(&id)).unwrap(), None);
    assert!(!snapshot(&h).await.encryption.has_key);
}

#[test]
fn a_command_holding_a_passphrase_prints_without_it() {
    let cmd = AppCommand::SetEncryptionKey { passphrase: Secret::new("hunter2-hunter2") };
    let shown = format!("{cmd:?}");
    assert!(!shown.contains("hunter2"), "{shown}");
}

/// Hashing a passphrase takes a second or more on a small computer. The core
/// must keep answering meanwhile: a held actor would delay keying a radio.
#[tokio::test(flavor = "multi_thread")]
async fn the_app_keeps_answering_while_a_key_is_being_hashed() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _) = start(&dir.path().join("mercurychat.db")).await;
    h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    let h2 = h.clone();
    let setting = tokio::spawn(async move { set_key(&h2, PHRASE).await });
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    let t = std::time::Instant::now();
    let s = snapshot(&h).await;
    let answered_in = t.elapsed();
    assert!(!setting.is_finished(), "the hash finished before the test could look: make the phrase slower to hash");
    assert!(answered_in < std::time::Duration::from_millis(250), "the snapshot waited {answered_in:?} for the hash");
    assert!(!s.encryption.has_key, "the key was not stored yet");
    setting.await.unwrap().unwrap();
    assert!(snapshot(&h).await.encryption.has_key);
}
