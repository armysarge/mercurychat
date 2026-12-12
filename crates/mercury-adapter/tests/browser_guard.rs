//! A real browser against the radio and modem ports (audit C1 and H2, the
//! Firefox check before the public beta). A page served from `localhost`
//! sends what any web page can: a plain cross-site POST to `127.0.0.1` with
//! radio or modem commands in its body, and a WebSocket to Mercury's UI port.
//! `localhost` and `127.0.0.1` are different sites, and neither is public, so
//! a browser's own blocks on public pages reaching the local network do not
//! hide the result: this is the hardest case for the guards.
//!
//! Each target sits behind a recorder that keeps the first bytes the browser
//! sent, so a pass says the request arrived and was turned away, not that it
//! never came. Targets:
//! - the built-in CAT server, on a fake IC-7300 (always);
//! - Hamlib's `rigctld` on its dummy radio (`MC_RIGCTLD`), reported, not
//!   asserted: Hamlib does not turn web requests away yet (CHANGELOG);
//! - Mercury with no sound card (`MC_MERCURY`): its control port and its
//!   WebSocket.
//!
//! `MC_BROWSER` names the browser (Firefox, Chrome or Edge); without it the
//! test says so and passes. Nothing here touches a real radio, and every
//! port is a free one picked at run time, never the station's own.
//!
//! ```text
//! MC_BROWSER="C:/Program Files/Mozilla Firefox/firefox.exe" \
//! MC_RIGCTLD=.../modem/rigctld.exe MC_MERCURY=.../modem/mercury.exe \
//!   cargo test -p mercury-adapter --test browser_guard -- --nocapture
//! ```

use mercury_adapter::cat::file::builtin;
use mercury_adapter::cat::server::fake::FakeRadio;
use mercury_adapter::cat::server::{CatServer, Engine};
use std::collections::HashMap;
use std::net::{SocketAddr, TcpListener as StdListener};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

/// What the page sends to a radio port: a frequency change and PTT on.
const RIG_BODY: &str = "F 7000000\nT 1\n";
/// What the page sends to Mercury: a bandwidth change and a callsign.
const MERCURY_BODY: &str = "BW500\rMYCALL N0HACK\r";
/// The fake radio's frequency before the page runs.
const CAT_FREQ: u64 = 7_105_000;

fn free_port() -> u16 {
    StdListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// A recorder in front of `target`: it forwards both ways and keeps the
/// first 4 KiB each client sent.
async fn recorder(target: SocketAddr) -> (u16, Arc<Mutex<Vec<Vec<u8>>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let kept = kept.clone();
            tokio::spawn(async move {
                let Ok(upstream) = TcpStream::connect(target).await else { return };
                let i = {
                    let mut k = kept.lock().unwrap();
                    k.push(Vec::new());
                    k.len() - 1
                };
                let (mut cr, mut cw) = client.into_split();
                let (mut ur, mut uw) = upstream.into_split();
                let up = async {
                    let mut buf = [0u8; 4096];
                    while let Ok(n) = cr.read(&mut buf).await {
                        if n == 0 {
                            break;
                        }
                        {
                            let mut k = kept.lock().unwrap();
                            let room = 4096usize.saturating_sub(k[i].len());
                            k[i].extend_from_slice(&buf[..n.min(room)]);
                        }
                        if uw.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                    let _ = uw.shutdown().await;
                };
                let down = async {
                    let _ = tokio::io::copy(&mut ur, &mut cw).await;
                    let _ = cw.shutdown().await;
                };
                tokio::join!(up, down);
            });
        }
    });
    (port, seen)
}

fn first_line(seen: &Arc<Mutex<Vec<Vec<u8>>>>) -> String {
    let k = seen.lock().unwrap();
    match k.iter().find(|b| !b.is_empty()) {
        Some(b) => {
            let text = String::from_utf8_lossy(b);
            let line = text.lines().next().unwrap_or("").to_string();
            format!("{} bytes, first line {line:?}", b.len())
        }
        None => "nothing arrived".into(),
    }
}

fn arrived(seen: &Arc<Mutex<Vec<Vec<u8>>>>) -> bool {
    seen.lock().unwrap().iter().any(|b| b.starts_with(b"POST ") || b.starts_with(b"GET "))
}

/// The page, with the ports filled in.
fn page(rig: Option<u16>, cat: u16, mercury: Option<u16>, ws: Option<u16>) -> String {
    let js_port = |p: Option<u16>| p.map_or("null".to_string(), |p| p.to_string());
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>browser guard</title><script>
const RIG = {rig}, CAT = {cat}, MERCURY = {mercury}, WS = {ws};
async function post(port, body) {{
  if (port === null) return "skipped";
  const stop = new AbortController();
  const t = setTimeout(() => stop.abort(), 4000);
  try {{
    await fetch(`http://127.0.0.1:${{port}}/`, {{ method: "POST", mode: "no-cors", headers: {{ "Content-Type": "text/plain" }}, body, signal: stop.signal }});
    return "answered";
  }} catch (e) {{
    return "error:" + e.name;
  }} finally {{ clearTimeout(t); }}
}}
function socket(port) {{
  if (port === null) return Promise.resolve("skipped");
  return new Promise((done) => {{
    try {{
      const w = new WebSocket(`ws://127.0.0.1:${{port}}/websocket`);
      w.onopen = () => {{ done("open"); w.close(); }};
      w.onerror = () => done("error");
      setTimeout(() => done("timeout"), 4000);
    }} catch (e) {{ done("throw:" + e.name); }}
  }});
}}
(async () => {{
  const r = {{}};
  r.rig = await post(RIG, {rig_body:?});
  r.cat = await post(CAT, {rig_body:?});
  r.mercury = await post(MERCURY, {mercury_body:?});
  r.ws = await socket(WS);
  r.agent = navigator.userAgent;
  await fetch("/done?" + new URLSearchParams(r));
}})();
</script>"#,
        rig = js_port(rig),
        mercury = js_port(mercury),
        ws = js_port(ws),
        rig_body = RIG_BODY,
        mercury_body = MERCURY_BODY,
    )
}

/// Serves the page on `localhost`, and hands over the page's report.
async fn serve(html: String) -> (u16, oneshot::Receiver<HashMap<String, String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = oneshot::channel();
    let tx = Arc::new(Mutex::new(Some(tx)));
    tokio::spawn(async move {
        while let Ok((s, _)) = listener.accept().await {
            let html = html.clone();
            let tx = tx.clone();
            tokio::spawn(async move {
                let (r, mut w) = s.into_split();
                let mut lines = BufReader::new(r).lines();
                let Ok(Some(request)) = lines.next_line().await else { return };
                while let Ok(Some(h)) = lines.next_line().await {
                    if h.is_empty() {
                        break;
                    }
                }
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                let reply = if let Some(query) = path.strip_prefix("/done?") {
                    let report = query
                        .split('&')
                        .filter_map(|kv| kv.split_once('='))
                        .map(|(k, v)| (k.to_string(), decode(v)))
                        .collect::<HashMap<_, _>>();
                    if let Some(tx) = tx.lock().unwrap().take() {
                        let _ = tx.send(report);
                    }
                    "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n".to_string()
                } else if path == "/" {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                        html.len()
                    )
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                };
                let _ = w.write_all(reply.as_bytes()).await;
                let _ = w.shutdown().await;
            });
        }
    });
    (port, rx)
}

/// `application/x-www-form-urlencoded` text, as URLSearchParams writes it.
fn decode(v: &str) -> String {
    let b = v.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Ok(x) = u8::from_str_radix(&v[i + 1..i + 3], 16) {
                    out.push(x);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// One rigctld command and its answer, on a fresh connection.
async fn ask_rigctld(port: u16, cmd: &str) -> String {
    let s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let (r, mut w) = s.into_split();
    w.write_all(format!("{cmd}\n").as_bytes()).await.unwrap();
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(5), BufReader::new(r).read_line(&mut line))
        .await
        .expect("rigctld answers")
        .unwrap();
    line.trim().to_string()
}

async fn wait_listening(port: u16, what: &str, child: &mut tokio::process::Child) {
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).await.is_err() {
        assert!(child.try_wait().unwrap().is_none(), "{what} exited before it listened");
        assert!(start.elapsed() < Duration::from_secs(20), "{what} did not listen within 20 s");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn browser_command(browser: &PathBuf, profile: &std::path::Path, url: &str) -> tokio::process::Command {
    let name = browser.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut cmd = tokio::process::Command::new(browser);
    if name.contains("firefox") {
        cmd.arg("-headless").arg("-no-remote").arg("-profile").arg(profile).arg(url);
    } else {
        cmd.arg("--headless=new")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(url);
    }
    cmd.kill_on_drop(true);
    cmd
}

#[tokio::test(flavor = "multi_thread")]
async fn a_web_page_cannot_drive_the_radio_or_the_modem() {
    let Some(browser) = env_path("MC_BROWSER") else {
        eprintln!("SKIP: set MC_BROWSER to a Firefox, Chrome or Edge to run this test");
        return;
    };
    let work = tempfile::tempdir().unwrap();

    // The built-in CAT server, on a fake IC-7300.
    let radio = builtin().into_iter().find(|r| r.name == "Icom IC-7300").unwrap();
    let (fake, log) = FakeRadio::new(radio.clone(), "FEFEE09403", "FD", true);
    log.lock().unwrap().freq = CAT_FREQ;
    let cat = CatServer::start("127.0.0.1:0".parse().unwrap(), Engine::new(radio, Box::new(fake))).await.unwrap();
    let (cat_port, cat_seen) = recorder(cat.addr).await;

    // Hamlib's rigctld on its dummy radio.
    let mut rig = None;
    if let Some(exe) = env_path("MC_RIGCTLD") {
        let port = free_port();
        let mut child = tokio::process::Command::new(&exe)
            .args(["-m", "1", "-T", "127.0.0.1", "-t", &port.to_string()])
            .current_dir(exe.parent().unwrap())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        wait_listening(port, "rigctld", &mut child).await;
        tokio::time::sleep(Duration::from_millis(600)).await; // rigctld's accept race (cat_hamlib.rs)
        let before = (ask_rigctld(port, "f").await, ask_rigctld(port, "t").await);
        let (rp, seen) = recorder(([127, 0, 0, 1], port).into()).await;
        rig = Some((child, port, rp, seen, before));
    }

    // Mercury with no sound card: its control port and its WebSocket.
    let mut mercury = None;
    if let Some(exe) = env_path("MC_MERCURY") {
        let dir = work.path().join("mercury");
        std::fs::create_dir_all(&dir).unwrap();
        let (control, bcast, ui) = (free_port(), free_port(), free_port());
        let log_path = dir.join("mercury.log");
        let mut child = tokio::process::Command::new(&exe)
            .arg("-C")
            .arg(dir.join("mercury.ini"))
            .args(["-x", "null", "-P", "none", "-p", &control.to_string(), "-b", &bcast.to_string()])
            .args(["-G", "-U", &ui.to_string()])
            .arg("-L")
            .arg(&log_path)
            .current_dir(&dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        wait_listening(control, "Mercury", &mut child).await;
        wait_listening(ui, "Mercury's WebSocket", &mut child).await;
        let (cp, cseen) = recorder(([127, 0, 0, 1], control).into()).await;
        let (wp, wseen) = recorder(([127, 0, 0, 1], ui).into()).await;
        mercury = Some((child, control, log_path, cp, cseen, wp, wseen));
    }

    let html = page(rig.as_ref().map(|r| r.2), cat_port, mercury.as_ref().map(|m| m.3), mercury.as_ref().map(|m| m.5));
    let (page_port, report) = serve(html).await;
    let url = format!("http://localhost:{page_port}/");
    let profile = work.path().join("profile");
    std::fs::create_dir_all(&profile).unwrap();
    let mut b = browser_command(&browser, &profile, &url).spawn().expect("the browser starts");
    let report = tokio::time::timeout(Duration::from_secs(90), report)
        .await
        .expect("the page reported within 90 s")
        .expect("the page's report");
    let _ = b.kill().await;
    tokio::time::sleep(Duration::from_millis(500)).await; // let the guards' closes and any late lines land

    println!("browser: {}", report.get("agent").map_or("?", |s| s.as_str()));
    let mut failures = Vec::new();

    // The built-in CAT server.
    let (freq, keyed, sets) = {
        let l = log.lock().unwrap();
        let sets = l.sent.iter().filter(|c| c.len() > 6 && c[4] == 0x05).count(); // CI-V 05: set frequency
        (l.freq, l.keyed, sets)
    };
    println!(
        "CAT server: page saw {:?}; recorder: {}; radio {} Hz, keyed {keyed}, frequency sets {sets}",
        report.get("cat"),
        first_line(&cat_seen),
        freq
    );
    if !arrived(&cat_seen) {
        failures.push("CAT server: the browser's request never arrived, so nothing was tested".to_string());
    }
    if freq != CAT_FREQ || keyed || sets > 0 {
        failures.push(format!("CAT server: the page changed the radio (freq {freq}, keyed {keyed}, sets {sets})"));
    }
    // Control: the same command from a program (not a page) does change it,
    // so the check above would have seen a change.
    let direct = ask_rigctld(cat.addr.port(), "F 7000000").await;
    let control = log.lock().unwrap().freq;
    println!("CAT server control: a program's \"F 7000000\" answered {direct:?}, radio now {control} Hz");
    if control != 7_000_000 {
        failures.push(format!("CAT server control: a program's frequency change did not reach the radio ({control})"));
    }

    // Hamlib's rigctld: reported only.
    if let Some((mut child, port, _, seen, before)) = rig {
        let after = (ask_rigctld(port, "f").await, ask_rigctld(port, "t").await);
        let changed = after != before;
        println!(
            "rigctld (dummy radio): page saw {:?}; recorder: {}; frequency {} -> {}, PTT {} -> {}{}",
            report.get("rig"),
            first_line(&seen),
            before.0,
            after.0,
            before.1,
            after.1,
            if changed { "  ** CHANGED BY THE PAGE (Hamlib has no guard yet) **" } else { "" }
        );
        let direct = ask_rigctld(port, "F 7000000").await;
        let control = ask_rigctld(port, "f").await;
        println!("rigctld control: a program's \"F 7000000\" answered {direct:?}, frequency now {control}");
        if control != "7000000" {
            failures.push(format!("rigctld control: a program's frequency change did not take ({control})"));
        }
        let _ = child.kill().await;
    }

    // Mercury.
    if let Some((mut child, control, log_path, _, cseen, _, wseen)) = mercury {
        let still_answers = TcpStream::connect(("127.0.0.1", control)).await.is_ok();
        let text = std::fs::read_to_string(&log_path).unwrap_or_default();
        let ran: Vec<&str> =
            text.lines().filter(|l| l.contains("Command received: BW500") || l.contains("N0HACK")).collect();
        println!(
            "Mercury control: page saw {:?}; recorder: {}; commands from the page in its log: {}; still answers: {still_answers}",
            report.get("mercury"),
            first_line(&cseen),
            ran.len()
        );
        println!("Mercury WebSocket: page saw {:?}; recorder: {}", report.get("ws"), first_line(&wseen));
        if !arrived(&cseen) {
            failures.push("Mercury control: the browser's request never arrived".to_string());
        }
        if !ran.is_empty() {
            failures.push(format!("Mercury control: the page's commands ran: {ran:?}"));
        }
        if !still_answers {
            failures.push("Mercury control: it stopped answering after the page".to_string());
        }
        if report.get("ws").map(String::as_str) == Some("open") {
            failures.push("Mercury WebSocket: a cross-site page opened it".to_string());
        }
        if !arrived(&wseen) {
            failures.push("Mercury WebSocket: the browser's upgrade never arrived".to_string());
        }
        // Control: the same command from a program is run and logged, so the
        // log check above would have seen the page's.
        {
            let mut s = TcpStream::connect(("127.0.0.1", control)).await.unwrap();
            s.write_all(b"BW500\r").await.unwrap();
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
        let logged = std::fs::read_to_string(&log_path).unwrap_or_default().contains("Command received: BW500");
        println!("Mercury control: a program's \"BW500\" is in its log: {logged}");
        if !logged {
            failures.push(
                "Mercury control: a program's command was not logged, so the log check proves nothing".to_string(),
            );
        }
        let _ = child.kill().await;
    }
    drop(cat);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
