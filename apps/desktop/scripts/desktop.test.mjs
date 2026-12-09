// Unit tests for src/desktop.ts: Settings → This computer and the tray's
// tooltip (A1, start with the computer and the tray, 9 Dec 2026).
// Run from the repo root: node --test apps/desktop/scripts/desktop.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { normalise, trayTooltip } from "../src/desktop.ts";

test("a background start needs the sign-in start", () => {
  assert.deepEqual(normalise({ startWithComputer: false, background: true, closeToTray: true }), {
    startWithComputer: false,
    background: false,
    closeToTray: true,
  });
  assert.deepEqual(normalise({ startWithComputer: true, background: true, closeToTray: false }), {
    startWithComputer: true,
    background: true,
    closeToTray: false,
  });
});

test("the tooltip names the app, the station and its mode", () => {
  assert.equal(trayTooltip(null, "No station"), "MercuryChat");
  assert.equal(trayTooltip("ZS6ABC", "Answering calls"), "MercuryChat · ZS6ABC · Answering calls");
});

test("the tooltip is cut to 200 characters", () => {
  assert.equal(trayTooltip("ZS6ABC", "x".repeat(300)).length, 200);
  assert.equal([...trayTooltip("ZS6ABC", "é".repeat(300))].length, 200);
});
