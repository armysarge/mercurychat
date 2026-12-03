// Unit tests for src/map/maidenhead.ts.
// Run from the repo root: node --test apps/desktop/scripts/maidenhead.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { gridLabels, gridLines, latLonToLocator, locatorToLatLon, validLocator } from "../src/map/maidenhead.ts";

const near = (a, b, eps = 1e-9) => assert.ok(Math.abs(a - b) < eps, `${a} vs ${b}`);

test("known_locators_give_their_centres", () => {
  // FN31 is Connecticut: 72-74 W, 41-42 N.
  const fn31 = locatorToLatLon("FN31");
  near(fn31.lon, -73); near(fn31.lat, 41.5);
  // JO62 (Berlin area): 12-14 E, 52-53 N.
  const jo62 = locatorToLatLon("JO62");
  near(jo62.lon, 13); near(jo62.lat, 52.5);
  // KG33 (Johannesburg area): 26-28 E, 26-27 S.
  const kg33 = locatorToLatLon("KG33");
  near(kg33.lon, 27); near(kg33.lat, -26.5);
});

test("six_and_eight_character_locators_are_finer", () => {
  const a = locatorToLatLon("JO62kn");
  assert.ok(Math.abs(a.lon - 13) < 1 && Math.abs(a.lat - 52.5) < 0.5);
  const b = locatorToLatLon("JO62kn55");
  assert.ok(Math.abs(b.lon - a.lon) < 2 / 24 && Math.abs(b.lat - a.lat) < 1 / 24);
  near(locatorToLatLon("AA00").lon, -179); near(locatorToLatLon("AA00").lat, -89.5);
  near(locatorToLatLon("RR99").lon, 179); near(locatorToLatLon("RR99").lat, 89.5);
});

test("letters_are_case_insensitive_and_bad_input_is_refused", () => {
  assert.deepEqual(locatorToLatLon("jo62KN"), locatorToLatLon("JO62kn"));
  for (const bad of ["", "FN3", "FN31x", "SS11", "FN3a", "FN31zz", "FN31kn5", "hello"]) {
    assert.equal(validLocator(bad), false, bad);
    assert.equal(locatorToLatLon(bad), null, bad);
  }
});

test("a_point_gives_its_four_character_locator", () => {
  assert.equal(latLonToLocator(41.5, -73), "FN31");
  assert.equal(latLonToLocator(52.5, 13), "JO62");
  assert.equal(latLonToLocator(-90, -180), "AA00");
  assert.equal(latLonToLocator(90, 180), "RR99");
});

test("fields_are_drawn_far_out_and_squares_close_in", () => {
  const world = gridLines(-180, 180, -90, 90);
  assert.equal(world.lon.length, 19);
  assert.equal(world.lat.length, 19);
  assert.ok(world.lon.every((l) => l.major));
  const europe = gridLines(-10, 30, 35, 60);
  assert.ok(europe.lon.length > 19 && europe.lon.some((l) => !l.major) && europe.lon.some((l) => l.major));
  assert.equal(gridLabels(-180, 180, -90, 90).length, 18 * 18);
  assert.equal(gridLabels(-10, 30, 35, 60).length, 0, "squares are not labelled while too many are in view");
  const near = gridLabels(10, 20, 45, 50);
  assert.ok(near.length > 0 && near.every((l) => l.text.length === 4));
});
