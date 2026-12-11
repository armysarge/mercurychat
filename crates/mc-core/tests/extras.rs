//! Chat extras (9 Dec 2026): ping (get report), "is typing", reactions and
//! "I'm away", in the app against a Station peer on the fake Mercury pair.
#![cfg(feature = "sim")]

use mc_core::app::{
    spawn_app, AppCommand, AppError, AppEvent, AppHandle, AppOptions, AppSnapshot, CommandOk, EventEnvelope,
    ModemState, PingWindows,
};
use mc_core::profile::{ModemTarget, StationProfile};
use mc_core::session::PeerMsg;
use mc_core::station::{Station, StationConfig};
use mc_core::{SessionCommand, SessionEvent};
use mc_storage::Store;
use mch_protocol::payload::*;
use mch_protocol::ObjectId;
use mercury_adapter::fake::FakeNet;
use mercury_adapter::fake_ws::FakeWs;
use mercury_adapter::{Callsign, Endpoint};
use std::path::Path;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio::sync::mpsc;

const US: &str = "ZS6ABC";
const PEER: &str = "ZS6PEER";

fn status(snr: f32) -> String {
    format!(
        r#"{{"type":"status","bitrate":0,"snr":{snr},"direction":"rx","tx_gain_db":0.0,"audio_ok":true,"audio_error":"","arq_tx_mode":"","arq_rx_mode":"","radio_frequency_hz":null,"radio_frequency_age_ms":null,"freq_offset_hz":3.0,"freq_offset_age_ms":100,"listen_mode":1,"busy":""}}"#
    )
}

/// The app and its telemetry, listening, with nothing linked yet.
struct App {
    h: AppHandle,
    rx: Receiver<EventEnvelope>,
    net: std::sync::Arc<FakeNet>,
    _ws: FakeWs,
}

/// A peer's running session.
struct Peer {
    cmds: mpsc::Sender<SessionCommand>,
    events: mpsc::UnboundedReceiver<SessionEvent>,
}

impl App {
    async fn call(&self, c: AppCommand) -> Result<CommandOk, AppError> {
        self.h.call(c).await
    }

    async fn snapshot(&self) -> AppSnapshot {
        match self.call(AppCommand::Snapshot).await.unwrap() {
            CommandOk::Snapshot(s) => s,
            other => panic!("{other:?}"),
        }
    }

    /// The next event `pick` accepts, within `within`.
    async fn event<T>(&mut self, within: Duration, pick: impl Fn(&AppEvent) -> Option<T>) -> Option<T> {
        let end = tokio::time::Instant::now() + within;
        loop {
            match tokio::time::timeout_at(end, self.rx.recv()).await {
                Ok(Ok(e)) => {
                    if let Some(t) = pick(&e.event) {
                        return Some(t);
                    }
                }
                Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
                Ok(Err(e)) => panic!("{e}"),
                Err(_) => return None,
            }
        }
    }

    async fn idle(&mut self) {
        let end = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            let s = self.snapshot().await;
            if s.session.is_none() && matches!(s.modem, ModemState::Listening | ModemState::Ready) {
                return;
            }
            assert!(tokio::time::Instant::now() < end, "the app did not go idle: {:?}", s.modem);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn qsos(&self) -> usize {
        match self.call(AppCommand::Qsos { limit: 50 }).await.unwrap() {
            CommandOk::Qsos { qsos } => qsos.len(),
            other => panic!("{other:?}"),
        }
    }
}

impl Peer {
    async fn sends(&self, m: PeerMsg) {
        self.cmds.send(SessionCommand::Peer(m)).await.unwrap();
    }

    /// The next minor-1/minor-3 message the app sent this peer.
    async fn gets(&mut self, within: Duration) -> Option<PeerMsg> {
        let end = tokio::time::Instant::now() + within;
        loop {
            match tokio::time::timeout_at(end, self.events.recv()).await {
                Ok(Some(SessionEvent::Peer(m))) => return Some(m),
                Ok(Some(_)) => {}
                Ok(None) => return None,
                Err(_) => return None,
            }
        }
    }

    /// The next chat the app sent, by its text.
    async fn chat(&mut self, within: Duration) -> Option<String> {
        let end = tokio::time::Instant::now() + within;
        loop {
            match tokio::time::timeout_at(end, self.events.recv()).await {
                Ok(Some(SessionEvent::ChatReceived { text, .. })) => return Some(text),
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => return None,
            }
        }
    }

    async fn negotiated(&mut self) -> bool {
        loop {
            match tokio::time::timeout(Duration::from_secs(10), self.events.recv()).await.expect("negotiated") {
                Some(SessionEvent::Negotiated { ping, .. }) => return ping,
                Some(_) => {}
                None => panic!("the peer's session ended"),
            }
        }
    }
}

/// The app (ZS6ABC, answering calls), with telemetry reporting `snr` dB.
async fn app(root: &Path, snr: f32, windows: Option<PingWindows>) -> App {
    let net = FakeNet::start().await;
    let ws = FakeWs::start().await;
    ws.set_status(Some(&status(snr)));
    let mut p = StationProfile::new_existing(US);
    p.modem = ModemTarget::Existing {
        host: "127.0.0.1".into(),
        control_port: net.a_base,
        data_port: net.a_base + 1,
        broadcast_port: None,
        telemetry_url: Some(ws.url.clone()),
    };
    let opts = AppOptions {
        sim_root: Some(root.to_path_buf()),
        stations_root: Some(root.join("stations")),
        ping_windows: windows,
        ..AppOptions::default()
    };
    let h = spawn_app(Store::open_in_memory().unwrap(), opts);
    let id = match h.call(AppCommand::SaveProfile { profile: p }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    let mut rx = h.subscribe();
    h.call(AppCommand::SelectProfile { id: Some(id) }).await.unwrap();
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(15), rx.recv()).await.expect("listening").unwrap();
        if let AppEvent::ModemState { state: ModemState::Listening, .. } = ev.event {
            break;
        }
    }
    let app = App { h, rx, net, _ws: ws };
    let end = tokio::time::Instant::now() + Duration::from_secs(10);
    while app.snapshot().await.telemetry.snr_db.is_none() {
        assert!(tokio::time::Instant::now() < end, "no telemetry SNR on the app");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    app
}

fn peer_station(app: &App, root: &Path, caps: Option<&[&str]>) -> Station {
    let mut cfg = StationConfig::defaults(
        Callsign::parse(PEER).unwrap(),
        Endpoint::base("127.0.0.1", app.net.b_base),
        &root.join("peer"),
    );
    if let Some(caps) = caps {
        cfg.capabilities = caps.iter().map(|c| c.to_string()).collect();
    }
    Station::open(cfg).unwrap()
}

fn run_peer(mut st: Station, info: mc_core::ConnectInfo) -> Peer {
    let (cmds, mut cmd_rx) = mpsc::channel(16);
    let (ev_tx, events) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (_req_tx, mut req_rx) = mpsc::channel(4);
        st.run_session(&info, &mut cmd_rx, &mut req_rx, ev_tx).await
    });
    Peer { cmds, events }
}

/// The peer calls the app (a ping when `ping`); both sessions negotiated.
async fn peer_calls(app: &mut App, root: &Path, caps: Option<&[&str]>, ping: bool) -> Peer {
    let mut st = peer_station(app, root, caps);
    st.attach().await.unwrap();
    let mut info = st.call(&Callsign::parse(US).unwrap(), Duration::from_secs(10)).await.unwrap();
    info.ping = ping;
    let mut peer = run_peer(st, info);
    peer.negotiated().await;
    let end = tokio::time::Instant::now() + Duration::from_secs(10);
    while app.snapshot().await.session.is_none() {
        assert!(tokio::time::Instant::now() < end, "no session on the app");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    peer
}

/// The peer listens; the app pings it. Returns the peer once it is linked.
async fn app_pings(app: &mut App, root: &Path) -> Peer {
    let mut st = peer_station(app, root, None);
    st.attach().await.unwrap();
    st.set_listen(true).await.unwrap();
    app.call(AppCommand::Ping { peer: PEER.into() }).await.unwrap();
    let info = st.wait_incoming(Duration::from_secs(20)).await.unwrap();
    let mut peer = run_peer(st, info);
    assert!(peer.negotiated().await, "the peer's side knows it is a ping");
    peer
}

fn ping_result(e: &AppEvent) -> Option<AppEvent> {
    matches!(e, AppEvent::PingResult { .. }).then(|| e.clone())
}

/// The text of the next activity line of `kind`.
fn activity(kind: &'static str) -> impl Fn(&AppEvent) -> Option<String> {
    move |e| match e {
        AppEvent::Activity { entry } if entry.kind == kind => Some(entry.text.clone()),
        _ => None,
    }
}

fn refusal(e: AppError) -> &'static str {
    match e {
        AppError::Refused { reason, .. } => reason,
        other => panic!("not a refusal: {other:?}"),
    }
}

// ---- ping

#[tokio::test(flavor = "multi_thread")]
async fn ping_reports_both_snrs_and_hangs_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let mut peer = app_pings(&mut app, dir.path()).await;
    let Some(PeerMsg::InfoRequest(id, req)) = peer.gets(Duration::from_secs(10)).await else {
        panic!("the ping asked for no report")
    };
    assert_eq!(req.what, InfoWhat::Snr);
    let report =
        InfoResponse { snr: Some(SnrReport { db: 6.0, age_s: 1, source: "arq".into() }), station: None, reason: None };
    peer.sends(PeerMsg::InfoResponse(id, Box::new(report))).await;
    let r = app.event(Duration::from_secs(15), ping_result).await.expect("a ping result");
    let AppEvent::PingResult { peer: who, they_hear_db, we_hear_db, outcome, .. } = r else { unreachable!() };
    assert_eq!((who.as_str(), outcome.as_str()), (PEER, "report"));
    assert_eq!(they_hear_db.map(|d| d.0), Some(6.0));
    assert_eq!(we_hear_db.map(|d| d.0), Some(4.5));
    let note = app.event(Duration::from_secs(5), activity("ping")).await.expect("a log line");
    assert_eq!(note, "Ping ZS6PEER: they hear you at +6 dB · you hear them at +5 dB");
    app.idle().await;
    assert_eq!(app.qsos().await, 0, "a ping is not a QSO");
}

#[tokio::test(flavor = "multi_thread")]
async fn ping_without_answer_hangs_up_after_the_answer_window() {
    let dir = tempfile::tempdir().unwrap();
    let windows = PingWindows { answer: Duration::from_secs(1), whole: Duration::from_secs(30) };
    let mut app = app(dir.path(), 4.5, Some(windows)).await;
    let mut peer = app_pings(&mut app, dir.path()).await;
    assert!(matches!(peer.gets(Duration::from_secs(10)).await, Some(PeerMsg::InfoRequest(..))));
    let r = app.event(Duration::from_secs(15), ping_result).await.expect("a ping result");
    assert!(matches!(r, AppEvent::PingResult { ref outcome, .. } if outcome == "noReport"), "{r:?}");
    let note = app.event(Duration::from_secs(5), activity("ping")).await.expect("a log line");
    assert_eq!(note, "Ping ZS6PEER: no report");
    app.idle().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ping_cap_stops_an_unanswered_call() {
    let dir = tempfile::tempdir().unwrap();
    let windows = PingWindows { answer: Duration::from_secs(30), whole: Duration::from_secs(2) };
    let mut app = app(dir.path(), 4.5, Some(windows)).await;
    // Nobody listens on the other side: the call is never answered.
    app.call(AppCommand::Ping { peer: PEER.into() }).await.unwrap();
    let r = app.event(Duration::from_secs(20), ping_result).await.expect("a ping result");
    assert!(matches!(r, AppEvent::PingResult { ref outcome, .. } if outcome == "noAnswer"), "{r:?}");
    app.idle().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ping_cancelled_by_hand_ends_at_once() {
    let dir = tempfile::tempdir().unwrap();
    // A long cap: the result must come from the cancel, not the cap.
    let windows = PingWindows { answer: Duration::from_secs(30), whole: Duration::from_secs(60) };
    let mut app = app(dir.path(), 4.5, Some(windows)).await;
    app.call(AppCommand::Ping { peer: PEER.into() }).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    app.call(AppCommand::CancelCall).await.unwrap();
    let r = app.event(Duration::from_secs(5), ping_result).await.expect("a ping result after the cancel");
    assert!(matches!(r, AppEvent::PingResult { ref outcome, .. } if outcome == "cancelled"), "{r:?}");
    let note = app.event(Duration::from_secs(5), activity("ping")).await.expect("a log line");
    assert_eq!(note, "Ping ZS6PEER: cancelled");
    app.idle().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ping_is_refused_like_a_call_during_a_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let _peer = peer_calls(&mut app, dir.path(), None, false).await;
    assert!(app.call(AppCommand::Ping { peer: PEER.into() }).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn pinged_side_makes_no_qso_and_marks_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 2.5, None).await;
    let _peer = peer_calls(&mut app, dir.path(), None, true).await;
    let by = app
        .event(Duration::from_secs(10), |e| match e {
            AppEvent::PingedBy { peer, we_hear_db } => Some((peer.clone(), we_hear_db.map(|d| d.0))),
            _ => None,
        })
        .await
        .expect("PingedBy");
    assert_eq!((by.0.as_str(), by.1), (PEER, Some(2.5)));
    let note = app.event(Duration::from_secs(5), activity("ping")).await.expect("a log line");
    assert_eq!(note, "ZS6PEER pinged you (you hear them at +3 dB)");
    assert!(app.snapshot().await.session.expect("a session").ping);
    assert_eq!(app.qsos().await, 0);
}

// ---- is typing

#[tokio::test(flavor = "multi_thread")]
async fn typing_sent_once_then_not_until_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let mut peer = peer_calls(&mut app, dir.path(), None, false).await;
    app.call(AppCommand::Typing { peer: PEER.into() }).await.unwrap();
    app.call(AppCommand::Typing { peer: PEER.into() }).await.unwrap();
    assert_eq!(peer.gets(Duration::from_secs(5)).await, Some(PeerMsg::Typing));
    assert_eq!(peer.gets(Duration::from_secs(2)).await, None, "only one per message");
    app.call(AppCommand::SendChat { peer: PEER.into(), text: "hello".into() }).await.unwrap();
    assert_eq!(peer.chat(Duration::from_secs(10)).await.as_deref(), Some("hello"));
    // Once the message is delivered and nothing is queued, the next reply may say so again.
    tokio::time::sleep(Duration::from_secs(2)).await;
    app.call(AppCommand::Typing { peer: PEER.into() }).await.unwrap();
    assert_eq!(peer.gets(Duration::from_secs(5)).await, Some(PeerMsg::Typing));
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_not_sent_on_a_weak_link() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), -4.0, None).await;
    let mut peer = peer_calls(&mut app, dir.path(), None, false).await;
    app.call(AppCommand::Typing { peer: PEER.into() }).await.unwrap();
    assert_eq!(peer.gets(Duration::from_secs(3)).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_not_sent_while_something_is_queued() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let mut peer = peer_calls(&mut app, dir.path(), None, false).await;
    // A slow link: our message is still in Mercury's buffer.
    app.net.set_drain_rate(0, 2.0);
    tokio::time::sleep(Duration::from_millis(300)).await;
    app.call(AppCommand::SendChat { peer: PEER.into(), text: "a longer message on its way".into() }).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    app.call(AppCommand::Typing { peer: PEER.into() }).await.unwrap();
    // The link speeds up: the chat arrives, and no TYPING frame after it.
    app.net.set_drain_rate(0, 100_000.0);
    assert_eq!(peer.chat(Duration::from_secs(10)).await.as_deref(), Some("a longer message on its way"));
    assert_eq!(peer.gets(Duration::from_secs(3)).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_not_sent_without_extras() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let mut peer = peer_calls(&mut app, dir.path(), Some(&["chat", "file/2", "qsy/1", "info/1"]), false).await;
    app.call(AppCommand::Typing { peer: PEER.into() }).await.unwrap();
    assert_eq!(peer.gets(Duration::from_secs(3)).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn peer_typing_reaches_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let peer = peer_calls(&mut app, dir.path(), None, false).await;
    peer.sends(PeerMsg::Typing).await;
    let who = app
        .event(Duration::from_secs(10), |e| match e {
            AppEvent::PeerTyping { peer } => Some(peer.clone()),
            _ => None,
        })
        .await;
    assert_eq!(who.as_deref(), Some(PEER));
}

// ---- reactions

/// The peer sends a message; its id, as the app knows it.
async fn received(app: &mut App, peer: &Peer, text: &str) -> String {
    peer.cmds.send(SessionCommand::SendChat { id: ObjectId::random(), text: text.into() }).await.unwrap();
    app.event(Duration::from_secs(10), |e| match e {
        AppEvent::MessageChanged { message } if message.body == text && message.direction == "in" => {
            Some(message.id.clone())
        }
        _ => None,
    })
    .await
    .expect("the message on the app")
}

#[tokio::test(flavor = "multi_thread")]
async fn react_sends_stores_and_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let mut peer = peer_calls(&mut app, dir.path(), None, false).await;
    let id = received(&mut app, &peer, "nice antenna").await;
    for emoji in [Some("👍"), Some("😄"), None] {
        let e = emoji.map(String::from);
        app.call(AppCommand::React { message_id: id.clone(), emoji: e.clone() }).await.unwrap();
        match peer.gets(Duration::from_secs(5)).await {
            Some(PeerMsg::Reaction(mid, r)) => assert_eq!((mid.to_hex(), r.emoji), (id.clone(), e.clone())),
            other => panic!("{other:?}"),
        }
    }
    // The history shows what is stored: taken back, so none of ours.
    match app.call(AppCommand::History { peer: PEER.into(), before_seq: None, limit: 10 }).await.unwrap() {
        CommandOk::History { messages } => {
            let m = messages.iter().find(|m| m.id == id).unwrap();
            assert_eq!(m.reactions.mine, None);
        }
        other => panic!("{other:?}"),
    }
}

/// Our stored reaction to `id`, from the history.
async fn my_reaction(app: &App, id: &str) -> Option<String> {
    match app.call(AppCommand::History { peer: PEER.into(), before_seq: None, limit: 10 }).await.unwrap() {
        CommandOk::History { messages } => messages.iter().find(|m| m.id == id).unwrap().reactions.mine.clone(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn unsent_reaction_dropped_at_link_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let _peer = peer_calls(&mut app, dir.path(), None, false).await;
    let id = received(&mut app, &_peer, "qsl?").await;
    // A slow link: what the app sends stays in Mercury's buffer.
    app.net.set_drain_rate(0, 1.0);
    tokio::time::sleep(Duration::from_millis(300)).await;
    app.call(AppCommand::React { message_id: id.clone(), emoji: Some("👍".into()) }).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    app.net.drop_link();
    let dropped = app
        .event(Duration::from_secs(10), |e| match e {
            AppEvent::Reaction { message_id, by_me: true, emoji: None, .. } if *message_id == id => Some(()),
            _ => None,
        })
        .await;
    assert!(dropped.is_some(), "the unsent reaction was not taken back");
    app.idle().await;
    assert_eq!(my_reaction(&app, &id).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn sent_reaction_survives_link_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let mut peer = peer_calls(&mut app, dir.path(), None, false).await;
    let id = received(&mut app, &peer, "qsl?").await;
    app.call(AppCommand::React { message_id: id.clone(), emoji: Some("👍".into()) }).await.unwrap();
    assert!(matches!(peer.gets(Duration::from_secs(5)).await, Some(PeerMsg::Reaction(..))));
    tokio::time::sleep(Duration::from_millis(300)).await;
    app.net.drop_link();
    app.idle().await;
    assert_eq!(my_reaction(&app, &id).await.as_deref(), Some("👍"));
}

/// Audit L14: a change that never went out goes back to the reaction the
/// peer has, instead of deleting it.
#[tokio::test(flavor = "multi_thread")]
async fn an_unsent_change_falls_back_to_the_delivered_reaction() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let mut peer = peer_calls(&mut app, dir.path(), None, false).await;
    let id = received(&mut app, &peer, "qsl?").await;
    app.call(AppCommand::React { message_id: id.clone(), emoji: Some("👍".into()) }).await.unwrap();
    assert!(matches!(peer.gets(Duration::from_secs(5)).await, Some(PeerMsg::Reaction(..))));
    tokio::time::sleep(Duration::from_millis(300)).await;
    app.net.set_drain_rate(0, 1.0);
    tokio::time::sleep(Duration::from_millis(300)).await;
    app.call(AppCommand::React { message_id: id.clone(), emoji: Some("😎".into()) }).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    app.net.drop_link();
    let back = app
        .event(Duration::from_secs(10), |e| match e {
            AppEvent::Reaction { message_id, by_me: true, emoji, .. }
                if *message_id == id && emoji.as_deref() != Some("😎") =>
            {
                Some(emoji.clone())
            }
            _ => None,
        })
        .await;
    assert_eq!(back, Some(Some("👍".into())), "the window is told the delivered one");
    app.idle().await;
    assert_eq!(my_reaction(&app, &id).await.as_deref(), Some("👍"));
}

#[tokio::test(flavor = "multi_thread")]
async fn react_is_refused_without_a_link_extras_or_a_known_emoji() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let id = ObjectId([4; 16]).to_hex();
    let no_link = app.call(AppCommand::React { message_id: id.clone(), emoji: Some("👍".into()) }).await;
    assert_eq!(refusal(no_link.unwrap_err()), "extras.refused.noLink");
    let peer = peer_calls(&mut app, dir.path(), Some(&["chat", "file/2", "info/1"]), false).await;
    let mid = received(&mut app, &peer, "hi").await;
    let old = app.call(AppCommand::React { message_id: mid.clone(), emoji: Some("👍".into()) }).await;
    assert_eq!(refusal(old.unwrap_err()), "extras.refused.unsupported");
    let fire = app.call(AppCommand::React { message_id: mid, emoji: Some("🔥".into()) }).await;
    assert_eq!(refusal(fire.unwrap_err()), "extras.refused.unknownEmoji");
}

#[tokio::test(flavor = "multi_thread")]
async fn peer_reactions_are_stored_and_unknown_messages_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let peer = peer_calls(&mut app, dir.path(), None, false).await;
    let id = received(&mut app, &peer, "73").await;
    peer.sends(PeerMsg::Reaction(ObjectId([9; 16]), Reaction { emoji: Some("👋".into()) })).await;
    peer.sends(PeerMsg::Reaction(ObjectId::from_hex(&id).unwrap(), Reaction { emoji: Some("🙏".into()) })).await;
    let got = app
        .event(Duration::from_secs(10), |e| match e {
            AppEvent::Reaction { message_id, by_me, emoji, .. } => Some((message_id.clone(), *by_me, emoji.clone())),
            _ => None,
        })
        .await
        .expect("the peer's reaction");
    assert_eq!(got, (id, false, Some("🙏".to_string())), "the unknown message's reaction was ignored");
}

// ---- I'm away

#[tokio::test(flavor = "multi_thread")]
async fn away_settings_round_trip_and_validate() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path(), 4.5, None).await;
    match app.call(AppCommand::AwaySettings).await.unwrap() {
        CommandOk::Away { text, auto_minutes } => {
            assert_eq!(text, "Away from the radio. Leave a message and I'll reply when I'm back.");
            assert_eq!(auto_minutes, 0);
        }
        other => panic!("{other:?}"),
    }
    app.call(AppCommand::SetAwaySettings { text: "Out walking the dog".into(), auto_minutes: 15 }).await.unwrap();
    match app.call(AppCommand::AwaySettings).await.unwrap() {
        CommandOk::Away { text, auto_minutes } => {
            assert_eq!((text.as_str(), auto_minutes), ("Out walking the dog", 15))
        }
        other => panic!("{other:?}"),
    }
    assert!(app.call(AppCommand::SetAwaySettings { text: "x".repeat(121), auto_minutes: 0 }).await.is_err());
    assert!(app.call(AppCommand::SetAwaySettings { text: "ok".into(), auto_minutes: 241 }).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn away_sent_once_at_the_start_of_an_incoming_link() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    app.call(AppCommand::SetAwaySettings { text: "Out walking the dog".into(), auto_minutes: 0 }).await.unwrap();
    app.call(AppCommand::SetAway { on: true, auto: false }).await.unwrap();
    assert!(app.snapshot().await.away.on);
    let mut peer = peer_calls(&mut app, dir.path(), None, false).await;
    assert_eq!(
        peer.gets(Duration::from_secs(5)).await,
        Some(PeerMsg::Away(Away { text: "Out walking the dog".into() }))
    );
    assert_eq!(peer.gets(Duration::from_secs(2)).await, None, "once");
}

#[tokio::test(flavor = "multi_thread")]
async fn away_not_sent_midlink_or_to_a_peer_without_extras() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let mut peer = peer_calls(&mut app, dir.path(), None, false).await;
    app.call(AppCommand::SetAway { on: true, auto: false }).await.unwrap();
    assert_eq!(peer.gets(Duration::from_secs(2)).await, None, "not mid-link");
    drop(peer);
    let dir2 = tempfile::tempdir().unwrap();
    let mut app2 = self::app(dir2.path(), 4.5, None).await;
    app2.call(AppCommand::SetAway { on: true, auto: false }).await.unwrap();
    let mut old = peer_calls(&mut app2, dir2.path(), Some(&["chat", "file/2", "info/1"]), false).await;
    assert_eq!(old.gets(Duration::from_secs(3)).await, None, "an older peer gets nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn peer_away_reaches_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 4.5, None).await;
    let peer = peer_calls(&mut app, dir.path(), None, false).await;
    peer.sends(PeerMsg::Away(Away { text: "QRT for dinner".into() })).await;
    let got = app
        .event(Duration::from_secs(10), |e| match e {
            AppEvent::PeerAway { peer, text } => Some((peer.clone(), text.clone())),
            _ => None,
        })
        .await;
    assert_eq!(got, Some((PEER.to_string(), "QRT for dinner".to_string())));
}
