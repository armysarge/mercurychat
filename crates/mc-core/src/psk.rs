//! PSK Reporter reports (https://pskreporter.info/pskdev.html): the stations
//! this station hears, sent as IPFIX over UDP. This module is the pure part:
//! the message bytes and the rules about what may be sent and when. The task
//! that owns the socket is in `app::psk_reporter`.
//!
//! Integers are big-endian. A string is one length byte then its bytes
//! (at most 254). A data set is padded with zero bytes to a multiple of 4.
//! The rules of the service: at most one datagram every 5 minutes unless it
//! is full, each callsign at most once per 5 minutes, the record formats
//! (templates) in the first three datagrams and then hourly, and the same
//! UDP source port throughout.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The server that takes reports (UDP).
pub const HOST: &str = "report.pskreporter.info";
pub const PORT: u16 = 4739;
/// The service's own test listener: it analyses a packet instead of publishing it.
pub const TEST_PORT: u16 = 14739;

/// The shortest time between two datagrams, and between two reports of one callsign.
pub const SEND_EVERY: Duration = Duration::from_secs(5 * 60);
/// Templates go in this many of the first datagrams, then this often.
pub const TEMPLATE_FIRST: u32 = 3;
pub const TEMPLATE_EVERY: Duration = Duration::from_secs(60 * 60);
/// A datagram is full (and may go at once) at this many spots; the service
/// takes about 16 bytes a spot and 80 to 90 per datagram.
pub const MAX_SPOTS: usize = 60;

const ENTERPRISE: u32 = 30351;
const RECEIVER_TEMPLATE: u16 = 0x9992;
const SENDER_TEMPLATE: u16 = 0x9993;
/// `informationSource`: 1 is "automatically extracted", the only kind that counts.
const AUTOMATIC: u8 = 1;

/// The mode name sent for every spot. PSK Reporter reads an ADIF mode or
/// submode; Mercury's modes have no ADIF name, so this is the application name.
pub const MODE: &str = "MercuryChat";

/// Who is hearing: the receiver record in every datagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receiver {
    pub callsign: String,
    pub locator: String,
    /// The program, for example `MercuryChat 0.5.0`.
    pub software: String,
}

/// One station heard.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub callsign: String,
    pub locator: Option<String>,
    pub freq_hz: u64,
    pub snr_db: Option<i8>,
    pub heard_unix: u32,
}

/// A string with its length byte; over 254 bytes it is cut (callsigns and
/// locators never are).
fn string(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    let n = b.len().min(254);
    out.push(n as u8);
    out.extend_from_slice(&b[..n]);
}

fn pad4(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// An enterprise field in a template: its id with the top bit set, its length
/// (`0xFFFF` for a string) and the enterprise number.
fn field(out: &mut Vec<u8>, id: u16, len: u16) {
    out.extend_from_slice(&(0x8000 | id).to_be_bytes());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&ENTERPRISE.to_be_bytes());
}

const VAR: u16 = 0xFFFF;

/// The receiver's format: callsign, locator and software (one scope field: the callsign).
fn receiver_template() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&[0x00, 0x03, 0x00, 0x24]);
    b.extend_from_slice(&RECEIVER_TEMPLATE.to_be_bytes());
    b.extend_from_slice(&[0x00, 0x03, 0x00, 0x01]);
    field(&mut b, 2, VAR);
    field(&mut b, 4, VAR);
    field(&mut b, 8, VAR);
    b.extend_from_slice(&[0, 0]);
    b
}

/// The sender's format: callsign, frequency (4 bytes), SNR, IMD, mode,
/// information source, locator, then the time heard (IPFIX `flowStartSeconds`).
fn sender_template() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&[0x00, 0x02, 0x00, 0x44]);
    b.extend_from_slice(&SENDER_TEMPLATE.to_be_bytes());
    b.extend_from_slice(&[0x00, 0x08]);
    field(&mut b, 1, VAR);
    field(&mut b, 5, 4);
    field(&mut b, 6, 1);
    field(&mut b, 7, 1);
    field(&mut b, 10, VAR);
    field(&mut b, 11, 1);
    field(&mut b, 3, VAR);
    b.extend_from_slice(&[0x00, 0x96, 0x00, 0x04]);
    b
}

fn receiver_set(r: &Receiver) -> Vec<u8> {
    let mut b = vec![0u8; 4];
    string(&mut b, &r.callsign);
    string(&mut b, &r.locator);
    string(&mut b, &r.software);
    pad4(&mut b);
    b[..2].copy_from_slice(&RECEIVER_TEMPLATE.to_be_bytes());
    let n = b.len() as u16;
    b[2..4].copy_from_slice(&n.to_be_bytes());
    b
}

fn sender_set(spots: &[Spot]) -> Vec<u8> {
    let mut b = vec![0u8; 4];
    for s in spots {
        string(&mut b, &s.callsign);
        // Four bytes reach 4.29 GHz: a frequency above that is not a radio's here.
        b.extend_from_slice(&u32::try_from(s.freq_hz).unwrap_or(0).to_be_bytes());
        b.push(s.snr_db.unwrap_or(0) as u8);
        b.push(0); // IMD: not measured
        string(&mut b, MODE);
        b.push(AUTOMATIC);
        string(&mut b, s.locator.as_deref().unwrap_or(""));
        b.extend_from_slice(&s.heard_unix.to_be_bytes());
    }
    pad4(&mut b);
    b[..2].copy_from_slice(&SENDER_TEMPLATE.to_be_bytes());
    let n = b.len() as u16;
    b[2..4].copy_from_slice(&n.to_be_bytes());
    b
}

/// One datagram: the header, the templates when asked, the receiver and the spots.
/// `sequence` is the number of spots sent before this datagram; `domain` stays
/// the same for the whole run.
pub fn datagram(
    receiver: &Receiver,
    spots: &[Spot],
    templates: bool,
    now_unix: u32,
    sequence: u32,
    domain: u32,
) -> Vec<u8> {
    let mut body = Vec::new();
    if templates {
        body.extend_from_slice(&receiver_template());
        body.extend_from_slice(&sender_template());
    }
    body.extend_from_slice(&receiver_set(receiver));
    if !spots.is_empty() {
        body.extend_from_slice(&sender_set(spots));
    }
    let mut out = Vec::with_capacity(16 + body.len());
    out.extend_from_slice(&[0x00, 0x0A]);
    out.extend_from_slice(&((16 + body.len()) as u16).to_be_bytes());
    out.extend_from_slice(&now_unix.to_be_bytes());
    out.extend_from_slice(&sequence.to_be_bytes());
    out.extend_from_slice(&domain.to_be_bytes());
    out.extend_from_slice(&body);
    out
}

/// A callsign worth reporting: letters, digits and `/`, with at least one of
/// each of a letter and a digit. Anything else (a typo, noise) is left out.
pub fn reportable_callsign(c: &str) -> bool {
    c.len() >= 3
        && c.len() <= 15
        && c.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'/')
        && c.bytes().any(|b| b.is_ascii_digit())
        && c.bytes().any(|b| b.is_ascii_uppercase())
}

/// A Maidenhead locator of 4, 6 or 8 characters.
pub fn valid_locator(l: &str) -> bool {
    let b = l.as_bytes();
    matches!(b.len(), 4 | 6 | 8)
        && b[0..2].iter().all(|c| (b'A'..=b'R').contains(&c.to_ascii_uppercase()))
        && b[2..4].iter().all(u8::is_ascii_digit)
        && (b.len() < 6 || b[4..6].iter().all(|c| (b'A'..=b'X').contains(&c.to_ascii_uppercase())))
        && (b.len() < 8 || b[6..8].iter().all(u8::is_ascii_digit))
}

/// What waits to be sent, and the rules about it.
#[derive(Debug, Default)]
pub struct Outbox {
    pending: Vec<Spot>,
    last_reported: HashMap<String, Instant>,
    datagrams: u32,
    last_templates: Option<Instant>,
    last_sent: Option<Instant>,
    /// Spots sent so far: the sequence number of the next datagram.
    sent: u32,
}

impl Outbox {
    /// Queue a spot, unless this callsign was reported in the last 5 minutes
    /// or is already waiting (the newest of those is kept).
    pub fn add(&mut self, spot: Spot, now: Instant) {
        if !reportable_callsign(&spot.callsign) || spot.freq_hz == 0 {
            return;
        }
        if self.last_reported.get(&spot.callsign).is_some_and(|t| now.duration_since(*t) < SEND_EVERY) {
            return;
        }
        match self.pending.iter_mut().find(|s| s.callsign == spot.callsign) {
            Some(p) => *p = spot,
            None => self.pending.push(spot),
        }
    }

    pub fn waiting(&self) -> usize {
        self.pending.len()
    }

    /// Whether a datagram may go now: something waits, and 5 minutes have
    /// passed since the last one (or it is full). `jitter` is added to the 5
    /// minutes so the sends are not aligned to a clock.
    pub fn due(&self, now: Instant, jitter: Duration) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        self.pending.len() >= MAX_SPOTS || self.last_sent.is_none_or(|t| now.duration_since(t) >= SEND_EVERY + jitter)
    }

    /// Take what waits (at most a datagram's worth) and say whether the
    /// templates go with it. The caller sends it with [`datagram`].
    pub fn take(&mut self, now: Instant) -> (Vec<Spot>, bool, u32) {
        let n = self.pending.len().min(MAX_SPOTS);
        let spots: Vec<Spot> = self.pending.drain(..n).collect();
        for s in &spots {
            self.last_reported.insert(s.callsign.clone(), now);
        }
        self.last_reported.retain(|_, t| now.duration_since(*t) < SEND_EVERY * 2);
        let templates = self.datagrams < TEMPLATE_FIRST
            || self.last_templates.is_none_or(|t| now.duration_since(t) >= TEMPLATE_EVERY);
        if templates {
            self.last_templates = Some(now);
        }
        let sequence = self.sent;
        self.datagrams += 1;
        self.sent += spots.len() as u32;
        self.last_sent = Some(now);
        (spots, templates, sequence)
    }

    /// Forget what waits (reporting was switched off, or the station changed).
    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    fn n1dq() -> Receiver {
        Receiver { callsign: "N1DQ".into(), locator: "FN42hn".into(), software: "Homebrew v5.6".into() }
    }

    /// The service's own example of a receiver record.
    #[test]
    fn the_receiver_record_is_the_documented_bytes() {
        let want =
            hex("99 92 00 20 04 4E 31 44 51 06 46 4E 34 32 68 6E 0D 48 6F 6D 65 62 72 65 77 20 76 35 2E 36 00 00");
        assert_eq!(receiver_set(&n1dq()), want);
    }

    #[test]
    fn the_receiver_template_is_the_documented_bytes() {
        let want = hex(
            "00 03 00 24 99 92 00 03 00 01 80 02 FF FF 00 00 76 8F 80 04 FF FF 00 00 76 8F 80 08 FF FF 00 00 76 8F 00 00",
        );
        assert_eq!(receiver_template(), want);
    }

    /// The service's fourth sender format (callsign, frequency, SNR, IMD, mode, source, locator, time).
    #[test]
    fn the_sender_template_is_the_documented_bytes() {
        let want = hex("00 02 00 44 99 93 00 08 \
             80 01 FF FF 00 00 76 8F 80 05 00 04 00 00 76 8F 80 06 00 01 00 00 76 8F 80 07 00 01 00 00 76 8F \
             80 0A FF FF 00 00 76 8F 80 0B 00 01 00 00 76 8F 80 03 FF FF 00 00 76 8F 00 96 00 04");
        assert_eq!(sender_template(), want);
    }

    /// A record: callsign, frequency, SNR, IMD, mode, source, locator, time; the set padded to 4.
    #[test]
    fn a_sender_record_is_laid_out_in_template_order() {
        let spot = Spot {
            callsign: "KB1MBX".into(),
            locator: Some("FN31".into()),
            freq_hz: 14_070_987,
            snr_db: Some(-7),
            heard_unix: 1_200_960_104,
        };
        let set = sender_set(&[spot]);
        let mut want = hex("99 93 00 00");
        want.extend_from_slice(&[6]);
        want.extend_from_slice(b"KB1MBX");
        want.extend_from_slice(&hex("00 D6 B4 CB F9 00"));
        want.extend_from_slice(&[11]);
        want.extend_from_slice(b"MercuryChat");
        want.push(1);
        want.extend_from_slice(&[4]);
        want.extend_from_slice(b"FN31");
        want.extend_from_slice(&hex("47 95 32 68"));
        pad4(&mut want);
        let n = want.len() as u16;
        want[2..4].copy_from_slice(&n.to_be_bytes());
        assert_eq!(set, want);
        assert_eq!(set.len() % 4, 0);
    }

    /// The header and the framing, as in the service's example datagram (172 bytes, sequence 1).
    #[test]
    fn the_header_carries_the_length_time_sequence_and_domain() {
        let d = datagram(&n1dq(), &[], true, 1_200_960_114, 1, 0);
        assert_eq!(&d[0..2], &[0x00, 0x0A]);
        assert_eq!(u16::from_be_bytes([d[2], d[3]]) as usize, d.len());
        assert_eq!(&d[4..8], &1_200_960_114u32.to_be_bytes());
        assert_eq!(&d[8..12], &1u32.to_be_bytes());
        assert_eq!(&d[12..16], &0u32.to_be_bytes());
        // Templates, then the receiver record.
        assert_eq!(d.len(), 16 + 36 + 68 + 32);
        let without = datagram(&n1dq(), &[], false, 1_200_960_114, 4, 0);
        assert_eq!(without.len(), 16 + 32, "without templates: the header and the receiver record");
    }

    #[test]
    fn callsigns_and_locators_are_checked_before_they_are_sent() {
        for ok in ["N1DQ", "KB1MBX", "DL1ABC/P", "ZS6XYZ"] {
            assert!(reportable_callsign(ok), "{ok}");
        }
        for bad in ["", "AB", "ABCDEF", "123", "n1dq", "K B1", "TOOLONGCALLSIGN12"] {
            assert!(!reportable_callsign(bad), "{bad}");
        }
        for ok in ["FN42", "FN42hn", "JO22ab33", "KG33"] {
            assert!(valid_locator(ok), "{ok}");
        }
        for bad in ["", "FN4", "ZZ99", "FN42zz", "FN42h", "1234"] {
            assert!(!valid_locator(bad), "{bad}");
        }
    }

    fn spot(call: &str) -> Spot {
        Spot { callsign: call.into(), locator: None, freq_hz: 14_105_000, snr_db: Some(3), heard_unix: 1_000 }
    }

    #[test]
    fn nothing_goes_before_five_minutes_and_a_callsign_is_reported_once_in_five() {
        let t0 = Instant::now();
        let mut o = Outbox::default();
        o.add(spot("N1DQ"), t0);
        o.add(spot("N1DQ"), t0);
        assert_eq!(o.waiting(), 1, "one waiting spot per callsign");
        assert!(o.due(t0, Duration::ZERO), "the first datagram has no earlier one to wait for");
        let (spots, templates, seq) = o.take(t0);
        assert_eq!((spots.len(), templates, seq), (1, true, 0));
        // The same callsign again within five minutes: dropped.
        o.add(spot("N1DQ"), t0 + Duration::from_secs(60));
        assert_eq!(o.waiting(), 0);
        // Another callsign waits for the five minutes.
        o.add(spot("KB1MBX"), t0 + Duration::from_secs(60));
        assert!(!o.due(t0 + Duration::from_secs(120), Duration::ZERO));
        assert!(!o.due(t0 + SEND_EVERY, Duration::from_secs(30)), "the jitter is added");
        assert!(o.due(t0 + SEND_EVERY + Duration::from_secs(30), Duration::from_secs(30)));
        // After five minutes the first callsign may be reported again.
        o.add(spot("N1DQ"), t0 + SEND_EVERY + Duration::from_secs(1));
        assert_eq!(o.waiting(), 2);
        let (spots, _, seq) = o.take(t0 + SEND_EVERY + Duration::from_secs(1));
        assert_eq!((spots.len(), seq), (2, 1), "the sequence counts spots sent before");
    }

    #[test]
    fn the_templates_go_in_the_first_three_datagrams_then_hourly() {
        let t0 = Instant::now();
        let mut o = Outbox::default();
        let mut sent = Vec::new();
        for i in 0..5u64 {
            let t = t0 + SEND_EVERY * i as u32;
            o.add(spot(&format!("N{i}DQ")), t);
            sent.push(o.take(t).1);
        }
        assert_eq!(sent, vec![true, true, true, false, false]);
        let late = t0 + TEMPLATE_EVERY + SEND_EVERY * 6;
        o.add(spot("K1ABC"), late);
        assert!(o.take(late).1, "an hour later the templates go again");
    }

    #[test]
    fn a_full_datagram_goes_at_once_and_noise_is_not_queued() {
        let t0 = Instant::now();
        let mut o = Outbox::default();
        o.add(spot("N1DQ"), t0);
        o.take(t0);
        for i in 0..MAX_SPOTS {
            o.add(spot(&format!("K{i}ABC")), t0 + Duration::from_secs(1));
        }
        assert!(o.due(t0 + Duration::from_secs(2), Duration::ZERO), "full: no five-minute wait");
        o.add(Spot { freq_hz: 0, ..spot("W1AW") }, t0);
        o.add(spot("???"), t0);
        assert_eq!(o.waiting(), MAX_SPOTS, "no frequency or a bad callsign is not queued");
    }
}
