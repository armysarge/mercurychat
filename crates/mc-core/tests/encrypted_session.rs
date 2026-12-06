//! The encryption switch and the hold (Mercury 1.9.27): the app on side A of a
//! fake pair, a Station of the test's own on side B as SIM1. Whatever the
//! operator sends reaches the peer only on an encrypted link, or after they
//! chose to send it in the clear.
#![cfg(feature = "sim")]

mod common;

use mc_core::app::info::{ShareConfig, ShareField};
use mc_core::app::{
    spawn_app, AppCommand, AppError, AppEvent, AppHandle, AppOptions, AppSnapshot, CommandOk, LinkState, ModemState,
};
use mc_core::files::PhotoSize;
use mc_core::profile::{ModemTarget, StationProfile};
use mc_core::session::{PeerMsg, SessionCommand, SessionEvent};
use mc_core::station::{Station, StationConfig};
use mc_storage::{OutState, Store};
use mch_protocol::payload::{InfoRequest, InfoWhat};
use mch_protocol::ObjectId;
use mercury_adapter::fake::FakeNet;
use mercury_adapter::{Callsign, Endpoint};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio::sync::mpsc;

const US: &str = "ZS6ABC";
const PEER: &str = "SIM1";
/// How long "nothing reaches the peer" is watched.
const QUIET: Duration = Duration::from_secs(2);

/// What station A holds for the peer, and so how a call links.
#[derive(Clone, Copy, PartialEq)]
enum Keys {
    Both,
    /// We hold no key for the peer: a clear link.
    Missing,
    /// We hold a wrong key: the call fails.
    Wrong,
}

async fn net(keys: Keys) -> Arc<FakeNet> {
    let net = FakeNet::start().await;
    for (i, peer) in [(0, PEER), (1, US)] {
        net.set_crypto(i, true);
        net.set_trusts(i, peer, Some(true));
    }
    match keys {
        Keys::Both => {}
        Keys::Missing => net.set_trusts(0, PEER, None),
        Keys::Wrong => net.set_trusts(0, PEER, Some(false)),
    }
    net
}

struct App {
    h: AppHandle,
    rx: Receiver<mc_core::app::EventEnvelope>,
    id: String,
    root: PathBuf,
}

impl App {
    /// An app on its own Mercury (side A), the notice acknowledged and the
    /// switch as asked, saved before the station is first selected.
    async fn start(root: &Path, net: &FakeNet, switch: bool) -> App {
        let mut p = StationProfile::new_existing(US);
        p.name = Some("Pat".into());
        p.modem = ModemTarget::Existing {
            host: "127.0.0.1".into(),
            control_port: net.a_base,
            data_port: net.a_base + 1,
            broadcast_port: None,
            telemetry_url: None,
        };
        let opts = AppOptions {
            sim_root: Some(root.to_path_buf()),
            stations_root: Some(root.join("stations")),
            ..AppOptions::default()
        };
        let db = root.join("mercurychat.db");
        let h = spawn_app(Store::open(&db).unwrap(), opts);
        let id = match h.call(AppCommand::SaveProfile { profile: p }).await.unwrap() {
            CommandOk::Profile(p) => p.id,
            other => panic!("{other:?}"),
        };
        let rx = h.subscribe();
        let mut app = App { h, rx, id: id.clone(), root: root.to_path_buf() };
        if switch {
            let mut store = Store::open(&db).unwrap();
            store.set_setting(&mc_core::app::encryption::ack_setting(&id), "2026-12-03T00:00:00Z").unwrap();
            store.set_setting(&mc_core::app::encryption::on_setting(&id), "true").unwrap();
        }
        app.h.call(AppCommand::SelectProfile { id: Some(id) }).await.unwrap();
        app.until(ModemState::Listening).await;
        app
    }

    async fn until(&mut self, want: ModemState) -> Option<String> {
        loop {
            let e = tokio::time::timeout(common::secs(30), self.rx.recv()).await.expect("an event").unwrap();
            if let AppEvent::ModemState { state, detail } = e.event {
                if state == want {
                    return detail;
                }
                assert_ne!(state, ModemState::Faulted, "faulted: {detail:?}");
            }
        }
    }

    async fn snapshot(&self) -> AppSnapshot {
        match self.h.call(AppCommand::Snapshot).await.unwrap() {
            CommandOk::Snapshot(s) => s,
            other => panic!("{other:?}"),
        }
    }

    async fn security(&self, want: LinkState) {
        let end = tokio::time::Instant::now() + common::secs(15);
        loop {
            let s = self.snapshot().await;
            if s.session.as_ref().map(|s| s.security) == Some(want) {
                return;
            }
            assert!(tokio::time::Instant::now() < end, "wanted {want:?}, have {:?} ({:?})", s.session, s.modem);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// "Send unencrypted" for the session on screen.
    async fn release(&self) {
        let session_id = self.snapshot().await.session.expect("a session").session_id;
        self.h.call(AppCommand::SendUnencrypted { session_id }).await.unwrap();
    }

    async fn say(&self, text: &str) {
        self.h.call(AppCommand::SendChat { peer: PEER.into(), text: text.into() }).await.unwrap();
    }

    fn outgoing(&self) -> Vec<(String, OutState)> {
        let store = Store::open(&self.root.join("stations").join(&self.id).join("station.db")).unwrap();
        store
            .messages(PEER)
            .unwrap()
            .into_iter()
            .filter_map(|m| Some((m.body, store.out_state(PEER, &m.wire_id).unwrap()?)))
            .collect()
    }

    /// Call SIM1, which waits for the call on side B and serves the session.
    async fn call(&self, net: &FakeNet, dir: &Path) -> Peer {
        let peer = Peer::waiting(net, dir).await;
        self.h.call(AppCommand::Call { peer: PEER.into() }).await.unwrap();
        peer
    }
}

/// SIM1 on side B, listening, with its session run once it is called.
struct Peer {
    cmds: mpsc::Sender<SessionCommand>,
    events: mpsc::UnboundedReceiver<SessionEvent>,
}

impl Peer {
    async fn waiting(net: &FakeNet, dir: &Path) -> Peer {
        let end = tokio::time::Instant::now() + common::secs(10);
        while net.has_client(1) {
            assert!(tokio::time::Instant::now() < end, "the last peer did not leave");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let call = Callsign::parse(PEER).unwrap();
        let cfg = StationConfig::defaults(call, Endpoint::base("127.0.0.1", net.b_base), &dir.join("peer"));
        let mut st = Station::open(cfg).unwrap();
        st.attach().await.unwrap();
        st.set_listen(true).await.unwrap();
        let (cmds, mut cmd_rx) = mpsc::channel(16);
        let (ev_tx, events) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let Ok(info) = st.wait_incoming(Duration::from_secs(60)).await else { return };
            let (_req_tx, mut req_rx) = mpsc::channel(4);
            st.run_session(&info, &mut cmd_rx, &mut req_rx, ev_tx).await;
        });
        Peer { cmds, events }
    }

    /// The next thing of the operator's that reached the peer, within `within`.
    /// SIM1 on side B calls the app, and serves the session once it connects.
    async fn calling(net: &FakeNet, dir: &Path) -> Peer {
        let end = tokio::time::Instant::now() + common::secs(10);
        while net.has_client(1) {
            assert!(tokio::time::Instant::now() < end, "the last peer did not leave");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let cfg = StationConfig::defaults(
            Callsign::parse(PEER).unwrap(),
            Endpoint::base("127.0.0.1", net.b_base),
            &dir.join("peer"),
        );
        let mut st = Station::open(cfg).unwrap();
        st.attach().await.unwrap();
        let (cmds, mut cmd_rx) = mpsc::channel(16);
        let (ev_tx, events) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let Ok(info) = st.call(&Callsign::parse(US).unwrap(), Duration::from_secs(60)).await else { return };
            let (_req_tx, mut req_rx) = mpsc::channel(4);
            st.run_session(&info, &mut cmd_rx, &mut req_rx, ev_tx).await;
        });
        Peer { cmds, events }
    }

    async fn gets(&mut self, within: Duration) -> Option<SessionEvent> {
        let end = tokio::time::Instant::now() + within;
        loop {
            match tokio::time::timeout_at(end, self.events.recv()).await {
                Ok(Some(
                    e @ (SessionEvent::ChatReceived { .. } | SessionEvent::FileOffered { .. } | SessionEvent::Peer(_)),
                )) => return Some(e),
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => return None,
            }
        }
    }

    async fn chat(&mut self) -> String {
        match self.gets(common::secs(15)).await {
            Some(SessionEvent::ChatReceived { text, .. }) => text,
            other => panic!("no chat reached the peer: {other:?}"),
        }
    }

    async fn nothing(&mut self) {
        let got = self.gets(QUIET).await;
        assert!(got.is_none(), "something reached the peer on a held link: {got:?}");
    }
}

fn refusal(e: AppError) -> &'static str {
    match e {
        AppError::Refused { reason, .. } => reason,
        other => panic!("not a refusal: {other:?}"),
    }
}

/// The last `ENCRYPT` comes before the last `LISTEN ON`.
fn encrypt_then_listen(net: &FakeNet, want: &str) {
    let log = net.log();
    let encrypt = log.iter().rposition(|l| l == want).unwrap_or_else(|| panic!("no {want}: {log:#?}"));
    let listen = log.iter().rposition(|l| l == "A> LISTEN ON").expect("listening");
    assert!(encrypt < listen, "{want} came after LISTEN ON: {log:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn switch_off_sends_encrypt_off_before_listen() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Both).await;
    let mut app = App::start(dir.path(), &net, false).await;
    encrypt_then_listen(&net, "A> ENCRYPT OFF");
    let first = net.log().iter().filter(|l| *l == "A> ENCRYPT OFF").count();
    // Mercury forgets ENCRYPT OFF with the client: it is sent again.
    net.kill_client(0);
    app.until(ModemState::Recovering).await;
    app.until(ModemState::Listening).await;
    assert_eq!(net.log().iter().filter(|l| *l == "A> ENCRYPT OFF").count(), first + 1);
    encrypt_then_listen(&net, "A> ENCRYPT OFF");

    // And with the switch off the link is just a link.
    let mut peer = app.call(&net, dir.path()).await;
    app.until(ModemState::Connected).await;
    app.security(LinkState::Plain).await;
    app.say("hello").await;
    assert_eq!(peer.chat().await, "hello");
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_the_switch_on_while_listening_reaches_the_modem() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Both).await;
    let app = App::start(dir.path(), &net, false).await;
    app.h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    app.h.call(AppCommand::SetEncryptionOn { on: true }).await.unwrap();
    let end = tokio::time::Instant::now() + common::secs(10);
    while !net.log().iter().any(|l| l == "A> ENCRYPT ON") {
        assert!(tokio::time::Instant::now() < end, "no ENCRYPT ON: {:#?}", net.log());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut peer = app.call(&net, dir.path()).await;
    app.security(LinkState::Encrypted).await;
    app.say("sealed").await;
    assert_eq!(peer.chat().await, "sealed");
}

#[tokio::test(flavor = "multi_thread")]
async fn refused_encrypt_means_not_listening() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Both).await;
    net.set_encrypt_wrong(0, true);
    let mut p = StationProfile::new_existing(US);
    p.modem = ModemTarget::Existing {
        host: "127.0.0.1".into(),
        control_port: net.a_base,
        data_port: net.a_base + 1,
        broadcast_port: None,
        telemetry_url: None,
    };
    let opts = AppOptions { stations_root: Some(dir.path().join("stations")), ..AppOptions::default() };
    let h = spawn_app(Store::open_in_memory().unwrap(), opts);
    let id = match h.call(AppCommand::SaveProfile { profile: p }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    let mut rx = h.subscribe();
    h.call(AppCommand::SelectProfile { id: Some(id) }).await.unwrap();
    let detail = loop {
        let e = tokio::time::timeout(common::secs(30), rx.recv()).await.expect("ready").unwrap();
        if let AppEvent::ModemState { state: ModemState::Ready, detail: Some(d) } = e.event {
            break d;
        }
    };
    assert!(detail.contains("ENCRYPT"), "{detail}");
    assert!(!net.log().iter().any(|l| l == "A> LISTEN ON"), "{:#?}", net.log());
    // Nor does it call.
    h.call(AppCommand::Call { peer: PEER.into() }).await.unwrap();
    let reason = loop {
        let e = tokio::time::timeout(common::secs(30), rx.recv()).await.expect("call failed").unwrap();
        if let AppEvent::CallFailed { reason, .. } = e.event {
            break reason;
        }
    };
    assert!(reason.contains("ENCRYPT"), "{reason}");
    assert!(!net.log().iter().any(|l| l.starts_with("A> CONNECT")), "{:#?}", net.log());
}

#[tokio::test(flavor = "multi_thread")]
async fn encrypted_link_sends_the_outbox() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Both).await;
    let app = App::start(dir.path(), &net, true).await;
    encrypt_then_listen(&net, "A> ENCRYPT ON");
    app.say("queued before the call").await;
    let mut peer = app.call(&net, dir.path()).await;
    app.security(LinkState::Encrypted).await;
    assert_eq!(peer.chat().await, "queued before the call");
    app.say("typed during it").await;
    assert_eq!(peer.chat().await, "typed during it");
}

/// The hold is the same when the other station made the call.
#[tokio::test(flavor = "multi_thread")]
async fn an_incoming_clear_link_holds_what_the_operator_sends() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Missing).await;
    let app = App::start(dir.path(), &net, true).await;
    let mut peer = Peer::calling(&net, dir.path()).await;
    app.security(LinkState::HeldClear).await;
    app.say("typed").await;
    peer.nothing().await;
    app.release().await;
    assert_eq!(peer.chat().await, "typed");
}

/// The switch is not changed while a call is being set up: the link would be
/// made with one setting and then run on another.
#[tokio::test(flavor = "multi_thread")]
async fn the_switch_waits_while_a_call_is_being_set_up() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Both).await;
    net.set_unanswered_calls(true);
    let mut app = App::start(dir.path(), &net, false).await;
    app.h.call(AppCommand::AcknowledgeEncryptionNotice).await.unwrap();
    app.h.call(AppCommand::Call { peer: PEER.into() }).await.unwrap();
    app.until(ModemState::Calling).await;
    let on = app.h.call(AppCommand::SetEncryptionOn { on: true }).await.unwrap_err();
    assert_eq!(refusal(on), "encryption.refused.busy");
    assert!(!net.log().iter().any(|l| l == "A> ENCRYPT ON"), "{:#?}", net.log());
}

/// A click made for a link that has ended must not release the one now held.
#[tokio::test(flavor = "multi_thread")]
async fn a_release_for_another_session_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Missing).await;
    let app = App::start(dir.path(), &net, true).await;
    app.say("queued").await;
    let mut peer = app.call(&net, dir.path()).await;
    app.security(LinkState::HeldClear).await;
    let old = AppCommand::SendUnencrypted { session_id: "an-earlier-session".into() };
    assert_eq!(refusal(app.h.call(old).await.unwrap_err()), "encryption.refused.notHeld");
    peer.nothing().await;
    app.security(LinkState::HeldClear).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn clear_link_holds_queued_and_typed_messages_until_released_for_that_session() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Missing).await;
    let mut app = App::start(dir.path(), &net, true).await;
    app.say("queued").await;
    let mut peer = app.call(&net, dir.path()).await;
    app.security(LinkState::HeldClear).await;
    app.say("typed").await;
    peer.nothing().await;
    assert!(app.outgoing().iter().all(|(_, s)| *s == OutState::Queued), "{:?}", app.outgoing());

    app.release().await;
    app.security(LinkState::ReleasedClear).await;
    assert_eq!(peer.chat().await, "queued");
    assert_eq!(peer.chat().await, "typed");

    // The choice was for that session only.
    app.h.call(AppCommand::Disconnect).await.unwrap();
    app.until(ModemState::Listening).await;
    drop(peer);
    let mut peer = app.call(&net, dir.path()).await;
    app.security(LinkState::HeldClear).await;
    app.say("again").await;
    peer.nothing().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn disconnect_while_held_keeps_messages_unsent() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Missing).await;
    let mut app = App::start(dir.path(), &net, true).await;
    let mut peer = app.call(&net, dir.path()).await;
    app.security(LinkState::HeldClear).await;
    app.say("kept").await;
    peer.nothing().await;
    let asked = std::time::Instant::now();
    app.h.call(AppCommand::Disconnect).await.unwrap();
    app.until(ModemState::Listening).await;
    // No waiting for a receipt that cannot come.
    assert!(asked.elapsed() < common::secs(20), "{:?}", asked.elapsed());
    assert_eq!(app.outgoing(), [("kept".to_string(), OutState::Queued)]);
}

/// Mercury 1.9.27 sends the link line after every CONNECTED with its mode on.
/// If it never comes, nothing says the link is safe: no time limit releases.
#[tokio::test(flavor = "multi_thread")]
async fn no_link_line_holds_and_then_asks_the_operator() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Both).await;
    net.set_mute_link_line(0, true);
    let app = App::start(dir.path(), &net, true).await;
    app.say("waiting").await;
    let mut peer = app.call(&net, dir.path()).await;
    app.security(LinkState::Unknown).await;
    peer.nothing().await;
    // Mercury never says: after the wait the operator is asked, nothing is sent.
    tokio::time::sleep(Duration::from_secs(4)).await;
    app.security(LinkState::Unknown).await;
    app.security(LinkState::HeldClear).await;
    peer.nothing().await;
    app.release().await;
    app.security(LinkState::ReleasedClear).await;
    assert_eq!(peer.chat().await, "waiting");
}

/// Switch on, but the operator's own Mercury has `[crypto] mode = off`: it
/// says so at ENCRYPT ON and sends no link lines. The link is in the clear.
#[tokio::test(flavor = "multi_thread")]
async fn a_modem_without_crypto_holds_as_a_clear_link() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Both).await;
    net.set_crypto(0, false);
    let app = App::start(dir.path(), &net, true).await;
    let mut peer = app.call(&net, dir.path()).await;
    app.security(LinkState::HeldClear).await;
    app.say("held").await;
    peer.nothing().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn held_link_answers_no_station_info_and_offers_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Missing).await;
    let app = App::start(dir.path(), &net, true).await;
    let config = ShareConfig { fields: vec![ShareField::Name] };
    app.h.call(AppCommand::SetShareSettings { config }).await.unwrap();
    let mut peer = app.call(&net, dir.path()).await;
    app.security(LinkState::HeldClear).await;
    let id = ObjectId([5; 16]);
    let ask = PeerMsg::InfoRequest(id, InfoRequest { what: InfoWhat::Station });
    peer.cmds.send(SessionCommand::Peer(ask)).await.unwrap();
    let note = dir.path().join("note.txt");
    std::fs::write(&note, "a note").unwrap();
    let path = note.to_string_lossy().into_owned();
    let prepared = match app.h.call(AppCommand::PrepareFile { path, photo: PhotoSize::Original }).await.unwrap() {
        CommandOk::Prepared(p) => p,
        other => panic!("{other:?}"),
    };
    app.h.call(AppCommand::SendFile { prep_id: prepared.prep_id }).await.unwrap();
    peer.nothing().await;

    app.release().await;
    let mut got = Vec::new();
    while got.len() < 2 {
        match peer.gets(common::secs(15)).await {
            Some(SessionEvent::Peer(PeerMsg::InfoResponse(at, _))) => {
                assert_eq!(at, id);
                got.push("info");
            }
            Some(SessionEvent::FileOffered { .. }) => got.push("file"),
            other => panic!("after releasing: {other:?}, had {got:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn switch_cannot_change_during_a_session() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Both).await;
    let mut app = App::start(dir.path(), &net, true).await;
    let _peer = app.call(&net, dir.path()).await;
    app.until(ModemState::Connected).await;
    let e = app.h.call(AppCommand::SetEncryptionOn { on: false }).await.unwrap_err();
    assert_eq!(refusal(e), "encryption.refused.busy");
    assert!(app.snapshot().await.encryption.on);
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_call_with_switch_on_mentions_keys() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(Keys::Wrong).await;
    let mut app = App::start(dir.path(), &net, true).await;
    let _peer = app.call(&net, dir.path()).await;
    let reason = loop {
        let e = tokio::time::timeout(common::secs(30), app.rx.recv()).await.expect("call failed").unwrap();
        if let AppEvent::CallFailed { reason, .. } = e.event {
            break reason;
        }
    };
    assert!(reason.contains("keys may not match"), "{reason}");
    app.until(ModemState::Listening).await;
}
