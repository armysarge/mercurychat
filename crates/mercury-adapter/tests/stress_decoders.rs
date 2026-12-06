//! Audit (Dec 2026): every decoder of what Mercury, rigctld, flrig or a radio
//! sends, fed random and mutated input, returns an error instead of
//! panicking. Deterministic: a fixed xorshift seed per case, named in any
//! failure, so it reproduces.

use mercury_adapter::cat::{codec::FreqCoding, file};
use mercury_adapter::control::{parse_event, LineParser};
use mercury_adapter::rigctl::{parse_model_list, parse_reply, Level, RigRequest};
use mercury_adapter::telemetry::{self, Spectrum};
use mercury_adapter::{flrig, kiss, monitor};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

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

/// Bytes that matter to these formats: line ends, KISS framing, JSON and
/// number punctuation, UTF-8 lead and continuation bytes.
const INTERESTING: [u8; 16] =
    [b'\r', b'\n', 0xC0, 0xDB, 0xDC, 0xDD, b' ', b'=', b'-', b'.', b'"', b'{', b'}', 0x80, 0xFF, b'9'];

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
                let end = (at + 1 + rng.below(16)).min(v.len());
                let run = v[at..end].to_vec();
                v.splice(at..at, run);
            }
            _ => {}
        }
    }
    v
}

fn text(rng: &mut Rng, seeds: &[&str]) -> String {
    let base = seeds[rng.below(seeds.len())].as_bytes().to_vec();
    let bytes = if rng.below(10) == 0 {
        let n = rng.below(200);
        rng.bytes(n)
    } else {
        mutate(rng, base)
    };
    String::from_utf8_lossy(&bytes).into_owned()
}

fn check(case: &str, seed: u64, f: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(f)).is_err() {
        panic!("{case} panicked: seed {seed:#x}");
    }
}

/// Every line Mercury 1.9.27 sends on its control port (TNC.md), and the
/// MONITOR reports.
const CONTROL: [&str; 24] = [
    "OK",
    "WRONG",
    "BUSY",
    "BUSY ON",
    "REGISTERED ZS6ABC",
    "CONNECTED ZS6ABC N0CALL 2300",
    "DISCONNECTED",
    "PENDING",
    "CANCELPENDING",
    "BUFFER 1234",
    "PTT ON",
    "SN -3.5",
    "BITRATE (3) 1234 BPS",
    "IAMALIVE",
    "CQFRAME ZS6ABC 2300",
    "MONITOR CQ ZS6ABC 2300 SNR=-7.5",
    "MONITOR MFSK BCAST_DATA LEN=96 SNR=7.5",
    "VERSION VARA 1.9.27",
    "TUNE 50",
    "ENCRYPTED LINK",
    "ENCRYPTION READY",
    "MODE 11 MFSK",
    "BUSYDETECT ON",
    "BEACONMODE -1 LISTEN",
];

#[test]
fn control_lines_never_panic() {
    for n in 0..30_000u64 {
        let seed = 0x9E37_79B9_7F4A_7C15 ^ n;
        let mut rng = Rng(seed);
        let line = text(&mut rng, &CONTROL);
        check("a control line", seed, || {
            let _ = parse_event(&line);
            if let Some(rest) = line.strip_prefix("MONITOR ") {
                let _ = monitor::parse_cq(rest);
                let _ = monitor::parse_broadcast(rest);
            }
            let _ = monitor::parse_cq(&line);
            let _ = monitor::parse_broadcast(&line);
        });
        // The same bytes as a stream, in random pieces.
        let mut stream = line.into_bytes();
        stream.push(b'\r');
        check("the line parser", seed, || {
            let mut p = LineParser::new();
            let mut at = 0;
            while at < stream.len() {
                let end = (at + 1 + rng.below(8)).min(stream.len());
                if let Ok(lines) = p.push(&stream[at..end]) {
                    lines.iter().for_each(|l| drop(parse_event(l)));
                }
                at = end;
            }
        });
    }
}

#[test]
fn kiss_streams_never_panic() {
    for n in 0..20_000u64 {
        let seed = 0xD1B5_4A32_D192_ED03 ^ n;
        let mut rng = Rng(seed);
        let mut stream = Vec::new();
        for _ in 0..1 + rng.below(3) {
            let n = rng.below(130);
            let payload = rng.bytes(n);
            stream.extend(kiss::encode([0x00, 0x01, 0x02, 0x03][rng.below(4)], &payload));
        }
        let stream = if rng.below(4) == 0 { stream } else { mutate(&mut rng, stream) };
        check("the KISS decoder", seed, || {
            let mut d = kiss::Decoder::new();
            let mut at = 0;
            while at < stream.len() {
                let end = (at + 1 + rng.below(40)).min(stream.len());
                d.push(&stream[at..end]);
                at = end;
            }
        });
    }
}

#[test]
fn telemetry_never_panics() {
    let status = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ws/status.json"))
        .expect("the status fixture");
    let seeds = [
        status.as_str(),
        r#"{"type":"capture_dev_list","list":["Line In (USB Audio CODEC)","default"]}"#,
        r#"{"type":"radio_list","list":["IC-7300","FT-991A"]}"#,
        r#"{"type":"audio_system","value":"wasapi"}"#,
        r#"{"type":"input_channel","value":"left"}"#,
    ];
    for n in 0..20_000u64 {
        let seed = 0xA076_1D64_78BD_642F ^ n;
        let mut rng = Rng(seed);
        let frame = text(&mut rng, &seeds);
        let bin = if rng.below(2) == 0 {
            let n = rng.below(1200);
            rng.bytes(n)
        } else {
            mutate(&mut rng, vec![0u8; 520])
        };
        check("telemetry", seed, || {
            let _ = telemetry::parse_event(&frame);
            let _ = telemetry::parse_text(&frame);
            let _ = Spectrum::decode(&bin);
        });
    }
}

#[test]
fn rig_replies_never_panic() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rigctld");
    let fixtures: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "txt"))
        .map(|e| std::fs::read_to_string(e.path()).unwrap())
        .collect();
    let seeds: Vec<&str> = fixtures.iter().map(String::as_str).collect();
    let requests = [
        RigRequest::GetFreq,
        RigRequest::SetFreq(14_074_000),
        RigRequest::GetMode,
        RigRequest::SetMode { mode: "PKTUSB".into(), passband_hz: 0 },
        RigRequest::GetVfo,
        RigRequest::SetVfo("VFOA".into()),
        RigRequest::GetSplit,
        RigRequest::SetSplit { on: false, tx_vfo: "VFOB".into() },
        RigRequest::GetPtt,
        RigRequest::PttOff,
        RigRequest::GetLevel(Level::RfPower),
        RigRequest::GetLevel(Level::Swr),
        RigRequest::SetLevel(Level::RfPower, 0.5),
        RigRequest::DumpCaps,
    ];
    let flrig_seeds = [
        "<?xml version=\"1.0\"?><methodResponse><params><param><value>14074000</value></param></params></methodResponse>",
        "<methodResponse><fault><value><struct><member><name>faultString</name><value>bad</value></member></struct></value></fault></methodResponse>",
    ];
    for n in 0..20_000u64 {
        let seed = 0x2545_F491_4F6C_DD1D ^ n;
        let mut rng = Rng(seed);
        let block = text(&mut rng, &seeds);
        let req = &requests[rng.below(requests.len())];
        let body = text(&mut rng, &flrig_seeds);
        check("a rig reply", seed, || {
            let _ = parse_reply(req, &block);
            let _ = parse_model_list(&block);
            let _ = flrig::parse_response(&body);
        });
    }
}

#[test]
fn cat_files_and_replies_never_panic() {
    let builtin = include_str!("../src/cat/builtin.mccat");
    let radios = file::parse(builtin).radios;
    assert!(!radios.is_empty(), "the built-in radios load");
    for n in 0..3_000u64 {
        let seed = 0x1405_7B7E_F767_814F ^ n;
        let mut rng = Rng(seed);
        let damaged = text(&mut rng, &[builtin]);
        let coding = text(&mut rng, &["bcd-le", "bcd-be", "decimal", "hex-le", "text"]);
        let n = rng.below(24);
        let reply = rng.bytes(n);
        let hz = rng.next() % 3_000_000_000;
        let radio = &radios[rng.below(radios.len())];
        check("the CAT file format", seed, || {
            for r in file::parse(&damaged).radios {
                let _ = r.parse_freq_reply(&reply);
                let _ = r.set_freq_bytes(hz);
            }
            let _ = FreqCoding::parse(&coding);
            let _ = radio.parse_freq_reply(&reply);
            let _ = radio.set_freq_bytes(hz);
        });
    }
}
