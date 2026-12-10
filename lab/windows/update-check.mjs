// The updater (U1, 9 Dec 2026) in the real window, against a local server and
// a throwaway lab key: never the owner's. A debug build on the simulator: no
// Mercury, no audio, no rig, no RF. Nothing is installed: the "installer" the
// server offers is a few signed bytes, and Install now is only tried during a
// link, where it must be refused.
//   U3 the server offers the running version: Check now says up to date
//   U4 the server is down: Check now says it could not check, with the reason;
//      the app keeps running
//   U1 the server offers a newer version: it is downloaded (slowly: the body
//      ends 35 s after it starts, longer than the check's 30 s timeout) and checked
//      against the lab key, the notice says it is ready to install, and
//      Settings → Updates says so too
//   U2 Install now during a link with SIM1 is refused: "Not during a call or a
//      link"; still running and still linked
//   U5 the daily check turned off: after a restart no request reaches the server
//   U6 no console errors
// The full self-install (the NSIS installer replacing the app) needs a signed
// release installer: the first release with the updater proves it.
//
// 1. Make the lab key and the build's config (once; kept in <lab dir>):
//      node lab/windows/update-check.mjs prepare <lab dir>
// 2. Build with that config, apart from the usual build:
//      npm --prefix apps/desktop run build
//      TAURI_CONFIG="$(cat <lab dir>/tauri-config.json)" CARGO_TARGET_DIR=<lab dir>/target \
//        cargo build -p mercurychat --features tauri/custom-protocol
// 3. Run:
//      node lab/windows/update-check.mjs run <lab dir>/target/debug/mercurychat.exe <empty data dir> <lab dir> [port]
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join, resolve } from "node:path";
import { firstUse, kill, launch, page, sleep, until } from "./cdp.mjs";
import { click, pill, setInput } from "./m2-dom.mjs";

const SERVER_PORT = 9390;
const SLOW_DOWNLOAD_MS = 35_000;
const [mode, ...args] = process.argv.slice(2);
const root = resolve(new URL("../..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1"));
const tauri = (...a) =>
  execFileSync(process.execPath, [join(root, "node_modules/@tauri-apps/cli/tauri.js"), ...a], { cwd: root, encoding: "utf8" });

if (mode === "prepare") {
  const [labDir] = args;
  if (!labDir) usage();
  mkdirSync(labDir, { recursive: true });
  const key = join(labDir, "lab-updater.key");
  if (!existsSync(key)) tauri("signer", "generate", "--ci", "-p", "", "-w", key);
  const payload = join(labDir, "payload.exe");
  writeFileSync(payload, "MercuryChat update lab: not an installer\n");
  rmSync(`${payload}.sig`, { force: true });
  tauri("signer", "sign", "-f", key, "-p", "", payload);
  const config = {
    plugins: {
      updater: {
        pubkey: readFileSync(`${key}.pub`, "utf8").trim(),
        endpoints: [`http://127.0.0.1:${SERVER_PORT}/latest.json`],
        dangerousInsecureTransportProtocol: true,
      },
    },
  };
  writeFileSync(join(labDir, "tauri-config.json"), JSON.stringify(config));
  console.log(`lab key, signed payload and tauri-config.json in ${labDir}`);
  process.exit(0);
}
if (mode !== "run") usage();
const [exe, dataDir, labDir, port = "9378"] = args;
if (!exe || !dataDir || !labDir) usage();

function usage() {
  console.error("usage: node update-check.mjs prepare <lab dir>\n       node update-check.mjs run <mercurychat.exe> <empty data dir> <lab dir> [port]");
  process.exit(2);
}

// ---- the local update server: latest.json as the test sets it, and the signed payload.
let offered = null; // null: the server answers 503
let requests = 0;
const signature = readFileSync(join(labDir, "payload.exe.sig"), "utf8");
const server = createServer((req, res) => {
  requests += 1;
  if (req.url === "/payload.exe") {
    // Slow on purpose: the download must not share the check's 30 s timeout.
    const body = readFileSync(join(labDir, "payload.exe"));
    const half = Math.floor(body.length / 2);
    res.writeHead(200, { "content-type": "application/octet-stream", "content-length": String(body.length) });
    res.write(body.subarray(0, half));
    setTimeout(() => res.end(body.subarray(half)), SLOW_DOWNLOAD_MS);
    return;
  }
  if (req.url !== "/latest.json" || !offered) {
    res.writeHead(503).end("down for the test");
    return;
  }
  res.writeHead(200, { "content-type": "application/json" });
  res.end(
    JSON.stringify({
      version: offered,
      notes: "lab",
      pub_date: "2026-12-10T08:00:00Z",
      platforms: { "windows-x86_64": { url: `http://127.0.0.1:${SERVER_PORT}/payload.exe`, signature } },
    }),
  );
});
await new Promise((r) => server.listen(SERVER_PORT, "127.0.0.1", r));

const CALL = "ZS6UPD";
const watchErrors = `(() => {
  if (window.__uiErrors) return;
  window.__uiErrors = [];
  const keep = (x) => window.__uiErrors.push(String(x?.stack ?? x?.message ?? x).slice(0, 300));
  const err = console.error.bind(console);
  console.error = (...a) => { keep(a.join(' ')); err(...a); };
  addEventListener('error', (e) => keep(e.error ?? e.message));
  addEventListener('unhandledrejection', (e) => keep(e.reason));
})()`;
const appCall = (cmd) => `window.__TAURI_INTERNALS__.invoke('app_call', { cmd: ${JSON.stringify(cmd)} })`;
const status = () => s.eval("window.__TAURI_INTERNALS__.invoke('update_status')");
const idle = `['ready','listening'].includes(${pill})`;
const text = (sel) => `document.querySelector(${JSON.stringify(sel)})?.textContent.replace(/\\s+/g, ' ').trim() ?? null`;

const results = [];
let s;
let app;

async function openUpdates() {
  await s.eval(`document.querySelector('[data-rail="settings"]').click()`);
  await until(s, "!!document.querySelector('#tab-updates')", "the Updates tab");
  await s.eval("document.querySelector('#tab-updates').click()");
  await until(s, "!!document.querySelector('.update-check')", "Check now");
}
async function checkNow(want, what, within = 20000) {
  await s.eval("document.querySelector('.update-check').click()");
  await until(s, `document.querySelector('.update-state')?.textContent.includes(${JSON.stringify(want)})`, what, within);
  return s.eval(text(".update-state"));
}

try {
  if (existsSync(dataDir)) rmSync(dataDir, { recursive: true, force: true });
  // A development build checks by itself only when asked, here 1.5 s after the core is up.
  process.env.MC_UPDATE_AUTO = "1";
  process.env.MC_UPDATE_FIRST_MS = "1500";
  const running = JSON.parse(readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8")).version;
  offered = running;
  app = launch(exe, dataDir, port);
  s = await firstUse(port, "Use simulator", 40000);
  await s.eval(watchErrors);
  await s.eval(setInput('form.simulator input[name="callsign"]', CALL));
  await s.eval(click("Use simulator"));
  await until(s, `${idle} && !!document.querySelector('.station-home')`, "the workspace", 30000);

  // ---- U3: the running version on offer: up to date (the first automatic check, then Check now).
  await until(s, `window.__TAURI_INTERNALS__.invoke('update_status').then((u) => u.state === 'upToDate')`, "the first automatic check", 20000);
  await openUpdates();
  const u3 = await checkNow("up to date", "up to date after Check now");
  results.push(`PASS U3 with ${running} on offer: "${u3}"`);

  // ---- U4: the server down: could not check, with the reason; still running.
  offered = null;
  const u4 = await checkNow("Could not check", "could not check");
  if (!(await s.eval(idle))) throw new Error("U4: the station is not idle after a failed check");
  results.push(`PASS U4 with the server down: "${u4.slice(0, 120)}"; the app keeps running`);

  // ---- U1: a newer version: downloaded, checked against the lab key, offered.
  offered = "9.9.9-beta.1";
  const u1 = await checkNow("ready to install", "ready to install", SLOW_DOWNLOAD_MS + 30000);
  const st = await status();
  if (st.state !== "ready" || st.version !== offered || !st.canInstall) throw new Error(`U1: the status is ${JSON.stringify(st)}`);
  await until(s, "!!document.querySelector('.update-notice')", "the update notice", 5000);
  const notice = await s.eval(text(".update-notice span"));
  if (notice !== `MercuryChat ${offered} is ready to install.`) throw new Error(`U1: the notice reads ${JSON.stringify(notice)}`);
  results.push(`PASS U1 ${offered} downloaded in ${SLOW_DOWNLOAD_MS / 1000} s and its signature checked: "${u1}"; the notice reads "${notice}"`);

  // ---- U2: Install now during a link is refused.
  await s.eval(`${appCall({ type: "call", peer: "SIM1" })}.catch((e) => console.error('call', JSON.stringify(e)))`);
  await until(s, `${pill} === 'connected'`, "connected to SIM1", 30000);
  await s.eval("document.querySelector('.update-notice-install').click()");
  await until(s, "!!document.querySelector('.update-notice .err')", "the refusal", 5000);
  const refusal = await s.eval(text(".update-notice .err"));
  if (!refusal.startsWith("Not during a call or a link")) throw new Error(`U2: Install now said ${JSON.stringify(refusal)}`);
  await sleep(1000);
  if ((await s.eval(pill)) !== "connected") throw new Error("U2: the link did not stay up");
  if ((await status()).state !== "ready") throw new Error("U2: the update is no longer ready");
  results.push(`PASS U2 Install now during a link: "${refusal}"; still linked, the update still ready`);
  await s.eval(`${appCall({ type: "disconnect" })}.catch((e) => console.error('disconnect', JSON.stringify(e)))`);
  await until(s, idle, "the link ended", 30000);

  // ---- U6 (before the restart): no console errors.
  const errors = await s.eval("window.__uiErrors");
  if (errors.length) throw new Error(`U6: console errors: ${errors.join(" | ")}`);
  results.push("PASS U6 no console errors");

  // ---- U5: the daily check off; after a restart nothing asks the server. Off
  // also means the downloaded update is not installed at this quit.
  await openUpdates();
  await s.eval("document.querySelector('input.updates-auto').click()");
  await until(s, "window.__TAURI_INTERNALS__.invoke('update_status').then((u) => !u.enabled)", "the check turned off", 5000);
  kill(app);
  s.close();
  await sleep(1500);
  offered = "9.9.9-beta.2";
  requests = 0;
  app = launch(exe, dataDir, port);
  s = await page(port, (t) => t.includes(CALL), "the window after a restart", 40000);
  await until(s, `${idle} && !!document.querySelector('.station-home')`, "the workspace after a restart", 30000);
  await sleep(6000);
  if (requests !== 0) throw new Error(`U5: ${requests} request(s) reached the server with the check off`);
  const off = await status();
  if (off.enabled || off.state !== "idle") throw new Error(`U5: after the restart the status is ${JSON.stringify(off)}`);
  results.push("PASS U5 with the daily check off, no request reached the server in the 6 s after a restart");
} catch (e) {
  results.push(`FAIL ${e.message}`);
  if (app) results.push("app output (tail): " + app.out.slice(-1500));
} finally {
  try { s?.close(); } catch {}
  if (app) kill(app);
  server.close();
}
for (const line of results) console.log(line);
process.exit(results.some((l) => l.startsWith("FAIL")) ? 1 : 0);
