// Unit tests for src/channelWait.ts: the clocks the waiting line and Ignore
// busy show, and what the On air panel's Now cell says (wait-for-clear
// design, 7 Dec 2026). Run from the repo root:
// node --test apps/desktop/scripts/channelWait.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { clock, gapLeft, ignoreLeft, nowCell, waited } from "../src/channelWait.ts";

test("clock: m:ss, and h:mm:ss from an hour; never negative", () => {
  assert.equal(clock(0), "0:00");
  assert.equal(clock(61_000), "1:01");
  assert.equal(clock(3_661_000), "1:01:01");
  assert.equal(clock(-5), "0:00");
  assert.equal(clock(59_999), "0:59", "whole seconds, rounded down");
});

test("waited: since the wait began", () => {
  const now = Date.parse("2026-12-07T10:00:42.000Z");
  const w = { what: "cq", peer: null, sinceUtc: "2026-12-07T10:00:00.000Z", givesUpUtc: "2026-12-07T10:02:00.000Z" };
  assert.equal(waited(w, now), "0:42");
});

test("ignoreLeft: the time left, or null when off or over", () => {
  const now = Date.parse("2026-12-07T10:00:00.000Z");
  assert.equal(ignoreLeft(null, now), null);
  assert.equal(ignoreLeft("2026-12-07T09:59:00.000Z", now), null, "a past time is over");
  assert.equal(ignoreLeft("2026-12-07T10:01:58.000Z", now), "1:58");
  assert.equal(ignoreLeft("2026-12-07T10:00:00.400Z", now), "0:01", "a part second still left shows as one");
});

test("gapLeft: a broadcast's gap as m:ss, or empty once it may go (send gaps)", () => {
  const end = Date.parse("2026-12-07T10:30:00.000Z");
  const at = (msBefore) => gapLeft("2026-12-07T10:30:00.000Z", end - msBefore);
  assert.equal(gapLeft(null, end), "", "none of that kind yet");
  assert.equal(gapLeft(undefined, end), "");
  assert.equal(at(0), "", "at the end exactly it may go (Review Focus 1)");
  assert.equal(at(-5), "", "after the end");
  assert.equal(at(1), "0:01", "a part second still left shows as one");
  assert.equal(at(60_000), "1:00");
  assert.equal(at(30 * 60_000), "30:00");
  assert.equal(at(60 * 60_000), "60:00", "minutes, never hours: the longest beacon interval");
});

test("nowCell: transmitting, then waiting, busy, connected, listening", () => {
  const base = { transmitting: false, waiting: false, channel: "clear", connected: false };
  assert.equal(nowCell({ ...base, transmitting: true, waiting: true, channel: "busy", connected: true }), "tx");
  assert.equal(nowCell({ ...base, waiting: true, channel: "busy", connected: true }), "waiting");
  assert.equal(nowCell({ ...base, channel: "busy", connected: true }), "busy");
  assert.equal(nowCell({ ...base, connected: true }), "connected");
  assert.equal(nowCell(base), "listening");
  assert.equal(nowCell({ ...base, channel: "off" }), "listening", "Off is not busy");
});
