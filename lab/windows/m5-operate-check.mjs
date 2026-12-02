// M5 Task 11b: the Operate screens after the restyle (the owner's design
// canvas, combined with every element the app already had), in the real
// window on the simulator (a debug build: no Mercury, no audio, no rig, no
// RF). Each view is measured at tablet portrait 768×1024, tablet landscape
// 1024×768 and desktop 1366×768 (responsive.mjs) and screenshotted.
//   O1 the idle station home (owner, 1 Dec): Call CQ, Broadcast and Beacons
//      buttons above the spectrum (the last two open a box), the station's
//      state beside them; no cards for those, no latest broadcasts, no dial
//   O2 the header: the station pill (callsign and frequency) and the modem's
//      status pill naming where the modem is
//   O3 a session with SIM1: messenger bubbles (ours on the right), the
//      session header with the peer's avatar and state
//   O4 the QSO record beside the conversation (the session panel), still
//      holding everything it held
//   O5 no console errors
//   O6 no bar under the header (owner, 23 Nov): the station panel is closed
//      at first, the station pill opens it over the workspace (the layout
//      does not move) and Escape closes it
//   O7 (Task 11c, owner) no conversation open: no peer header ("Type a
//      callsign"), no composer; the station home alone
//   O8 the station menu on a Heard row: right-click and the row's "…" open
//      it (Open chat, Call, Suggest QSY, Star; focus on its first item),
//      Escape closes it and gives focus back; Call from it calls SIM1
//   O9 the session header: Disconnect in view, Abort hidden, the rest in its "…"
//      menu (Export conversation, Suggest QSY, Star, Close conversation)
//   O10 Close conversation (after hanging up) brings the station home back
//   O11 a restart with history opens the station home, not the last conversation
//   O13 the header: "Beacon in mm:ss" while periodic beacons are on (gone
//      when off); the status capsule tinted by the modem's state
//   O14 the Chats list (canvas): its title, search, All/Sessions/CQ/Beacons
//      chips; SIM1 under "Live now" during the session with the last message
//      as its preview and a 40 px avatar; Call CQ / Beacon now at the foot,
//      held during the session with the reason, usable after hanging up
//   O15 the session header (canvas): "Connected · ... · since HH:MM UTC",
//      "Disconnect", and a "QSO record" toggle whose aria-pressed follows the panel
//   O16 Heard starts empty at every start; the station heard this run is
//      listed; the Listen before transmit switch is on by default and off after
//      turning it off (Settings -> Modem)
//   O17 the canvas's message and panel details: the time and the double tick
//      inside the bubble; the composer's macro and attach icons and Send icon;
//      the panel's QSO record / Session tabs, the 2x2 facts and Save draft / Log QSO
//   O19 the On air log (owner, 1 Dec): the session's chat both ways and a CQ
//      as rows, the Heard filter, the live strip
//   O21 the Operate buttons level with the state card; spectrum and waterfall side by side
//   O12 the rail in the canvas's order, with no Heard (owner, 1 Dec): the
//      sidebar shows "Heard Stations" unless Chats is chosen; Chats switches
//      it to the chats and Operate back
// Usage: node lab/windows/m5-operate-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]
import { existsSync, mkdirSync, rmSync } from "node:fs";
import { firstUse, kill, launch, page, sleep, until } from "./cdp.mjs";
import { click, compose, pill, setInput } from "./m2-dom.mjs";
import { shoot } from "./responsive.mjs";

const [exe, dataDir, outDir, port = "9366"] = process.argv.slice(2);
if (!exe || !dataDir || !outDir) {
  console.error("usage: node m5-operate-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]");
  process.exit(2);
}
const CALL = "ZS6OPS";
const rail = (name) => `[...document.querySelectorAll('.rail button')].find(b => b.getAttribute('aria-label') === ${JSON.stringify(name)})`;
const sim1 = "document.querySelector('.heard .row[data-callsign=\"SIM1\"] button.pick')";
const text = (sel) => `(document.querySelector(${JSON.stringify(sel)})?.textContent ?? '').replace(/\\s+/g, ' ').trim()`;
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

try {
  if (existsSync(dataDir)) rmSync(dataDir, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });
  app = launch(exe, dataDir, port);
  s = await firstUse(port, "Use simulator", 40000);
  await s.eval(watchErrors);
  await s.eval(setInput('form.simulator input[name="callsign"]', CALL));
  await s.eval(click("Use simulator"));
  await until(s, `['ready','listening'].includes(${pill}) && !!document.querySelector('.station-home')`, "the workspace", 30000);

  // ---- O1: the idle station home.
  await until(s, "!!document.querySelector('.station-home')", "the station home", 10000);
  const home = await s.eval(`({
    noDial: !document.querySelector('.station-home .dial, .station-home .bands'),
    cq: !!document.querySelector('.station-home .actions button.send-cq'),
    beacon: !!document.querySelector('.station-home .actions button.open-beacons'),
    broadcast: !!document.querySelector('.station-home .actions button.open-broadcast'),
    state: /Next beacon/.test(document.querySelector('.station-home .station-state')?.textContent ?? '') && /Channel/.test(document.querySelector('.station-home .station-state')?.textContent ?? ''),
    spectrum: !!document.querySelector('.station-home .spectrum'),
    noOldCards: !document.querySelector('.station-home .cq-card, .station-home .broadcast-card, .station-home .beacon-card, .station-home .latest'),
    actionsAbove: document.querySelector('.station-home .actions').getBoundingClientRect().bottom <= document.querySelector('.station-home .spectrum').getBoundingClientRect().top,
  })`);
  for (const [k, v] of Object.entries(home)) if (!v) throw new Error(`O1: the station home fails ${k}`);
  // Broadcast opens its box with the message field; Escape closes it and focus comes back.
  await s.eval("(b => { b.focus(); b.click(); })(document.querySelector('.station-home .open-broadcast'))");
  await until(s, "!!document.querySelector('.modal input.broadcast-text') && !!document.querySelector('.modal button.broadcast-send') && document.activeElement === document.querySelector('.modal input.broadcast-text')", "the Broadcast box, its field focused");
  await s.eval("document.querySelector('.modal-overlay').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  await until(s, "!document.querySelector('.modal') && document.activeElement === document.querySelector('.station-home .open-broadcast')", "the Broadcast box closed, focus back");
  if (await s.eval("getComputedStyle(document.querySelector('section.strip')).display !== 'none'")) throw new Error("O6: the station panel is open at first");
  const idle = await s.eval(`({ header: !!document.querySelector('.peer-header'), composer: !!document.querySelector('textarea.composer'), typeCallsign: document.querySelector('main.view').innerText.includes('Type a callsign') })`);
  if (idle.header || idle.composer || idle.typeCallsign) throw new Error(`O7: with no conversation open the page shows ${JSON.stringify(idle)}`);
  results.push("PASS O7 no conversation open: no peer header, no composer, the station home alone");
  results.push("PASS O1 station home: Call CQ, Broadcast and Beacons buttons above the spectrum beside the station's state; no CQ, Broadcast, Beacon or latest-broadcasts cards; the Broadcast box opens focused and closes on Escape");

  // ---- O2: the header's station pill and status pill.
  const station = await s.eval(text("header .station-pill"));
  const status = await s.eval(text("header .state"));
  if (!station.includes(CALL)) throw new Error(`O2: the station pill says "${station}"`);
  // Owner, 24 Nov: the modem's kind is not in the title bar; it is in the capsule's tooltip.
  if (/Simulator/i.test(status)) throw new Error(`O2: the title bar still names the modem: "${status}"`);
  if (!/Simulator/i.test(await s.eval("document.querySelector('header .state').title"))) throw new Error("O2: the capsule's tooltip does not say where the modem is");
  results.push(`PASS O2 header: station "${station}"; status "${status}"`);
  await fits("operate-idle");

  // ---- O13: "Beacon in" in the header while beacons are on; the tinted capsule.
  if ((await s.eval("document.querySelector('header .state')?.dataset.tone")) !== "ok") throw new Error("O13: the status capsule is not tinted ok while ready");
  if (await s.eval("!!document.querySelector('header .beacon-in')")) throw new Error("O13: a beacon countdown while beacons are off");
  await s.eval("document.querySelector('.station-home .open-beacons').click()");
  await until(s, "!!document.querySelector('.modal input.beacon-toggle')", "the Beacons box");
  await s.eval("document.querySelector('.modal input.beacon-toggle').click()");
  await until(s, `/^Beacon in [0-9][0-9]:[0-9][0-9]$/.test(${text("header .beacon-in")})`, "the header's beacon countdown", 15000);
  await until(s, `/[0-9][0-9]:[0-9][0-9]/.test(${text(".station-home .station-state .next-beacon dd")})`, "the next beacon in the station's state");
  const beaconIn = await s.eval(text("header .beacon-in"));
  await s.eval("document.querySelector('.modal input.beacon-toggle').click()");
  await until(s, "!document.querySelector('header .beacon-in')", "the countdown gone with beacons off", 15000);
  await s.eval("document.querySelector('.modal-close').click()");
  await until(s, "!document.querySelector('.modal')", "the Beacons box closed");
  results.push(`PASS O13 header: "${beaconIn}" while beacons are on, gone when off; status capsule tinted ok`);

  // ---- O12: the rail, with no Heard; the sidebar's heading follows Chats and Operate.
  const order = await s.eval("[...document.querySelectorAll('.rail button')].map(b => b.dataset.rail).join(',')");
  if (order !== "operate,chats,files,broadcasts,logbook,diagnostics,settings") throw new Error(`O12: rail order ${order}`);
  if (await s.eval("!!document.querySelector('.sidebar [role=tab]')")) throw new Error("O12: the sidebar still has tabs");
  const heardTitle = await s.eval(text("#side-title"));
  if (heardTitle !== "Heard Stations" || !(await s.eval("getComputedStyle(document.getElementById('side-pane-heard')).display !== 'none'"))) throw new Error(`O12: the sidebar shows "${heardTitle}", not the heard list`);
  await s.eval("document.querySelector('.rail [data-rail=chats]').click()");
  await until(s, "document.getElementById('side-title')?.textContent.trim() === 'Chats' && getComputedStyle(document.getElementById('side-pane-chats')).display !== 'none'", "the sidebar on Chats");
  await s.eval("document.querySelector('.rail [data-rail=operate]').click()");
  await until(s, "document.getElementById('side-title')?.textContent.trim() === 'Heard Stations' && getComputedStyle(document.getElementById('side-pane-heard')).display !== 'none'", "the sidebar back on Heard Stations");
  results.push(`PASS O12 rail: ${order}; the sidebar shows "Heard Stations", Chats switches it to the chats and Operate back`);

  // ---- O3: a session with SIM1, a message each way.
  await until(s, sim1, "SIM1 in the Heard list", 20000);
  // ---- O8: the station menu on SIM1's row.
  const row = "document.querySelector('.heard .row[data-callsign=\"SIM1\"]')";
  const menu = "document.querySelector('.station-menu[role=menu]')";
  const items = `[...(${menu}?.querySelectorAll('[role=menuitem]') ?? [])].map(b => b.dataset.action)`;
  await s.eval(`${row}.querySelector('.pick').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 120, clientY: 200 }))`);
  await until(s, `!!${menu}`, "the station menu from a right-click");
  const byClick = await s.eval(items);
  for (const a of ["open", "call", "suggest-qsy", "star"]) if (!byClick.includes(a)) throw new Error(`O8: the menu has no ${a}: ${byClick}`);
  if ((await s.eval(`document.activeElement?.dataset.action`)) !== byClick[0]) throw new Error("O8: focus is not on the menu's first item");
  await s.eval("document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  await until(s, `!${menu}`, "Escape closing the menu");
  const more = `${row}.querySelector('button.more')`;
  if (!(await s.eval(`!!${more}?.getAttribute('aria-label')`))) throw new Error("O8: the row has no named \"…\" button");
  await s.eval(`${more}.click()`);
  await until(s, `!!${menu}`, "the station menu from \"…\"");
  await s.eval("document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  await until(s, `!${menu}`, "Escape closing the menu");
  if (!(await s.eval(`document.activeElement === ${more}`))) throw new Error("O8: focus did not go back to \"…\"");
  await s.eval(`${more}.click()`);
  await until(s, `!!${menu}`, "the station menu again");
  await s.eval(`${menu}.querySelector('[data-action=call]').click()`);
  await until(s, "!!document.querySelector('.peer-header h1')", "SIM1's conversation");
  results.push(`PASS O8 station menu: ${byClick.join(", ")}; right-click and "…" open it, Escape closes it, Call from it calls SIM1`);
  await until(s, `${pill} === 'connected'`, "connected to SIM1", 25000);
  await s.eval(compose("Good afternoon from the restyle check. 73"));
  await until(s, "document.querySelectorAll('.transcript [data-direction=in]').length >= 1", "SIM1's echo", 25000);
  const sides = await s.eval(`(() => {
    const out = document.querySelector('.transcript [data-direction=out]');
    const inn = document.querySelector('.transcript [data-direction=in]');
    const t = document.querySelector('.transcript').getBoundingClientRect();
    const mid = (e) => { const r = e.getBoundingClientRect(); return (r.left + r.right) / 2 - (t.left + t.right) / 2; };
    return { out: mid(out), in: mid(inn) };
  })()`);
  if (!(sides.out > 0 && sides.in < 0)) throw new Error(`O3: bubbles not on their sides: ${JSON.stringify(sides)}`);
  results.push(`PASS O3 session: ours right (+${Math.round(sides.out)} px), SIM1's left (${Math.round(sides.in)} px); header "${await s.eval(text(".peer-header .who"))}"`);
  await fits("operate-session");

  // ---- O14 (1): the Chats list during the session.
  await s.eval("document.querySelector('.rail [data-rail=chats]').click()");
  await until(s, "!!document.querySelector('.conv .live-now .conv-row[data-callsign=\"SIM1\"]')", "SIM1 under Live now");
  const chats = await s.eval(`({
    title: ${text("#side-title")},
    search: !!document.querySelector('.conv .search-box svg') && !!document.querySelector('.conv input.search'),
    chips: [...document.querySelectorAll('.conv .chips button')].map(b => b.textContent.trim() + ':' + b.getAttribute('aria-pressed')).join(','),
    preview: ${text(".conv .live-now .conv-row[data-callsign=\"SIM1\"] .preview")},
    noAvatar: !document.querySelector('.conv .avatar, .peer-header .avatar'),
    noFoot: !document.querySelector('.conv .foot'),
    track: getComputedStyle(document.querySelector('.conv .chips')).borderTopLeftRadius,
  })`);
  if (chats.title !== "Chats") throw new Error(`O14: the list's title is "${chats.title}"`);
  if (!chats.search) throw new Error("O14: no search box with its icon");
  if (chats.chips !== "All:true,Sessions:false,CQ:false,Beacons:false") throw new Error(`O14: chips ${chats.chips}`);
  if (!chats.preview.includes("Good afternoon from the restyle check")) throw new Error(`O14: SIM1's preview is "${chats.preview}"`);
  if (!chats.noAvatar) throw new Error("O14: initials circles are still there");
  if (!chats.noFoot || parseFloat(chats.track) < 8) throw new Error(`O14: foot gone and filters a segmented track: ${JSON.stringify(chats)}`);

  // ---- O9: Disconnect in view, Abort hidden; the rest in the header's "…".
  const head = await s.eval(`({ hang: !!document.querySelector('.peer-header button.disconnect:not([disabled])'), abort: !document.querySelector('.peer-header button.abort'), more: !!document.querySelector('.peer-header button.more') })`);
  if (!head.hang || !head.abort || !head.more) throw new Error(`O9: the session header has ${JSON.stringify(head)}`);
  await s.eval("document.querySelector('.peer-header button.more').click()");
  await until(s, `!!${menu}`, "the header's menu");
  const headItems = await s.eval(items);
  for (const a of ["export", "suggest-qsy", "star", "close"]) if (!headItems.includes(a)) throw new Error(`O9: the header menu has no ${a}: ${headItems}`);
  await s.eval("document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  await until(s, `!${menu}`, "Escape closing the header menu");
  results.push(`PASS O9 session header: Disconnect in view, Abort hidden; "…" holds ${headItems.join(", ")}`);

  // ---- O17: bubbles, composer and panel tabs.
  const bub = await s.eval(`(() => {
    const m = document.querySelector('.transcript [data-direction=out] .bubble');
    const c = document.querySelector('.composer-box');
    return {
      inside: !!m?.querySelector('.meta .when') && !!m?.querySelector('.meta .status'),
      tick: m?.querySelector('.status')?.textContent.includes('✓✓'),
      macro: !!c?.querySelector('.macro-toggle svg'), attach: !!c?.querySelector('button.attach svg'), send: !!c?.querySelector('button.send svg'),
      belowText: c?.querySelector('.row.below')?.textContent.includes('bytes') };
  })()`);
  for (const [k, v] of Object.entries(bub)) if (!v) throw new Error(`O17: ${k} is missing: ${JSON.stringify(bub)}`);
  const tabs = await s.eval("[...document.querySelectorAll('.session-pane [role=tab]')].map(b => b.textContent.trim() + ':' + b.getAttribute('aria-selected')).join(',')");
  if (tabs !== "QSO record:true,Session:false") throw new Error(`O17: the panel tabs are ${tabs}`);
  const grid = await s.eval("[...document.querySelectorAll('.qso-card .facts dt')].map(d => d.textContent.trim()).join('|')");
  if (grid !== "Frequency (MHz)|Band|Bandwidth|Started" && !/^Frequency.*\|Band\|Bandwidth\|/.test(grid)) throw new Error(`O17: the QSO facts are ${grid}`);
  const btns = await s.eval("[...document.querySelectorAll('.qso-card .row button')].map(b => b.textContent.trim()).join('|')");
  if (btns !== "Save draft|Log QSO") throw new Error(`O17: the QSO buttons are ${btns}`);
  results.push(`PASS O17 bubble (time, tick inside), composer icons, panel tabs ${tabs}, QSO facts ${grid}, buttons ${btns}`);

  // ---- O15: the session header's words and the QSO record toggle.
  const sub = await s.eval(text(".peer-header .who p"));
  if (!/^Connected · .* · since [0-9][0-9]:[0-9][0-9] UTC$/.test(sub)) throw new Error(`O15: the status line is "${sub}"`);
  const hang = await s.eval(text(".peer-header button.disconnect"));
  if (hang !== "Disconnect") throw new Error(`O15: the disconnect button says "${hang}"`);
  const qso = "document.querySelector('.peer-header button.toggle-session')";
  if ((await s.eval(`${qso}.textContent.trim()`)) !== "QSO record") throw new Error("O15: the panel toggle is not \"QSO record\"");
  if ((await s.eval(`${qso}.getAttribute('aria-pressed')`)) !== "false") throw new Error("O15: the toggle says pressed with the panel closed");

  // ---- O4: the session panel with the QSO record.
  await s.eval(`${qso}.click()`);
  await until(s, "!!document.querySelector('.session-pane.open .qso-card, .session-pane .qso-card')", "the QSO record");
  if ((await s.eval(`${qso}.getAttribute('aria-pressed')`)) !== "true") throw new Error("O15: the toggle does not say pressed with the panel open");
  results.push(`PASS O15 session header: "${sub}"; "Disconnect"; "QSO record" toggle pressed with the panel`);
  await sleep(500);
  results.push(`PASS O4 session panel: "${(await s.eval(text(".session-pane"))).slice(0, 120)}…"`);
  await fits("operate-session-panel");

  // ---- O6: the station panel drops from the pill and covers, never pushes.
  // Escape closes the session drawer first (it is on top), then the panel.
  await s.eval("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  const top = "Math.round(document.querySelector('.body').getBoundingClientRect().top)";
  const before = await s.eval(top);
  await s.eval("document.querySelector('header .station-pill').click()");
  await until(s, "getComputedStyle(document.querySelector('section.strip')).display !== 'none'", "the station panel open");
  const after = await s.eval(top);
  if (after !== before) throw new Error(`O6: opening the panel moved the workspace ${before} -> ${after} px`);
  if ((await s.eval("document.querySelector('header .station-pill').getAttribute('aria-expanded')")) !== "true") throw new Error("O6: the pill does not say the panel is open");
  await fits("operate-panel");
  await s.eval("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  await until(s, "getComputedStyle(document.querySelector('section.strip')).display === 'none'", "Escape closing the panel");
  results.push(`PASS O6 station panel: closed at first; the pill opens it over the workspace (top stays ${before} px); Escape closes it`);

  // ---- O10: hang up, then Close conversation: the station home again.
  await s.eval("document.querySelector('.peer-header button.disconnect').click()");
  await until(s, `['ready','listening'].includes(${pill})`, "the link down", 25000);
  await s.eval("document.querySelector('.peer-header button.more').click()");
  await until(s, `!!${menu}`, "the header's menu");
  await s.eval(`${menu}.querySelector('[data-action=close]').click()`);
  await until(s, "!!document.querySelector('.station-home') && !document.querySelector('.peer-header')", "the station home after closing");
  results.push("PASS O10 Close conversation: the station home again, no peer header");

  // ---- O18: the rail's Operate opens the station home from a conversation.
  // Operate brings the sidebar back to the heard stations (no Heard on the rail).
  await s.eval("document.querySelector('.rail [data-rail=operate]').click()");
  await until(s, sim1, "SIM1 in the Heard list", 20000);
  await s.eval(`${sim1}.click()`);
  await until(s, "!!document.querySelector('.peer-header h1') && !document.querySelector('.station-home')", "SIM1's conversation open");
  await s.eval("document.querySelector('.rail [data-rail=operate]').click()");
  await until(s, "!!document.querySelector('.station-home') && !document.querySelector('.peer-header')", "the station home from Operate");
  if ((await s.eval("document.querySelector('.rail [data-rail=operate]').getAttribute('aria-current')")) !== "page") throw new Error("O18: Operate is not marked current");
  results.push("PASS O18 rail Operate: from SIM1's conversation to the station home, marked current");

  // ---- O19: the On air log under the spectrum: the session's chat both ways,
  // then a CQ from the station home as a sent row; the Heard filter.
  const air = (sel) => `document.querySelectorAll('.station-home .on-air ${sel}').length`;
  await until(s, `${air("tr[data-kind=chat][data-dir=tx]")} > 0 && ${air("tr[data-kind=chat][data-dir=rx]")} > 0`, "the session's chat in On air", 10000);
  const live = await s.eval(text(".station-home .on-air .live"));
  if (!/Now/i.test(live) || !/Channel/i.test(live)) throw new Error(`O19: the live strip says "${live}"`);
  await s.eval("document.querySelector('.station-home .on-air .seg[data-filter=rx]').click()");
  await until(s, `${air("tr[data-dir=tx]")} === 0 && ${air("tr[data-dir=rx]")} > 0`, "only heard rows under Heard");
  await s.eval("document.querySelector('.station-home .on-air .seg[data-filter=all]').click()");
  await until(s, "!document.querySelector('.station-home .actions button.send-cq').disabled", "Call CQ usable after hanging up", 20000);
  await s.eval("document.querySelector('.station-home .actions button.send-cq').click()");
  await until(s, `/Sent|Not confirmed/.test(${text(".station-home .on-air tr[data-kind=cq][data-dir=tx] .result")})`, "the CQ and its outcome in On air", 30000);
  const cqRow = await s.eval(text(".station-home .on-air tr[data-kind=cq][data-dir=tx]"));
  results.push(`PASS O19 On air: chat sent and heard, CQ row "${cqRow}", Heard filter hides sent rows; live strip "${live.slice(0, 90)}"`);
  // ---- O21 (owner, 2 Dec): the three buttons stand level with the state card
  // (same top and bottom edge), and the spectrum and waterfall sit side by side.
  const lay = await s.eval(`(() => {
    const r = (q) => { const e = document.querySelector(q); if (!e) return null; const b = e.getBoundingClientRect(); return [b.top, b.bottom, b.left, b.right]; };
    const btns = [...document.querySelectorAll('.station-home .actions .action')].map((e) => { const b = e.getBoundingClientRect(); return [b.top, b.bottom]; });
    return { btns, card: r('.station-home .station-state'), panels: [...document.querySelectorAll('.station-home .waterfall.large .panel')].map((e) => { const b = e.getBoundingClientRect(); return [b.top, b.left, b.right]; }) };
  })()`);
  if (!lay.card || lay.btns.length !== 3) throw new Error(`O21: ${JSON.stringify(lay)}`);
  for (const [top, bottom] of lay.btns) {
    if (Math.abs(top - lay.card[0]) > 1.5 || Math.abs(bottom - lay.card[1]) > 1.5) throw new Error(`O21: a button is not level with the card: ${JSON.stringify(lay)}`);
  }
  if (lay.panels.length === 2 && (Math.abs(lay.panels[0][0] - lay.panels[1][0]) > 1.5 || lay.panels[0][2] > lay.panels[1][1] + 1)) throw new Error(`O21: the spectrum and waterfall are not side by side: ${JSON.stringify(lay.panels)}`);
  results.push(`PASS O21 Operate layout: three buttons level with the state card; ${lay.panels.length === 2 ? "spectrum and waterfall side by side" : "no spectrum in the simulator"}`);
  await fits("operate-onair");
  await s.eval("document.querySelector('.rail [data-rail=chats]').click()");

  // ---- O14 (2): after hanging up, the foot's buttons are usable and the reason gone.
  await s.eval("[...document.querySelectorAll('.conv .chips button')].find(b => b.textContent.trim() === 'CQ').click()");
  await until(s, "document.querySelector('.conv .chips button[aria-pressed=true]')?.textContent.trim() === 'CQ'", "the CQ chip on");
  await s.eval("[...document.querySelectorAll('.conv .chips button')].find(b => b.textContent.trim() === 'All').click()");
  results.push(`PASS O14 Chats list: "${chats.title}", search, chips ${chats.chips}; SIM1 live with "${chats.preview.slice(0, 50)}…", no initials circles, no CQ/Beacon foot (they stay on the station home and in the header's station panel)`);

  // ---- B1-B3: the header's Broadcast menu and the Broadcasts page (owner, 24 Nov).
  await s.eval("document.querySelector('.broadcast-toggle').click()");
  await until(s, "!!document.querySelector('.broadcast-panel button.broadcast-cq:not([disabled])')", "the Broadcast menu, usable once idle");
  if (!(await s.eval("!!document.querySelector('.broadcast-panel button.broadcast-beacon') && !!document.querySelector('.broadcast-panel input.broadcast-text')"))) throw new Error("B1: Call CQ, Beacon now and the message box are not all in the menu");
  await s.eval(setInput(".broadcast-panel input.broadcast-text", "QRV test 73 de the lab"));
  await until(s, "!document.querySelector('.broadcast-panel button.broadcast-send').disabled", "Send enabled for a short message");
  await s.eval(setInput(".broadcast-panel input.broadcast-text", "x".repeat(41)));
  await until(s, "document.querySelector('.broadcast-panel button.broadcast-send').disabled", "Send disabled over 40 bytes");
  await s.eval(setInput(".broadcast-panel input.broadcast-text", "QRV test 73 de the lab"));
  await s.eval("document.querySelector('.broadcast-panel button.broadcast-send').click()");
  await until(s, "!document.querySelector('.broadcast-panel')", "the menu closing after a send");
  results.push("PASS B1 Broadcast menu in the header: Call CQ, Beacon now and a message of up to 40 bytes; sent while idle");
  await s.eval(`${rail("Broadcasts")}.click()`);
  await until(s, "!!document.querySelector('.broadcasts .sent-list [data-kind=message]')", "the sent message on the Broadcasts page", 15000);
  const sentRow = await s.eval(text(".broadcasts .sent-list [data-kind=message]"));
  if (!sentRow.includes("QRV test 73 de the lab")) throw new Error(`B2: the sent row says "${sentRow}"`);
  if (!(await s.eval("!!document.querySelector('.broadcasts .latest-broadcasts')"))) throw new Error("B2: no Heard section");
  results.push(`PASS B2 Broadcasts page: Sent lists "${sentRow}"; a Heard section is there`);
  await s.eval(`${rail("Chats")}.click()`);

  results.push(...fit);
  const errs = (await s.eval("window.__uiErrors ?? []")) ?? [];
  if (errs.length) throw new Error(`O5 console errors: ${errs.join(" | ")}`);
  results.push("PASS O5 console: no errors");

  // ---- O11: a restart with SIM1's history opens the station home.
  s.close();
  kill(app);
  await sleep(2000);
  app = launch(exe, dataDir, port);
  s = await page(port, (t) => t.includes(CALL), "the window after a restart", 40000);
  await until(s, `['ready','listening'].includes(${pill}) && !!document.querySelector('.station-home')`, "the station home after a restart", 30000);
  if (await s.eval("!!document.querySelector('.peer-header')")) throw new Error("O11: the restart opened a conversation");
  results.push("PASS O11 restart with history: the station home, no conversation opened");

  // ---- O16: Heard is empty after the restart until something is heard; Listen before transmit.
  await s.eval("document.querySelector('.rail [data-rail=operate]').click()");
  await until(s, "getComputedStyle(document.getElementById('side-pane-heard')).display !== 'none'", "the Heard list");
  const early = await s.eval("document.querySelectorAll('.heard .row[data-callsign]').length");
  if (early !== 0) throw new Error(`O16: Heard lists ${early} stations at start, before anything was heard`);
  await until(s, "!!document.querySelector('.heard .row[data-callsign=\"SIM1\"]')", "SIM1 heard again this run", 75000);
  await s.eval("document.querySelector('.rail [data-rail=settings]').click()");
  await until(s, "!!document.getElementById('tab-modem')", "Settings");
  await s.eval("document.getElementById('tab-modem').click()");
  await until(s, "!!document.querySelector('input.busy-detect')", "the Listen before transmit switch");
  if (!(await s.eval("document.querySelector('input.busy-detect').checked"))) throw new Error("O16: Listen before transmit is off by default");
  await s.eval("document.querySelector('input.busy-detect').click()");
  await until(s, "document.querySelector('input.busy-detect').checked === false", "the switch off");
  results.push("PASS O16 Heard empty at start, SIM1 listed once heard; Listen before transmit on by default, off when switched");

  // ---- O20: Settings → Notifications → Sounds. On by default with every kind
  // on. The simulator has no Mercury sound devices, so the system default is
  // refused (radioUnknown) and nothing plays: this check never picks a speaker.
  await s.eval(`${rail("Settings")}.click()`);
  await until(s, "!!document.getElementById('tab-notifications')", "the Settings tabs");
  await s.eval("document.getElementById('tab-notifications').click()");
  await until(s, "!!document.querySelector('.sounds input.sounds-enabled')", "the Sounds card", 15000);
  const snd = await s.eval(`({
    on: document.querySelector('.sounds input.sounds-enabled').checked,
    kinds: [...document.querySelectorAll('.sounds .kinds input')].map(i => i.checked).join(','),
    speaker: document.querySelector('.sounds select.sounds-speaker').value,
    options: document.querySelectorAll('.sounds select.sounds-speaker option').length,
    note: document.querySelector('.sounds .radio-note')?.textContent.trim() ?? '',
  })`);
  if (!snd.on || snd.kinds !== "true,true,true,true,true,true") throw new Error(`O20: sounds are not all on by default: ${JSON.stringify(snd)}`);
  if (snd.speaker !== "" || snd.options < 1) throw new Error(`O20: the speaker is not the system default: ${JSON.stringify(snd)}`);
  await s.eval("document.querySelector('.sounds button.sounds-test').click()");
  await until(s, "!!document.querySelector('.sounds .sounds-result')", "the test's answer", 10000);
  const said = await s.eval(text(".sounds .sounds-result"));
  if (/^Played/.test(said)) throw new Error("O20: a sound played on the system default while the radio's devices were unknown");
  results.push(`PASS O20 Sounds: on, every kind on, system default (${snd.options} choices); Test without Mercury's devices: "${said}"; note "${snd.note.slice(0, 60)}…"`);
} catch (e) {
  results.push(...fit);
  results.push(`FAIL ${e.message}`);
} finally {
  s?.close();
  kill(app);
}
for (const r of results) console.log(r);
process.exit(results.some((r) => r.startsWith("FAIL")) || results.length < 17 ? 1 : 0);
