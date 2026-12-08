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

test("fifteen steps with a conversation, fourteen without", () => {
  const withChat = tourSteps(true).map((s) => s.id);
  assert.deepEqual(withChat, ["welcome", "station", "frequency", "answering", "cq", "beacons", "broadcast", "onAir", "heard", "call", "compose", "chats", "map", "more", "done"]);
  const without = tourSteps(false).map((s) => s.id);
  assert.deepEqual(without, ["welcome", "station", "frequency", "answering", "cq", "beacons", "broadcast", "onAir", "heard", "startChat", "chats", "map", "more", "done"]);
  assert.equal(new Set(withChat).size, withChat.length);
  assert.equal(tourSteps(true).find((s) => s.id === "frequency").strip, true);
  assert.ok(tourSteps(true).filter((s) => s.id !== "frequency").every((s) => !s.strip));
  assert.equal(tourSteps(true)[0].target, null);
  assert.equal(tourSteps(true).at(-1).target, null);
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
