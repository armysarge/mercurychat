//! A2 Data plane: bytes written on A's data port arrive byte-exact on B's,
//! including the largest MCH/1 chat frame (4096 bytes of text) split
//! across writes; BUFFER drains to 0.

use mch_protocol::payload::chat_frame;
use mch_protocol::{encode, ObjectId};
use mercury_adapter::ControlEvent;
use mercury_contract::{contract, link, next_event, Tag};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test(flavor = "multi_thread")]
async fn data_byte_exact() {
    contract("data_byte_exact", Tag::Both, |t| async move {
        let (mut a, mut b) = link(&t).await;
        // A full-size chat: MCH/1 caps chat text at 4096 bytes.
        let text = "73 ✓ ".repeat(585); // 4095 bytes of UTF-8
        let bytes = encode(&chat_frame(ObjectId([7; 16]), &text).unwrap()).unwrap();
        let (one, rest) = bytes.split_at(13);
        let (two, three) = rest.split_at(rest.len() / 2 + 5);
        for part in [one, two, three] {
            a.data.write_all(part).await.unwrap();
        }
        let mut got = vec![0u8; bytes.len()];
        tokio::time::timeout(t.arq_timeout(), b.data.read_exact(&mut got)).await.expect("delivered in time").unwrap();
        assert_eq!(got, bytes);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn buffer_drains_to_zero() {
    contract("buffer_drains_to_zero", Tag::Both, |t| async move {
        let (mut a, mut b) = link(&t).await;
        let payload: Vec<u8> = (0..=255u8).cycle().take(2000).collect();
        a.data.write_all(&payload).await.unwrap();
        let mut got = vec![0u8; payload.len()];
        tokio::time::timeout(t.arq_timeout(), b.data.read_exact(&mut got)).await.expect("delivered in time").unwrap();
        // After delivery Mercury reports an empty queue (asked, or on its own).
        let end = tokio::time::Instant::now() + t.arq_timeout();
        loop {
            a.client.query("BUFFER").await.unwrap();
            let ev = next_event(&mut a, t.reply(), "BUFFER", |e| matches!(e, ControlEvent::Buffer(_))).await;
            if ev == ControlEvent::Buffer(0) {
                break;
            }
            assert!(tokio::time::Instant::now() < end, "BUFFER never drained: {ev:?}");
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    })
    .await;
}

/// DISCONNECT sends what the modem still holds before the link ends
/// (Mercury 1.9.28: the deferred disconnect drains its backlog). MercuryChat
/// relies on it: chat and a file's cancel written just before DISCONNECT
/// still reach the peer (audit L2).
#[tokio::test(flavor = "multi_thread")]
async fn disconnect_sends_what_it_holds() {
    contract("disconnect_sends_what_it_holds", Tag::Both, |t| async move {
        // The fake sends 300 bytes a second, so the 600 take 2 s of their own:
        // the wait adds that to the usual timeout, which a busy machine (the
        // whole workspace testing at once) otherwise used up.
        const RATE: f64 = 300.0;
        if let Some(net) = t.fake() {
            net.set_drain_rate(0, RATE);
        }
        let (mut a, mut b) = link(&t).await;
        let payload: Vec<u8> = (0..=255u8).cycle().take(600).collect();
        let sending = std::time::Duration::from_secs_f64(payload.len() as f64 / RATE);
        a.data.write_all(&payload).await.unwrap();
        assert_eq!(a.client.command(&mercury_adapter::Command::Disconnect).await, Ok(mercury_adapter::Ack::Ok));
        let mut got = vec![0u8; payload.len()];
        tokio::time::timeout(t.arq_timeout() + sending, b.data.read_exact(&mut got))
            .await
            .expect("what A held was sent before the link ended")
            .unwrap();
        assert_eq!(got, payload);
        next_event(&mut b, t.arq_timeout(), "DISCONNECTED on B", |e| *e == ControlEvent::Disconnected).await;
    })
    .await;
}
