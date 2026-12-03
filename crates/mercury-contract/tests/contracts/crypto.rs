//! Mercury's session encryption (1.9.27, TNC.md "ENCRYPT" and "ENCRYPTED
//! LINK"): with `[crypto] mode = optional` on both stations, a session between
//! stations holding each other's key is encrypted; without the peer's key, or
//! after `ENCRYPT OFF`, it comes up in the clear and says so; a wrong key
//! fails the call. MercuryChat holds its messages on exactly these lines.

use mc_core::app::builtin::{BuiltInStart, MercuryPtt, Supervisor};
use mc_core::app::encryption;
use mc_core::crypto::keys;
use mc_core::profile::BuiltInPorts;
use mercury_adapter::{Ack, AdapterEvent, Attachment, Callsign, Command, ControlEvent, Endpoint};
use mercury_contract::{attach, call, contract, dial, link, next_event, Station, Tag, Target, Trust};

/// The `ENCRYPTED LINK` / `UNENCRYPTED LINK` line that follows CONNECTED.
async fn security(t: &Target, x: &mut Attachment, what: &str) -> bool {
    let line = |e: &ControlEvent| matches!(e, ControlEvent::LinkSecurity { .. });
    match next_event(x, t.arq_timeout(), what, line).await {
        ControlEvent::LinkSecurity { encrypted } => encrypted,
        other => panic!("{other:?}"),
    }
}

async fn hang_up(t: &Target, a: &mut Attachment, b: &mut Attachment) {
    assert_eq!(a.client.command(&Command::Disconnect).await, Ok(Ack::Ok));
    next_event(a, t.arq_timeout(), "DISCONNECTED on A", |e| *e == ControlEvent::Disconnected).await;
    next_event(b, t.arq_timeout(), "DISCONNECTED on B", |e| *e == ControlEvent::Disconnected).await;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
}

/// `ENCRYPT ON|OFF` is answered `OK`, then the station status. An earlier status
/// line can still be on its way (Mercury queues them in order), so the last one
/// within the reply time is the one in effect.
async fn encrypt(t: &Target, x: &mut Attachment, on: bool) {
    assert_eq!(x.client.command(&Command::Encrypt(on)).await, Ok(Ack::Ok));
    let end = tokio::time::Instant::now() + t.reply();
    let mut seen = Vec::new();
    while let Ok(Some(e)) = tokio::time::timeout_at(end, x.events.recv()).await {
        if let AdapterEvent::Control(ControlEvent::Encryption { ready }) = e {
            seen.push(ready);
        }
    }
    println!("NOTE clear_link_after_encrypt_off status lines after ENCRYPT {on}: {seen:?}");
    assert_eq!(seen.last(), Some(&on), "{seen:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn encrypted_link_when_both_hold_keys() {
    contract("encrypted_link_when_both_hold_keys", Tag::Both, |t| async move {
        let (mut a, mut b) = link(&t).await;
        assert!(security(&t, &mut a, "the link line on A").await);
        assert!(security(&t, &mut b, "the link line on B").await);
        hang_up(&t, &mut a, &mut b).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn clear_link_after_encrypt_off() {
    contract("clear_link_after_encrypt_off", Tag::Both, |t| async move {
        let mut a = attach(&t.a, &t).await;
        let mut b = attach(&t.b, &t).await;
        encrypt(&t, &mut a, false).await;
        call(&t, &mut a, &mut b).await;
        assert!(!security(&t, &mut a, "the link line on A").await);
        assert!(!security(&t, &mut b, "the link line on B").await);
        hang_up(&t, &mut a, &mut b).await;
        encrypt(&t, &mut a, true).await;
        call(&t, &mut a, &mut b).await;
        assert!(security(&t, &mut a, "the link line on A, back on").await);
        hang_up(&t, &mut a, &mut b).await;
    })
    .await;
}

/// The key is removed and put back while Mercury runs: it reads `peers_dir`
/// for each call, so MercuryChat need not restart it to add a station.
#[tokio::test(flavor = "multi_thread")]
async fn clear_link_without_peer_key() {
    contract("clear_link_without_peer_key", Tag::Both, |t| async move {
        let mut a = attach(&t.a, &t).await;
        let mut b = attach(&t.b, &t).await;
        let missing = t.trust(Trust::Missing);
        call(&t, &mut a, &mut b).await;
        assert!(!security(&t, &mut a, "the link line on A").await);
        hang_up(&t, &mut a, &mut b).await;
        drop(missing);
        call(&t, &mut a, &mut b).await;
        assert!(security(&t, &mut a, "the link line on A, key back").await);
        hang_up(&t, &mut a, &mut b).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_peer_key_fails_the_call() {
    contract("wrong_peer_key_fails_the_call", Tag::Both, |t| async move {
        let mut a = attach(&t.a, &t).await;
        let b = attach(&t.b, &t).await;
        let _wrong = t.trust(Trust::Wrong);
        dial(&t, &a, &b).await;
        let end = |e: &ControlEvent| matches!(e, ControlEvent::Connected { .. } | ControlEvent::Disconnected);
        assert_eq!(next_event(&mut a, t.arq_timeout(), "the end of the call", end).await, ControlEvent::Disconnected);
        assert_eq!(a.client.command(&Command::Abort).await, Ok(Ack::Ok));
    })
    .await;
}

/// A station with `[crypto] mode = off` (the fake's default): `ENCRYPT ON`
/// changes nothing and no link line follows CONNECTED.
#[tokio::test(flavor = "multi_thread")]
async fn crypto_off_station_sends_no_link_line() {
    contract("crypto_off_station_sends_no_link_line", Tag::FakeOnly, |t| async move {
        let net = t.fake().expect("fake only");
        net.set_crypto(0, false);
        let mut a = attach(&t.a, &t).await;
        let mut b = attach(&t.b, &t).await;
        assert_eq!(a.client.command(&Command::Encrypt(true)).await, Ok(Ack::Ok));
        let status = |e: &ControlEvent| matches!(e, ControlEvent::Encryption { .. });
        assert_eq!(
            next_event(&mut a, t.reply(), "the status", status).await,
            ControlEvent::Encryption { ready: false }
        );
        call(&t, &mut a, &mut b).await;
        assert!(!security(&t, &mut b, "the link line on B").await);
        assert_eq!(a.client.command(&Command::Disconnect).await, Ok(Ack::Ok));
        let next = |e: &ControlEvent| matches!(e, ControlEvent::LinkSecurity { .. } | ControlEvent::Disconnected);
        assert_eq!(
            next_event(&mut a, t.arq_timeout(), "DISCONNECTED with no link line", next).await,
            ControlEvent::Disconnected
        );
    })
    .await;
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
