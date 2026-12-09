// Ask before calling (owner, 9 Dec 2026: "Confirm every Call"), in the real
// window on the simulator. A debug build: no Mercury, no audio, no rig, no RF.
//   C1 picking a station only opens its chat: no question, nothing sent
//   C2 the chat header's Call asks "Call SIM1?", with Call focused; Cancel
//      sends nothing, and neither does Escape
//   C3 the station menu's Call asks too; Call there links with SIM1
//   C4 the station menu's Ping asks "Ping SIM1?"; Cancel sends nothing
//   C5 Don't ask again with Call: the call goes, the setting is off in
//      Settings → Chat, and the next Call goes without asking
//   C6 the setting turned on again: Call asks again
//   C7 no console errors
// Build first:
//   npm --prefix apps/desktop run build && cargo build -p mercurychat --features tauri/custom-protocol
// Usage: node lab/windows/call-confirm-check.mjs <mercurychat.exe> <empty data dir> [port]
import { existsSync, rmSync } from "node:fs";
import { firstUse, kill, launch, sleep, until } from "./cdp.mjs";
import { click, pill, setInput } from "./m2-dom.mjs";

const [exe, dataDir, port = "9376"] = process.argv.slice(2);
if (!exe || !dataDir) {
  console.error("usage: node call-confirm-check.mjs <mercurychat.exe> <empty data dir> [port]");
  process.exit(2);
}
const CALL = "ZS6CNF";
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
const idle = `['ready','listening'].includes(${pill})`;
const row = `document.querySelector('.heard .row[data-callsign="SIM1"]')`;
const dialog = "document.querySelector('.call-confirm')";
const title = "document.querySelector('.modal h2')?.textContent.trim() ?? null";
const headerCall = "[...document.querySelectorAll('.peer-header .actions button')].find((b) => b.textContent.trim() === 'Call')";
/** The core's log lines for a call or a ping: what Cancel must never cause. */
const airLines = () =>
  s.eval(`${appCall({ type: "activity" })}.then((r) => (r.entries ?? []).map((e) => e.atUtc + ' ' + e.text).filter((t) => /\\b(call(ing|ed)?|ping|link(ed)? with) SIM1/i.test(t)))`);

const results = [];
let s;
let app;

async function menu(action) {
  await s.eval(`${row}.querySelector('button.more').click()`);
  await until(s, `!!document.querySelector('.station-menu [data-action="${action}"]')`, `${action} in the station menu`, 5000);
  await s.eval(`document.querySelector('.station-menu [data-action="${action}"]').click()`);
}
async function asked(expected) {
  await until(s, `!!${dialog}`, `the question "${expected}"`, 5000);
  const got = await s.eval(title);
  if (got !== expected) throw new Error(`the question reads ${JSON.stringify(got)}, not ${JSON.stringify(expected)}`);
}
/** Nothing new on the air, the app idle and the question gone, for `ms`. */
async function quiet(before, what, ms = 3000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (!(await s.eval(idle))) throw new Error(`${what}: the modem is ${await s.eval(pill)}`);
    await sleep(250);
  }
  if (await s.eval(`!!${dialog}`)) throw new Error(`${what}: the question is still open`);
  const added = (await airLines()).filter((l) => !before.includes(l));
  if (added.length) throw new Error(`${what}: the log gained ${JSON.stringify(added)}`);
}
async function linkThenEnd(what) {
  await until(s, `${pill} === 'connected'`, `connected to SIM1 (${what})`, 30000);
  await s.eval(`${appCall({ type: "disconnect" })}.catch((e) => console.error('disconnect', JSON.stringify(e)))`);
  await until(s, idle, `the link ended (${what})`, 30000);
  await until(s, `!!${row}`, "SIM1 back in the Heard list", 20000);
}
async function openChatSettings() {
  await s.eval(`document.querySelector('[data-rail="settings"]').click()`);
  await until(s, "!!document.querySelector('#tab-chat')", "the Chat tab in Settings");
  await s.eval("document.querySelector('#tab-chat').click()");
  await until(s, "!!document.querySelector('input.chat-ask-before-call')", "Ask before calling in Settings → Chat");
}

try {
  if (existsSync(dataDir)) rmSync(dataDir, { recursive: true, force: true });
  app = launch(exe, dataDir, port);
  s = await firstUse(port, "Use simulator", 40000);
  await s.eval(setInput('form.simulator input[name="callsign"]', CALL));
  await s.eval(click("Use simulator"));
  await until(s, `${idle} && !!document.querySelector('.station-home')`, "the workspace", 30000);
  // firstUse turns the question off for lab sessions: on again, as a new install has it, read as the page loads.
  await s.eval("localStorage.setItem('mc.askBeforeCall', '1'); location.reload()");
  await sleep(1000);
  await until(s, `!!document.body && ${idle} && !!document.querySelector('.station-home')`, "the workspace after a reload", 30000);
  await s.eval(watchErrors);
  await until(s, `!!${row}`, "SIM1 in the Heard list", 20000);

  // ---- C1: picking a station opens its chat, nothing more.
  let before = await airLines();
  await s.eval(`${row}.querySelector('button.pick').click()`);
  await until(s, "document.querySelector('.peer-header h1')?.textContent.trim() === 'SIM1'", "SIM1's conversation");
  await quiet(before, "C1 after picking SIM1");
  results.push("PASS C1 picking SIM1 opened its chat; no question, nothing sent");

  // ---- C2: the header's Call asks; Cancel and Escape send nothing.
  await s.eval(`${headerCall}.click()`);
  await asked("Call SIM1?");
  const focus = await s.eval("document.activeElement?.className ?? ''");
  if (!focus.includes("confirm-go")) throw new Error(`C2: focus is on ${JSON.stringify(focus)}, not Call`);
  await s.eval("document.querySelector('.confirm-cancel').click()");
  await quiet(before, "C2 after Cancel");
  await s.eval(`${headerCall}.click()`);
  await asked("Call SIM1?");
  await s.eval("document.querySelector('.modal-overlay').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  await quiet(before, "C2 after Escape");
  results.push('PASS C2 the header\'s Call asked "Call SIM1?" with Call focused; Cancel and Escape sent nothing');

  // ---- C3: the station menu's Call asks; Call there links.
  await menu("call");
  await asked("Call SIM1?");
  await s.eval("document.querySelector('.confirm-go').click()");
  await linkThenEnd("C3");
  results.push("PASS C3 the station menu's Call asked too; Call linked with SIM1");

  // ---- C4: Ping asks in its own words; Cancel sends nothing.
  before = await airLines();
  await menu("ping");
  await asked("Ping SIM1?");
  await s.eval("document.querySelector('.confirm-cancel').click()");
  await quiet(before, "C4 after Cancel");
  if (await s.eval(`!!${row}?.querySelector('.ping-result')`)) throw new Error("C4: a ping result shows after Cancel");
  results.push('PASS C4 Ping asked "Ping SIM1?"; Cancel sent nothing');

  // ---- C5: Don't ask again sticks.
  await menu("call");
  await asked("Call SIM1?");
  await s.eval("document.querySelector('.dont-ask input').click()");
  await s.eval("document.querySelector('.confirm-go').click()");
  await linkThenEnd("C5 first call");
  if ((await s.eval("localStorage.getItem('mc.askBeforeCall')")) !== "0") throw new Error("C5: Don't ask again was not kept");
  await openChatSettings();
  if (await s.eval("document.querySelector('input.chat-ask-before-call').checked")) throw new Error("C5: the setting still reads on");
  await s.eval(`document.querySelector('[data-rail="operate"]').click()`);
  await until(s, `!!${row}`, "the Heard list");
  await menu("call");
  await sleep(300);
  if (await s.eval(`!!${dialog}`)) throw new Error("C5: Call asked again after Don't ask again");
  await linkThenEnd("C5 second call");
  results.push("PASS C5 Don't ask again with Call: kept, off in Settings → Chat, and the next Call went without asking");

  // ---- C6: the setting on again: Call asks.
  await openChatSettings();
  await s.eval("document.querySelector('input.chat-ask-before-call').click()");
  if ((await s.eval("localStorage.getItem('mc.askBeforeCall')")) !== "1") throw new Error("C6: the switch did not turn asking on");
  await s.eval(`document.querySelector('[data-rail="operate"]').click()`);
  await until(s, `!!${row}`, "the Heard list");
  before = await airLines();
  await menu("call");
  await asked("Call SIM1?");
  await s.eval("document.querySelector('.confirm-cancel').click()");
  await quiet(before, "C6 after Cancel");
  results.push("PASS C6 with the setting on again, Call asked again");

  // ---- C7: no console errors.
  const errors = await s.eval("window.__uiErrors");
  if (errors.length) throw new Error(`C7: console errors: ${errors.join(" | ")}`);
  results.push("PASS C7 no console errors");
} catch (e) {
  results.push(`FAIL ${e.message}`);
  if (app) results.push("app output (tail): " + app.out.slice(-1500));
} finally {
  try { s?.close(); } catch {}
  if (app) kill(app);
}
for (const line of results) console.log(line);
process.exit(results.some((l) => l.startsWith("FAIL")) ? 1 : 0);
