//! A2 PTT: Mercury frames each transmission with PTT ON / PTT OFF; the lines
//! alternate, starting ON, and none is left open once the session is over.
//! None lasts 40 s: built-in radio control stops a transmission at 60 s.

use mch_protocol::payload::chat_frame;
use mch_protocol::{encode, ObjectId};
use mercury_adapter::{Ack, AdapterEvent, Command, ControlEvent};
use mercury_contract::{contract, link, stamped, Tag};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The longest a transmission may last here.
const LONGEST: Duration = Duration::from_secs(40);

#[tokio::test(flavor = "multi_thread")]
async fn ptt_frames_each_transmission() {
    contract("ptt_frames_each_transmission", Tag::Both, |t| async move {
        let (mut a, mut b) = link(&t).await;
        let mut events = stamped(&mut a);
        // A chat each way.
        for n in 0..2u8 {
            let bytes = encode(&chat_frame(ObjectId([n + 1; 16]), "ptt contract").unwrap()).unwrap();
            let (from, to) = if n == 0 { (&mut a.data, &mut b.data) } else { (&mut b.data, &mut a.data) };
            from.write_all(&bytes).await.unwrap();
            let mut got = vec![0u8; bytes.len()];
            tokio::time::timeout(t.arq_timeout(), to.read_exact(&mut got)).await.expect("delivered in time").unwrap();
        }
        assert_eq!(a.client.command(&Command::Disconnect).await, Ok(Ack::Ok));
        // Every PTT line up to DISCONNECTED, then the teardown's keydown after it.
        let mut lines = Vec::new();
        loop {
            match tokio::time::timeout(t.arq_timeout(), events.recv()).await.expect("DISCONNECTED on A in time") {
                Some((at, AdapterEvent::Control(ControlEvent::Ptt(on)))) => lines.push((at, on)),
                Some((_, AdapterEvent::Control(ControlEvent::Disconnected))) => break,
                Some((_, AdapterEvent::Control(_) | AdapterEvent::RawLine(_))) => {}
                other => panic!("waiting for DISCONNECTED on A: {other:?}"),
            }
        }
        let end = tokio::time::Instant::now() + t.reply();
        while let Ok(Some((at, event))) = tokio::time::timeout_at(end, events.recv()).await {
            if let AdapterEvent::Control(ControlEvent::Ptt(on)) = event {
                lines.push((at, on));
            }
        }
        let ptt: Vec<bool> = lines.iter().map(|(_, on)| *on).collect();
        assert!(!ptt.is_empty(), "no PTT line at all");
        for (i, on) in ptt.iter().enumerate() {
            assert_eq!(*on, i % 2 == 0, "PTT lines do not alternate from ON: {ptt:?}");
        }
        assert_eq!(ptt.last(), Some(&false), "a PTT ON was left open: {ptt:?}");
        for pair in lines.chunks_exact(2) {
            let keyed = pair[1].0.duration_since(pair[0].0);
            assert!(keyed < LONGEST, "a transmission lasted {keyed:?}, over {LONGEST:?}");
        }
    })
    .await;
}
