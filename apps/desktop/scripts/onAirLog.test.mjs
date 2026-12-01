// Unit tests for src/onAirLog.ts: the On air log in Operate (owner, 1 Dec).
// Run from the repo root: node --test apps/desktop/scripts/onAirLog.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { AIR_MAX, OnAirLog, filterRows, pttText, snrText } from "../src/onAirLog.ts";

const T = "2026-12-01T12:00:00Z";

test("a broadcast opens a row when the modem takes it and closes on its outcome", () => {
  const l = new OnAirLog();
  l.broadcast("cq", { type: "submitted" }, T);
  assert.equal(l.rows.length, 1);
  assert.equal(l.rows[0].status, "sending");
  assert.equal(l.rows[0].dir, "tx");
  l.broadcast("cq", { type: "transmitted" }, T);
  assert.equal(l.rows[0].status, "sent");
});

test("a refused broadcast never went out and is not listed", () => {
  const l = new OnAirLog();
  l.broadcast("beacon", { type: "refused", reason: "busy" }, T);
  assert.equal(l.rows.length, 0);
});

test("not confirmed is said as such, never as sent", () => {
  const l = new OnAirLog();
  l.broadcast("beacon", { type: "submitted" }, T);
  l.broadcast("beacon", { type: "notConfirmed", reason: null }, T);
  assert.equal(l.rows[0].status, "notConfirmed");
});

test("PTT time counts toward the broadcast on air, and only that one", () => {
  const l = new OnAirLog();
  l.broadcast("cq", { type: "submitted" }, T);
  l.activity("ptt", "PTT on", 1000);
  l.activity("ptt", "PTT off", 7100);
  l.broadcast("cq", { type: "transmitted" }, T);
  assert.equal(l.rows[0].pttMs, 6100);
  // A key-up later (an ARQ session) is not put on the CQ.
  l.activity("ptt", "PTT on", 9000);
  l.activity("ptt", "PTT off", 9500);
  assert.equal(l.rows[0].pttMs, 6100);
  assert.equal(l.pttSince, null);
});

test("the broadcast message gets its text from the core's line", () => {
  const l = new OnAirLog();
  l.broadcast("message", { type: "submitted" }, T);
  l.broadcast("message", { type: "transmitted" }, T);
  l.activity("message", "Message sent: QRV on 20 m", 0);
  assert.equal(l.rows[0].kind, "broadcast");
  assert.equal(l.rows[0].text, "QRV on 20 m");
});

test("a chat message is one row that follows its state", () => {
  const l = new OnAirLog();
  const m = { id: "a1", peer: "ZS6XYZ", direction: "out", body: "hi", createdUtc: T, receivedUtc: null, state: "queued", seq: 1 };
  l.message(m, "2300");
  l.message({ ...m, state: "delivered" }, "2300");
  assert.equal(l.rows.length, 1);
  assert.equal(l.rows[0].status, "delivered");
  assert.equal(l.rows[0].mode, "2300");
  l.message({ ...m, direction: "in", state: "received", receivedUtc: T }, null);
  assert.equal(l.rows.length, 2);
  assert.equal(l.rows[0].dir, "rx");
});

test("a file shows its progress while it moves, and none once done", () => {
  const l = new OnAirLog();
  const v = { id: "f1", direction: "out", peer: "ZS6XYZ", originalName: "log.adi", savedName: null, size: 100, wireSize: 200, state: "sending", bytesDone: 50, etaS: null, reason: null, offerExpiresS: null, createdUtc: T };
  l.transfer(v, null);
  assert.equal(l.rows[0].progress, 25);
  l.transfer({ ...v, state: "complete", bytesDone: 200 }, null);
  assert.equal(l.rows.length, 1);
  assert.equal(l.rows[0].progress, null);
  assert.equal(l.rows[0].status, "complete");
});

test("heard CQs and beacons are rows; their S/N fills in later; sessions are not rows", () => {
  const l = new OnAirLog();
  const st = { callsign: "ZS6XYZ", lastHeardUtc: T, source: "cq", grid: null, caps: null, count: 1, favourite: false, snr: null, bandwidth: "500", freq: null, band: null, offsetHz: null, name: null, qth: null, status: null };
  l.heard(st);
  l.heard({ ...st, snr: { value: 5, source: "x", atUtc: T, ageMs: null } });
  assert.equal(l.rows.length, 1);
  assert.equal(l.rows[0].snrDb, 5);
  l.heard({ ...st, lastHeardUtc: "2026-12-01T12:05:00Z", source: "session" });
  assert.equal(l.rows.length, 1);
  l.heard({ ...st, lastHeardUtc: null, source: null });
  assert.equal(l.rows.length, 1);
});

test("a heard broadcast is one row, its S/N added when it comes", () => {
  const l = new OnAirLog();
  const b = { id: 7, callsign: "ZR1ABC", message: "net at 18:00", atUtc: T, snr: null, mode: null, freq: null, band: null };
  l.broadcastHeard(b);
  l.broadcastHeard({ ...b, snr: { value: -4, source: "x", atUtc: T, ageMs: null }, mode: "500" });
  assert.equal(l.rows.length, 1);
  assert.equal(l.rows[0].snrDb, -4);
  assert.equal(l.rows[0].mode, "500");
});

test("newest first, and the log keeps at most AIR_MAX rows", () => {
  const l = new OnAirLog();
  for (let i = 0; i < AIR_MAX + 5; i++) l.broadcastHeard({ id: i, callsign: "A", message: String(i), atUtc: T, snr: null, mode: null, freq: null, band: null });
  assert.equal(l.rows.length, AIR_MAX);
  assert.equal(l.rows[0].text, String(AIR_MAX + 4));
});

test("filters and number formats", () => {
  const l = new OnAirLog();
  l.broadcast("cq", { type: "submitted" }, T);
  l.broadcastHeard({ id: 1, callsign: "A", message: "x", atUtc: T, snr: null, mode: null, freq: null, band: null });
  assert.equal(filterRows(l.rows, "all").length, 2);
  assert.equal(filterRows(l.rows, "tx")[0].kind, "cq");
  assert.equal(filterRows(l.rows, "rx")[0].kind, "broadcast");
  assert.equal(snrText(7), "+7 dB");
  assert.equal(snrText(-4.4), "−4 dB");
  assert.equal(snrText(null), "");
  assert.equal(pttText(6100), "6.1 s");
  assert.equal(pttText(null), "");
});

test("clear starts afresh", () => {
  const l = new OnAirLog();
  l.broadcast("cq", { type: "submitted" }, T);
  l.activity("ptt", "PTT on", 0);
  l.clear();
  assert.equal(l.rows.length, 0);
  assert.equal(l.pttSince, null);
});
