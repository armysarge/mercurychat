// Gaps between broadcasts (send gaps, 7 Dec 2026), in the real window on the
// simulator: one CQ, broadcast message and QSY suggestion a minute, and no two
// beacons closer than the beacon interval. A debug build: no Mercury, no
// audio, no rig, no RF.
//   G1 the beacon interval offers 15 to 60 minutes and shows 30
//   G2 after Call CQ, its buttons on the station home, in the station panel
//      and in the header's Broadcast menu are disabled and count down from
//      1:00, each saying "One CQ a minute. The next can go in m:ss." on hover;
//      the station panel keeps Call CQ, Beacon now and Tune inside it at every
//      width
//   G3 after Beacon now, its buttons count down from 30:00: "One beacon every
//      30 minutes. The next can go in m:ss."
//   G4 after a broadcast message, its Send counts down from 1:00
//   G5 the CQ buttons come back once the minute is up
//   G6 each of those views fits at 768, 1024 and 1366 px wide (responsive.mjs)
//   G7 no console errors
// Build first:
//   npm --prefix apps/desktop run build && cargo build -p mercurychat --features tauri/custom-protocol
// Usage: node lab/windows/gap-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]
import { existsSync, mkdirSync, rmSync } from "node:fs";
import { firstUse, kill, launch, sleep, until } from "./cdp.mjs";
import { click, pill, setInput } from "./m2-dom.mjs";
import { SIZES, shoot } from "./responsive.mjs";

const [exe, dataDir, outDir, port = "9368"] = process.argv.slice(2);
if (!exe || !dataDir || !outDir) {
  console.error("usage: node gap-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]");
  process.exit(2);
}
const CALL = "ZS6GAP";
const has = (sel) => `!!document.querySelector(${JSON.stringify(sel)})`;
const enabled = (sel) => `document.querySelector(${JSON.stringify(sel)})?.disabled === false`;
const HOME_CQ = ".station-home .send-cq";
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
const panelShown = "getComputedStyle(document.querySelector('section.strip')).display !== 'none'";
/** Open (true) or close the station panel from the header's pill; only a change clicks. */
async function stationPanel(open) {
  if ((await s.eval(panelShown)) !== open) await s.eval("document.querySelector('header .station-pill').click()");
  await until(s, open ? panelShown : `!(${panelShown})`, open ? "the station panel open" : "the station panel closed");
}
/** Open or close the header's Broadcast menu. */
async function broadcastMenu(open) {
  if ((await s.eval(has(".broadcast-panel"))) !== open) await s.eval("document.querySelector('.broadcast-menu .broadcast-toggle').click()");
  await until(s, open ? has(".broadcast-panel") : `!${has(".broadcast-panel")}`, open ? "the Broadcast menu open" : "the Broadcast menu closed");
}
/** Open one of the station home's dialogs (its card's selector), or close the open one. */
async function dialog(card) {
  if (card) {
    await s.eval(`document.querySelector(${JSON.stringify(card)}).click()`);
    await until(s, has(".modal"), `the dialog from ${card}`);
  } else {
    await s.eval("document.querySelector('.modal').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
    await until(s, `!${has(".modal")}`, "the dialog closed");
  }
}
/** A button's countdown, title and state, read in one go (one tick). */
const button = (sel) => `(() => {
  const b = document.querySelector(${JSON.stringify(sel)});
  return b && { time: b.querySelector('.gap-time')?.textContent.trim() ?? '', title: b.title, off: b.disabled };
})()`;
/** The button at `sel` is off and counts down from at most `minutes`, its title saying `rule` and the same time. */
async function countsDown(where, sel, minutes, rule) {
  const b = await s.eval(button(sel));
  if (!b) throw new Error(`${where}: no button ${sel}`);
  const m = /^(\d+):([0-5]\d)$/.exec(b.time);
  if (!b.off || !m) throw new Error(`${where}: not off with a countdown: ${JSON.stringify(b)}`);
  const secs = Number(m[1]) * 60 + Number(m[2]);
  if (secs > minutes * 60 || secs < minutes * 60 - 45) throw new Error(`${where}: the countdown reads ${b.time}`);
  if (b.title !== `${rule} The next can go in ${b.time}.`) throw new Error(`${where}: the title is "${b.title}"`);
  return b.time;
}
/** At each width, Call CQ, Beacon now and Tune stay inside the station panel. */
async function panelButtonsFit(where) {
  for (const [name, w, h] of SIZES) {
    await s.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    await sleep(400);
    const over = await s.eval(`(() => {
      const edge = document.querySelector('section.strip .buttons').getBoundingClientRect().right;
      return ['cq', 'beacon-now', 'tune']
        .map(c => [c, Math.round(document.querySelector('section.strip button.' + c).getBoundingClientRect().right - edge)])
        .filter(([, px]) => px > 1);
    })()`);
    if (over.length) throw new Error(`${where}: at ${name} the station panel cuts off ${over.map(([c, px]) => `${c} by ${px} px`).join(", ")}`);
  }
  await s.send("Emulation.clearDeviceMetricsOverride");
}

try {
  if (existsSync(dataDir)) rmSync(dataDir, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });
  app = launch(exe, dataDir, port);
  s = await firstUse(port, "Use simulator", 40000);
  await s.eval(watchErrors);
  await s.eval(setInput('form.simulator input[name="callsign"]', CALL));
  await s.eval(click("Use simulator"));
  await until(s, `['ready','listening'].includes(${pill}) && !!document.querySelector('.station-home')`, "the workspace", 30000);

  // ---- G1: the beacon interval is 15 to 60 minutes, 30 by default.
  await dialog(".station-home .open-beacons");
  const interval = await s.eval(`(() => {
    const sel = document.querySelector('.modal select.beacon-interval');
    return sel && { options: [...sel.options].map(o => o.value).join(','), value: sel.value };
  })()`);
  if (interval?.options !== "15,20,30,45,60" || interval.value !== "30") throw new Error(`G1: the interval offers ${JSON.stringify(interval)}`);
  await dialog(null);
  results.push(`PASS G1 the beacon interval offers ${interval.options} minutes and shows ${interval.value}`);

  // ---- G2: Call CQ, then its buttons count down from a minute everywhere.
  await until(s, enabled(HOME_CQ), "Call CQ usable", 15000);
  await s.eval(`document.querySelector(${JSON.stringify(HOME_CQ)}).click()`);
  await until(s, has(`${HOME_CQ} .gap-time`), "the station home's CQ counting down", 15000);
  const cqRule = "One CQ a minute.";
  const homeCq = await countsDown("G2 station home", HOME_CQ, 1, cqRule);
  await fits("gap-cq-home");
  await stationPanel(true);
  const panelCq = await countsDown("G2 station panel", "section.strip button.cq", 1, cqRule);
  // There the time takes the label's place: the button is still named, with the time.
  const named = await s.eval("(() => { const b = document.querySelector('section.strip button.cq'); return [b.getAttribute('aria-label'), b.querySelector('.gap-time')?.textContent.trim()]; })()");
  if (named[0] !== `Call CQ ${named[1]}`) throw new Error(`G2: the panel's CQ button is named "${named[0]}" (time ${named[1]})`);
  await panelButtonsFit("G2");
  await fits("gap-cq-panel");
  await stationPanel(false);
  await broadcastMenu(true);
  const menuCq = await countsDown("G2 Broadcast menu", ".broadcast-panel .broadcast-cq", 1, cqRule);
  await fits("gap-cq-menu");
  await broadcastMenu(false);
  results.push(`PASS G2 after Call CQ: the station home ${homeCq}, the station panel ${panelCq}, the Broadcast menu ${menuCq}, each off with "${cqRule} The next can go in …"; Call CQ, Beacon now and Tune stay inside the panel at every width`);

  // ---- G3: Beacon now, then its buttons count down from the interval.
  await dialog(".station-home .open-beacons");
  await until(s, enabled(".modal button.beacon-now"), "Beacon now usable (the CQ gone out)", 20000);
  await s.eval("document.querySelector('.modal button.beacon-now').click()");
  await until(s, has(".modal button.beacon-now .gap-time"), "Beacon now counting down", 15000);
  const beaconRule = "One beacon every 30 minutes.";
  const dialogBeacon = await countsDown("G3 Beacons dialog", ".modal button.beacon-now", 30, beaconRule);
  await fits("gap-beacon-dialog");
  await dialog(null);
  await stationPanel(true);
  const panelBeacon = await countsDown("G3 station panel", "section.strip button.beacon-now", 30, beaconRule);
  await panelButtonsFit("G3");
  await stationPanel(false);
  await broadcastMenu(true);
  const menuBeacon = await countsDown("G3 Broadcast menu", ".broadcast-panel .broadcast-beacon", 30, beaconRule);
  await broadcastMenu(false);
  results.push(`PASS G3 after Beacon now: the Beacons dialog ${dialogBeacon}, the station panel ${panelBeacon}, the Broadcast menu ${menuBeacon}, each off with "${beaconRule} The next can go in …"`);

  // ---- G4: a broadcast message, then its Send counts down.
  await dialog(".station-home .open-broadcast");
  await s.eval(setInput(".modal input.broadcast-text", "gap check"));
  await until(s, enabled(".modal .broadcast-send"), "Send usable (the beacon gone out)", 20000);
  await s.eval("document.querySelector('.modal .broadcast-send').click()");
  await until(s, `!${has(".modal")}`, "the Broadcast dialog closed once sent", 15000);
  await dialog(".station-home .open-broadcast");
  await until(s, has(".modal .broadcast-send .gap-time"), "Send counting down", 15000);
  const messageRule = "One broadcast message a minute.";
  const send = await countsDown("G4 Broadcast dialog", ".modal .broadcast-send", 1, messageRule);
  await fits("gap-message-dialog");
  await dialog(null);
  results.push(`PASS G4 after a broadcast message: Send ${send}, off with "${messageRule} The next can go in …"`);

  // ---- G5: the CQ buttons come back once the minute is up.
  await until(s, `${enabled(HOME_CQ)} && !${has(`${HOME_CQ} .gap-time`)}`, "Call CQ usable again after its minute", 75000);
  const back = await s.eval(`document.querySelector(${JSON.stringify(HOME_CQ)}).title`);
  results.push(`PASS G5 the minute up: Call CQ usable again, its hover back to "${back}"`);

  // ---- G7: no console errors.
  const errors = await s.eval("window.__uiErrors");
  if (errors.length) throw new Error(`G7: console errors: ${errors.join(" | ")}`);
  results.push("PASS G7 no console errors");
} catch (e) {
  results.push(`FAIL ${e.message}`);
  try {
    const lines = await s.eval(`(async () => {
      const r = await window.__TAURI_INTERNALS__.invoke('app_call', { cmd: { type: 'activity' } });
      return (r.entries ?? []).slice(-25).map(e => e.atUtc.slice(11, 23) + ' ' + e.kind + ': ' + e.text);
    })()`);
    results.push(["activity (last 25):", ...lines].join("\n  "));
    const snap = await s.eval(`(async () => {
      const r = await window.__TAURI_INTERNALS__.invoke('app_call', { cmd: { type: 'snapshot' } });
      return JSON.stringify({ modem: r.modem, txWait: r.txWait, broadcastGaps: r.broadcastGaps, beacon: r.beacon?.intervalMin });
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
if (fit.length && !fit.some((l) => l.startsWith("FAIL"))) console.log(`PASS G6 ${fit.length} views fit at 768, 1024 and 1366 px wide`);
process.exit(failed ? 1 : 0);
