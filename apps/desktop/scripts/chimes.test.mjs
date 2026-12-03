// Unit tests for src/chimes.ts: which core events chime (owner, 1 Dec).
// Run from the repo root: node --test apps/desktop/scripts/chimes.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { Chimes } from "../src/chimes.ts";

const T = "2026-12-01T12:00:00Z";
const msg = (over = {}) => ({ type: "messageChanged", message: { id: "a1", peer: "ZS6XYZ", direction: "in", body: "hi", createdUtc: T, receivedUtc: T, state: "received", seq: 1, ...over } });
const station = (over = {}) => ({ callsign: "ZS6XYZ", lastHeardUtc: T, source: "cq", grid: null, caps: null, count: 1, favourite: false, snr: null, bandwidth: null, freq: null, band: null, offsetHz: null, name: null, qth: null, status: null, ...over });

test("a received message chimes once; our own messages never", () => {
  const c = new Chimes();
  assert.equal(c.fromEvent(msg()), "message");
  assert.equal(c.fromEvent(msg()), null, "the same message again");
  assert.equal(c.fromEvent(msg({ id: "a2", direction: "out", state: "queued" })), null, "our own message is not a received one");
});

test("a station heard chimes for each new hearing, not for its S/N arriving", () => {
  const c = new Chimes();
  assert.equal(c.fromEvent({ type: "heard", station: station() }), "heard");
  assert.equal(c.fromEvent({ type: "heardUpdated", station: station({ snr: { value: 4, source: "x", atUtc: T, ageMs: null } }) }), null);
  assert.equal(c.fromEvent({ type: "heardUpdated", station: station({ lastHeardUtc: "2026-12-01T12:05:00Z", source: "beacon" }) }), "heard");
  assert.equal(c.fromEvent({ type: "heard", station: station({ callsign: "SIM1", source: "session" }) }), null, "a session is not a hearing");
  assert.equal(c.fromEvent({ type: "heard", station: station({ callsign: "FAV", lastHeardUtc: null, source: null }) }), null, "a favourite never heard");
});

test("our message chimes once when it is delivered, not when it is queued or failed", () => {
  const c = new Chimes();
  const m = (state) => ({ type: "messageChanged", message: { id: 5, peer: "ZS6XYZ", direction: "out", state, text: "hi", atUtc: T } });
  assert.equal(c.fromEvent(m("queued")), null);
  assert.equal(c.fromEvent(m("awaiting_receipt")), null);
  assert.equal(c.fromEvent(m("delivered")), "delivered");
  assert.equal(c.fromEvent(m("delivered")), null, "the same one again");
  assert.equal(c.fromEvent(m("failed")), null);
});

test("a broadcast heard chimes once, a received file once when complete", () => {
  const c = new Chimes();
  const b = { id: 7, callsign: "ZR1ABC", message: "net", atUtc: T, snr: null, mode: null, freq: null, band: null };
  assert.equal(c.fromEvent({ type: "broadcastHeard", broadcast: b }), "broadcast");
  assert.equal(c.fromEvent({ type: "broadcastHeard", broadcast: { ...b, mode: "500" } }), null);
  const f = { id: "f1", direction: "in", peer: "ZS6XYZ", originalName: "a.txt", savedName: null, size: 1, wireSize: 1, state: "receiving", bytesDone: 0, etaS: null, reason: null, offerExpiresS: null, createdUtc: T };
  assert.equal(c.fromEvent({ type: "transfer", transfer: f }), null);
  assert.equal(c.fromEvent({ type: "transfer", transfer: { ...f, state: "complete" } }), "file");
  assert.equal(c.fromEvent({ type: "transfer", transfer: { ...f, state: "complete" } }), null);
  assert.equal(c.fromEvent({ type: "transfer", transfer: { ...f, id: "f2", direction: "out", state: "complete" } }), null, "a file we sent");
});

test("a new session chimes once; a failed call chimes", () => {
  const c = new Chimes();
  const s = { peer: "SIM1", direction: "outgoing", sinceUtc: T, peerApp: null, sessionId: "s1", bandwidth: "2300", caps: [], files: true, peerMaxFile: 0 };
  assert.equal(c.fromEvent({ type: "session", session: s }), "connected");
  assert.equal(c.fromEvent({ type: "session", session: s }), null);
  assert.equal(c.fromEvent({ type: "session", session: null }), null);
  assert.equal(c.fromEvent({ type: "session", session: { ...s, sessionId: "s2" } }), "connected");
  assert.equal(c.fromEvent({ type: "callFailed", peer: "SIM1", reason: "timeout" }), "failed");
  assert.equal(c.fromEvent({ type: "profilesChanged" }), null);
});
