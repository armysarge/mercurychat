// Unit tests for lab/release/latest-json.mjs: the file the updater reads (U1),
// written when the owner publishes a release. Run from the repo root:
// node --test apps/desktop/scripts/latestJson.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { latestJson, newer } from "../../../lab/release/latest-json.mjs";

const input = {
  version: "0.5.0-beta.3",
  pubDate: "2026-12-12T09:00:00Z",
  windows: { signature: "dW50cnVzdGVk...c2ln" },
};

test("Tauri's format, pointing at the release's own files", () => {
  const j = latestJson(input);
  assert.deepEqual(Object.keys(j), ["version", "notes", "pub_date", "platforms"]);
  assert.equal(j.version, "0.5.0-beta.3");
  assert.equal(j.pub_date, "2026-12-12T09:00:00Z");
  assert.match(j.notes, /releases\/tag\/v0\.5\.0-beta\.3/);
  assert.deepEqual(j.platforms["windows-x86_64"], {
    url: "https://github.com/armysarge/mercurychat/releases/download/v0.5.0-beta.3/MercuryChat_0.5.0-beta.3_x64-setup.exe",
    signature: "dW50cnVzdGVk...c2ln",
  });
  // Linux is only told: its entry leads to the release page, never installed from.
  assert.deepEqual(j.platforms["linux-x86_64"], { url: "https://github.com/armysarge/mercurychat/releases/tag/v0.5.0-beta.3", signature: "" });
});

test("a tag's v and the signature file's line end are taken off", () => {
  const j = latestJson({ ...input, version: "v0.5.0-beta.3", windows: { signature: "abc\n" } });
  assert.equal(j.version, "0.5.0-beta.3");
  assert.equal(j.platforms["windows-x86_64"].signature, "abc");
});

test("a version that is not semver, or no Windows signature, is refused", () => {
  assert.throws(() => latestJson({ ...input, version: "updates" }), /not a version/);
  assert.throws(() => latestJson({ ...input, version: "0.5" }), /not a version/);
  assert.throws(() => latestJson({ ...input, windows: { signature: "" } }), /signature/);
  assert.throws(() => latestJson({ ...input, windows: {} }), /signature/);
  assert.throws(() => latestJson({ ...input, pubDate: "yesterday" }), /date/);
});

test("versions compare as semver, pre-releases before their release", () => {
  assert.equal(newer("0.5.0-beta.2", "0.5.0-beta.3"), true);
  assert.equal(newer("0.5.0-beta.9", "0.5.0-beta.10"), true);
  assert.equal(newer("0.5.0-beta.3", "0.5.0"), true);
  assert.equal(newer("0.5.0", "0.5.0-beta.3"), false);
  assert.equal(newer("0.5.0-beta.3", "0.5.0-beta.3"), false);
  assert.equal(newer("0.5.0-beta.3", "0.5.0-beta.2"), false);
  assert.equal(newer("0.5.0-alpha.1", "0.5.0-beta.1"), true);
  assert.equal(newer("0.5.0-beta", "0.5.0-beta.1"), true, "more fields sort after fewer");
  assert.equal(newer("0.9.0", "0.10.0"), true);
});
