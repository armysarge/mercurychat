//! A passphrase becomes a 32-byte key (Argon2id, a fixed public salt, so two
//! stations that type the same phrase get the same key without exchanging
//! anything) and a short key check the operators can read to each other.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The shortest passphrase accepted, in characters after normalising.
pub const MIN_PASSPHRASE_CHARS: usize = 8;

/// A 32-byte key. Wiped when dropped; its `Debug` never shows it.
pub struct Key([u8; 32]);

#[derive(Debug, PartialEq, Eq)]
pub enum KeyError {
    TooShort { min: usize },
}

/// How well a passphrase protects the key. A guide, not a guarantee.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Strength {
    Weak,
    Fair,
    Good,
}

/// The passphrase as both stations must read it: Unicode NFKC (so an accented
/// letter typed as one character or as two is the same), without leading or
/// trailing whitespace (a pasted newline or a stray space must not make a
/// different key). Spaces inside count.
pub fn normalise(passphrase: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    passphrase.nfkc().collect::<String>().trim().to_string()
}

/// The fixed, public salt: the same on every station, so no exchange is needed.
/// An eavesdropper can therefore try phrases offline; only a long phrase
/// protects the key (docs/E1-encryption-design.md 3.1).
const SALT: &[u8] = b"MercuryChat-E1-key-v1";

/// Argon2id: 128 MiB, 8 passes, 1 lane: 0.73 s per guess with the reference C
/// implementation on the development PC (2 Dec 2026), a few seconds on a
/// Raspberry Pi. Paid once, when a key is set; the derived key is what is kept.
fn argon2() -> argon2::Argon2<'static> {
    let params = argon2::Params::new(128 * 1024, 8, 1, Some(32)).expect("fixed parameters are valid");
    argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
}

pub fn derive(passphrase: &str) -> Result<Key, KeyError> {
    let phrase = normalise(passphrase);
    if phrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(KeyError::TooShort { min: MIN_PASSPHRASE_CHARS });
    }
    let mut out = [0u8; 32];
    argon2().hash_password_into(phrase.as_bytes(), SALT, &mut out).expect("fixed parameters and salt are valid");
    Ok(Key(out))
}

/// A guide for the operator: under 8 characters is refused (`None`), a phrase
/// that repeats a few characters is weak however long, then by length.
pub fn strength(passphrase: &str) -> Option<Strength> {
    let phrase = normalise(passphrase);
    let length = phrase.chars().count();
    if length < MIN_PASSPHRASE_CHARS {
        return None;
    }
    let distinct = phrase.chars().collect::<std::collections::HashSet<_>>().len();
    Some(match length {
        _ if distinct < 5 => Strength::Weak,
        0..=11 => Strength::Weak,
        12..=19 => Strength::Fair,
        _ => Strength::Good,
    })
}

impl Key {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    pub fn from_hex(s: &str) -> Option<Key> {
        let bytes = hex::decode(s).ok()?;
        Some(Key(bytes.try_into().ok()?))
    }

    /// Three groups of four upper-case hex characters, read from one station to
    /// the other to show both hold the same key. It reveals nothing usable: it
    /// is 48 bits of a hash of the key.
    pub fn check(&self) -> String {
        use sha2::{Digest, Sha256};
        let digest = Sha256::new().chain_update(b"MCH-ENC1-CHECK").chain_update(self.0).finalize();
        let hex = hex::encode_upper(&digest[..6]);
        format!("{}-{}-{}", &hex[0..4], &hex[4..8], &hex[8..12])
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.0.zeroize();
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(p: &str) -> Key {
        derive(p).unwrap()
    }

    #[test]
    fn eight_characters_are_accepted_and_seven_refused() {
        assert!(derive("abcdefgh").is_ok());
        assert_eq!(derive("abcdefg").unwrap_err(), KeyError::TooShort { min: 8 });
        assert_eq!(derive("").unwrap_err(), KeyError::TooShort { min: 8 });
        // Counted in characters, not bytes: seven accented letters are seven.
        assert!(derive("ééééééé").is_err());
    }

    #[test]
    fn the_same_phrase_gives_the_same_key_and_another_gives_another() {
        assert_eq!(key("correct horse").as_bytes(), key("correct horse").as_bytes());
        assert_ne!(key("correct horse").as_bytes(), key("correct horsf").as_bytes());
    }

    #[test]
    fn different_unicode_forms_of_one_phrase_give_one_key() {
        let one = "caf\u{e9}-phrase"; // é as one character
        let two = "cafe\u{301}-phrase"; // e and a combining accent
        assert_ne!(one, two);
        assert_eq!(key(one).as_bytes(), key(two).as_bytes());
    }

    #[test]
    fn outer_whitespace_and_a_trailing_newline_are_ignored() {
        assert_eq!(key("correct horse\n").as_bytes(), key("correct horse").as_bytes());
        assert_eq!(key("  correct horse \r\n").as_bytes(), key("correct horse").as_bytes());
    }

    #[test]
    fn inner_spaces_matter() {
        assert_ne!(key("correct horse").as_bytes(), key("correcthorse").as_bytes());
        assert_eq!(normalise("a  b"), "a  b");
    }

    #[test]
    fn the_key_check_has_three_groups_of_four_upper_case_hex_characters() {
        let c = key("correct horse").check();
        let groups: Vec<&str> = c.split('-').collect();
        assert_eq!(groups.len(), 3, "{c}");
        for g in groups {
            assert_eq!(g.len(), 4, "{c}");
            assert!(g.chars().all(|ch| ch.is_ascii_digit() || ('A'..='F').contains(&ch)), "{c}");
        }
        assert_ne!(c, key("correct horsf").check());
    }

    /// Recorded once, and equal to the reference C implementation's output
    /// (`argon2 MercuryChat-E1-key-v1 -id -t 8 -m 17 -p 1 -l 32`). It must never
    /// change: the other station derives the same key from the same phrase, so a
    /// change would lock every pair of stations out of each other.
    #[test]
    fn a_known_phrase_gives_a_fixed_key_and_check() {
        let k = key("correct horse battery staple");
        assert_eq!(k.to_hex(), "6ac77ed826a88974a9b81ee357dfaa953c6fafedc0d11c3aa82d629749fa7ed4");
        assert_eq!(k.check(), "6B22-FE1E-BA01");
    }

    #[test]
    fn hex_round_trips_and_rejects_bad_input() {
        let k = key("correct horse");
        assert_eq!(Key::from_hex(&k.to_hex()).unwrap().as_bytes(), k.as_bytes());
        assert!(Key::from_hex("").is_none());
        assert!(Key::from_hex(&"ab".repeat(31)).is_none(), "too short");
        assert!(Key::from_hex(&"ab".repeat(33)).is_none(), "too long");
        assert!(Key::from_hex(&"zz".repeat(32)).is_none(), "not hex");
    }

    #[test]
    fn debug_output_never_shows_the_key() {
        let k = key("correct horse");
        let shown = format!("{k:?}");
        assert_eq!(shown, "Key(..)");
        assert!(!shown.contains(&k.to_hex()[..8]));
    }

    #[test]
    fn strength_is_none_under_eight_weak_to_eleven_fair_to_nineteen_good_from_twenty() {
        assert_eq!(strength("abcdefg"), None);
        assert_eq!(strength("abcd1234"), Some(Strength::Weak)); // 8
        assert_eq!(strength("abcd1234xyz"), Some(Strength::Weak)); // 11
        assert_eq!(strength("abcd1234xyzq"), Some(Strength::Fair)); // 12
        assert_eq!(strength("abcd1234xyzqrstuvwx"), Some(Strength::Fair)); // 19
        assert_eq!(strength("abcd1234xyzqrstuvwxy"), Some(Strength::Good)); // 20
    }

    #[test]
    fn a_phrase_of_one_repeated_character_is_weak() {
        assert_eq!(strength("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), Some(Strength::Weak));
    }
}
