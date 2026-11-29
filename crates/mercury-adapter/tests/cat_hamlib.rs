//! The built-in CAT server as Mercury meets it: through Hamlib's network
//! client (model 2), which is what Mercury's `set_ptt_config hamlib` opens.
//! A real Hamlib rigctld (`MC_RIGCTLD`, e.g. the release bundle's) opens our
//! server and is then asked for the frequency and to key and unkey; without
//! `MC_RIGCTLD` this test says so and passes.

use mercury_adapter::cat::file::builtin;
use mercury_adapter::cat::server::fake::FakeRadio;
use mercury_adapter::cat::server::{CatServer, Engine};
use mercury_adapter::rigctl::answers_as_rigctld;
use std::net::{SocketAddr, TcpListener};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// One request through Hamlib's rigctld, its reply up to `RPRT`.
async fn ask(addr: SocketAddr, line: &str) -> String {
    let s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let (r, mut w) = s.into_split();
    w.write_all(format!("{line}\n").as_bytes()).await.unwrap();
    let mut r = BufReader::new(r);
    let mut out = String::new();
    let read = async {
        while !out.contains("RPRT") {
            if r.read_line(&mut out).await.unwrap() == 0 {
                break;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), read).await.expect("rigctld answers");
    out
}

#[tokio::test]
async fn hamlib_opens_the_cat_server_and_keys_through_it() {
    let Some(rigctld) = std::env::var_os("MC_RIGCTLD").filter(|v| !v.is_empty()) else {
        eprintln!("SKIP: set MC_RIGCTLD to a Hamlib rigctld to run this test");
        return;
    };
    let radio = builtin().into_iter().find(|r| r.name == "Icom IC-7300").unwrap();
    let (fake, log) = FakeRadio::new(radio.clone(), "FEFEE09403", "FD", true);
    log.lock().unwrap().freq = 7_105_000;
    let server = CatServer::start("127.0.0.1:0".parse().unwrap(), Engine::new(radio, Box::new(fake))).await.unwrap();

    let port = free_port();
    let mut child = tokio::process::Command::new(rigctld)
        .args(["-m", "2", "-r", &server.addr.to_string(), "-T", "127.0.0.1", "-t", &port.to_string()])
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();

    // Hamlib opens our server first (`\chk_vfo`, then `\dump_state` up to
    // `done`); only then does its rigctld answer. A reply Hamlib cannot read
    // to the end costs it 20 s and the open fails.
    let start = Instant::now();
    while !answers_as_rigctld(addr).await {
        assert!(start.elapsed() < Duration::from_secs(8), "Hamlib did not open the CAT server within 8 s");
        assert!(child.try_wait().unwrap().is_none(), "rigctld exited: Hamlib could not open the CAT server");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(ask(addr, "+f").await.contains("Frequency: 7105000"));

    assert!(ask(addr, "+T 1").await.contains("RPRT 0"));
    assert!(log.lock().unwrap().keyed, "keyed through Hamlib");
    assert!(ask(addr, "+T 0").await.contains("RPRT 0"));
    assert!(!log.lock().unwrap().keyed, "unkeyed through Hamlib");
    let _ = child.kill().await;
}
