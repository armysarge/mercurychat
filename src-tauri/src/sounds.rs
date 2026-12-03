//! App sounds (owner, 1 Dec): short chimes for a message received, a station
//! or a broadcast heard, a file received, a session connected or a call
//! failed. On by default, each with its own switch, at a volume the operator
//! sets, on a speaker the operator picks.
//!
//! Never on the radio. A sound is not played when:
//! - the speaker is one of the devices Mercury uses (its input or output, as
//!   Mercury reports them, or as last seen when Mercury cannot say now);
//! - the station is transmitting (PTT, the tuning carrier, or a broadcast or
//!   key-up the window knows of);
//! - the speaker cannot be checked: a generic route (`default`, `pulse`…)
//!   that could be the radio's card, or the system default while Mercury's
//!   devices have never been seen.
//!
//! The chimes are made here (sine notes with a soft attack and decay): no
//! sound files are shipped. The rules are plain functions, tested on their
//! own; only `play` and `speakers` touch the sound system.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const FILE: &str = "sounds.json";
const MAX_BYTES: u64 = 16 * 1024;
const MAX_NAME: usize = 200;
const MAX_RADIO: usize = 8;

/// What a sound is for.
pub const KINDS: [&str; 7] = ["message", "delivered", "heard", "broadcast", "file", "connected", "failed"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SoundPrefs {
    pub enabled: bool,
    /// The speaker's name as the sound system lists it; `None` is the system default.
    pub speaker: Option<String>,
    /// 0–100.
    pub volume: u8,
    pub message: bool,
    /// Your message was acknowledged by the other station.
    pub delivered: bool,
    pub heard: bool,
    pub broadcast: bool,
    pub file: bool,
    pub connected: bool,
    pub failed: bool,
    /// The devices Mercury used when it last said (kept for when it cannot).
    pub radio_devices: Vec<String>,
}

impl Default for SoundPrefs {
    fn default() -> Self {
        SoundPrefs {
            enabled: true,
            speaker: None,
            volume: 60,
            message: true,
            delivered: true,
            heard: true,
            broadcast: true,
            file: true,
            connected: true,
            failed: true,
            radio_devices: Vec::new(),
        }
    }
}

impl SoundPrefs {
    fn wants(&self, kind: &str) -> bool {
        match kind {
            "message" => self.message,
            "delivered" => self.delivered,
            "heard" => self.heard,
            "broadcast" => self.broadcast,
            "file" => self.file,
            "connected" => self.connected,
            "failed" => self.failed,
            _ => false,
        }
    }

    fn check(&self) -> Result<(), String> {
        if self.volume > 100 {
            return Err("the volume is 0 to 100".into());
        }
        if self.speaker.as_ref().is_some_and(|s| s.is_empty() || s.chars().count() > MAX_NAME) {
            return Err("the speaker's name is empty or too long".into());
        }
        if self.radio_devices.len() > MAX_RADIO || self.radio_devices.iter().any(|d| d.chars().count() > MAX_NAME) {
            return Err("too many radio devices".into());
        }
        Ok(())
    }
}

/// The saved preferences; a missing, oversized or corrupt file is the defaults.
pub fn load(dir: &Path) -> SoundPrefs {
    let path = dir.join(FILE);
    let fits = std::fs::metadata(&path).map(|m| m.len() <= MAX_BYTES).unwrap_or(false);
    let read = fits.then(|| std::fs::read_to_string(&path).ok()).flatten();
    read.and_then(|t| serde_json::from_str::<SoundPrefs>(&t).ok()).filter(|p| p.check().is_ok()).unwrap_or_default()
}

/// Check and write atomically (temp file, then rename).
pub fn save(dir: &Path, prefs: &SoundPrefs) -> Result<(), String> {
    prefs.check()?;
    let text = serde_json::to_string(prefs).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| format!("cannot save the sound settings: {e}"))?;
    std::fs::rename(&tmp, dir.join(FILE)).map_err(|e| format!("cannot save the sound settings: {e}"))
}

// ---- which device is which

fn norm(s: &str) -> String {
    let mapped: String = s.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' }).collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The part in the last brackets: "Speakers (USB Audio CODEC)" → "usb audio codec".
fn inner(s: &str) -> Option<String> {
    let open = s.rfind('(')?;
    let close = s[open..].find(')')? + open;
    Some(norm(&s[open + 1..close])).filter(|t| !t.is_empty())
}

/// ALSA's card name: "plughw:CARD=CODEC,DEV=0" → "codec".
fn card(s: &str) -> Option<String> {
    let at = s.find("CARD=")? + 5;
    let rest = &s[at..];
    let end = rest.find(|c: char| c == ',' || c.is_whitespace()).unwrap_or(rest.len());
    Some(norm(&rest[..end])).filter(|t| !t.is_empty())
}

/// Could `a` and `b` be the same sound card? Errs towards yes: a speaker
/// wrongly taken for the radio stays silent; the reverse would transmit.
pub fn same_device(a: &str, b: &str) -> bool {
    let (na, nb) = (norm(a), norm(b));
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb || na.contains(&nb) || nb.contains(&na) {
        return true;
    }
    let (ia, ib) = (inner(a), inner(b));
    if ia.is_some() && ia == ib || ia.as_deref() == Some(nb.as_str()) || ib.as_deref() == Some(na.as_str()) {
        return true;
    }
    let (ca, cb) = (card(a), card(b));
    ca.is_some() && ca == cb
}

/// A route that stands for whichever card the system picks: it cannot be checked.
pub fn generic(name: &str) -> bool {
    let n = norm(name);
    ["default", "sysdefault", "pulse", "pipewire", "jack", "dmix"]
        .iter()
        .any(|g| n == *g || n.starts_with(&format!("{g} ")))
}

/// Why a sound is not played, or where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Play(String),
    Skip(&'static str),
}

pub struct Situation<'a> {
    /// A test from Settings: plays even with the sound or its kind off.
    pub test: bool,
    pub transmitting: bool,
    /// The speakers the sound system lists now.
    pub speakers: &'a [String],
    /// The system default's name, if any.
    pub default: Option<&'a str>,
    /// Mercury's devices, now or as last seen; empty when never seen.
    pub radio: &'a [String],
}

pub fn decide(prefs: &SoundPrefs, kind: &str, s: &Situation) -> Verdict {
    if !KINDS.contains(&kind) {
        return Verdict::Skip("unknownKind");
    }
    if !s.test && !prefs.enabled {
        return Verdict::Skip("off");
    }
    if !s.test && !prefs.wants(kind) {
        return Verdict::Skip("kindOff");
    }
    if s.transmitting {
        return Verdict::Skip("transmitting");
    }
    let target = match (&prefs.speaker, s.default) {
        (Some(name), _) if s.speakers.iter().any(|x| x == name) => name.clone(),
        (Some(_), _) => return Verdict::Skip("speakerMissing"),
        (None, Some(d)) => d.to_string(),
        (None, None) => return Verdict::Skip("noSpeaker"),
    };
    if generic(&target) {
        return Verdict::Skip("unverifiable");
    }
    // The system default may well be the radio's card: only once Mercury's devices are known.
    if s.radio.is_empty() && prefs.speaker.is_none() {
        return Verdict::Skip("radioUnknown");
    }
    if s.radio.iter().any(|r| same_device(r, &target)) {
        return Verdict::Skip("radioDevice");
    }
    Verdict::Play(target)
}

// ---- the chimes

/// (frequency Hz, start ms, length ms, loudness 0–1)
type Note = (f32, u32, u32, f32);

fn notes(kind: &str) -> &'static [Note] {
    match kind {
        "message" => &[(1318.5, 0, 140, 0.8), (1760.0, 110, 220, 0.8)],
        "delivered" => &[(988.0, 0, 90, 0.4), (1318.5, 80, 140, 0.4)],
        "heard" => &[(880.0, 0, 120, 0.5)],
        "broadcast" => &[(1046.5, 0, 110, 0.6), (1046.5, 150, 130, 0.6)],
        "file" => &[(784.0, 0, 150, 0.7), (987.8, 100, 150, 0.7), (1174.7, 200, 260, 0.7)],
        "connected" => &[(659.3, 0, 150, 0.7), (987.8, 120, 240, 0.7)],
        "failed" => &[(523.3, 0, 200, 0.7), (392.0, 170, 300, 0.7)],
        _ => &[],
    }
}

/// The chime as mono samples at `rate`, scaled by `volume` (0–100). Peaks stay well under 1.
pub fn render(kind: &str, rate: u32, volume: u8) -> Vec<f32> {
    let ns = notes(kind);
    let end_ms = ns.iter().map(|n| n.1 + n.2).max().unwrap_or(0) + 30;
    let len = (rate as u64 * end_ms as u64 / 1000) as usize;
    let mut out = vec![0f32; len];
    let gain = 0.35 * (volume.min(100) as f32 / 100.0);
    for &(freq, start, dur, loud) in ns {
        let s0 = (rate as u64 * start as u64 / 1000) as usize;
        let n = (rate as u64 * dur as u64 / 1000) as usize;
        let attack = (rate as f32 * 0.006).max(1.0);
        for i in 0..n {
            let Some(slot) = out.get_mut(s0 + i) else { break };
            let t = i as f32 / rate as f32;
            let env = (i as f32 / attack).min(1.0) * (-4.5 * i as f32 / n as f32).exp() * (1.0 - i as f32 / n as f32);
            *slot += (std::f32::consts::TAU * freq * t).sin() * env * loud * gain;
        }
    }
    for s in &mut out {
        *s = s.clamp(-0.9, 0.9);
    }
    out
}

// ---- the sound system

/// One sound at a time: a burst of events plays one chime, not a pile-up.
static PLAYING: AtomicBool = AtomicBool::new(false);

mod system {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};
    use std::sync::Arc;
    use std::time::Duration;

    fn name(d: &cpal::Device) -> Option<String> {
        d.description().ok().map(|x| x.name().to_string())
    }

    /// The output devices' names, and the default's.
    pub fn speakers() -> (Vec<String>, Option<String>) {
        let host = cpal::default_host();
        let mut names: Vec<String> =
            host.output_devices().map(|ds| ds.filter_map(|d| name(&d)).collect()).unwrap_or_default();
        names.dedup();
        (names, host.default_output_device().and_then(|d| name(&d)))
    }

    /// Play `samples` (mono, at the rate `make` is given) on the device named `target`.
    pub fn play(target: &str, make: impl FnOnce(u32) -> Vec<f32>) -> Result<Duration, String> {
        let host = cpal::default_host();
        let device = host
            .output_devices()
            .map_err(|e| e.to_string())?
            .find(|d| name(d).as_deref() == Some(target))
            .ok_or_else(|| format!("{target} is not available"))?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let format = config.sample_format();
        let config: cpal::StreamConfig = config.into();
        let samples = Arc::new(make(config.sample_rate));
        let length = Duration::from_secs_f64(samples.len() as f64 / config.sample_rate as f64);
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, &config, samples),
            SampleFormat::I16 => build::<i16>(&device, &config, samples),
            SampleFormat::I32 => build::<i32>(&device, &config, samples),
            SampleFormat::U16 => build::<u16>(&device, &config, samples),
            SampleFormat::F64 => build::<f64>(&device, &config, samples),
            other => return Err(format!("unsupported sample format {other}")),
        }?;
        stream.play().map_err(|e| e.to_string())?;
        std::thread::sleep(length + Duration::from_millis(120));
        drop(stream);
        Ok(length)
    }

    fn build<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        samples: Arc<Vec<f32>>,
    ) -> Result<cpal::Stream, String> {
        let channels = config.channels as usize;
        let mut at = 0usize;
        device
            .build_output_stream(
                *config,
                move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                    for frame in data.chunks_mut(channels) {
                        let v = samples.get(at).copied().unwrap_or(0.0);
                        at += 1;
                        for s in frame.iter_mut() {
                            *s = T::from_sample(v);
                        }
                    }
                },
                |e| tracing::debug!("sound stream: {e}"),
                None,
            )
            .map_err(|e| e.to_string())
    }
}

pub use system::speakers;

/// Play `kind` on `target` in the background; false when one is already playing.
pub fn play(target: String, kind: &str, volume: u8) -> bool {
    if PLAYING.swap(true, Ordering::AcqRel) {
        return false;
    }
    let kind: Arc<str> = Arc::from(kind);
    std::thread::spawn(move || {
        if let Err(e) = system::play(&target, |rate| render(&kind, rate, volume)) {
            tracing::debug!("sound not played: {e}");
        }
        std::thread::sleep(Duration::from_millis(30));
        PLAYING.store(false, Ordering::Release);
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_radio_card_is_recognised_however_it_is_named() {
        // Windows: Mercury and the sound system name the IC-7300's codec alike.
        assert!(same_device("Speakers (USB Audio CODEC)", "Speakers (USB Audio CODEC )"));
        assert!(
            same_device("Microphone (USB Audio CODEC)", "Speakers (USB Audio CODEC)"),
            "the same card, other direction"
        );
        assert!(same_device("USB Audio CODEC", "Speakers (2- USB Audio CODEC)"));
        // Linux: ALSA ids by card name.
        assert!(same_device("plughw:CARD=CODEC,DEV=0", "hw:CARD=CODEC,DEV=0"));
        assert!(same_device("plughw:CARD=CODEC,DEV=0", "front:CARD=CODEC,DEV=0"));
    }

    #[test]
    fn another_card_is_not_the_radio() {
        assert!(!same_device("Speakers (USB Audio CODEC)", "Speakers (Realtek(R) Audio)"));
        assert!(!same_device("hw:CARD=CODEC,DEV=0", "hw:CARD=PCH,DEV=0"));
        assert!(!same_device("", "Speakers (Realtek(R) Audio)"));
    }

    #[test]
    fn generic_routes_cannot_be_checked() {
        // "Default …" is whatever the system routes to, too: unchecked, so not used.
        for g in ["default", "pulse", "pipewire", "sysdefault:CARD=PCH", "Default Audio Device"] {
            assert!(generic(g), "{g}");
        }
        assert!(!generic("Speakers (Realtek(R) Audio)"));
    }

    fn situation<'a>(speakers: &'a [String], default: Option<&'a str>, radio: &'a [String]) -> Situation<'a> {
        Situation { test: false, transmitting: false, speakers, default, radio }
    }

    #[test]
    fn a_chosen_speaker_that_is_not_the_radio_plays() {
        let speakers = names(&["Speakers (Realtek(R) Audio)", "Speakers (USB Audio CODEC)"]);
        let radio = names(&["Speakers (USB Audio CODEC)", "Microphone (USB Audio CODEC)"]);
        let prefs = SoundPrefs { speaker: Some("Speakers (Realtek(R) Audio)".into()), ..Default::default() };
        assert_eq!(
            decide(&prefs, "message", &situation(&speakers, None, &radio)),
            Verdict::Play("Speakers (Realtek(R) Audio)".into())
        );
    }

    #[test]
    fn never_on_the_radio_even_when_chosen_or_default() {
        let speakers = names(&["Speakers (Realtek(R) Audio)", "Speakers (USB Audio CODEC)"]);
        let radio = names(&["Speakers (USB Audio CODEC)"]);
        let chosen = SoundPrefs { speaker: Some("Speakers (USB Audio CODEC)".into()), ..Default::default() };
        assert_eq!(decide(&chosen, "message", &situation(&speakers, None, &radio)), Verdict::Skip("radioDevice"));
        let by_default = SoundPrefs::default();
        let s = situation(&speakers, Some("Speakers (USB Audio CODEC)"), &radio);
        assert_eq!(decide(&by_default, "message", &s), Verdict::Skip("radioDevice"));
        // Not even as a test from Settings.
        let test = Situation { test: true, ..s };
        assert_eq!(decide(&by_default, "message", &test), Verdict::Skip("radioDevice"));
    }

    #[test]
    fn the_default_waits_until_the_radio_devices_are_known() {
        let speakers = names(&["Speakers (Realtek(R) Audio)"]);
        let prefs = SoundPrefs::default();
        assert_eq!(
            decide(&prefs, "heard", &situation(&speakers, Some("Speakers (Realtek(R) Audio)"), &[])),
            Verdict::Skip("radioUnknown")
        );
        // A speaker the operator picked is their choice.
        let chosen = SoundPrefs { speaker: Some("Speakers (Realtek(R) Audio)".into()), ..prefs };
        assert!(matches!(decide(&chosen, "heard", &situation(&speakers, None, &[])), Verdict::Play(_)));
    }

    #[test]
    fn silent_while_transmitting_and_when_switched_off() {
        let speakers = names(&["Speakers (Realtek(R) Audio)"]);
        let radio = names(&["USB Audio CODEC"]);
        let prefs = SoundPrefs { speaker: Some("Speakers (Realtek(R) Audio)".into()), ..Default::default() };
        let tx = Situation { transmitting: true, ..situation(&speakers, None, &radio) };
        assert_eq!(decide(&prefs, "message", &tx), Verdict::Skip("transmitting"));
        let off = SoundPrefs { enabled: false, ..prefs.clone() };
        assert_eq!(decide(&off, "message", &situation(&speakers, None, &radio)), Verdict::Skip("off"));
        let no_heard = SoundPrefs { heard: false, ..prefs.clone() };
        assert_eq!(decide(&no_heard, "heard", &situation(&speakers, None, &radio)), Verdict::Skip("kindOff"));
        assert!(matches!(decide(&no_heard, "message", &situation(&speakers, None, &radio)), Verdict::Play(_)));
        // A test plays with the sounds off, but never while transmitting.
        let test = Situation { test: true, ..situation(&speakers, None, &radio) };
        assert!(matches!(decide(&off, "message", &test), Verdict::Play(_)));
        assert_eq!(decide(&off, "message", &Situation { transmitting: true, ..test }), Verdict::Skip("transmitting"));
    }

    #[test]
    fn a_missing_or_generic_speaker_is_not_used() {
        let speakers = names(&["default", "Speakers (Realtek(R) Audio)"]);
        let radio = names(&["USB Audio CODEC"]);
        let gone = SoundPrefs { speaker: Some("Headphones (Bluetooth)".into()), ..Default::default() };
        assert_eq!(decide(&gone, "message", &situation(&speakers, None, &radio)), Verdict::Skip("speakerMissing"));
        let generic_pick = SoundPrefs { speaker: Some("default".into()), ..Default::default() };
        assert_eq!(
            decide(&generic_pick, "message", &situation(&speakers, None, &radio)),
            Verdict::Skip("unverifiable")
        );
        assert_eq!(
            decide(&SoundPrefs::default(), "message", &situation(&speakers, Some("default"), &radio)),
            Verdict::Skip("unverifiable")
        );
        assert_eq!(
            decide(&SoundPrefs::default(), "message", &situation(&speakers, None, &radio)),
            Verdict::Skip("noSpeaker")
        );
        assert_eq!(
            decide(&SoundPrefs::default(), "nonsense", &situation(&speakers, None, &radio)),
            Verdict::Skip("unknownKind")
        );
    }

    #[test]
    fn every_kind_has_a_quiet_short_chime() {
        for kind in KINDS {
            let s = render(kind, 48_000, 100);
            assert!(!s.is_empty(), "{kind}");
            assert!(s.len() < 48_000, "{kind} is under a second");
            let peak = s.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!(peak > 0.05 && peak <= 0.9, "{kind} peak {peak}");
        }
        assert!(render("message", 48_000, 0).iter().all(|v| *v == 0.0), "volume 0 is silent");
    }

    #[test]
    fn prefs_round_trip_and_bad_files_are_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), SoundPrefs::default(), "no file: on, at the defaults");
        let p = SoundPrefs {
            volume: 30,
            speaker: Some("Speakers (Realtek(R) Audio)".into()),
            heard: false,
            radio_devices: names(&["USB Audio CODEC"]),
            ..Default::default()
        };
        save(dir.path(), &p).unwrap();
        assert_eq!(load(dir.path()), p);
        assert!(save(dir.path(), &SoundPrefs { volume: 101, ..Default::default() }).is_err());
        std::fs::write(dir.path().join(FILE), "{not json").unwrap();
        assert_eq!(load(dir.path()), SoundPrefs::default());
    }
}
