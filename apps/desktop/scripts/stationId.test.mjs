// Unit tests for src/stationId.ts: when the station ID notice shows during a
// link, and the time it reads (station-id design, 8 Dec 2026). Run from the
// repo root: node --test apps/desktop/scripts/stationId.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { NOTICE_AFTER_MS, idNotice } from "../src/stationId.ts";

const start = "2026-12-08T10:00:00.000Z";
const after = (ms) => idNotice(start, Date.parse(start) + ms);
const MIN = 60_000;

test("no start, or one that does not parse, hides it", () => {
  const hidden = { show: false, elapsed: "" };
  assert.deepEqual(idNotice(null, Date.parse(start)), hidden);
  assert.deepEqual(idNotice("garbage", Date.parse(start)), hidden);
  assert.deepEqual(idNotice("", Date.parse(start)), hidden);
});

test("it shows from 9 minutes, and reads m:ss", () => {
  assert.equal(NOTICE_AFTER_MS, 9 * MIN);
  assert.equal(after(8 * MIN + 59_000).show, false);
  assert.deepEqual(after(9 * MIN), { show: true, elapsed: "9:00" });
  assert.deepEqual(after(9 * MIN + 12_000), { show: true, elapsed: "9:12" });
});

test("from an hour it reads h:mm:ss", () => {
  assert.deepEqual(after(61 * MIN + 5_000), { show: true, elapsed: "1:01:05" });
});

test("a link across midnight UTC counts on", () => {
  const late = "2026-12-08T23:58:00.000Z";
  assert.deepEqual(idNotice(late, Date.parse(late) + 10 * MIN), { show: true, elapsed: "10:00" });
});

test("a start ahead of the clock hides it", () => {
  assert.deepEqual(after(-5_000), { show: false, elapsed: "0:00" });
});
