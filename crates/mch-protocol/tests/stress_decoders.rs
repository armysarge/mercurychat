//! Audit (Dec 2026): every decoder that reads bytes from the air, fed random
//! and mutated input, returns an error instead of panicking. Deterministic: a
//! fixed xorshift seed per case, named in any failure, so it reproduces.

use mch_protocol::beacon::{self, Beacon, ExtendedBeacon, Mode, QsySuggestion, Tlv};
use mch_protocol::payload::*;
use mch_protocol::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

/// Bytes that matter to the formats: JSON punctuation, UTF-8 lead and
/// continuation bytes, and the edges of a byte.
const INTERESTING: [u8; 12] = [0x00, 0x01, 0x7F, 0x80, 0xBF, 0xC0, 0xFF, b'"', b'{', b'}', b'\\', b'9'];

fn mutate(rng: &mut Rng, mut v: Vec<u8>) -> Vec<u8> {
    for _ in 0..1 + rng.below(6) {
        let at = rng.below(v.len() + 1);
        let last = v.len().saturating_sub(1);
        match rng.below(6) {
            0 if !v.is_empty() => v[at.min(last)] = rng.next() as u8,
            1 if !v.is_empty() => {
                let bit = rng.below(8);
                v[at.min(last)] ^= 1 << bit;
            }
            2 => v.truncate(at),
            3 => {
                let n = rng.below(12);
                let extra = rng.bytes(n);
                v.splice(at..at, extra);
            }
            4 => v.insert(at, INTERESTING[rng.below(INTERESTING.len())]),
            _ if at < v.len() => {
                // Duplicate a run, as a retransmission overlapping itself would.
                let end = (at + 1 + rng.below(16)).min(v.len());
                let run = v[at..end].to_vec();
                v.splice(at..at, run);
            }
            _ => {}
        }
    }
    v
}

/// One valid payload of each JSON-bearing frame type, to mutate.
fn payload_seeds() -> Vec<(FrameType, Vec<u8>)> {
    let id = ObjectId([7; 16]);
    let hello = Hello {
        app: "MercuryChat".into(),
        app_version: "0.5.0".into(),
        proto_minor: MINOR,
        nonce: ObjectId([3; 16]).to_hex(),
        callsign: "ZS6ABC".into(),
        capabilities: vec![CAP_QSY.into(), CAP_INFO.into(), CAP_FILE.into()],
        max_frame: 8192,
        max_file: 1 << 20,
        max_chunk: 512,
    };
    let offer = FileOffer {
        name: "photo.jpg".into(),
        size: 4000,
        sha256: "ab".repeat(32),
        mime: Some("image/jpeg".into()),
        encoding: Some(Encoding::Zstd),
        wire_size: 3000,
    };
    let propose = QsyPropose {
        candidates: vec![QsyCandidate {
            freq_hz: 14_105_000,
            mode: "PKTUSB".into(),
            passband_hz: 2800,
            name: "20m".into(),
        }],
        note: Some("move up".into()),
    };
    let info = InfoResponse {
        snr: Some(SnrReport { db: -3.5, age_s: 12, source: "modem".into() }),
        station: Some(StationShare { name: Some("Ann".into()), locator: Some("KG33".into()), ..Default::default() }),
        reason: None,
    };
    let frames = [
        hello.to_frame().unwrap(),
        HelloAck { nonce: ObjectId([3; 16]).to_hex(), major: MAJOR, minor: MINOR, capabilities: vec![CAP_QSY.into()] }
            .to_frame()
            .unwrap(),
        chat_frame(id, "hello there, 73").unwrap(),
        offer.to_frame(id).unwrap(),
        FileAccept { chunk: 512 }.to_frame(id).unwrap(),
        Reason::new("busy", "another file is under way").to_frame(FrameType::FileReject, id).unwrap(),
        chunk_frame(id, 1024, b"some file bytes").unwrap(),
        propose.to_frame(id).unwrap(),
        QsyAnswer::Accept { index: 0 }.to_frame(id).unwrap(),
        QsyAnswer::Decline { reason: Some("no".into()) }.to_frame(id).unwrap(),
        InfoRequest { what: InfoWhat::Station }.to_frame(id).unwrap(),
        info.to_frame(id).unwrap(),
    ];
    frames.into_iter().map(|f| (f.ftype, f.payload)).collect()
}

/// Every payload parser, whatever the frame's type says (a peer may lie).
fn parse_everything(f: &Frame) {
    let _ = Hello::from_frame(f);
    let _ = HelloAck::from_frame(f);
    let _ = chat_text(f);
    let _ = FileOffer::from_frame(f);
    let _ = FileAccept::from_frame(f);
    let _ = Reason::from_frame(f);
    let _ = parse_chunk(f);
    let _ = QsyPropose::from_frame(f);
    let _ = QsyAnswer::from_frame(f);
    let _ = InfoRequest::from_frame(f);
    let _ = InfoResponse::from_frame(f);
}

fn check(case: &str, seed: u64, f: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(f)).is_err() {
        panic!("{case} panicked: seed {seed:#x}");
    }
}

#[test]
fn payload_parsers_never_panic() {
    let seeds = payload_seeds();
    for n in 0..30_000u64 {
        let seed = 0x9E37_79B9_7F4A_7C15 ^ n;
        let mut rng = Rng(seed);
        let (ftype, base) = &seeds[rng.below(seeds.len())];
        let payload = if rng.below(10) == 0 {
            let n = rng.below(300);
            rng.bytes(n)
        } else {
            mutate(&mut rng, base.clone())
        };
        let frame = Frame::new(*ftype, ObjectId(rng.bytes(16).try_into().unwrap()), payload);
        check("a payload parser", seed, || parse_everything(&frame));
    }
}

#[test]
fn the_stream_decoder_never_panics() {
    let seeds = payload_seeds();
    for n in 0..20_000u64 {
        let seed = 0xD1B5_4A32_D192_ED03 ^ n;
        let mut rng = Rng(seed);
        // A few frames back to back, then damage to the stream itself.
        let mut stream = Vec::new();
        for _ in 0..1 + rng.below(3) {
            let (ftype, p) = &seeds[rng.below(seeds.len())];
            stream.extend(encode(&Frame::new(*ftype, ObjectId::ZERO, p.clone())).unwrap());
        }
        let stream = if rng.below(4) == 0 { stream } else { mutate(&mut rng, stream) };
        check("the stream decoder", seed, || {
            let mut d = Decoder::new();
            if rng.below(2) == 0 {
                d.set_chunk_limit(rng.below(2048));
            }
            let mut at = 0;
            while at < stream.len() {
                let end = (at + 1 + rng.below(64)).min(stream.len());
                d.push(&stream[at..end]);
                at = end;
                while let Ok(Some(f)) = d.next_frame() {
                    parse_everything(&f);
                }
            }
        });
    }
}

#[test]
fn broadcast_decoders_never_panic() {
    let b = Beacon::new(41, "ZS6ABC-7", Some("KG33xa"), beacon::CAP_CHAT).unwrap();
    let ext = ExtendedBeacon::new(b.clone(), vec![Tlv::Name("Ann".into()), Tlv::Status("QRV 20m".into())]).unwrap();
    let qsy =
        QsySuggestion::new(9, "ZS6ABC", "ZS1XYZ", vec![(14_105_000, Mode::PktUsb), (7_042_000, Mode::Usb)]).unwrap();
    let seeds = [b.encode(), ext.encode(), qsy.encode(), b"MCB1".to_vec()];
    for n in 0..30_000u64 {
        let seed = 0xA076_1D64_78BD_642F ^ n;
        let mut rng = Rng(seed);
        let base = seeds[rng.below(seeds.len())].clone();
        let p = if rng.below(10) == 0 {
            let n = rng.below(130);
            rng.bytes(n)
        } else {
            mutate(&mut rng, base)
        };
        check("a broadcast decoder", seed, || {
            let _ = beacon::classify(&p);
            let _ = Beacon::decode(&p);
            let _ = ExtendedBeacon::decode(&p);
            let _ = QsySuggestion::decode(&p);
            let s = String::from_utf8_lossy(&p);
            let _ = beacon::valid_grid(&s);
            let _ = beacon::normalise_grid(&s);
        });
    }
}
