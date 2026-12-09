// This computer (A1, start with the computer and the tray, 9 Dec 2026), in the
// real window on the simulator. A debug build: no Mercury, no audio, no rig, no RF.
//   D1 Settings → This computer: sign-in start off, background off and
//      disabled, close = Quit
//   D5 turning sign-in start on writes the lab's own Run value ("MercuryChat
//      lab", never the installed app's) with --autostart; off removes it
//   D3 close = tray: the close button hides the window, the app keeps running,
//      and the one "still running" notice is recorded
//   D4 a message received while hidden still reaches the window's script
//      (what notifications run on) within 5 s of when it would when shown
//   D2 close = Quit: the close button ends the app
//   D6 an autostart launch with "Start in the background": no window, no
//      splash, and the UI reports ready; without it the window shows
//   D7 the same launch with no station yet (first use): the window shows
//   D8 the same launch with start-up stalled past its timeout: the splash
//      comes on screen with the timeout message
//   D9 no console errors
// Single instance is off under MC_DATA_DIR (the lab runs several stations),
// so a second launch is checked by hand on an installed build.
// The check writes HKCU\...\Run "MercuryChat lab" (owner approved, 9 Dec 2026)
// and always removes it at the end. It refuses to touch a value already there.
// Build first:
//   npm --prefix apps/desktop run build && cargo build -p mercurychat --features tauri/custom-protocol
// Usage: node lab/windows/desktop-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { firstUse, kill, page, pages, connect, sleep, until } from "./cdp.mjs";
import { click, compose, pill, setInput } from "./m2-dom.mjs";

const [exe, dataDir, outDir, port = "9374"] = process.argv.slice(2);
if (!exe || !dataDir || !outDir) {
  console.error("usage: node desktop-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]");
  process.exit(2);
}
const here = dirname(fileURLToPath(import.meta.url));
const CALL = "ZS6DSK";
const RUN_KEY = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME = "MercuryChat lab";
const has = (sel) => `!!document.querySelector(${JSON.stringify(sel)})`;
const watchErrors = `(() => {
  if (window.__uiErrors) return;
  window.__uiErrors = [];
  const keep = (x) => window.__uiErrors.push(String(x?.stack ?? x?.message ?? x).slice(0, 300));
  const err = console.error.bind(console);
  console.error = (...a) => { keep(a.join(' ')); err(...a); };
  addEventListener('error', (e) => keep(e.error ?? e.message));
  addEventListener('unhandledrejection', (e) => keep(e.reason));
})()`;
const workspace = `['ready','listening'].includes(${pill}) && !!document.querySelector('.station-home')`;
const appCall = (cmd) => `window.__TAURI_INTERNALS__.invoke('app_call', { cmd: ${JSON.stringify(cmd)} })`;

/** Launch like cdp.mjs's `launch`, with arguments and extra environment. */
function start(dir, args = [], extra = {}) {
  const env = {
    ...process.env,
    MC_DATA_DIR: dir,
    WEBVIEW2_USER_DATA_FOLDER: join(tmpdir(), `mc-lab-webview2-${port}`),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
    ...extra,
  };
  const child = spawn(exe, args, { env, stdio: ["ignore", "pipe", "pipe"] });
  child.out = "";
  child.stdout.on("data", (d) => (child.out += d));
  child.stderr.on("data", (d) => (child.out += d));
  child.exited = new Promise((r) => child.once("exit", () => r(true)));
  return child;
}
/** The app's visible top-level windows (winrect.ps1): [{w, h, title}]. */
function windows(pid) {
  const out = execFileSync("powershell", ["-NoProfile", "-File", join(here, "winrect.ps1"), String(pid)], { encoding: "utf8" });
  return out.trim().split(/\r?\n/).filter(Boolean).map((l) => {
    const [x, y, w, h, ...t] = l.trim().split(/\s+/);
    return { w: Number(w), h: Number(h), title: t.join(" ") };
  });
}
const mainShown = (pid) => windows(pid).some((w) => w.w > 500 && w.h > 400);
const splashShown = (pid) => windows(pid).some((w) => w.w > 200 && w.w <= 500 && w.h <= 300);
/** Show a hidden window again, as the tray's Show does (the lab cannot click the tray). */
function showAgain(pid) {
  const ps = `Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class W {
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rr, B; }
  public static void Show(uint pid) { EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); R r; GetWindowRect(h, out r);
    if (p == pid && r.Rr - r.L > 500 && r.B - r.T > 400) ShowWindow(h, 5); return true; }, IntPtr.Zero); }
}
"@
[W]::Show(${pid})`;
  execFileSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore" });
}
function runValue() {
  try {
    return execFileSync("reg", ["query", RUN_KEY, "/v", RUN_NAME], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
  } catch {
    return null;
  }
}
function removeRunValue() {
  try {
    execFileSync("reg", ["delete", RUN_KEY, "/v", RUN_NAME, "/f"], { stdio: "ignore" });
  } catch {}
}
const prefsFile = (dir) => join(dir, "desktop.json");
const readPrefs = (dir) => (existsSync(prefsFile(dir)) ? JSON.parse(readFileSync(prefsFile(dir), "utf8")) : {});
const writePrefs = (dir, p) => writeFileSync(prefsFile(dir), JSON.stringify(p));
/** Wait until `test()` holds, or fail with `what`. */
async function waitFor(test, what, ms = 10000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await test()) return;
    await sleep(200);
  }
  throw new Error(`timed out waiting for ${what}`);
}
/** A launch that must stay off screen and running: ready printed, then for
 *  `hold` ms no window, and the app still there (an exited app has no window either). */
async function staysHidden(child, hold = 3000) {
  await waitFor(() => child.out.includes("MC_UI_READY_MS="), "the UI to report ready", 40000);
  const end = Date.now() + hold;
  while (Date.now() < end) {
    if (child.exitCode !== null || mainShown(child.pid) || splashShown(child.pid)) return false;
    await sleep(300);
  }
  return child.exitCode === null;
}
async function stop(child) {
  kill(child);
  await Promise.race([child.exited, sleep(5000)]);
}

const results = [];
let s;
let app;
let runBefore = runValue();

try {
  if (runBefore) throw new Error(`a "${RUN_NAME}" Run value is already there; this check will not touch it:\n${runBefore}`);
  if (existsSync(dataDir)) rmSync(dataDir, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });
  app = start(dataDir);
  s = await firstUse(port, "Use simulator", 40000);
  await s.eval(watchErrors);
  await s.eval(setInput('form.simulator input[name="callsign"]', CALL));
  await s.eval(click("Use simulator"));
  await until(s, workspace, "the workspace", 30000);
  await s.eval("localStorage.setItem('mc.tourOffered','1')");

  // ---- D1: the tab and its defaults.
  await s.eval(`document.querySelector('[data-rail="settings"]').click()`);
  await until(s, has("#tab-computer"), "the This computer tab");
  await s.eval("document.querySelector('#tab-computer').click()");
  await until(s, has(".computer-sign-in"), "the This computer settings");
  const d1 = await s.eval(`(() => { const q = (c) => document.querySelector(c);
    return { tab: q('#tab-computer').textContent.trim(), signIn: q('.computer-sign-in').checked, bg: q('.computer-background').checked,
      bgDisabled: q('.computer-background').disabled, quit: q('.computer-close-quit').checked, tray: q('.computer-close-tray').checked }; })()`);
  if (d1.tab !== "This computer" || d1.signIn || d1.bg || !d1.bgDisabled || !d1.quit || d1.tray) throw new Error(`D1: ${JSON.stringify(d1)}`);
  results.push("PASS D1 This computer: sign-in start off, background off and disabled, close = Quit");

  // ---- D5: the Run value follows the switch.
  await s.eval("document.querySelector('.computer-sign-in').click()");
  await until(s, "document.querySelector('.computer-sign-in').checked && !document.querySelector('.computer-background').disabled", "sign-in start on");
  const on = runValue();
  if (!on || !/mercurychat\.exe/i.test(on) || !on.includes("--autostart"))
    throw new Error(`D5: the Run value after turning it on: ${on}`);
  await s.eval("document.querySelector('.computer-sign-in').click()");
  await until(s, "!document.querySelector('.computer-sign-in').checked && document.querySelector('.computer-background').disabled", "sign-in start off");
  if (runValue()) throw new Error("D5: the Run value is still there after turning it off");
  results.push(`PASS D5 sign-in start writes "${RUN_NAME}" (${on.trim().split(/\r?\n/).pop().trim().replace(/\s+/g, " ")}) and removes it`);

  // ---- D3/D4: close to the tray, and a message received while hidden.
  await s.eval("document.querySelector('.computer-close-tray').click()");
  await until(s, "document.querySelector('.computer-close-tray').checked", "close = tray");
  // The radio shows checked at the click; the file is written once the save returns.
  await waitFor(() => readPrefs(dataDir).closeToTray === true, "desktop.json with closeToTray", 5000);
  await s.eval("document.querySelector('.rail [data-rail=operate]').click()");
  const pick = "document.querySelector('.heard .row[data-callsign=\"SIM1\"] button.pick')";
  await until(s, `!!${pick}`, "SIM1 in the Heard list", 30000);
  await s.eval(`${pick}.click()`);
  await until(s, "document.querySelector('.peer-header h1')?.textContent.trim() === 'SIM1'", "SIM1's conversation", 10000);
  await s.eval(`${appCall({ type: "call", peer: "SIM1" })}.catch((e) => console.error('call', JSON.stringify(e)))`);
  await until(s, `${pill} === 'connected'`, "connected to SIM1", 30000);
  const inCount = "document.querySelectorAll('.transcript [data-direction=in]').length";
  // Shown: how long SIM1's echo takes to appear.
  let before = await s.eval(inCount);
  let t0 = Date.now();
  await s.eval(compose("Shown, from the desktop check. 73"));
  await until(s, `${inCount} > ${before}`, "SIM1's echo while shown", 30000);
  const shownMs = Date.now() - t0;
  // Hidden: send, close to the tray at once, and time the echo reaching the page.
  before = await s.eval(inCount);
  await s.eval(`window.__echoAt = null; new MutationObserver((m, o) => { if (${inCount} > ${before}) { window.__echoAt = Date.now(); o.disconnect(); } })
    .observe(document.querySelector('.transcript'), { childList: true, subtree: true })`);
  t0 = Date.now();
  await s.eval(compose("Hidden, from the desktop check. 73"));
  await s.eval("document.querySelector('.winctl button.close').click()");
  await sleep(1500);
  const alive = app.exitCode === null;
  const hiddenNow = !mainShown(app.pid);
  const vis = await s.eval("document.visibilityState");
  if (!alive || !hiddenNow) throw new Error(`D3: after close: alive=${alive} hidden=${hiddenNow}`);
  await waitFor(async () => !!(await s.eval("window.__echoAt")), "SIM1's echo while hidden", 40000);
  const hiddenMs = (await s.eval("window.__echoAt")) - t0;
  const told = readPrefs(dataDir).toldHidden;
  results.push(`${told === true ? "PASS" : "FAIL"} D3 close = tray: the window hid (page ${vis}), the app kept running, toldHidden=${told}`);
  results.push(`${hiddenMs <= shownMs + 5000 ? "PASS" : "FAIL"} D4 an echo reached the hidden page in ${hiddenMs} ms (shown: ${shownMs} ms)`);

  // ---- D2: back on screen, close = Quit ends the app.
  showAgain(app.pid);
  await waitFor(() => mainShown(app.pid), "the window shown again", 5000);
  await s.eval(`${appCall({ type: "disconnect" })}.catch(() => {})`);
  await s.eval(`document.querySelector('[data-rail="settings"]').click()`);
  await until(s, has("#tab-computer"), "the This computer tab again");
  await s.eval("document.querySelector('#tab-computer').click()");
  await until(s, has(".computer-close-quit"), "the close choice");
  await s.eval("document.querySelector('.computer-close-quit').click()");
  await until(s, "document.querySelector('.computer-close-quit').checked", "close = Quit");
  await waitFor(() => readPrefs(dataDir).closeToTray === false, "desktop.json with closeToTray off", 5000);
  const errors = await s.eval("window.__uiErrors");
  await s.eval("document.querySelector('.winctl button.close').click()").catch(() => {});
  s.close();
  s = null;
  const quit = await Promise.race([app.exited, sleep(20000).then(() => false)]);
  if (!quit) throw new Error("D2: the app did not exit after its close button with close = Quit");
  results.push("PASS D2 close = Quit: the close button ended the app");
  results.push(`${errors.length === 0 ? "PASS" : "FAIL"} D9 console errors: ${errors.length ? JSON.stringify(errors) : "none"}`);

  // ---- D6: an autostart launch, in the background and not.
  writePrefs(dataDir, { ...readPrefs(dataDir), background: true });
  app = start(dataDir, ["--autostart"]);
  const bgHidden = await staysHidden(app);
  await stop(app);
  writePrefs(dataDir, { ...readPrefs(dataDir), background: false });
  app = start(dataDir, ["--autostart"]);
  await waitFor(() => app.out.includes("MC_UI_READY_MS="), "ready (background off)", 40000);
  await waitFor(() => mainShown(app.pid), "the window (background off)", 5000).catch(() => {});
  const fgShown = mainShown(app.pid);
  await stop(app);
  results.push(`${bgHidden && fgShown ? "PASS" : "FAIL"} D6 --autostart: background on stays hidden (${bgHidden}); background off shows the window (${fgShown})`);

  // ---- D7: first use, under a background autostart: the window shows.
  const fresh = `${dataDir}-first`;
  rmSync(fresh, { recursive: true, force: true });
  mkdirSync(fresh, { recursive: true });
  writePrefs(fresh, { background: true });
  app = start(fresh, ["--autostart"]);
  await waitFor(() => app.out.includes("MC_UI_READY_MS="), "ready (first use)", 40000);
  await waitFor(() => mainShown(app.pid), "the window at first use", 5000).catch(() => {});
  const firstShown = mainShown(app.pid);
  await stop(app);
  results.push(`${firstShown ? "PASS" : "FAIL"} D7 first use under a background autostart: the window shows`);

  // ---- D8: start-up stalled past its timeout, in the background: the splash shows it.
  writePrefs(dataDir, { ...readPrefs(dataDir), background: true });
  app = start(dataDir, ["--autostart"], { MC_BOOT_STALL_MS: "6000", MC_STARTUP_TIMEOUT_MS: "1500" });
  await waitFor(() => splashShown(app.pid), "the splash after the timeout", 5000).catch(() => {});
  const splashUp = splashShown(app.pid);
  let splashText = "";
  for (const t of await pages(port)) {
    if (!t.url.includes("splash")) continue;
    const ss = await connect(t.webSocketDebuggerUrl);
    splashText = await ss.eval("document.body.innerText");
    ss.close();
  }
  await stop(app);
  results.push(`${splashUp && /taking|long/i.test(splashText) ? "PASS" : "FAIL"} D8 a stalled background start shows the splash (${splashUp}): "${splashText.replace(/\s+/g, " ").trim().slice(0, 80)}"`);
} catch (e) {
  results.push(`FAIL ${e.message}`);
  if (app) kill(app);
} finally {
  s?.close();
  if (!runBefore) removeRunValue();
}
for (const r of results) console.log(r);
if (runValue() && !runBefore) console.log(`FAIL the "${RUN_NAME}" Run value is still there`);
process.exit(results.some((r) => r.startsWith("FAIL")) ? 1 : 0);
