// The chat extras (9 Dec 2026), in the real window on the simulator. A debug
// build: no Mercury, no audio, no rig, no RF. SIM1 speaks extras/1: it says
// "is typing" before each echo, reacts 👍 to each chat, and with
// MC_SIM_PEER_AWAY it is away.
//   X1 Ping SIM1 from its Heard row: the row shows "they hear you at +6 dB …"
//      and SIM1's away text; the app is idle again; no logbook record
//   X2 typing in our composer shows nothing here; SIM1's "is typing" shows
//      "SIM1 is typing…" before its echo, and goes when the echo arrives
//   X3 SIM1's 👍 shows under our message; our 😄 on its echo shows, and
//      choosing it again takes it back
//   X4 at the link start "SIM1 is away: Out walking the dog" shows on top
//   X5 I'm away (the station panel) shows the header badge; off clears it
//   X6 with no link the React button is off, saying why
//   X7 no console errors
// Build first:
//   npm --prefix apps/desktop run build && cargo build -p mercurychat --features tauri/custom-protocol
// Usage: node lab/windows/extras-check.mjs <mercurychat.exe> <empty data dir> [port] [png out dir]
import { existsSync, mkdirSync, rmSync } from "node:fs";
import { firstUse, kill, launch, until } from "./cdp.mjs";
import { click, pill, setInput } from "./m2-dom.mjs";
import { SIZES, shoot } from "./responsive.mjs";

const [exe, dataDir, port = "9375", outDir] = process.argv.slice(2);
if (!exe || !dataDir) {
  console.error("usage: node extras-check.mjs <mercurychat.exe> <empty data dir> [port]");
  process.exit(2);
}
const CALL = "ZS6XTR";
const AWAY = "Out walking the dog";
process.env.MC_SIM_PEER_AWAY = AWAY;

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
const text = (sel) => `document.querySelector(${JSON.stringify(sel)})?.textContent.replace(/\\s+/g, ' ').trim() ?? null`;
const idle = `['ready','listening'].includes(${pill})`;
const row = `document.querySelector('.heard .row[data-callsign="SIM1"]')`;
const qsos = `${appCall({ type: "qsos", limit: 50 })}.then((r) => r.qsos.length)`;
/** The message row: ours ('out') or SIM1's ('in'), by its text. */
const msg = (dir, body) =>
  `[...document.querySelectorAll('.transcript .msg.${dir}')].find((e) => e.querySelector('.body')?.textContent === ${JSON.stringify(body)})`;
/** Choose `emoji` from the React button of a message row. */
const reactWith = (rowExpr, emoji) => `(async () => {
  const r = ${rowExpr};
  if (!r) throw new Error('no message row');
  const b = r.querySelector('.react-btn');
  if (b.disabled) throw new Error('React is off: ' + b.title);
  b.click();
  await new Promise((ok) => setTimeout(ok, 50));
  const e = [...r.querySelectorAll('.react-picker button')].find((x) => x.textContent.trim() === ${JSON.stringify(emoji)});
  if (!e) throw new Error('no ' + ${JSON.stringify(emoji)} + ' in the picker');
  e.click();
})()`;

const results = [];
let s;
let app;

try {
  if (existsSync(dataDir)) rmSync(dataDir, { recursive: true, force: true });
  app = launch(exe, dataDir, port);
  s = await firstUse(port, "Use simulator", 40000);
  await s.eval(watchErrors);
  await s.eval(setInput('form.simulator input[name="callsign"]', CALL));
  await s.eval(click("Use simulator"));
  await until(s, `${idle} && !!document.querySelector('.station-home')`, "the workspace", 30000);
  await until(s, `!!${row}`, "SIM1 in the Heard list", 20000);

  // ---- X1: ping SIM1 from its Heard row.
  const before = await s.eval(qsos);
  await s.eval(`${row}.querySelector('button.more').click()`);
  await until(s, `!!document.querySelector('.station-menu [data-action="ping"]')`, "Ping in the station menu", 5000);
  await s.eval(`document.querySelector('.station-menu [data-action="ping"]').click()`);
  await until(s, `!!${row}.querySelector('.ping-result:not(.muted)')`, "the ping result on SIM1's row", 90000);
  const result = await s.eval(`${row}.querySelector('.ping-result').textContent.trim()`);
  if (!/^they hear you at \+6 dB( · you hear them at [+−]\d+ dB)? · away: Out walking the dog$/.test(result)) {
    throw new Error(`X1: the row reads ${JSON.stringify(result)}`);
  }
  await until(s, idle, "idle after the ping", 30000);
  const after = await s.eval(qsos);
  if (after !== before) throw new Error(`X1: the logbook went from ${before} to ${after} records`);
  results.push(`PASS X1 the ping's row reads "${result}"; idle again; logbook unchanged (${after})`);

  // ---- X4: a link with SIM1, its away text on top of the conversation.
  await s.eval(`${row}.querySelector('button.pick').click()`);
  await until(s, "!!document.querySelector('.peer-header h1')", "SIM1's conversation");
  await s.eval(`${appCall({ type: "call", peer: "SIM1" })}.catch((e) => console.error('call', JSON.stringify(e)))`);
  await until(s, `${pill} === 'connected'`, "connected to SIM1", 30000);
  await until(s, `!!document.querySelector('.peer-away')`, "SIM1's away note", 10000);
  const awayNote = await s.eval(text(".peer-away"));
  if (awayNote !== `SIM1 is away: ${AWAY}`) throw new Error(`X4: the note reads ${JSON.stringify(awayNote)}`);
  results.push(`PASS X4 "${awayNote}" on top of the conversation`);

  // ---- X2: our typing shows nothing here; SIM1's shows before its echo and goes with it.
  await s.eval(`(() => {
    window.__typing = [];
    new MutationObserver(() => {
      const t = document.querySelector('.scroller .typing');
      const echo = [...document.querySelectorAll('.transcript .msg.in .body')].some((b) => b.textContent === 'hello SIM1, 73');
      if (t) window.__typing.push({ text: t.textContent.trim(), echo });
    }).observe(document.body, { subtree: true, childList: true, characterData: true });
  })()`);
  await s.eval(setInput("textarea.composer", "hello SIM1, 73"));
  await new Promise((ok) => setTimeout(ok, 500));
  if (await s.eval("!!document.querySelector('.scroller .typing')")) throw new Error("X2: our own typing shows here");
  await s.eval("document.querySelector('button.send').click()");
  await until(s, `!!${msg("in", "hello SIM1, 73")}`, "SIM1's echo", 20000);
  await new Promise((ok) => setTimeout(ok, 300));
  const seen = await s.eval("window.__typing");
  const first = seen[0];
  if (!first || first.text !== "SIM1 is typing…" || first.echo) throw new Error(`X2: typing seen as ${JSON.stringify(seen.slice(0, 3))}`);
  if (await s.eval("!!document.querySelector('.scroller .typing')")) throw new Error("X2: the typing line stayed after the echo");
  results.push(`PASS X2 nothing shows for our own typing; "${first.text}" showed before SIM1's echo and went with it`);

  // ---- X3: SIM1's 👍 under ours; our 😄 on its echo, and taken back.
  await until(s, `${msg("out", "hello SIM1, 73")}?.querySelector('.reaction.theirs')?.textContent.trim() === '👍'`, "SIM1's 👍", 10000);
  await s.eval(reactWith(msg("in", "hello SIM1, 73"), "😄"));
  await until(s, `${msg("in", "hello SIM1, 73")}?.querySelector('.reaction.mine')?.textContent.trim() === '😄'`, "our 😄", 10000);
  await s.eval(reactWith(msg("in", "hello SIM1, 73"), "😄"));
  await until(s, `!${msg("in", "hello SIM1, 73")}?.querySelector('.reaction.mine')`, "our 😄 taken back", 10000);
  results.push("PASS X3 SIM1's 👍 shows under our message; our 😄 on its echo shows, and goes when chosen again");
  if (outDir) {
    // A look at the conversation with reactions, the away note and an open picker.
    mkdirSync(outDir, { recursive: true });
    await s.eval(reactWith(msg("in", "hello SIM1, 73"), "👋"));
    await s.eval(`${msg("in", "hello SIM1, 73")}.querySelector('.react-btn').click()`);
    results.push(...(await shoot(s, outDir, "extras-chat", SIZES)));
  }

  // ---- X5: I'm away from the station panel; the header badge; off again.
  await s.eval("document.querySelector('header .station-pill').click()");
  await until(s, "!!document.querySelector('#station-panel .away-toggle')?.offsetParent", "the station panel", 5000);
  await s.eval("document.querySelector('#station-panel .away-toggle').click()");
  await until(s, "!!document.querySelector('header .away-badge')", "the away badge", 5000);
  const badge = await s.eval(text("header .away-badge"));
  if (badge !== "Away") throw new Error(`X5: the badge reads ${JSON.stringify(badge)}`);
  await s.eval("document.querySelector('#station-panel .away-toggle').click()");
  await until(s, "!document.querySelector('header .away-badge')", "the badge gone", 5000);
  await s.eval("document.querySelector('header .station-pill').click()");
  results.push(`PASS X5 I'm away shows the header badge "${badge}"; I'm back clears it`);

  // ---- X6: no link, React is off and says why.
  await s.eval(`${appCall({ type: "disconnect" })}.catch(() => {})`);
  await until(s, idle, "idle after the link", 30000);
  await until(s, "!!document.querySelector('.transcript .react-btn')", "a React button", 5000);
  const off = await s.eval(`[...document.querySelectorAll('.transcript .react-btn')].map((b) => [b.disabled, b.title])`);
  if (!off.every(([d, t]) => d && t === "Reactions go out during a link")) throw new Error(`X6: React is ${JSON.stringify(off)}`);
  results.push(`PASS X6 with no link all ${off.length} React buttons are off: "${off[0][1]}"`);

  // ---- X7: no console errors.
  const errors = await s.eval("window.__uiErrors");
  if (errors.length) throw new Error(`X7: console errors: ${errors.join(" | ")}`);
  results.push("PASS X7 no console errors");
} catch (e) {
  results.push(`FAIL ${e.message}`);
  try {
    const lines = await s.eval(`${appCall({ type: "activity" })}.then((r) => (r.entries ?? []).slice(-25).map((e) => e.atUtc.slice(11, 23) + ' ' + e.kind + ': ' + e.text))`);
    results.push(["activity (last 25):", ...lines].join("\n  "));
    const snap = await s.eval(`${appCall({ type: "snapshot" })}.then((r) => JSON.stringify({ modem: r.modem, session: r.session, away: r.away }))`);
    results.push(`snapshot: ${snap}`);
    results.push(`console errors: ${JSON.stringify(await s.eval("window.__uiErrors"))}`);
  } catch (x) {
    results.push(`(no activity: ${x.message})`);
  }
  if (app) results.push("app output (tail): " + app.out.slice(-1500));
} finally {
  try { s?.close(); } catch {}
  if (app) kill(app);
}
for (const line of results) console.log(line);
process.exit(results.some((l) => l.startsWith("FAIL")) ? 1 : 0);
