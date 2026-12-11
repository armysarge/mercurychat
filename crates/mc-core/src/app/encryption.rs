//! Encryption is Mercury's own (1.9.27). The app keeps, per station profile,
//! the acknowledgement of the legal notice, the switch and the private key
//! (a file in the station's Mercury folder); and one list of trusted stations'
//! public keys for the whole app.

use crate::app::builtin::ini::MercuryCrypto;
use crate::crypto::keys;
use serde::Serialize;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// A station whose public key is held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrustedStation {
    pub callsign: String,
    pub fingerprint: String,
}

/// What the UI is told. Never a private key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EncryptionState {
    /// This station's keys are set up in the app: it runs the built-in modem
    /// (or the simulator). Your own Mercury is configured by you.
    pub available: bool,
    pub has_key: bool,
    /// Of this station's public key, to compare with the other operator.
    pub fingerprint: Option<String>,
    /// The callsign the public key was last saved under to share.
    pub shared_as: Option<String>,
    /// The legal notice has been acknowledged for this profile.
    pub acknowledged: bool,
    /// The encryption switch of this profile.
    pub on: bool,
    /// Shared by all profiles.
    pub trusted: Vec<TrustedStation>,
}

/// The setting holding when a profile's notice was acknowledged (UTC).
pub fn ack_setting(profile_id: &str) -> String {
    format!("enc.ack.{profile_id}")
}

/// The setting holding a profile's encryption switch (`true` when on).
pub fn on_setting(profile_id: &str) -> String {
    format!("enc.on.{profile_id}")
}

/// The setting holding the callsign a profile's public key was shared under.
pub fn shared_setting(profile_id: &str) -> String {
    format!("enc.shared.{profile_id}")
}

/// Earlier builds stored a key derived from a passphrase under this prefix.
/// Nothing uses it any more; it is removed when the station is opened.
pub(crate) const OLD_KEY_PREFIX: &str = "enc.key.";

/// A station profile's key folder, inside its Mercury folder.
pub fn crypto_dir(stations: &Path, profile_id: &str) -> PathBuf {
    stations.join(profile_id).join("mercury").join("crypto")
}

/// A station profile's private key.
pub fn private_key_file(stations: &Path, profile_id: &str) -> PathBuf {
    crypto_dir(stations, profile_id).join("station.key")
}

/// What the built-in Mercury's ini says about those files, relative to the
/// Mercury folder it is started in.
pub fn mercury_crypto() -> MercuryCrypto {
    MercuryCrypto { key_file: "crypto/station.key".into(), peers_dir: "crypto/peers".into() }
}

/// Make a profile's `peers_dir` hold exactly the trusted list. Mercury reads it
/// at each call, so a change needs no restart.
pub fn sync_peers(stations: &Path, profile_id: &str) -> io::Result<()> {
    let peers = crypto_dir(stations, profile_id).join("peers");
    std::fs::create_dir_all(&peers)?;
    let names: Vec<String> = trusted_stations(stations).iter().map(|t| format!("{}.pub", t.callsign)).collect();
    for entry in std::fs::read_dir(&peers)? {
        let entry = entry?;
        let name = entry.file_name();
        if !names.iter().any(|n| name.to_str() == Some(n)) {
            std::fs::remove_file(entry.path())?;
        }
    }
    for name in &names {
        std::fs::copy(trusted_dir(stations).join(name), peers.join(name))?;
    }
    Ok(())
}

/// Take a station's key out of every profile's `peers_dir`. Mercury trusts what
/// is there, so this comes before the trusted list changes: if a copy stays,
/// the list still names the station and the operator can try again.
pub fn revoke_peer(stations: &Path, file_callsign: &str) -> io::Result<()> {
    let profiles = match std::fs::read_dir(stations) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    let mut failed = Ok(());
    for profile in profiles {
        let peers = profile?.path().join("mercury").join("crypto").join("peers");
        match std::fs::remove_file(peers.join(format!("{file_callsign}.pub"))) {
            // A file among the station folders has no folder under it.
            Err(e) if !matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => failed = Err(e),
            _ => {}
        }
    }
    failed
}

/// The trusted stations' public keys, one `<CALLSIGN>.pub` each.
pub fn trusted_dir(stations: &Path) -> PathBuf {
    stations.join("trusted")
}

pub fn trusted_file(stations: &Path, file_callsign: &str) -> PathBuf {
    trusted_dir(stations).join(format!("{file_callsign}.pub"))
}

/// A key file's 32 bytes; `None` when it is any other size. At most one byte
/// more than a key is read, whatever the file is.
pub fn read_key_file(path: &Path) -> io::Result<Option<[u8; 32]>> {
    let mut bytes = Vec::with_capacity(33);
    std::fs::File::open(path)?.take(33).read_to_end(&mut bytes)?;
    Ok(keys::read_public(&bytes).ok())
}

/// This station's private key file: as [`read_key_file`], with every copy of
/// its bytes wiped from memory when dropped (audit L19).
pub fn read_private_key_file(path: &Path) -> io::Result<Option<keys::PrivateKey>> {
    let mut bytes = zeroize::Zeroizing::new(Vec::with_capacity(33));
    std::fs::File::open(path)?.take(33).read_to_end(&mut bytes)?;
    Ok(<[u8; 32]>::try_from(bytes.as_slice()).ok().map(zeroize::Zeroizing::new))
}

/// Create a private key file that only the user can read; never over an
/// existing one.
pub fn write_private_key(path: &Path, key: &[u8; 32]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    let written = file.write_all(key).and_then(|()| file.sync_all());
    if written.is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    written
}

/// The trusted list, by callsign. Files that are not a key named after a
/// callsign are passed over.
pub fn trusted_stations(stations: &Path) -> Vec<TrustedStation> {
    let Ok(entries) = std::fs::read_dir(trusted_dir(stations)) else { return Vec::new() };
    let mut list: Vec<TrustedStation> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let callsign = keys::file_callsign(name.strip_suffix(".pub")?).ok()?;
            let key = read_key_file(&e.path()).ok()??;
            Some(TrustedStation { callsign, fingerprint: keys::fingerprint(&key) })
        })
        .collect();
    list.sort_by(|a, b| a.callsign.cmp(&b.callsign));
    list
}
