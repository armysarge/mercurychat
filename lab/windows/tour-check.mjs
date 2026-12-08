// The app tour (app-tour design, 8 Dec 2026), in the real window on the
// simulator. A debug build: no Mercury, no audio, no rig, no RF.
//   T1 after setup the tour is offered once: "Take the tour" and "Not now";
//      Not now hides it and sets the flag; after a restart it is not offered
// Build first:
//   npm --prefix apps/desktop run build && cargo build -p mercurychat --features tauri/custom-protocol
// Usage: node lab/windows/tour-check.mjs <mercurychat.exe> <empty data dir> <png out dir> [port]
import { existsSync, mkdirSync, rmSync } from "node:fs";
import { firstUse, kill, launch, page, sleep, until } from "./cdp.mjs";
import { click, pill, setInput } from "./m2-dom.mjs";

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

const results = [];
let s;
let app;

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
  // The lab's WebView profile is kept per port between runs: start with the tour never offered.
  await s.eval("localStorage.removeItem('mc.tourOffered')");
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
