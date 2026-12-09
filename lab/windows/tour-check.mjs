// The app tour (app-tour design, 8 Dec 2026), in the real window on the
// simulator. A debug build: no Mercury, no audio, no rig, no RF.
//   T1 after setup the tour is offered once: "Take the tour" and "Not now";
//      Not now hides it and sets the flag; after a restart it is not offered
//   T1b a tour taken from About before the offer was answered answers it
//   T4 with no conversation yet: 17 steps, without Call, the composer and the QSO record
//   T2 every step at 768, 1024, 1366 and 1440 px: its control found, in the
//      window and in the spotlight, the card in the window and clear of it
//   T3 Done puts the window back (page, sidebar, drawer, station panel);
//      Escape mid-tour does too, keyboard focus stays in the tour, and a
//      conversation's draft survives the tour opening another
//   T5 nothing goes on the air during the walks
//   T6 a link starting closes the tour and shows the call; during a link
//      Take the tour is disabled, with the reason (T6b)
//   T7 the spotlight follows its control when the window changes size
//   T8 under reduced motion the spotlight jumps
//   T9 no console errors
//   T10 the card is never shown while the spotlight is off its step's control
//       (it waits for the spotlight's glide: tour fixes, 9 Dec 2026)
// Build first:
//   npm --prefix apps/desktop run build && cargo build -p mercurychat --features tauri/custom-protocol
// Usage: node lab/windows/tour-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { firstUse, kill, launch, page, sleep, until } from "./cdp.mjs";
import { click, compose, pill, setInput } from "./m2-dom.mjs";

const [exe, dataDir, outDir, port = "9373"] = process.argv.slice(2);
if (!exe || !dataDir || !outDir) {
  console.error("usage: node tour-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]");
  process.exit(2);
}
const CALL = "ZS6TUR";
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
const offerButtons = `[...document.querySelectorAll('.tour-offer button')].map((b) => b.textContent.trim())`;

const appCall = (cmd) => `window.__TAURI_INTERNALS__.invoke('app_call', { cmd: ${JSON.stringify(cmd)} })`;
const SIZES = [["tablet-portrait", 768, 1024], ["tablet-landscape", 1024, 768], ["desktop", 1366, 768], ["wide", 1440, 900]];
const DRAFT = "draft-x";
const STEPS_NO_CHAT = ["welcome", "station", "frequency", "profiles", "answering", "status", "encryption", "cq", "broadcast", "beacons", "onAir", "heard",
  "chats", "map", "more", "settings", "done"];
const STEPS_CHAT = [...STEPS_NO_CHAT.slice(0, 12), "call", "compose", "qso", ...STEPS_NO_CHAT.slice(12)];
/** Each step's control, as the design's table names it, then its fallback when the control can be missing (a copy: the check does not read tour.ts). */
const TARGET = {
  station: [".station-pill"], frequency: ["#station-panel .freq"], profiles: ["#station-panel .profile-switch"], answering: [".station-mode"],
  status: ["header .state"], encryption: [".encryption-switch", '[data-rail="settings"]'], cq: [".send-cq"], broadcast: [".open-broadcast"],
  beacons: [".open-beacons"], onAir: [".on-air"], heard: ["#side-pane-heard"], call: [".peer-header .actions"], compose: [".composer-box"],
  qso: [".session-pane", ".toggle-session"], chats: ["#side-pane-chats"], map: ['[data-rail="map"]'], more: [".rail"], settings: ['[data-rail="settings"]'],
};
/** In the page: the element a step's selectors find, the first on the page with a size and not hidden. */
const FIND_TARGET = `(sels) => (sels ?? []).map((q) => document.querySelector(q)).find((e) => e && e.getBoundingClientRect().width > 0 && e.getBoundingClientRect().height > 0 && getComputedStyle(e).visibility !== 'hidden') ?? null`;
/** T10: every frame, a shown card with its spotlight not on its control is written down. */
const WATCH_GLIDE = `(() => {
  window.__tourOff = [];
  if (window.__tourWatch) return;
  window.__tourWatch = true;
  const targets = ${JSON.stringify(TARGET)};
  const findTarget = ${FIND_TARGET};
  const frame = () => {
    const card = document.querySelector('.tour-card');
    const spot = document.querySelector('.tour-spot');
    if (card && spot && getComputedStyle(card).visibility === 'visible') {
      const t = findTarget(targets[card.dataset.step]);
      const a = spot.getBoundingClientRect();
      const b = t?.getBoundingClientRect();
      const on = b && a.left <= b.left + 2 && a.top <= b.top + 2 && a.right >= b.right - 2 && a.bottom >= b.bottom - 2;
      if (b && !on && window.__tourOff.length < 20) window.__tourOff.push(card.dataset.step + ' spot ' + [a.left, a.top, a.width, a.height].map(Math.round).join(',') + ' control ' + [b.left, b.top, b.width, b.height].map(Math.round).join(','));
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
})()`;
/** The tour as shown: the step, its count, and the boxes of the card, the spotlight and the step's control. */
const MEASURE = `(() => {
  const card = document.querySelector('.tour-card');
  if (!card) return null;
  const box = (e) => { if (!e) return null; const b = e.getBoundingClientRect(); return { x: b.left, y: b.top, w: b.width, h: b.height }; };
  const targets = ${JSON.stringify(TARGET)};
  const step = card.dataset.step;
  const sel = targets[step];
  const findTarget = ${FIND_TARGET};
  const count = card.querySelector('.tour-count').textContent.trim();
  const [n, total] = (count.match(/\\d+/g) ?? []).map(Number);
  return { step, count, last: n === total, card: box(card), spot: box(document.querySelector('.tour-spot')),
    target: sel ? box(findTarget(sel)) : null, hasTarget: !!sel, win: { w: innerWidth, h: innerHeight } };
})()`;
/** Where the operator is: what the tour must give back. */
const PLACE = `(() => {
  const side = document.querySelector('.sidebar');
  const panel = document.querySelector('#station-panel');
  return { rail: document.querySelector('.rail button.selected')?.dataset.rail ?? null, side: side?.dataset.side ?? null,
    drawer: !!side?.classList.contains('open'), panel: !!panel && getComputedStyle(panel).display !== 'none',
    about: document.querySelector('#tab-about')?.getAttribute('aria-selected') ?? null,
    peer: document.querySelector('.peer-header h1')?.textContent.trim() ?? '' };
})()`;

const results = [];
let s;
let app;

async function setSize(w, h) {
  await s.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
  await sleep(600);
}
const place = () => s.eval(PLACE);

/** Wait for the tour's card to show a step other than `prev`, laid out and the spotlight settled; its id. */
async function waitCard(prev) {
  await until(s, `(() => { const c = document.querySelector('.tour-card'); return !!c && c.dataset.step !== ${JSON.stringify(prev)} && getComputedStyle(c).visibility === 'visible'; })()`, `a tour step after ${prev}`, 5000);
  // The spotlight glides (280 ms) and follows a control still moving: wait until it holds still.
  const spotBox = "(() => { const b = document.querySelector('.tour-spot')?.getBoundingClientRect(); return b ? [b.left, b.top, b.width, b.height].join(',') : 'none'; })()";
  let before = await s.eval(spotBox);
  for (let i = 0; i < 20; i++) {
    await sleep(200);
    const now = await s.eval(spotBox);
    if (now === before) break;
    before = now;
  }
  return s.eval("document.querySelector('.tour-card').dataset.step");
}

async function openAbout() {
  await s.eval(`document.querySelector('[data-rail="settings"]').click()`);
  await until(s, has("#tab-about"), "the Settings tabs");
  await s.eval("document.querySelector('#tab-about').click()");
  await until(s, has(".start-tour"), "Take the tour in About");
}
async function tourFromAbout() {
  await openAbout();
  await s.eval("document.querySelector('.start-tour').click()");
  await waitCard(null);
}

/** Next until the card shows step `id`. */
async function stepTo(id) {
  let step = await waitCard(null);
  for (let i = 0; step !== id; i++) {
    if (i > 20) throw new Error(`never reached the ${id} step`);
    await s.eval("document.querySelector('.tour-next').click()");
    step = await waitCard(step);
  }
}

const inside = (r, win) => r.x >= -1 && r.y >= -1 && r.x + r.w <= win.w + 1 && r.y + r.h <= win.h + 1;
const contains = (o, i) => o.x <= i.x + 1 && o.y <= i.y + 1 && o.x + o.w >= i.x + i.w - 1 && o.y + o.h >= i.y + i.h - 1;
const overlap = (a, b) => Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x) > 1 && Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y) > 1;

/** Open the tour from Settings → About and press Next to the end, checking each step; the steps measured. */
async function walk(name) {
  await tourFromAbout();
  const out = [];
  for (let n = 1; ; n++) {
    const m = await s.eval(MEASURE);
    const where = `${name} ${m.win.w}x${m.win.h} step ${n} (${m.step})`;
    if (!inside(m.card, m.win)) throw new Error(`T2 ${where}: the card is outside the window: ${JSON.stringify(m.card)}`);
    if (m.hasTarget) {
      if (!m.target || m.target.w <= 0 || m.target.h <= 0) throw new Error(`T2 ${where}: its control is not on the page`);
      if (!inside(m.target, m.win)) throw new Error(`T2 ${where}: its control is outside the window: ${JSON.stringify(m.target)}`);
      if (!m.spot || !contains(m.spot, m.target)) throw new Error(`T2 ${where}: the spotlight ${JSON.stringify(m.spot)} does not cover ${JSON.stringify(m.target)}`);
      if (overlap(m.card, m.target)) throw new Error(`T2 ${where}: the card ${JSON.stringify(m.card)} covers its control ${JSON.stringify(m.target)}`);
    } else {
      const cx = m.card.x + m.card.w / 2;
      const cy = m.card.y + m.card.h / 2;
      if (m.spot || Math.abs(cx - m.win.w / 2) > 2 || Math.abs(cy - m.win.h / 2) > 2) throw new Error(`T2 ${where}: not a centred card: ${JSON.stringify(m)}`);
    }
    if (name === "desktop" || name === "tablet-portrait" || name === "no-chat") {
      const shot = await s.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(outDir, `tour-${name}-${String(n).padStart(2, "0")}-${m.step}.png`), Buffer.from(shot.data, "base64"));
    }
    out.push(m);
    await s.eval("document.querySelector('.tour-next').click()");
    if (m.last) {
      await until(s, `!${has(".tour")}`, "the tour closed after Done", 3000);
      return out;
    }
    if (n > 20) throw new Error(`T2 ${name}: more than 20 steps`);
    await waitCard(m.step);
  }
}

/** The core's log lines for anything this station sent or a call: what the tour must never cause. */
const airLines = () =>
  s.eval(`${appCall({ type: "activity" })}.then((r) => (r.entries ?? []).map((e) => e.atUtc + ' ' + e.text).filter((t) => /submitted to the modem|transmitted|not confirmed|\\bcall/i.test(t)))`);

/** The operator's own way to the Heard list: the rail's Operate. */
async function goHeard() {
  await s.eval(`document.querySelector('[data-rail="operate"]').click()`);
  await until(s, `document.querySelector('.sidebar')?.dataset.side === 'heard'`, "the Heard list");
}

/** The tour must not be on screen within `ms`. */
async function absent(sel, ms, what) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await s.eval(has(sel))) throw new Error(`${what}: ${sel} is on screen`);
    await sleep(200);
  }
}

/** Close the window with its own close button, as an operator does, and wait
 *  for the app to exit. A forced kill loses WebView2's local storage writes
 *  not yet on disk; a close keeps them. */
async function closeApp() {
  const exited = new Promise((r) => app.once("exit", r));
  await s.eval("document.querySelector('.winctl button.close').click()").catch(() => {});
  s.close();
  const ok = await Promise.race([exited.then(() => true), sleep(20000).then(() => false)]);
  if (!ok) {
    kill(app);
    throw new Error("the app did not exit after its close button");
  }
}

try {
  if (existsSync(dataDir)) rmSync(dataDir, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });
  app = launch(exe, dataDir, port);
  s = await firstUse(port, "Use simulator", 40000);
  // The lab's WebView profile is kept per port between runs: start with the tour never offered,
  // as the page loads (the flag is read then), so clear it and load the page again.
  await s.eval("localStorage.removeItem('mc.tourOffered'); location.reload()");
  s.close();
  s = await firstUse(port, "Use simulator", 40000);
  await s.eval(watchErrors);
  await s.eval(setInput('form.simulator input[name="callsign"]', CALL));
  await s.eval(click("Use simulator"));
  await until(s, workspace, "the workspace", 30000);

  // ---- T1: offered once.
  await until(s, has(".tour-offer"), "the tour offer", 5000);
  const buttons = await s.eval(offerButtons);
  if (JSON.stringify(buttons) !== JSON.stringify(["Take the tour", "Not now"])) throw new Error(`T1: the offer's buttons are ${JSON.stringify(buttons)}`);
  await s.eval("[...document.querySelectorAll('.tour-offer button')].find((b) => b.textContent.trim() === 'Not now').click()");
  await until(s, `!${has(".tour-offer")}`, "the offer gone after Not now", 3000);
  if ((await s.eval("localStorage.getItem('mc.tourOffered')")) !== "1") throw new Error("T1: Not now did not set the flag");
  await closeApp();
  app = launch(exe, dataDir, port);
  s = await page(port, (t) => t.includes(CALL), "the window after a restart", 40000);
  await s.eval(watchErrors);
  await until(s, workspace, "the workspace after a restart", 30000);
  await absent(".tour-offer", 5000, "T1 after a restart");
  results.push(`PASS T1 offered once after setup (${buttons.join(", ")}); Not now set the flag; not offered after a restart`);

  // ---- T1b: the tour taken from About before the offer was answered: no offer afterwards.
  await s.eval("localStorage.removeItem('mc.tourOffered'); location.reload()");
  await sleep(1000);
  await s.eval(watchErrors);
  await until(s, workspace, "the workspace after a reload", 30000);
  await until(s, has(".tour-offer"), "the offer after the flag was cleared", 8000);
  const offerWalk = await walk("about-first");
  await absent(".tour-offer", 4000, "T1b after a tour taken from About");
  results.push(`PASS T1b a tour taken from About (${offerWalk.length} steps) answers the offer: it does not come back`);

  // ---- T4: with no conversation yet, Call and the composer are one step on the Heard list.
  await setSize(1366, 768);
  const noChat = await walk("no-chat");
  const noChatIds = noChat.map((m) => m.step);
  if (JSON.stringify(noChatIds) !== JSON.stringify(STEPS_NO_CHAT)) throw new Error(`T4: the steps were ${noChatIds.join(", ")}`);
  results.push(`PASS T4 with no conversation the tour has ${noChatIds.length} steps, without Call, the composer and the QSO record`);

  // ---- A conversation with SIM1, and a draft left in it.
  await s.eval(`${appCall({ type: "call", peer: "SIM1" })}.catch((e) => console.error('call', JSON.stringify(e)))`);
  await until(s, `${pill} === 'connected'`, "connected to SIM1", 30000);
  const pick = "document.querySelector('.heard .row[data-callsign=\"SIM1\"] button.pick')";
  await goHeard();
  await until(s, `!!${pick}`, "SIM1 in the Heard list", 20000);
  await s.eval(`${pick}.click()`);
  await until(s, "document.querySelector('.peer-header h1')?.textContent.trim() === 'SIM1'", "SIM1's conversation");
  await s.eval(compose("Hello from the tour check."));
  await until(s, `document.querySelectorAll('.transcript [data-id]').length >= 1`, "the message in the transcript", 10000);
  await sleep(1500);
  await s.eval(`${appCall({ type: "disconnect" })}.catch((e) => console.error('disconnect', JSON.stringify(e)))`);
  await until(s, `['ready','listening'].includes(${pill})`, "the link ended", 30000);
  await s.eval(setInput("textarea.composer", DRAFT));
  await sleep(1500); // the draft is saved after a typing pause

  // ---- T2 (and T5): every step at four sizes, from Settings → About; nothing on air.
  const airBefore = await airLines();
  await s.eval(WATCH_GLIDE);
  const walked = [];
  for (const [name, w, h] of SIZES) {
    await setSize(w, h);
    await openAbout();
    const before = await place();
    const m = await walk(name);
    const ids = m.map((x) => x.step);
    if (JSON.stringify(ids) !== JSON.stringify(STEPS_CHAT)) throw new Error(`T2 ${name}: the steps were ${ids.join(", ")}`);
    const after = await place();
    if (JSON.stringify(after) !== JSON.stringify(before)) throw new Error(`T3 ${name}: after Done the window is ${JSON.stringify(after)}, not ${JSON.stringify(before)}`);
    walked.push(`${name} ${w}x${h}`);
  }
  const off = await s.eval("window.__tourOff");
  if (off.length) throw new Error(`T10: the card showed while the spotlight was off its control: ${off.join(" | ")}`);
  results.push(`PASS T10 over ${SIZES.length} walks the card never showed before the spotlight reached its control`);
  results.push(`PASS T2 all ${STEPS_CHAT.length} steps found, in the window, in the spotlight and clear of the card at ${walked.join(", ")}`);
  results.push("PASS T3a after Done the window is back on Settings → About, with the same sidebar, drawer and station panel");
  const airAfter = await airLines();
  const added = airAfter.filter((l) => !airBefore.includes(l));
  if (added.length) throw new Error(`T5: during the walks the log gained ${JSON.stringify(added)}`);
  results.push(`PASS T5 nothing went on the air during ${SIZES.length} walks (no new CQ, beacon, broadcast or call lines)`);

  // ---- T3b: Escape mid-tour from the station home; the draft survives.
  await setSize(1366, 768);
  await s.eval("localStorage.removeItem('mc.tourOffered'); location.reload()");
  await sleep(1000);
  await s.eval(watchErrors);
  await until(s, workspace, "the workspace after a reload", 30000);
  await until(s, has(".tour-offer"), "the offer after the flag was cleared", 8000);
  await s.eval("[...document.querySelectorAll('.tour-offer button')].find((b) => b.textContent.trim() === 'Take the tour').click()");
  await stepTo("call");
  if ((await s.eval("document.querySelector('.peer-header h1')?.textContent.trim()")) !== "SIM1") throw new Error("T3b: the call step did not open SIM1's conversation");
  const focusAt = await s.eval("(() => { const a = document.activeElement; return a ? a.tagName + '.' + a.className + (a.closest('.tour') ? ' (in the tour)' : ' (outside the tour)') : 'none'; })()");
  if (!focusAt.endsWith("(in the tour)")) throw new Error(`T3b: at the Call step keyboard focus is on ${focusAt}`);
  await s.eval("document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  await until(s, `!${has(".tour")}`, "the tour closed by Escape", 3000);
  const home = await s.eval(`({ home: !!document.querySelector('.station-home'), header: !!document.querySelector('.peer-header'), side: document.querySelector('.sidebar')?.dataset.side })`);
  if (!home.home || home.header || home.side !== "heard") throw new Error(`T3b: after Escape the window is ${JSON.stringify(home)}`);
  // Back to SIM1's conversation the operator's way, from Chats (the Heard list is empty until SIM1 is heard again).
  await s.eval(`document.querySelector('[data-rail="chats"]').click()`);
  const convRow = `document.querySelector('.conv-row[data-callsign="SIM1"] button.item')`;
  await until(s, `!!${convRow}`, "SIM1 in Chats", 10000);
  await s.eval(`${convRow}.click()`);
  await until(s, "document.querySelector('.peer-header h1')?.textContent.trim() === 'SIM1'", "SIM1's conversation again");
  const draft = await s.eval("document.querySelector('textarea.composer').value");
  if (draft !== DRAFT) throw new Error(`T3b: the draft reads ${JSON.stringify(draft)}`);
  results.push(`PASS T3b Escape at the Call step put back the station home and the Heard list; SIM1's draft still reads "${DRAFT}"`);

  // ---- T6: a link starting closes the tour and shows the call.
  await tourFromAbout();
  await s.eval(`${appCall({ type: "call", peer: "SIM1" })}.catch((e) => console.error('call', JSON.stringify(e)))`);
  await until(s, `!${has(".tour")}`, "the tour closed by the call", 5000);
  await until(s, "document.querySelector('.peer-header h1')?.textContent.trim() === 'SIM1'", "SIM1's call on screen", 5000);
  results.push("PASS T6 a call starting closed the tour and showed SIM1's conversation");
  await until(s, `${pill} === 'connected'`, "connected to SIM1", 30000);
  // ---- T6b: during a link the tour cannot be started (it would cover Disconnect).
  await openAbout();
  const busy = await s.eval("(() => { const b = document.querySelector('.start-tour'); return { disabled: b.disabled, title: b.title }; })()");
  if (!busy.disabled || !busy.title) throw new Error(`T6b: during a link Take the tour is ${JSON.stringify(busy)}`);
  results.push(`PASS T6b during a link Take the tour is disabled ("${busy.title}")`);
  await s.eval(`${appCall({ type: "disconnect" })}.catch((e) => console.error('disconnect', JSON.stringify(e)))`);
  await until(s, `['ready','listening'].includes(${pill})`, "the link ended", 30000);

  // ---- T7: the spotlight follows its control when the window changes size.
  await setSize(1366, 768);
  await tourFromAbout();
  await stepTo("cq");
  await setSize(1024, 768);
  await until(s, `(() => {
    const sp = document.querySelector('.tour-spot')?.getBoundingClientRect();
    const t = document.querySelector('.send-cq')?.getBoundingClientRect();
    return sp && t && sp.left <= t.left + 1 && sp.top <= t.top + 1 && sp.right >= t.right - 1 && sp.bottom >= t.bottom - 1;
  })()`, "the spotlight back on Call CQ after the resize", 1500);
  results.push("PASS T7 after a resize from 1366 to 1024 px the spotlight covers Call CQ again");
  await s.eval("document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  await until(s, `!${has(".tour")}`, "the tour closed", 3000);

  // ---- T8: reduced motion: the spotlight jumps.
  await setSize(1366, 768);
  await s.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
  await tourFromAbout();
  await stepTo("station");
  const duration = await s.eval("getComputedStyle(document.querySelector('.tour-spot')).transitionDuration");
  if (!duration.split(",").every((d) => parseFloat(d) === 0)) throw new Error(`T8: under reduced motion the spotlight's transition is ${duration}`);
  results.push(`PASS T8 under reduced motion the spotlight has no transition (${duration})`);
  await s.eval("document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  await s.send("Emulation.setEmulatedMedia", { features: [] });

  // ---- T9: no console errors.
  const errors = await s.eval("window.__uiErrors");
  if (errors.length) throw new Error(`T9: console errors: ${errors.join(" | ")}`);
  results.push("PASS T9 no console errors");
} catch (e) {
  results.push(`FAIL ${e.message}`);
  if (app) results.push("app output (tail): " + app.out.slice(-1500));
} finally {
  try { s?.close(); } catch {}
  if (app) kill(app);
}
for (const line of results) console.log(line);
process.exit(results.some((l) => l.startsWith("FAIL")) ? 1 : 0);
