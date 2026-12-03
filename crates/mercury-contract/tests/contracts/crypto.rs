//! Mercury's session encryption (1.9.27, TNC.md "ENCRYPT" and "ENCRYPTED
//! LINK"): with `[crypto] mode = optional` on both stations, a session between
//! stations holding each other's key is encrypted; without the peer's key, or
//! after `ENCRYPT OFF`, it comes up in the clear and says so; a wrong key
//! fails the call. MercuryChat holds its messages on exactly these lines.

use mercury_adapter::{Ack, AdapterEvent, Attachment, Command, ControlEvent};
use mercury_contract::{attach, call, contract, dial, link, next_event, Tag, Target, Trust};

/// The `ENCRYPTED LINK` / `UNENCRYPTED LINK` line that follows CONNECTED.
pub(crate) async fn security(t: &Target, x: &mut Attachment, what: &str) -> bool {
    let line = |e: &ControlEvent| matches!(e, ControlEvent::LinkSecurity { .. });
    match next_event(x, t.arq_timeout(), what, line).await {
        ControlEvent::LinkSecurity { encrypted } => encrypted,
        other => panic!("{other:?}"),
    }
}

pub(crate) async fn hang_up(t: &Target, a: &mut Attachment, b: &mut Attachment) {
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
