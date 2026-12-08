// The station ID notice (station-id design, 8 Dec 2026), in the real window on
// the simulator. A debug build: no Mercury, no audio, no rig, no RF. The page's
// clock is moved 9.5 minutes ahead rather than waiting 9 minutes in a link.
//   I1 a link with SIM1 shows no notice in its first minutes
//   I2 9 minutes in, the notice reads "Your callsign has not gone out for m:ss.
//      Mercury does not send it during a link.", as a status, with End and
//      identify; a screen reader hears a time too
//   I3 with SIM1's conversation open it sits right under the chat header
//   I4 those views fit at 768, 1024, 1366 and 1440 px wide (responsive.mjs)
//   I5 End and identify ends the link, the notice goes, and the station ID
//      follows at once (the station that hung up)
//   I6 no console errors
// Build first:
//   npm --prefix apps/desktop run build && cargo build -p mercurychat --features tauri/custom-protocol
// Usage: node lab/windows/id-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]
import { existsSync, mkdirSync, rmSync } from "node:fs";
import { firstUse, kill, launch, until } from "./cdp.mjs";
import { click, pill, setInput } from "./m2-dom.mjs";
import { SIZES, shoot } from "./responsive.mjs";

const [exe, dataDir, outDir, port = "9369"] = process.argv.slice(2);
if (!exe || !dataDir || !outDir) {
  console.error("usage: node id-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]");
  process.exit(2);
}
const CALL = "ZS6IDC";
const WIDTHS = [...SIZES, ["wide", 1440, 900]];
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
const appCall = (cmd) => `window.__TAURI_INTERNALS__.invoke('app_call', { cmd: ${JSON.stringify(cmd)} })`;
/** The notice as shown: the line without its screen-reader copy, that copy, the time, the button. */
const notice = `(() => {
  const n = document.querySelector('.id-notice');
  if (!n) return null;
  const line = n.querySelector('.line');
  const shown = line.cloneNode(true);
  shown.querySelectorAll('.sr-only').forEach((e) => e.remove());
  return {
    text: shown.textContent.replace(/\\s+/g, ' ').trim(),
    heard: line.querySelector('.sr-only')?.textContent.trim() ?? '',
    time: line.querySelector('.mono')?.textContent.trim() ?? '',
    role: line.getAttribute('role'),
    button: n.querySelector('button')?.textContent.trim() ?? '',
  };
})()`;

const results = [];
const fit = [];
let s;
let app;

try {
  if (existsSync(dataDir)) rmSync(dataDir, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });
  app = launch(exe, dataDir, port);
  s = await firstUse(port, "Use simulator", 40000);
  await s.eval(watchErrors);
  await s.eval(setInput('form.simulator input[name="callsign"]', CALL));
  await s.eval(click("Use simulator"));
  await until(s, `['ready','listening'].includes(${pill}) && !!document.querySelector('.station-home')`, "the workspace", 30000);

  // ---- I1: a link with SIM1, no notice in its first minutes.
  await s.eval(`${appCall({ type: "call", peer: "SIM1" })}.catch((e) => console.error('call', JSON.stringify(e)))`);
  await until(s, `${pill} === 'connected'`, "connected to SIM1", 30000);
  if (await s.eval(has(".id-notice"))) throw new Error("I1: the notice shows at the start of the link");
  const since = await s.eval(`${appCall({ type: "snapshot" })}.then((r) => r.stationId.linkSinceUtc)`);
  if (!since) throw new Error("I1: the snapshot has no link start");
  results.push(`PASS I1 linked with SIM1 at ${since}; no notice yet`);

  // ---- I2: 9.5 minutes later by the page's clock.
  await s.eval("(() => { const real = Date.now.bind(Date); Date.now = () => real() + 570000; })()");
  await until(s, has(".id-notice"), "the notice", 5000);
  const n = await s.eval(notice);
  const m = /^Your callsign has not gone out for (9:[0-5]\d)\. Mercury does not send it during a link\.$/.exec(n.text);
  if (!m || n.time !== m[1]) throw new Error(`I2: the notice reads ${JSON.stringify(n)}`);
  if (n.role !== "status" || !/^9:[0-5]\d$/.test(n.heard) || n.button !== "End and identify") {
    throw new Error(`I2: the notice is ${JSON.stringify(n)}`);
  }
  results.push(`PASS I2 the notice reads "${n.text}" as a status (a screen reader hears ${n.heard}), with "${n.button}"`);
  fit.push(...(await shoot(s, outDir, "id-notice-home", WIDTHS)));

  // ---- I3: with SIM1's conversation open, right under the chat header.
  const pick = "document.querySelector('.heard .row[data-callsign=\"SIM1\"] button.pick')";
  await until(s, `!!${pick}`, "SIM1 in the Heard list", 20000);
  await s.eval(`${pick}.click()`);
  await until(s, "!!document.querySelector('.peer-header h1')", "SIM1's conversation");
  if (!(await s.eval(has(".peer-header + .id-notice")))) throw new Error("I3: the notice is not right under the chat header");
  results.push("PASS I3 with SIM1's conversation open the notice sits right under the chat header");
  fit.push(...(await shoot(s, outDir, "id-notice-chat", WIDTHS)));

  // ---- I5: End and identify.
  await s.eval("document.querySelector('.id-notice button').click()");
  await until(s, `!${has(".id-notice")} && ${pill} !== 'connected'`, "the link ending and the notice gone", 20000);
  const idLine = `${appCall({ type: "activity" })}.then((r) => (r.entries ?? []).map((e) => e.text).find((t) => /^station ID (submitted|transmitted)/.test(t)) ?? null)`;
  await until(s, `${idLine}`, "the station ID in the activity log", 20000);
  const line = await s.eval(idLine);
  results.push(`PASS I5 End and identify ended the link, the notice went, and the log says "${line}"`);

  // ---- I6: no console errors.
  const errors = await s.eval("window.__uiErrors");
  if (errors.length) throw new Error(`I6: console errors: ${errors.join(" | ")}`);
  results.push("PASS I6 no console errors");
} catch (e) {
  results.push(`FAIL ${e.message}`);
  try {
    const lines = await s.eval(`${appCall({ type: "activity" })}.then((r) => (r.entries ?? []).slice(-25).map((e) => e.atUtc.slice(11, 23) + ' ' + e.kind + ': ' + e.text))`);
    results.push(["activity (last 25):", ...lines].join("\n  "));
    const snap = await s.eval(`${appCall({ type: "snapshot" })}.then((r) => JSON.stringify({ modem: r.modem, session: r.session?.peer, stationId: r.stationId }))`);
    results.push(`snapshot: ${snap}`);
  } catch (x) {
    results.push(`(no activity: ${x.message})`);
  }
  if (app) results.push("app output (tail): " + app.out.slice(-1500));
} finally {
  try { s?.close(); } catch {}
  if (app) kill(app);
}
for (const line of [...results, ...fit]) console.log(line);
const failed = [...results, ...fit].some((l) => l.startsWith("FAIL"));
if (fit.length && !fit.some((l) => l.startsWith("FAIL"))) console.log(`PASS I4 ${fit.length} views fit at 768, 1024, 1366 and 1440 px wide`);
process.exit(failed ? 1 : 0);
