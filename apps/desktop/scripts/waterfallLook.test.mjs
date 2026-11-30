// Unit tests for src/waterfallLook.ts: the waterfall's speed, colours,
// brightness and contrast (owner, 30 Nov). Run from the repo root:
// node --test apps/desktop/scripts/waterfallLook.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { adjust, DEFAULT_LOOK, PALETTES, paletteLut, readLook, rowEvery, SPEEDS } from "../src/waterfallLook.ts";

test("speeds: fast keeps every frame (5 a second), slower ones skip frames", () => {
  assert.deepEqual(SPEEDS, ["slow", "medium", "fast"]);
  assert.equal(rowEvery("fast"), 1);
  assert.equal(rowEvery("medium"), 2);
  assert.equal(rowEvery("slow"), 5);
  assert.equal(DEFAULT_LOOK.speed, "fast", "today's speed stays the default");
});

test("brightness and contrast: neutral leaves the level alone, always within 0 to 1", () => {
  for (const v of [0, 0.25, 0.5, 1]) assert.equal(adjust(v, 0, 1), v);
  assert.ok(adjust(0.3, 0.2, 1) > 0.3, "brighter lifts it");
  assert.ok(adjust(0.3, -0.2, 1) < 0.3, "darker lowers it");
  assert.ok(adjust(0.6, 0, 2) > 0.6 && adjust(0.4, 0, 2) < 0.4, "more contrast spreads around the middle");
  assert.equal(adjust(0.9, 0.5, 3), 1);
  assert.equal(adjust(0.1, -0.5, 3), 0);
});

test("every palette has 256 colours, from its first stop to its last", () => {
  assert.ok(PALETTES.includes("theme") && PALETTES.length >= 4);
  const lut = paletteLut("greyscale", [0, 0, 0], [255, 255, 255]);
  assert.equal(lut.length, 256 * 3);
  assert.deepEqual([...lut.slice(0, 3)], [0, 0, 0]);
  assert.deepEqual([...lut.slice(255 * 3)], [255, 255, 255]);
  // The theme palette runs between the theme's two waterfall colours.
  const theme = paletteLut("theme", [10, 20, 30], [200, 210, 220]);
  assert.deepEqual([...theme.slice(0, 3)], [10, 20, 30]);
  assert.deepEqual([...theme.slice(255 * 3)], [200, 210, 220]);
  for (const p of PALETTES) assert.equal(paletteLut(p, [0, 0, 0], [1, 1, 1]).length, 768, p);
});

test("a stored look is read back, and anything unknown falls back to the default", () => {
  assert.deepEqual(readLook(null), DEFAULT_LOOK);
  assert.deepEqual(readLook("not json"), DEFAULT_LOOK);
  const got = readLook(JSON.stringify({ speed: "slow", palette: "heat", brightness: 0.2, contrast: 1.5 }));
  assert.deepEqual(got, { speed: "slow", palette: "heat", brightness: 0.2, contrast: 1.5 });
  const bad = readLook(JSON.stringify({ speed: "warp", palette: "plaid", brightness: 9, contrast: -1 }));
  assert.equal(bad.speed, DEFAULT_LOOK.speed);
  assert.equal(bad.palette, DEFAULT_LOOK.palette);
  assert.equal(bad.brightness, 0.5, "kept within range");
  assert.equal(bad.contrast, 0.5, "kept within range");
});
