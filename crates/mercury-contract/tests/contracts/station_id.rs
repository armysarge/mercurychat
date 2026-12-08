//! Station ID (station-id design, 8 Dec 2026): MercuryChat identifies with a
//! `DE <CALL>` broadcast once a link is down, so a broadcast written right
//! after DISCONNECTED must go on the air, from the station that hung up and
//! from the one it hung up on. Each prints how long delivery took, so the lab
//! run shows how long Mercury holds a broadcast after a link.

use mercury_adapter::kiss;
use mercury_adapter::{Ack, Command, ControlEvent};
use mercury_contract::{attach, broadcast_port, call, contract, next_event, Tag, Target, LAB_MODE as MODE};
use tokio::time::Instant;

/// Which station writes its ID once the link is down.
#[derive(Clone, Copy)]
enum Sender {
    /// A, which hangs up.
    HungUp,
    /// B, which A hangs up on.
    HungUpOn,
}

/// A and B in the broadcast mode with both broadcast ports open, A calls B
/// and then hangs up. On its own DISCONNECTED, `sender` writes `DE <its
/// call>`: the other station's port must deliver exactly that.
async fn id_after_link(t: &Target, sender: Sender, name: &str) {
    let mut a = attach(&t.a, t).await;
    let mut b = attach(&t.b, t).await;
    // Before the link: MODE during a session answers BUSY.
    for x in [&a, &b] {
        assert_eq!(x.client.command(&Command::Mode(MODE)).await, Ok(Ack::Ok));
    }
    let (pa, mut ra) = broadcast_port(&t.a).await;
    let (pb, mut rb) = broadcast_port(&t.b).await;
    call(t, &mut a, &mut b).await;
    assert_eq!(a.client.command(&Command::Disconnect).await, Ok(Ack::Ok));
    let (station, port, other, mine) = match sender {
        Sender::HungUp => (&mut a, &pa, &mut rb, &t.a.call),
        Sender::HungUpOn => (&mut b, &pb, &mut ra, &t.b.call),
    };
    next_event(station, t.arq_timeout(), "DISCONNECTED", |e| *e == ControlEvent::Disconnected).await;
    let down = Instant::now();
    let id = format!("DE {}", mine.as_str()).into_bytes();
    port.send(&id).await.unwrap();
    let end = down + t.arq_timeout();
    loop {
        let f = tokio::time::timeout_at(end, other.recv())
            .await
            .expect("the ID within the timeout")
            .expect("broadcast port open");
        if f.cmd == kiss::CMD_DATA_STD {
            assert_eq!(f.payload, id, "delivered byte for byte");
            println!("NOTE {name} after_ms={}", down.elapsed().as_millis());
            return;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn id_after_hanging_up_goes_out() {
    contract("id_after_hanging_up_goes_out", Tag::Both, |t| async move {
        id_after_link(&t, Sender::HungUp, "id_after_hanging_up_goes_out").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn id_after_being_hung_up_on_goes_out() {
    contract("id_after_being_hung_up_on_goes_out", Tag::Both, |t| async move {
        id_after_link(&t, Sender::HungUpOn, "id_after_being_hung_up_on_goes_out").await;
    })
    .await;
}
