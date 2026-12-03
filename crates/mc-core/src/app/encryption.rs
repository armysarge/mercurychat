//! Encryption is Mercury's own (1.9.27). The app keeps, per station profile,
//! the acknowledgement of the legal notice about it.

use serde::Serialize;
use ts_rs::TS;

/// What the UI is told. Never a key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EncryptionState {
    /// The legal notice has been acknowledged for this profile.
    pub acknowledged: bool,
}

/// The setting holding when a profile's notice was acknowledged (UTC).
pub fn ack_setting(profile_id: &str) -> String {
    format!("enc.ack.{profile_id}")
}

/// Earlier builds stored a key derived from a passphrase under this prefix.
/// Nothing uses it any more; it is removed when the station is opened.
pub(crate) const OLD_KEY_PREFIX: &str = "enc.key.";
