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

/// A connection to Hamlib's rigctld, kept for the requests, as Mercury and other
/// programs keep theirs. Hamlib 4.6's rigctld now and then drops a connection
/// it has just accepted (its log says `handle_socket: fdopen: Bad file
/// descriptor`), which a client meets as a reset or a broken pipe before any
/// reply. A client then connects again, and so does this one; a drop after a
/// reply has started is a failure. The cause is a race in rigctld: a handler
/// thread that is finishing closes a descriptor number that the next
/// connection has already been given, so a client connects only after
/// `SETTLE` has passed since the previous one left.
const SETTLE: Duration = Duration::from_millis(600);

struct Rigctld {
    addr: SocketAddr,
    reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    writer: tokio::net::tcp::OwnedWriteHalf,
}

impl Rigctld {
    async fn open(
        addr: SocketAddr,
    ) -> std::io::Result<(BufReader<tokio::net::tcp::OwnedReadHalf>, tokio::net::tcp::OwnedWriteHalf)> {
        let (r, w) = tokio::net::TcpStream::connect(addr).await?.into_split();
        Ok((BufReader::new(r), w))
    }

    async fn connect(addr: SocketAddr) -> Self {
        let (reader, writer) = Self::open(addr).await.unwrap();
        Rigctld { addr, reader, writer }
    }

    /// One request, and the reply up to `RPRT`. A request is resent on a new
    /// connection (up to 5 times) when the connection fails before any reply.
    async fn ask(&mut self, line: &str) -> String {
        let mut last = String::new();
        for attempt in 1..=5 {
            match self.try_ask(line).await {
                Ok(out) => return out,
                Err(e) => {
                    last = e.to_string();
                    eprintln!("rigctld dropped the connection (attempt {attempt}): {last}");
                    tokio::time::sleep(SETTLE).await;
                    match Self::open(self.addr).await {
                        Ok((r, w)) => (self.reader, self.writer) = (r, w),
                        Err(e) => last = format!("{last}; reconnecting: {e}"),
                    }
                }
            }
        }
        panic!("rigctld kept dropping the connection for {line:?}: {last}");
    }

    async fn try_ask(&mut self, line: &str) -> std::io::Result<String> {
        self.writer
            .write_all(
                format!(
                    "{line}
"
                )
                .as_bytes(),
            )
            .await?;
        let mut out = String::new();
        let reader = &mut self.reader;
        let read = async {
            while !out.contains("RPRT") {
                if reader.read_line(&mut out).await? == 0 {
                    break;
                }
            }
            Ok::<(), std::io::Error>(())
        };
        tokio::time::timeout(Duration::from_secs(10), read).await.expect("rigctld answers")?;
        if out.is_empty() {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(out)
    }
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
    // rigctld answers a frequency request from its own cache while its poll
    // thread is still filling it, so the value arrives a moment after the open.
    tokio::time::sleep(SETTLE).await; // the probes above were connections that have just left
    let mut rigctld = Rigctld::connect(addr).await;
    let mut freq = rigctld.ask("+f").await;
    while !freq.contains("Frequency: 7105000") {
        assert!(start.elapsed() < Duration::from_secs(8), "rigctld never reported the frequency, last answer {freq:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
        freq = rigctld.ask("+f").await;
    }

    let on = rigctld.ask("+T 1").await;
    assert!(on.contains("RPRT 0"), "keying through Hamlib answered {on:?}");
    assert!(log.lock().unwrap().keyed, "keyed through Hamlib");
    let off = rigctld.ask("+T 0").await;
    assert!(off.contains("RPRT 0"), "unkeying through Hamlib answered {off:?}");
    assert!(!log.lock().unwrap().keyed, "unkeyed through Hamlib");
    let _ = child.kill().await;
}
