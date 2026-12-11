// Unit tests for src/tour.ts: the app tour's steps, when it is offered, what
// ends it, and where its spotlight and card go (app-tour design, 8 Dec 2026).
// Run from the repo root: node --test apps/desktop/scripts/tour.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { OFFER_KEY, bodyKey, linkCutsTour, nextIndex, placeCard, shouldOffer, spotlight, titleKey, tourSteps } from "../src/tour.ts";

const win = { w: 1366, h: 768 };
const base = { offered: false, setup: false, hasStation: true, idle: true, tourOpen: false };

test("the offer shows once, after setup, while idle", () => {
  assert.equal(OFFER_KEY, "mc.tourOffered");
  assert.equal(shouldOffer(base), true);
  for (const k of ["offered", "setup", "tourOpen"]) assert.equal(shouldOffer({ ...base, [k]: true }), false, k);
  for (const k of ["hasStation", "idle"]) assert.equal(shouldOffer({ ...base, [k]: false }), false, k);
});

test("a link ends the tour; idle states and waits do not", () => {
  for (const m of ["calling", "negotiating", "connected", "draining"]) assert.equal(linkCutsTour(m, false), true, m);
  for (const m of ["ready", "listening", "unavailable", "attaching", "faulted", "recovering"]) assert.equal(linkCutsTour(m, false), false, m);
  assert.equal(linkCutsTour("ready", true), true);
});

test("twenty steps with a conversation, seventeen without; broadcast before beacons", () => {
  const withChat = tourSteps(true).map((s) => s.id);
  assert.deepEqual(withChat, [
    "welcome", "station", "frequency", "profiles", "answering", "status", "encryption", "cq", "broadcast", "beacons",
    "onAir", "heard", "call", "compose", "qso", "chats", "map", "more", "settings", "done",
  ]);
  const without = tourSteps(false).map((s) => s.id);
  assert.deepEqual(without, [
    "welcome", "station", "frequency", "profiles", "answering", "status", "encryption", "cq", "broadcast", "beacons",
    "onAir", "heard", "chats", "map", "more", "settings", "done",
  ]);
  for (const list of [tourSteps(true), tourSteps(false)]) {
    const ids = list.map((s) => s.id);
    assert.equal(new Set(ids).size, ids.length, "no step twice");
    // Owner, 9 Dec: two steps in a row on the same control read as one step shown twice.
    list.slice(1).forEach((s, i) => {
      if (s.target) assert.notEqual(s.target, list[i].target, `${list[i].id} and ${s.id} point at the same control`);
    });
  }
  const strip = tourSteps(true).filter((s) => s.strip).map((s) => s.id);
  assert.deepEqual(strip, ["frequency", "profiles"], "the station panel is open for the frequency and the profile switch only");
  assert.equal(tourSteps(true)[0].target, null);
  assert.equal(tourSteps(true).at(-1).target, null);
});

test("a step whose control can be missing has a fallback that is there", () => {
  const byId = Object.fromEntries(tourSteps(true).map((s) => [s.id, s]));
  // The right panel is closed at narrow widths; encryption's switch shows once it is set up.
  assert.deepEqual([byId.qso.target, byId.qso.fallback], [".session-pane", ".toggle-session"]);
  assert.deepEqual([byId.encryption.target, byId.encryption.fallback], [".encryption-switch", '[data-rail="settings"]']);
  assert.equal(byId.heard.fallback, undefined);
});

test("every step's title and body exist in all four locales", () => {
  const get = (o, k) => k.split(".").reduce((x, p) => x?.[p], o);
  for (const l of ["en", "es", "fr", "pt-BR"]) {
    const j = JSON.parse(readFileSync(new URL(`../src/i18n/locales/${l}.json`, import.meta.url), "utf8"));
    for (const s of [...tourSteps(true), ...tourSteps(false)]) {
      for (const k of [titleKey(s.id), bodyKey(s.id)]) assert.equal(typeof get(j, k), "string", `${l} ${k}`);
    }
  }
});

test("the spotlight grows by its margin and stays in the window", () => {
  assert.deepEqual(spotlight({ x: 100, y: 100, w: 50, h: 20 }, 6, win), { x: 94, y: 94, w: 62, h: 32 });
  assert.deepEqual(spotlight({ x: 2, y: 0, w: 50, h: 20 }, 6, win), { x: 0, y: 0, w: 58, h: 26 });
});

test("the card goes right, then left, below, above, else centre, never over the spot", () => {
  const card = { w: 300, h: 160 };
  assert.equal(placeCard({ x: 100, y: 100, w: 80, h: 40 }, card, win, 12).side, "right");
  assert.equal(placeCard({ x: 1200, y: 100, w: 80, h: 40 }, card, win, 12).side, "left");
  assert.equal(placeCard({ x: 0, y: 50, w: 1366, h: 60 }, card, win, 12).side, "below");
  assert.equal(placeCard({ x: 0, y: 600, w: 1366, h: 100 }, card, win, 12).side, "above");
  assert.equal(placeCard({ x: 0, y: 0, w: 1366, h: 768 }, card, win, 12).side, "centre");
  const p = placeCard({ x: 100, y: 700, w: 80, h: 40 }, card, win, 12);
  assert.ok(p.y + card.h <= win.h && p.y >= 0, "clamped inside the window");
});

test("keys move through the steps and end it", () => {
  assert.equal(nextIndex(0, "ArrowRight", 3), 1);
  assert.equal(nextIndex(1, "Enter", 3), 2);
  assert.equal(nextIndex(2, "Enter", 3), "end");
  assert.equal(nextIndex(0, "ArrowLeft", 3), 0);
  assert.equal(nextIndex(2, "ArrowLeft", 3), 1);
  assert.equal(nextIndex(1, "Escape", 3), "end");
  assert.equal(nextIndex(1, "a", 3), null);
});

test("with asking off, the Heard and Call steps do not say Call asks first", () => {
  assert.equal(bodyKey("heard"), "tour.step.heard.body");
  assert.equal(bodyKey("call", true), "tour.step.call.body");
  assert.equal(bodyKey("heard", false), "tour.step.heard.bodyNoAsk");
  assert.equal(bodyKey("call", false), "tour.step.call.bodyNoAsk");
  assert.equal(bodyKey("compose", false), "tour.step.compose.body", "other steps have one wording");
  for (const l of ["en", "es", "fr", "pt-BR"]) {
    const j = JSON.parse(readFileSync(new URL(`../src/i18n/locales/${l}.json`, import.meta.url), "utf8"));
    for (const id of ["heard", "call"]) assert.equal(typeof j.tour.step[id].bodyNoAsk, "string", `${l} ${id}`);
  }
});
