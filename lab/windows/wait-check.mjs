// Waiting for a clear channel (wait-for-clear design, 7 Dec 2026), in the
// real window on the simulator with the channel held busy (MC_SIM_BUSY=1: our
// fake Mercury says BUSY ON a moment after the attach and never BUSY OFF). A
// debug build: no Mercury, no audio, no rig, no RF.
//   W1 the channel reads Busy: the On air panel's Channel cell says so, with
//      "Ignore busy for 2 hours" (never cut off by the narrow cell); so does
//      the station's state
//   W2 Call CQ waits: the banner says "Waiting for a clear channel: CQ, m:ss"
//      with Send now and Cancel, the time ticks, the Now cell says what waits
//      (wrapped, never cut off), and Call CQ is disabled
//   W3 Cancel: the banner goes and nothing is sent ("not sent: cancelled")
//   W4 Send now: the CQ goes with the channel busy
//   W5 Tune waits: its button reads "Waiting" and the banner has Send now
//      and Cancel, as does the open station panel (which covers the banner);
//      pressing Tune again cancels it
//   W6 a call waits in Operate's Calling step with Send now (Cancel is the
//      header's) and no banner; Cancel puts the station back; Send now calls
//   W7 Ignore busy: "Busy ignored, h:mm:ss left" with Stop ignoring; a CQ goes
//      at once; Stop ignoring brings the button back
//   W8 each of those views fits at 768, 1024 and 1366 px wide (responsive.mjs)
//   W9 no console errors
// Build first:
//   npm --prefix apps/desktop run build && cargo build -p mercurychat --features tauri/custom-protocol
// Usage: node lab/windows/wait-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]
import { existsSync, mkdirSync, rmSync } from "node:fs";
import { firstUse, kill, launch, sleep, until } from "./cdp.mjs";
import { click, pill, setInput } from "./m2-dom.mjs";
import { SIZES, shoot } from "./responsive.mjs";

const [exe, dataDir, outDir, port = "9367"] = process.argv.slice(2);
if (!exe || !dataDir || !outDir) {
  console.error("usage: node wait-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]");
  process.exit(2);
}
// The app launched below holds the channel busy (cdp.mjs passes this environment on).
process.env.MC_SIM_BUSY = "1";
const CALL = "ZS6WAI";
const text = (sel) => `(document.querySelector(${JSON.stringify(sel)})?.textContent ?? '').replace(/\\s+/g, ' ').trim()`;
const has = (sel) => `!!document.querySelector(${JSON.stringify(sel)})`;
const BANNER = ".banner.waiting";
const CQ = ".station-home .send-cq";
const lastCq = text(".station-home .station-state .last-cq dd");
const sim1 = "document.querySelector('.heard .row[data-callsign=\"SIM1\"] button.pick')";
const headerButton = (label) => `[...document.querySelectorAll('.peer-header .actions button')].find(b => b.textContent.trim() === ${JSON.stringify(label)})`;
const watchErrors = `(() => {
  if (window.__uiErrors) return;
  window.__uiErrors = [];
  const keep = (x) => window.__uiErrors.push(String(x?.stack ?? x?.message ?? x).slice(0, 300));
  const err = console.error.bind(console);
  console.error = (...a) => { keep(a.join(' ')); err(...a); };
  addEventListener('error', (e) => keep(e.error ?? e.message));
  addEventListener('unhandledrejection', (e) => keep(e.reason));
})()`;

const results = [];
const fit = [];
let s;
let app;
const fits = async (view) => fit.push(...(await shoot(s, outDir, view)));
/** Nothing on the air and nothing waiting: the next send can start. A CQ
 *  counts as sent at CANCELPENDING, a moment before Mercury's PTT goes off,
 *  and the rig gate refuses Tune until it has (the Now cell's tx). */
/** At each width, the Channel cell's parts (its state, Ignore busy or the
 *  time left and Stop ignoring) lie inside the cell, which clips: none cut off. */
async function channelFits(view) {
  const bad = [];
  for (const [name, w, h] of SIZES) {
    await s.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    await sleep(400);
    const cut = await s.eval(`(() => {
      const box = document.querySelector('.live .channel dd').getBoundingClientRect();
      return [...document.querySelectorAll('.live .channel dd button, .live .channel dd .ignoring, .live .channel dd .state')]
        .filter(e => e.getBoundingClientRect().right > box.right + 1 || e.scrollWidth > e.clientWidth + 1)
        .map(e => e.className.split(' ').pop() + '@' + Math.round(e.getBoundingClientRect().right) + '>' + Math.round(box.right));
    })()`);
    if (cut.length) bad.push(`${name} ${cut.join(", ")}`);
  }
  await s.send("Emulation.clearDeviceMetricsOverride");
  if (bad.length) throw new Error(`${view}: the Channel cell cuts off ${bad.join("; ")}`);
}
/** Open (true) or close the station panel from the header's pill. Its state is
 *  kept between runs, and this lab profile is too, so only a change clicks. */
const panelShown = "getComputedStyle(document.querySelector('section.strip')).display !== 'none'";
async function stationPanel(open) {
  if ((await s.eval(panelShown)) !== open) await s.eval("document.querySelector('header .station-pill').click()");
  await until(s, open ? panelShown : `!(${panelShown})`, open ? "the station panel open" : "the station panel closed");
}
const quiet = `!${has(BANNER)} && !document.querySelector('.banner.on-air') && !document.querySelector('.live .now.tx')`;
/** Quiet, and Call CQ usable: after a CQ that went, its gap (one CQ a minute,
 *  send gaps) keeps it off for up to a minute. */
const idleAgain = (what, ms = 30000) => until(s, `${quiet} && !document.querySelector(${JSON.stringify(CQ)})?.disabled`, what, ms);

try {
  if (existsSync(dataDir)) rmSync(dataDir, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });
  app = launch(exe, dataDir, port);
  s = await firstUse(port, "Use simulator", 40000);
  await s.eval(watchErrors);
  await s.eval(setInput('form.simulator input[name="callsign"]', CALL));
  await s.eval(click("Use simulator"));
  await until(s, `['ready','listening'].includes(${pill}) && !!document.querySelector('.station-home')`, "the workspace", 30000);

  // ---- W1: the channel reads Busy, with Ignore busy beside it.
  await until(s, `${text(".live .channel .state")} === "Busy"`, "the Channel cell reading Busy", 15000);
  const ignoreLabel = await s.eval(text(".live .channel button.ignore-busy"));
  if (ignoreLabel !== "Ignore busy for 2 hours") throw new Error(`W1: the Channel cell's button says "${ignoreLabel}"`);
  const stateChannel = await s.eval(text(".station-home .station-state .channel dd"));
  if (stateChannel !== "Busy") throw new Error(`W1: the station's state says the channel is "${stateChannel}"`);
  await channelFits("W1");
  results.push(`PASS W1 the channel reads Busy; the Channel cell offers "${ignoreLabel}", whole at every width`);

  // ---- W2: Call CQ waits for a clear channel.
  await s.eval(`document.querySelector(${JSON.stringify(CQ)}).click()`);
  await until(s, has(BANNER), "the waiting banner", 10000);
  const line1 = await s.eval(text(`${BANNER} .line`));
  if (!/^Waiting for a clear channel: CQ, 0:0\d$/.test(line1)) throw new Error(`W2: the banner says "${line1}"`);
  await sleep(2100);
  const line2 = await s.eval(text(`${BANNER} .line`));
  if (line2 === line1) throw new Error(`W2: the waiting time does not tick ("${line1}")`);
  const w2 = await s.eval(`({
    status: document.querySelector('${BANNER} .line')?.getAttribute('role'),
    sendNow: ${text(`${BANNER} .send-now`)},
    cancel: ${text(`${BANNER} .cancel-wait`)},
    now: ${text(".live .now dd")},
    cqOff: document.querySelector(${JSON.stringify(CQ)}).disabled,
    // What waits must be readable, not cut off: the cell wraps instead.
    nowFits: (d => d.scrollWidth <= d.clientWidth + 1)(document.querySelector('.live .now dd')),
  })`);
  if (w2.status !== "status") throw new Error(`W2: the waiting line is not a status (${w2.status})`);
  if (w2.sendNow !== "Send now" || w2.cancel !== "Cancel") throw new Error(`W2: the banner's buttons are "${w2.sendNow}" and "${w2.cancel}"`);
  if (w2.now !== "Waiting for a clear channel: CQ") throw new Error(`W2: the Now cell says "${w2.now}"`);
  if (!w2.cqOff) throw new Error("W2: Call CQ is not disabled while the CQ waits");
  if (!w2.nowFits) throw new Error("W2: the Now cell cuts off what waits");
  await fits("wait-cq-banner");
  results.push(`PASS W2 Call CQ waits: "${line1}" then "${line2}", Send now and Cancel, the Now cell "${w2.now}", Call CQ disabled`);

  // ---- W3: Cancel sends nothing.
  await s.eval(`document.querySelector('${BANNER} .cancel-wait').click()`);
  await until(s, `!${has(BANNER)}`, "the banner gone after Cancel");
  await until(s, `/cancelled/.test(${lastCq})`, "the last CQ: not sent, cancelled");
  results.push(`PASS W3 Cancel: the banner goes; last CQ "${await s.eval(lastCq)}"`);

  // ---- W4: Send now sends it with the channel busy.
  await idleAgain("Call CQ usable again");
  await s.eval(`document.querySelector(${JSON.stringify(CQ)}).click()`);
  await until(s, has(`${BANNER} .send-now`), "the waiting banner again", 10000);
  await s.eval(`document.querySelector('${BANNER} .send-now').click()`);
  await until(s, `!${has(BANNER)}`, "the banner gone after Send now");
  await until(s, `/^(Sending|Sent)$/.test(${lastCq})`, "the CQ sent", 15000);
  results.push(`PASS W4 Send now: the CQ goes with the channel busy; last CQ "${await s.eval(lastCq)}"`);

  // ---- W5: Tune waits on its button; pressing it again cancels.
  await until(s, quiet, "the CQ gone out", 30000);
  await stationPanel(true);
  // The simulator's rig reads PTT by polling, and the core refuses Tune ("not
  // while transmitting") until it has read the CQ's PTT off; the window may
  // hear of that reading a moment later. So ask the core, twice.
  const rigOff = "(async () => (await window.__TAURI_INTERNALS__.invoke('app_call', { cmd: { type: 'snapshot' } })).rig?.ptt !== 'on')()";
  for (let i = 0; i < 2; i++) {
    await until(s, rigOff, "the rig reading PTT off", 15000);
    await sleep(400);
  }
  await until(s, "document.querySelector('section.strip button.tune')?.disabled === false", "Tune usable in the station panel", 15000);
  await s.eval("document.querySelector('section.strip button.tune').click()");
  await until(s, has(".popover .tune-confirm"), "Tune's warning", 5000);
  const pressed = await s.eval(`(async () => {
    const before = await window.__TAURI_INTERNALS__.invoke('app_call', { cmd: { type: 'snapshot' } });
    document.querySelector('.popover .tune-confirm').click();
    return JSON.stringify({ at: new Date().toISOString().slice(11, 23), ptt: before.rig?.ptt, modem: before.modem.type });
  })()`);
  const tuned = await until(s, `${text("section.strip button.tune")} === "Waiting" || ${text("section.strip .rig-error")}`, "the Tune button waiting", 10000);
  if (tuned !== true) throw new Error(`W5: Tune refused: "${tuned}" (pressed ${pressed})`);
  const tuneLine = await s.eval(text(`${BANNER} .line`));
  if (!/^Waiting for a clear channel: Tune, 0:0\d$/.test(tuneLine)) throw new Error(`W5: the banner says "${tuneLine}"`);
  const tuneButton = await s.eval(text("section.strip button.tune"));
  // The open panel covers the banner: it says so itself, with Send now and Cancel.
  const panelLine = await s.eval(text("section.strip .wait-notice .line"));
  if (!/^Waiting for a clear channel: Tune, 0:0\d$/.test(panelLine)) throw new Error(`W5: the open station panel says "${panelLine}" of the wait`);
  if (!(await s.eval(`${has("section.strip .wait-notice .send-now")} && ${has("section.strip .wait-notice .cancel-wait")}`))) throw new Error("W5: the station panel's waiting line has no Send now and Cancel");
  if (await s.eval("document.querySelector('section.strip .wait-notice .line')?.getAttribute('role')")) throw new Error("W5: the panel's line is a second status (announced twice)");
  // The panel cuts long lines short: in full on hover, as its other lines are.
  const panelTitle = await s.eval("document.querySelector('section.strip .wait-notice .line')?.title ?? ''");
  if (!/^Waiting for a clear channel: Tune, 0:0\d$/.test(panelTitle)) throw new Error(`W5: the panel's waiting line has the title "${panelTitle}"`);
  // The waiting Tune button stays inside the panel at every width. (At 768 px
  // the panel already cuts off Rig with nothing waiting: not this check's.)
  for (const [name, w, h] of SIZES) {
    await s.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    await sleep(400);
    const over = await s.eval(`(() => {
      const edge = document.querySelector('section.strip .buttons').getBoundingClientRect().right;
      return Math.round(document.querySelector('section.strip button.tune').getBoundingClientRect().right - edge);
    })()`);
    if (over > 1) throw new Error(`W5: at ${name} the panel cuts the waiting Tune button off by ${over} px`);
  }
  await s.send("Emulation.clearDeviceMetricsOverride");
  await fits("wait-tune-panel");
  await s.eval("document.querySelector('section.strip button.tune').click()");
  await until(s, `!${has(BANNER)} && ${text("section.strip button.tune")} === "Tune"`, "Tune cancelled from its button");
  await stationPanel(false);
  results.push(`PASS W5 Tune waits: its button "${tuneButton}", the banner "${tuneLine}", the open panel "${panelLine}" with Send now and Cancel; pressing Tune cancels it`);

  // ---- W6: a call waits in Operate's Calling step.
  await until(s, sim1, "SIM1 in the Heard list", 30000);
  await s.eval(`${sim1}.click()`);
  await until(s, "!!document.querySelector('.peer-header h1')", "SIM1's conversation");
  await s.eval(`${headerButton("Call")}.click()`);
  await until(s, has(".progress .wait-notice"), "the waiting call in the Calling step", 10000);
  const w6 = await s.eval(`({
    line: ${text(".progress .wait-notice .line")},
    sendNow: ${has(".progress .wait-notice .send-now")},
    ownCancel: ${has(".progress .wait-notice .cancel-wait")},
    banner: ${has(BANNER)},
    header: !!(${headerButton("Cancel")}),
    pill: ${pill},
  })`);
  if (!/^Waiting for a clear channel: call to SIM1, 0:0\d$/.test(w6.line)) throw new Error(`W6: the Calling step says "${w6.line}"`);
  if (!w6.sendNow || w6.ownCancel || w6.banner || !w6.header || w6.pill !== "calling") throw new Error(`W6: ${JSON.stringify(w6)}`);
  await fits("wait-call-operate");
  await s.eval(`${headerButton("Cancel")}.click()`);
  await until(s, `!${has(".progress")} && ['ready','listening'].includes(${pill})`, "the station back after Cancel", 10000);
  await s.eval(`${headerButton("Call")}.click()`);
  await until(s, has(".progress .wait-notice .send-now"), "the call waiting again", 10000);
  await s.eval("document.querySelector('.progress .wait-notice .send-now').click()");
  await until(s, `${pill} === 'connected'`, "connected to SIM1 after Send now", 30000);
  await s.eval(`${headerButton("Disconnect")}.click()`);
  await until(s, `['ready','listening'].includes(${pill})`, "the link closed", 30000);
  results.push(`PASS W6 a call waits in the Calling step: "${w6.line}", Send now there, Cancel in the header, no banner; Cancel puts the station back; Send now calls SIM1`);

  // ---- W7: Ignore busy for 2 hours.
  await s.eval("document.querySelector('.rail button[data-rail=operate]').click()");
  await until(s, has(".station-home .live .channel"), "the station home again");
  await s.eval("document.querySelector('.live .channel button.ignore-busy').click()");
  await until(s, has(".live .channel .ignoring"), "Busy ignored", 5000);
  const ignoring = await s.eval(text(".live .channel .ignoring"));
  if (!/^Busy ignored, (2:00:00|1:59:[0-5]\d) left$/.test(ignoring)) throw new Error(`W7: the Channel cell says "${ignoring}"`);
  const stop = await s.eval(text(".live .channel button.stop-ignoring"));
  if (stop !== "Stop ignoring") throw new Error(`W7: the stop button says "${stop}"`);
  if ((await s.eval(text(".live .channel .state"))) !== "Busy") throw new Error("W7: the channel no longer shows Busy while ignored");
  await channelFits("W7");
  await fits("ignore-busy-on");
  await idleAgain("Call CQ usable with Ignore busy on, a minute after W4's CQ", 75000);
  await s.eval(`document.querySelector(${JSON.stringify(CQ)}).click()`);
  const end = Date.now() + 1500;
  while (Date.now() < end) {
    if (await s.eval(has(BANNER))) throw new Error("W7: a CQ waits with Ignore busy on");
    await sleep(100);
  }
  await until(s, `/^(Sending|Sent)$/.test(${lastCq})`, "the CQ sent at once", 15000);
  await s.eval("document.querySelector('.live .channel button.stop-ignoring').click()");
  await until(s, `${has(".live .channel button.ignore-busy")} && !${has(".live .channel .ignoring")}`, "Ignore busy offered again");
  results.push(`PASS W7 Ignore busy: "${ignoring}" with "${stop}", the channel still Busy; a CQ goes at once; Stop ignoring brings the button back`);

  // ---- W9: no console errors.
  const errors = await s.eval("window.__uiErrors");
  if (errors.length) throw new Error(`W9: console errors: ${errors.join(" | ")}`);
  results.push("PASS W9 no console errors");
} catch (e) {
  results.push(`FAIL ${e.message}`);
  // The core's last activity lines (PTT, busy, rig), for the cause.
  try {
    const lines = await s.eval(`(async () => {
      const r = await window.__TAURI_INTERNALS__.invoke('app_call', { cmd: { type: 'activity' } });
      return (r.entries ?? []).slice(-25).map(e => e.atUtc.slice(11, 23) + ' ' + e.kind + ': ' + e.text);
    })()`);
    results.push(["activity (last 25):", ...lines].join("\n  "));
    const snap = await s.eval(`(async () => {
      const r = await window.__TAURI_INTERNALS__.invoke('app_call', { cmd: { type: 'snapshot' } });
      return JSON.stringify({ modem: r.modem, ptt: r.rig?.ptt, link: r.rig?.link, fault: r.rig?.fault, tune: r.tune, txWait: r.txWait });
    })()`);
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
if (fit.length && !fit.some((l) => l.startsWith("FAIL"))) console.log(`PASS W8 ${fit.length} views fit at 768, 1024 and 1366 px wide`);
process.exit(failed ? 1 : 0);
