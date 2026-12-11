//! Rig settings, per-band levels and presets (M3b Task 3).

use mc_core::app::{
    BandLevels, CatLink, Endpoint, FreqControl, LineState, Parity, PttLine, PttMethod, PttSettings, RigConfig,
};
use mc_core::band::band_for;
use mc_core::presets::presets;
use mc_storage::Store;
use std::collections::HashSet;

#[test]
fn every_preset_is_inside_its_band() {
    for region in [1u8, 2, 3] {
        let ps = presets(region);
        let mut keys = HashSet::new();
        let mut bands = HashSet::new();
        for p in &ps {
            let band =
                band_for(p.freq_hz).unwrap_or_else(|| panic!("{} at {} Hz is outside every band", p.key, p.freq_hz));
            bands.insert(band);
            assert_eq!(p.mode, "PKTUSB", "{}", p.key);
            assert!(keys.insert(p.key), "{} twice", p.key);
            assert!(!p.name.is_empty() && !p.name.contains("suggested"), "{}", p.name);
            assert!(!p.purpose.is_empty(), "{}", p.key);
        }
        for b in ["80m", "40m", "30m", "20m", "15m", "12m", "10m"] {
            assert!(bands.contains(b), "region {region} has nothing on {b}");
        }
    }
    assert!(presets(4).is_empty());
}

/// The dial frequencies WSJT-X uses (its default frequency list: FT8, FT4, JT65, JT9,
/// WSPR; JS8Call shares the JT9 spots), and the FT8 DXpedition spot on 20 m.
const BUSY_SPOTS: &[(u64, Spot)] = &[
    (1_840_000, Spot::Signal),
    (3_568_600, Spot::Wspr),
    (3_570_000, Spot::Signal),
    (3_572_000, Spot::Signal),
    (3_573_000, Spot::Signal),
    (3_575_000, Spot::Signal),
    (3_578_000, Spot::Signal),
    (7_038_600, Spot::Wspr),
    (7_047_500, Spot::Signal),
    (7_074_000, Spot::Signal),
    (7_076_000, Spot::Signal),
    (7_078_000, Spot::Signal),
    (10_136_000, Spot::Signal),
    (10_138_000, Spot::Signal),
    (10_138_700, Spot::Wspr),
    (10_140_000, Spot::Signal),
    (14_074_000, Spot::Signal),
    (14_076_000, Spot::Signal),
    (14_078_000, Spot::Signal),
    (14_080_000, Spot::Signal),
    (14_090_000, Spot::Signal),
    (14_095_600, Spot::Wspr),
    (18_100_000, Spot::Signal),
    (18_102_000, Spot::Signal),
    (18_104_000, Spot::Signal),
    (18_104_600, Spot::Wspr),
    (21_074_000, Spot::Signal),
    (21_076_000, Spot::Signal),
    (21_078_000, Spot::Signal),
    (21_094_600, Spot::Wspr),
    (21_140_000, Spot::Signal),
    (24_915_000, Spot::Signal),
    (24_917_000, Spot::Signal),
    (24_919_000, Spot::Signal),
    (24_922_000, Spot::Signal),
    (24_924_600, Spot::Wspr),
    (28_074_000, Spot::Signal),
    (28_076_000, Spot::Signal),
    (28_078_000, Spot::Signal),
    (28_124_600, Spot::Wspr),
    (28_180_000, Spot::Signal),
];

#[derive(Clone, Copy)]
enum Spot {
    /// A signal 3 kHz wide above the dial frequency.
    Signal,
    /// A WSPR signal: 200 Hz wide, 1.4 kHz above the dial frequency.
    Wspr,
}

/// A suggestion is a 2.8 kHz data signal above its dial frequency. It must stay at
/// least 1 kHz from every busy spot, so it never sits on top of an FT8, FT4, WSPR or
/// DXpedition signal.
#[test]
fn no_preset_sits_on_a_busy_digital_spot() {
    const GUARD: u64 = 1_000;
    for region in [1u8, 2, 3] {
        for p in presets(region) {
            let (lo, hi) = (p.freq_hz, p.freq_hz + 2_800);
            for &(dial, kind) in BUSY_SPOTS {
                let (slo, shi) = match kind {
                    Spot::Signal => (dial, dial + 3_000),
                    Spot::Wspr => (dial + 1_400, dial + 1_600),
                };
                let clear = hi + GUARD <= slo || lo >= shi + GUARD;
                assert!(clear, "{} at {} Hz is on top of the spot at {dial} Hz", p.key, p.freq_hz);
            }
        }
    }
}

#[test]
fn rig_config_defaults_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("a.db")).unwrap();
    let d = RigConfig::default();
    assert_eq!(d.freq_control, FreqControl::None, "the M3a behaviour: Mercury's read-only frequency");
    assert_eq!(d.ptt.method, PttMethod::LeaveMercury);
    assert_eq!((d.external.host.as_str(), d.external.port), ("127.0.0.1", 4532));
    assert_eq!((d.flrig.host.as_str(), d.flrig.port), ("127.0.0.1", 12345));
    assert_eq!((d.cat.baud, d.cat.data_bits, d.cat.stop_bits, d.cat.wait_ms), (9600, 8, 1, 0));
    assert_eq!((d.read_every_s, d.offset_hz, d.ptt.cm108_gpio), (2, 0, 3));
    assert_eq!(d.data_mode, "PKTUSB");
    assert!(!d.restore_on_startup, "restore is opt-in (RIG-03)");
    assert!(d.validate().is_empty(), "{:?}", d.validate());
    assert_eq!(RigConfig::load(&store, "p1"), d);
    assert_eq!(RigConfig::load(&store, "p2"), d, "per profile");
}

#[test]
fn v2_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("a.db")).unwrap();
    let mut c = RigConfig { freq_control: FreqControl::ManagedRigctld, ..RigConfig::default() };
    c.cat.model = Some(3073);
    c.cat.serial_port = "COM10".into();
    c.cat.parity = Parity::Even;
    c.cat.dtr = LineState::On;
    c.ptt = PttSettings {
        method: PttMethod::SerialLine,
        line: PttLine::Dtr,
        invert: true,
        ptt_port: "COM11".into(),
        cm108_gpio: 2,
    };
    c.offset_hz = -1500;
    c.read_every_s = 5;
    c.hamlib_dir = r"C:\Hamlib\bin".into();
    c.save(&mut store, "p1").unwrap();
    assert_eq!(RigConfig::load(&store, "p1"), c);
}

fn legacy(store: &mut Store, json: &str) -> RigConfig {
    store.set_setting("profile.p1.rig.config", json).unwrap();
    RigConfig::load(store, "p1")
}

#[test]
fn legacy_rigctld_becomes_external() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("a.db")).unwrap();
    let c = legacy(&mut store, r#"{"arrangement":"rigctld","host":"10.0.0.5","port":4600,"restoreOnStartup":true}"#);
    assert_eq!(c.freq_control, FreqControl::ExternalRigctld);
    assert_eq!(c.external, Endpoint { host: "10.0.0.5".into(), port: 4600 });
    assert_eq!(c.ptt.method, PttMethod::Cat);
    assert!(c.restore_on_startup);
}

#[test]
fn legacy_mercury_and_none_become_none_leave_mercury() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("a.db")).unwrap();
    for a in ["mercury", "none"] {
        let c = legacy(
            &mut store,
            &format!(r#"{{"arrangement":"{a}","host":"127.0.0.1","port":4532,"restoreOnStartup":false}}"#),
        );
        assert_eq!(c.freq_control, FreqControl::None, "{a}");
        assert_eq!(c.ptt.method, PttMethod::LeaveMercury, "{a}");
    }
}

#[test]
fn validate_rejects() {
    type Bend = fn(&mut RigConfig);
    let cases: [(Bend, &str); 8] = [
        (|c| c.read_every_s = 3, "readEverySeconds"),
        (|c| c.offset_hz = 10_000_001, "offsetHz"),
        (|c| c.cat.data_bits = 6, "dataBits"),
        (|c| c.cat.stop_bits = 3, "stopBits"),
        (|c| c.cat.wait_ms = 1001, "waitMs"),
        (|c| c.ptt.cm108_gpio = 5, "cm108Gpio"),
        (
            |c| {
                c.freq_control = FreqControl::ManagedRigctld;
                c.cat.serial_port = "COM3".into();
            },
            "model",
        ),
        (
            |c| {
                c.freq_control = FreqControl::ManagedRigctld;
                c.cat.model = Some(1);
                c.cat.link = CatLink::Serial;
                c.cat.serial_port = String::new();
            },
            "serialPort",
        ),
    ];
    for (bend, field) in cases {
        let mut c = RigConfig::default();
        bend(&mut c);
        let errs = c.validate();
        assert_eq!(errs.len(), 1, "{field}: {errs:?}");
        assert_eq!(errs[0].field, field);
    }
}

#[test]
fn band_levels_reject_out_of_range() {
    assert_eq!(BandLevels::default(), BandLevels { tx_gain_db: 0.0, tune_dbfs: -20.0 });
    for ok in [BandLevels { tx_gain_db: -20.0, tune_dbfs: -60.0 }, BandLevels { tx_gain_db: 20.0, tune_dbfs: 0.0 }] {
        assert!(ok.validate().is_ok(), "{ok:?}");
    }
    for bad in [
        BandLevels { tx_gain_db: 20.5, tune_dbfs: -20.0 },
        BandLevels { tx_gain_db: -20.5, tune_dbfs: -20.0 },
        BandLevels { tx_gain_db: 0.0, tune_dbfs: 0.5 },
        BandLevels { tx_gain_db: 0.0, tune_dbfs: -61.0 },
        BandLevels { tx_gain_db: f32::NAN, tune_dbfs: -20.0 },
    ] {
        assert!(bad.validate().is_err(), "{bad:?}");
    }
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("a.db")).unwrap();
    assert!(BandLevels::load_all(&store, "p1").is_empty());
    let l = BandLevels { tx_gain_db: -3.5, tune_dbfs: -25.0 };
    BandLevels::save(&mut store, "p1", "40m", l).unwrap();
    assert_eq!(BandLevels::load_all(&store, "p1").get("40m"), Some(&l));
    assert_eq!(BandLevels::for_band(&store, "p1", "20m"), BandLevels::default());
}

#[test]
fn rigctld_spec_maps_settings() {
    use mc_core::app::rigctld_spec_for;
    let listen = "127.0.0.1:4532".parse().unwrap();
    let mut c = RigConfig { freq_control: FreqControl::ManagedRigctld, ..RigConfig::default() };
    c.cat.model = Some(3073);
    c.cat.serial_port = "COM10".into();
    c.cat.wait_ms = 100;
    c.cat.dtr = LineState::Off;
    c.ptt.method = PttMethod::SerialLine;
    c.ptt.ptt_port = "COM11".into();
    let s = rigctld_spec_for(&c, listen).unwrap();
    assert_eq!((s.model, s.rig_path.as_str(), s.baud), (3073, "COM10", Some(9600)));
    let conf: Vec<String> = s.conf.iter().map(|(k, v)| format!("{k}={v}")).collect();
    assert_eq!(conf, ["serial_parity=None", "data_bits=8", "stop_bits=1", "post_write_delay=100", "dtr_state=OFF"]);
    assert_eq!((s.ptt_type, s.ptt_path.as_deref()), ("RTS", Some("COM11")));

    c.ptt.line = PttLine::Dtr;
    c.ptt.ptt_port = String::new();
    assert_eq!(rigctld_spec_for(&c, listen).unwrap().ptt_type, "DTR");
    assert_eq!(rigctld_spec_for(&c, listen).unwrap().ptt_path, None);
    for (m, want) in [
        (PttMethod::Cat, "RIG"),
        // CM108 is Mercury's own (spec §5.2): rigctld reads PTT from the rig.
        (PttMethod::Cm108, "RIG"),
        (PttMethod::NoPtt, "NONE"),
        (PttMethod::LeaveMercury, "RIG"),
    ] {
        c.ptt.method = m;
        assert_eq!(rigctld_spec_for(&c, listen).unwrap().ptt_type, want, "{m:?}");
    }

    c.cat.link = CatLink::Tcp;
    c.cat.tcp_addr = "192.168.1.20:50001".into();
    let s = rigctld_spec_for(&c, listen).unwrap();
    assert_eq!((s.rig_path.as_str(), s.baud, s.conf.len()), ("192.168.1.20:50001", None, 0));

    c.cat.model = None;
    assert!(rigctld_spec_for(&c, listen).is_none(), "no model: nothing to start");
}

#[test]
fn mercury_ptt_mapping_table() {
    use mc_core::app::mercury_ptt_for;
    use mercury_adapter::telemetry::TelemetryCmd;
    let managed: std::net::SocketAddr = "127.0.0.1:4532".parse().unwrap();
    let cmd = |m: &str, d: &str, model: i32, line: &str, invert: &str, gpio: u8| TelemetryCmd::SetPttConfig {
        method: m.into(),
        device: d.into(),
        model,
        speed: 0,
        line: line.into(),
        invert: invert.into(),
        gpio,
    };
    let with = |fc: FreqControl, m: PttMethod| {
        let mut c = RigConfig { freq_control: fc, ..RigConfig::default() };
        c.ptt.method = m;
        c.cat.serial_port = "COM10".into();
        c.external = Endpoint { host: "10.0.0.5".into(), port: 4600 };
        c
    };
    for fc in [FreqControl::None, FreqControl::ManagedRigctld, FreqControl::ExternalRigctld, FreqControl::Flrig] {
        assert_eq!(mercury_ptt_for(&with(fc, PttMethod::LeaveMercury), managed), None, "{fc:?}");
        assert_eq!(mercury_ptt_for(&with(fc, PttMethod::NoPtt), managed), Some(cmd("none", "", 0, "rts", "none", 3)));
    }
    for m in [PttMethod::Cat, PttMethod::SerialLine] {
        assert_eq!(
            mercury_ptt_for(&with(FreqControl::ManagedRigctld, m), managed),
            Some(cmd("hamlib", "127.0.0.1:4532", 2, "rts", "none", 3)),
            "{m:?}"
        );
        assert_eq!(
            mercury_ptt_for(&with(FreqControl::ExternalRigctld, m), managed),
            Some(cmd("hamlib", "10.0.0.5:4600", 2, "rts", "none", 3)),
            "{m:?}"
        );
    }
    let mut serial = with(FreqControl::None, PttMethod::SerialLine);
    serial.ptt.line = PttLine::Dtr;
    serial.ptt.invert = true;
    assert_eq!(mercury_ptt_for(&serial, managed), Some(cmd("serial", "COM10", 0, "dtr", "dtr", 3)));
    serial.ptt.ptt_port = "COM11".into();
    serial.freq_control = FreqControl::Flrig;
    assert_eq!(mercury_ptt_for(&serial, managed), Some(cmd("serial", "COM11", 0, "dtr", "dtr", 3)));
    // CM108 is a HID device, not the COM port: Mercury drives it with the
    // chosen GPIO whatever runs the CAT (spec §5.2; final review).
    for fc in [FreqControl::None, FreqControl::ManagedRigctld, FreqControl::ExternalRigctld, FreqControl::Flrig] {
        let mut cm = with(fc, PttMethod::Cm108);
        cm.ptt.cm108_gpio = 2;
        assert_eq!(mercury_ptt_for(&cm, managed), Some(cmd("cm108", "", 0, "rts", "none", 2)), "{fc:?}");
    }
}

#[test]
fn cat_ptt_needs_a_rigctld() {
    for fc in [FreqControl::None, FreqControl::Flrig] {
        let mut c = RigConfig { freq_control: fc, ..RigConfig::default() };
        c.ptt.method = PttMethod::Cat;
        let errs = c.validate();
        assert_eq!(errs.len(), 1, "{fc:?}: {errs:?}");
        assert_eq!(errs[0].field, "pttMethod");
    }
}

/// The built-in CAT engine (M5 Task 11e): it needs a radio and a port, and
/// Mercury keys through it exactly as through MercuryChat's own rigctld.
#[test]
fn the_cat_engine_needs_a_radio_and_a_port_and_keys_like_the_managed_rigctld() {
    use mc_core::app::mercury_ptt_for;
    let managed: std::net::SocketAddr = "127.0.0.1:4532".parse().unwrap();
    let mut c = RigConfig { freq_control: FreqControl::CatFile, ..RigConfig::default() };
    let fields: Vec<_> = c.validate().into_iter().map(|e| e.field).collect();
    assert_eq!(fields, vec!["radio", "serialPort"]);
    c.cat.radio = "Icom IC-7300".into();
    c.cat.serial_port = "COM3".into();
    assert!(c.validate().is_empty());
    c.ptt.method = PttMethod::Cat;
    assert!(c.validate().is_empty(), "CAT PTT is allowed through the engine");
    assert_eq!(
        mercury_ptt_for(&c, managed),
        mercury_ptt_for(&RigConfig { freq_control: FreqControl::ManagedRigctld, ..c.clone() }, managed),
    );
}

/// A pasted port is written into Mercury's ini: a line break in it would add a line of its own.
#[test]
fn ports_with_control_characters_are_rejected() {
    for field in ["serialPort", "pttPort", "tcpAddr"] {
        let mut c = RigConfig::default();
        match field {
            "serialPort" => c.cat.serial_port = "COM3\n[main]\nbind_address=0.0.0.0".into(),
            "pttPort" => c.ptt.ptt_port = "COM4\r\nx=1".into(),
            _ => c.cat.tcp_addr = "10.0.0.5:4532\n".into(),
        }
        let errs = c.validate();
        assert!(errs.iter().any(|e| e.field == field), "{field}: {errs:?}");
    }
    let mut ok = RigConfig::default();
    ok.cat.serial_port = "COM3".into();
    assert!(ok.validate().is_empty());
}

/// Audit L8: a stored value that cannot be read shows as the defaults, and
/// the next save keeps a copy of it rather than losing it.
#[test]
fn an_unreadable_stored_config_is_kept_before_a_save() {
    let mut store = Store::open_in_memory().unwrap();
    let key = "profile.p1.rig.config";
    store.set_setting(key, "{not json").unwrap();
    assert_eq!(RigConfig::load(&store, "p1"), RigConfig::default());
    RigConfig::default().save(&mut store, "p1").unwrap();
    assert_eq!(store.setting(&format!("{key}.unreadable")).unwrap().as_deref(), Some("{not json"));
    // A readable one is saved over as usual, with no copy.
    store.set_setting("profile.p1.rig.levels", "[1,2").unwrap();
    BandLevels::save(&mut store, "p1", "20m", BandLevels::default()).unwrap();
    assert_eq!(store.setting("profile.p1.rig.levels.unreadable").unwrap().as_deref(), Some("[1,2"));
    BandLevels::save(&mut store, "p1", "40m", BandLevels::default()).unwrap();
    assert!(store.setting("profile.p2.rig.config.unreadable").unwrap().is_none());
}
