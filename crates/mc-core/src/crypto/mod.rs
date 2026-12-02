//! Optional encryption with a key the operator sets (docs/E1-encryption-design.md).
//! Off unless a key is set and the operator turns it on for a conversation.

pub mod key;
pub mod secret;

pub use key::{derive, normalise, strength, Key, KeyError, Strength, MIN_PASSPHRASE_CHARS};
pub use secret::Secret;
