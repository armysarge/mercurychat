// Unit tests for src/callConfirm.ts: asking before a call goes on the air
// (owner, 9 Dec 2026: "Confirm every Call"). Run from the repo root:
// node --test apps/desktop/scripts/callConfirm.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { confirmCall, confirmKeys, linkStarted } from "../src/callConfirm.ts";

/** The question's answer, and what the dialog was shown and what it stored. */
function deps(ask, answer) {
  const seen = { shown: [], stopped: 0 };
  return {
    seen,
    d: {
      ask: () => ask,
      show: async (q) => {
        seen.shown.push(q);
        return answer;
      },
      stopAsking: () => seen.stopped++,
    },
  };
}

test("with asking on, Call asks first and calls on yes", async () => {
  const { seen, d } = deps(true, { go: true, dontAsk: false });
  assert.equal(await confirmCall("call", "SIM1", d), true);
  assert.deepEqual(seen.shown, [{ kind: "call", peer: "SIM1" }]);
  assert.equal(seen.stopped, 0);
});

test("Cancel sends nothing, and its Don't ask again is not kept", async () => {
  const { seen, d } = deps(true, { go: false, dontAsk: true });
  assert.equal(await confirmCall("ping", "SIM1", d), false);
  assert.equal(seen.stopped, 0);
});

test("Call with Don't ask again stops the question", async () => {
  const { seen, d } = deps(true, { go: true, dontAsk: true });
  assert.equal(await confirmCall("call", "ZS6ABC", d), true);
  assert.equal(seen.stopped, 1);
});

test("with asking off, nothing is shown and the call goes", async () => {
  const { seen, d } = deps(false, { go: false, dontAsk: false });
  assert.equal(await confirmCall("call", "SIM1", d), true);
  assert.deepEqual(seen.shown, []);
});

test("a Ping is asked about in its own words", () => {
  const call = confirmKeys("call");
  const ping = confirmKeys("ping");
  assert.deepEqual(call, { title: "callConfirm.call.title", body: "callConfirm.call.body", go: "callConfirm.call.go" });
  assert.deepEqual(ping, { title: "callConfirm.ping.title", body: "callConfirm.ping.body", go: "callConfirm.ping.go" });
});

test("every locale has the question's words", () => {
  const keys = ["title", "body", "go"].flatMap((k) => [`call.${k}`, `ping.${k}`]).concat(["dontAsk", "cancel", "setting", "settingHint"]);
  for (const loc of ["en", "es", "fr", "pt-BR"]) {
    const d = JSON.parse(readFileSync(new URL(`../src/i18n/locales/${loc}.json`, import.meta.url), "utf8")).callConfirm;
    for (const k of keys) {
      const v = k.split(".").reduce((o, p) => o?.[p], d);
      assert.equal(typeof v, "string", `${loc} callConfirm.${k}`);
    }
    assert.match(d.call.title, /\{peer\}/, `${loc} call.title names the station`);
    assert.match(d.ping.title, /\{peer\}/, `${loc} ping.title names the station`);
  }
});

test("a link that starts closes the question; idle states do not", () => {
  for (const s of ["calling", "negotiating", "connected"]) assert.equal(linkStarted(s), true, s);
  for (const s of ["listening", "ready", "draining", "unavailable"]) assert.equal(linkStarted(s), false, s);
});
