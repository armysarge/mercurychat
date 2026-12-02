//! The encryption key and the notice about it, one pair per station profile
//! (docs/E1-encryption-design.md sections 1 to 3). E1a only stores them: no
//! frame is sealed yet.

use crate::crypto::Strength;
use serde::Serialize;
use ts_rs::TS;

/// What the UI is told. Never the key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EncryptionState {
    pub has_key: bool,
    /// `XXXX-XXXX-XXXX`, to read to the other station.
    pub key_check: Option<String>,
    /// The legal notice has been acknowledged for this profile.
    pub acknowledged: bool,
}

/// The answer to a passphrase hint request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EncryptionHint {
    /// `None` under the minimum length.
    pub strength: Option<Strength>,
    #[ts(type = "number")]
    pub min: u32,
}

/// The setting holding a profile's derived key (hex).
pub fn key_setting(profile_id: &str) -> String {
    format!("enc.key.{profile_id}")
}

/// The setting holding when a profile's notice was acknowledged (UTC).
pub fn ack_setting(profile_id: &str) -> String {
    format!("enc.ack.{profile_id}")
}
