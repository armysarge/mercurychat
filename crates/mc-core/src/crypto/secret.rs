//! A string that must not appear in a log: the passphrase typed in the UI. Its
//! `Debug` shows nothing, so a command that holds one can be printed safely.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;
use zeroize::Zeroize;

/// On the wire it is a plain string (written by hand: `ts-rs` cannot read
/// `#[serde(transparent)]`).
#[derive(Clone, PartialEq, Eq, TS)]
#[ts(type = "string")]
pub struct Secret(String);

impl Serialize for Secret {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d).map(Secret)
    }
}

impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Secret(s.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_plain_string_on_the_wire_and_silent_in_debug() {
        let s: Secret = serde_json::from_str("\"correct horse\"").unwrap();
        assert_eq!(s.expose(), "correct horse");
        assert_eq!(serde_json::to_string(&s).unwrap(), "\"correct horse\"");
        assert_eq!(format!("{s:?}"), "Secret(..)");
    }
}
