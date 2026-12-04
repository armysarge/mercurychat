//! MercuryChat's own Mercury setups on real Mercury: its supervisor's Mercury
//! calling station B. Named to run last: station A overhears B answering the
//! third station here, and Mercury then holds A's own calls to B for some
//! minutes ("is connecting with another station"), which would fail whatever
//! contract came next.

use crate::crypto::{hang_up, security};
use mc_core::app::builtin::ini::MercuryCrypto;
use mc_core::app::builtin::{BuiltInStart, MercuryPtt, Supervisor};
use mc_core::app::encryption;
use mc_core::crypto::keys;
use mc_core::profile::BuiltInPorts;
use mercury_adapter::{Ack, Attachment, Callsign, Command, ControlEvent, Endpoint};
use mercury_contract::{attach, contract, next_event, Station, Tag, Target};

/// Station C: a Mercury the app's supervisor starts in `dir` from its generated
/// ini, with the app's crypto settings or (no key) with encryption off.
async fn app_mercury(dir: &std::path::Path, crypto: Option<MercuryCrypto>) -> (Supervisor, Station) {
    // The lab's null sinks, as Mercury would have saved a chosen card.
    std::fs::write(
        dir.join("mercury.ini"),
        "[main]\nsound_system = pulse\ninput_device = \"b_to_a.monitor\"\noutput_device = \"a_to_b\"\n",
    )
    .unwrap();
    let ports = BuiltInPorts { control: 8500, broadcast: 8600, ui: 10200, rigctld: 4700 };
    let cfg = BuiltInStart {
        mercury: std::env::var("MC_MERCURY_BIN").expect("MC_MERCURY_BIN").into(),
        dir: dir.to_path_buf(),
        ports,
        ptt: MercuryPtt::None,
        crypto,
        audio_null: false,
    };
    let sup = Supervisor::start(cfg).await.unwrap_or_else(|e| panic!("the built-in Mercury did not start: {e:?}"));
    let station = Station {
        ep: Endpoint::base("127.0.0.1", ports.control),
        bcast: ([127, 0, 0, 1], ports.broadcast).into(),
        ws: None,
        call: Callsign::parse("N0CTC").unwrap(),
    };
    (sup, station)
}

/// `x` calls B, which listens.
async fn call_b(t: &Target, x: &mut Attachment, from: &Callsign, b: &mut Attachment) {
    for (s, call) in [(&*x, from), (&*b, &t.b.call)] {
        assert_eq!(s.client.command(&Command::MyCall(call.clone())).await, Ok(Ack::Ok));
    }
    assert_eq!(b.client.command(&Command::Listen(true)).await, Ok(Ack::Ok));
    let connect = Command::Connect { mycall: from.clone(), theircall: t.b.call.clone() };
    assert_eq!(x.client.command(&connect).await, Ok(Ack::Ok));
}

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
        let (sup, c_station) = app_mercury(dir.path(), Some(crypto)).await;
        let mut c = attach(&c_station, &t).await;
        let mut b = attach(&t.b, &t).await;
        call_b(&t, &mut c, &c_station.call, &mut b).await;
        assert!(security(&t, &mut c, "the link line on the app's modem").await);
        assert!(security(&t, &mut b, "the link line on B").await);
        hang_up(&t, &mut c, &mut b).await;
        drop(c);
        sup.stop().await;
        std::fs::remove_file(lab.join("b").join("N0CTC.pub")).unwrap();
    })
    .await;
}

/// A station with `[crypto] mode = off`, as the app's Mercury runs without a
/// key. The app sends `ENCRYPT` on every attach and does not listen or call
/// unless it is answered `OK`: it is, `DISABLED` either way, and the station
/// still connects, with no link line after its `CONNECTED`.
#[tokio::test(flavor = "multi_thread")]
async fn crypto_off_station_takes_encrypt_and_connects() {
    contract("crypto_off_station_takes_encrypt_and_connects", Tag::Both, |t| async move {
        let dir = tempfile::tempdir().unwrap();
        let (sup, station) = match t.fake() {
            Some(net) => {
                net.set_crypto(0, false);
                (None, t.a.clone())
            }
            None => {
                let (sup, c) = app_mercury(dir.path(), None).await;
                (Some(sup), c)
            }
        };
        let mut x = attach(&station, &t).await;
        let mut b = attach(&t.b, &t).await;
        for on in [false, true] {
            assert_eq!(x.client.command(&Command::Encrypt(on)).await, Ok(Ack::Ok), "ENCRYPT {on}");
            let status = |e: &ControlEvent| matches!(e, ControlEvent::Encryption { .. });
            assert_eq!(
                next_event(&mut x, t.reply(), "the status", status).await,
                ControlEvent::Encryption { ready: false }
            );
        }
        call_b(&t, &mut x, &station.call, &mut b).await;
        let connected = |e: &ControlEvent| matches!(e, ControlEvent::Connected { .. });
        next_event(&mut x, t.arq_timeout(), "CONNECTED", connected).await;
        assert!(!security(&t, &mut b, "the link line on B").await);
        assert_eq!(x.client.command(&Command::Disconnect).await, Ok(Ack::Ok));
        let next = |e: &ControlEvent| matches!(e, ControlEvent::LinkSecurity { .. } | ControlEvent::Disconnected);
        assert_eq!(
            next_event(&mut x, t.arq_timeout(), "DISCONNECTED with no link line", next).await,
            ControlEvent::Disconnected
        );
        drop(x);
        if let Some(sup) = sup {
            sup.stop().await;
        }
    })
    .await;
}
