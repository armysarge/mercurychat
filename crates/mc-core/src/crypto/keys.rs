//! Mercury's key files: 32 raw bytes of X25519, one private key per station
//! and one `<CALLSIGN>.pub` per trusted station.

use rand::TryRngCore;
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

/// A private key's bytes, wiped from memory when dropped (audit L19).
pub type PrivateKey = Zeroizing<[u8; 32]>;

/// The longest callsign with its SSID that names a key file.
const MAX_CALLSIGN: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    /// Not a key file: it must be exactly 32 bytes.
    NotAKey,
    /// Not a callsign that can name a key file.
    NotACallsign,
}

/// A new key pair, from the operating system's randomness: (private, public).
pub fn generate() -> (PrivateKey, [u8; 32]) {
    let mut private = Zeroizing::new([0u8; 32]);
    rand::rngs::OsRng.try_fill_bytes(private.as_mut()).expect("the operating system provides randomness");
    let public = public_of(&private);
    (private, public)
}

/// The public key belonging to a private key file. The secret made from it
/// is wiped when dropped.
pub fn public_of(private: &[u8; 32]) -> [u8; 32] {
    PublicKey::from(&StaticSecret::from(*private)).to_bytes()
}

/// What two operators compare: the first 8 bytes of SHA-256 of the public key,
/// 16 hex digits, as Mercury prints it.
pub fn fingerprint(public: &[u8; 32]) -> String {
    Sha256::digest(public)[..8].iter().map(|b| format!("{b:02x}")).collect()
}

pub fn read_public(bytes: &[u8]) -> Result<[u8; 32], KeyError> {
    bytes.try_into().map_err(|_| KeyError::NotAKey)
}

/// The callsign as it names a key file (`<CALLSIGN>.pub`): uppercase, with its
/// SSID. Only letters, digits and `-`, so it can never leave its folder, and
/// never a name Windows keeps for a device.
pub fn file_callsign(call: &str) -> Result<String, KeyError> {
    let c = call.trim().to_ascii_uppercase();
    let plain = !c.is_empty()
        && c.len() <= MAX_CALLSIGN
        && c.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
        && c.bytes().any(|b| b.is_ascii_alphanumeric());
    let device = matches!(c.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (c.len() == 4 && (c.starts_with("COM") || c.starts_with("LPT")) && c.as_bytes()[3].is_ascii_digit());
    if plain && !device {
        Ok(c)
    } else {
        Err(KeyError::NotACallsign)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex32(s: &str) -> [u8; 32] {
        std::array::from_fn(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
    }

    #[test]
    fn the_fingerprint_is_the_first_eight_bytes_of_sha256() {
        assert_eq!(fingerprint(&[0u8; 32]), "66687aadf862bd77");
        // A public key made by Mercury's own mercury_keygen, with the
        // fingerprint it printed for it.
        let mercury = hex32("d3c61cd6a3651ed30a0bae773bb5513700713c95806bdfc911e2904d3cc85d3c");
        assert_eq!(fingerprint(&mercury), "15f742d27d6487bb");
    }

    /// The X25519 example of RFC 7748 section 6.1, as libsodium computes it.
    #[test]
    fn the_public_key_follows_rfc_7748() {
        let private = hex32("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
        let public = hex32("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a");
        assert_eq!(public_of(&private), public);
    }

    #[test]
    fn generated_pairs_match_and_differ() {
        let (private, public) = generate();
        assert_eq!(public_of(&private), public);
        assert_ne!(generate().0, private);
    }

    #[test]
    fn only_a_32_byte_file_is_a_public_key() {
        assert_eq!(read_public(&[7u8; 32]), Ok([7u8; 32]));
        for len in [0, 31, 33, 64] {
            assert_eq!(read_public(&vec![7u8; len]), Err(KeyError::NotAKey), "{len} bytes");
        }
    }

    #[test]
    fn a_key_file_is_named_only_after_a_plain_callsign() {
        assert_eq!(file_callsign("zs6abc-7").unwrap(), "ZS6ABC-7");
        assert_eq!(file_callsign(" ZS6ABC ").unwrap(), "ZS6ABC");
        for bad in [
            "",
            "ZS6ABC/P",
            "..",
            "a\\b",
            "ZS6 ABC",
            "ZS6ABC.pub",
            "----",
            "ABCDEFGHIJKLMNO",
            "COM1",
            "lpt9",
            "CON",
            "Ä1",
        ] {
            assert_eq!(file_callsign(bad), Err(KeyError::NotACallsign), "{bad:?}");
        }
    }
}
