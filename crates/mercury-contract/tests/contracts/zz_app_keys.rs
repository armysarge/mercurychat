//! MercuryChat's own encryption setup on real Mercury. Named to run last:
//! station A overhears B answering the third station here, and Mercury then
//! holds A's own calls to B for some minutes ("is connecting with another
//! station"), which would fail whatever contract came next.

use crate::crypto::{hang_up, security};
use mc_core::app::builtin::{BuiltInStart, MercuryPtt, Supervisor};
use mc_core::app::encryption;
use mc_core::crypto::keys;
use mc_core::profile::BuiltInPorts;
use mercury_adapter::{Ack, Callsign, Command, Endpoint};
use mercury_contract::{attach, contract, Station, Tag};

/// The whole chain MercuryChat sets up: a key pair the app made, in the
/// folders the app writes, read by a Mercury the app's supervisor starts from
/// its generated ini (relative paths), linking encrypted with station B.
#[tokio::test(flavor = "multi_thread")]
async fn app_made_keys_give_an_encrypted_link() {
    contract("app_made_keys_give_an_encrypted_link", Tag::RealOnly, |t| async move {
        let lab = std::path::PathBuf::from(std::env::var("MC_CRYPTO_DIR").expect("MC_CRYPTO_DIR"));
        let dir = tempfile::tempdir().unwrap();
        let (private, public) = keys::generate();
        let crypto = encryption::mercury_crypto();
        encryption::write_private_key(&dir.path().join(&crypto.key_file), &private).unwrap();
        let peers = dir.path().join(&crypto.peers_dir);
        std::fs::create_dir_all(&peers).unwrap();
        std::fs::copy(lab.join("a").join("N0CTB.pub"), peers.join("N0CTB.pub")).unwrap();
        std::fs::write(lab.join("b").join("N0CTC.pub"), public).unwrap();
        // The lab's null sinks, as Mercury would have saved a chosen card.
        std::fs::write(
            dir.path().join("mercury.ini"),
            "[main]\nsound_system = pulse\ninput_device = \"b_to_a.monitor\"\noutput_device = \"a_to_b\"\n",
        )
        .unwrap();
        let ports = BuiltInPorts { control: 8500, broadcast: 8600, ui: 10200, rigctld: 4700 };
        let cfg = BuiltInStart {
            mercury: std::env::var("MC_MERCURY_BIN").expect("MC_MERCURY_BIN").into(),
            dir: dir.path().to_path_buf(),
            ports,
            ptt: MercuryPtt::None,
            crypto: Some(crypto),
            audio_null: false,
        };
        let sup = Supervisor::start(cfg).await.unwrap_or_else(|e| panic!("the built-in Mercury did not start: {e:?}"));
        let c_station = Station {
            ep: Endpoint::base("127.0.0.1", ports.control),
            bcast: ([127, 0, 0, 1], ports.broadcast).into(),
            ws: None,
            call: Callsign::parse("N0CTC").unwrap(),
        };
        let mut c = attach(&c_station, &t).await;
        let mut b = attach(&t.b, &t).await;
        for (x, call) in [(&c, &c_station.call), (&b, &t.b.call)] {
            assert_eq!(x.client.command(&Command::MyCall(call.clone())).await, Ok(Ack::Ok));
        }
        assert_eq!(b.client.command(&Command::Listen(true)).await, Ok(Ack::Ok));
        let connect = Command::Connect { mycall: c_station.call.clone(), theircall: t.b.call.clone() };
        assert_eq!(c.client.command(&connect).await, Ok(Ack::Ok));
        assert!(security(&t, &mut c, "the link line on the app's modem").await);
        assert!(security(&t, &mut b, "the link line on B").await);
        hang_up(&t, &mut c, &mut b).await;
        drop(c);
        sup.stop().await;
        std::fs::remove_file(lab.join("b").join("N0CTC.pub")).unwrap();
    })
    .await;
}
