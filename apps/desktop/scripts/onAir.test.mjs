// Unit tests for src/onAir.ts: what is being transmitted to everyone right
// now, from the core's broadcast outcomes (owner, 30 Nov: one notice in one
// place, sends disabled meanwhile). Run from the repo root:
// node --test apps/desktop/scripts/onAir.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { isBusyRefusal, nextOnAir } from "../src/onAir.ts";

const submitted = { type: "submitted" };
const transmitted = { type: "transmitted" };
const notConfirmed = { type: "notConfirmed", reason: null };
const busy = { type: "refused", reason: "not sent: a broadcast is still being sent" };
const refusedOther = { type: "refused", reason: "not sent: Tune is on" };

test("a submitted broadcast is on air until its own outcome", () => {
  let on = nextOnAir(null, "cq", submitted);
  assert.equal(on, "cq");
  on = nextOnAir(on, "beacon", busy);
  assert.equal(on, "cq", "a refusal of another send leaves it on air");
  on = nextOnAir(on, "beacon", notConfirmed);
  assert.equal(on, "cq", "another kind's outcome does not end it");
  assert.equal(nextOnAir(on, "cq", transmitted), null);
  assert.equal(nextOnAir("message", "message", notConfirmed), null);
});

test("a refusal does not put anything on air", () => {
  assert.equal(nextOnAir(null, "beacon", refusedOther), null);
  assert.equal(nextOnAir(null, "beacon", busy), null);
});

test("the busy refusal is recognised, in an error text too", () => {
  assert.ok(isBusyRefusal(busy.reason));
  assert.ok(isBusyRefusal("That cannot be done right now: not sent: a broadcast is still being sent"));
  assert.ok(!isBusyRefusal(refusedOther.reason));
  assert.ok(!isBusyRefusal(""));
});
