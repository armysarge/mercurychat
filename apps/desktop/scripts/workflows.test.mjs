// The GitHub workflows get read access only, and run actions at exact commits:
// a tag can be moved to other code, a commit cannot.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

const dir = new URL("../../../.github/workflows/", import.meta.url);
const workflows = readdirSync(dir)
  .filter((f) => /\.ya?ml$/.test(f))
  .map((f) => [f, readFileSync(new URL(f, dir), "utf8").replace(/\r/g, "")]);

test("every workflow limits its token to reading the repository", () => {
  assert.ok(workflows.length > 0);
  for (const [name, text] of workflows) {
    const block = text.match(/^permissions:\n((?:[ \t]+.*\n)+)/m);
    assert.ok(block, `${name}: no top-level permissions block`);
    assert.equal(block[1].trim(), "contents: read", name);
    const overrides = text.match(/^\s*permissions\s*:/gm).length - 1;
    if (name === "pages.yml") {
      // The one exception: the Pages deploy job publishes the site.
      const job = text.match(/^ {4}permissions:\n((?: {6}.*\n)+)/m);
      assert.ok(job && overrides === 1, `${name}: only the deploy job may add permissions`);
      const granted = job[1].split("\n").map((l) => l.trim()).filter(Boolean);
      assert.deepEqual(granted, ["contents: read", "pages: write", "id-token: write"], name);
    } else if (name === "release.yml") {
      // The one other exception: the publish job creates a DRAFT release, only when asked.
      assert.equal(overrides, 1, `${name}: only the publish job may add permissions`);
      const job = text.match(/^ {2}publish:\n((?: {4}.*\n| *\n)+)/m);
      assert.ok(job, `${name}: no publish job`);
      const perms = job[1].match(/^ {4}permissions:\n((?: {6}.*\n)+)/m);
      assert.ok(perms, `${name}: the publish job has no permissions block`);
      assert.deepEqual(perms[1].split("\n").map((l) => l.trim()).filter(Boolean), ["contents: write"], name);
      assert.match(job[1], /^ {4}if: \$\{\{ inputs\.draft \}\}$/m, `${name}: the publish job must only run when "draft" is ticked`);
      assert.match(job[1], /publish-draft\.sh/, `${name}: the publish job must go through publish-draft.sh`);
      assert.doesNotMatch(job[1], /gh release (edit|delete)|draft=false/, `${name}: the publish job must never publish`);
    } else if (name === "updates.yml") {
      // The updater's latest.json (U1): one job writes it, when the owner publishes a release.
      assert.equal(overrides, 1, `${name}: only the latest-json job may add permissions`);
      const job = text.match(/^ {2}latest-json:\n((?: {4}.*\n| *\n)+)/m);
      assert.ok(job, `${name}: no latest-json job`);
      const perms = job[1].match(/^ {4}permissions:\n((?: {6}.*\n)+)/m);
      assert.deepEqual(perms?.[1].split("\n").map((l) => l.trim()).filter(Boolean), ["contents: write"], name);
    } else {
      assert.equal(overrides, 0, `${name}: a job overrides the permissions`);
    }
  }
});

test("every action is pinned to a full commit, with its version noted", () => {
  let seen = 0;
  for (const [name, text] of workflows) {
    for (const line of text.split("\n").filter((l) => /^\s*(-\s+)?uses:/.test(l))) {
      seen += 1;
      assert.match(line, /uses:\s+[\w.-]+\/[\w./-]+@[0-9a-f]{40}\s+# v\d+\.\d+\.\d+$/, `${name}: ${line.trim()}`);
    }
  }
  assert.ok(seen >= 5, `only ${seen} actions found`);
});

// The jobs that run cargo on the runner itself (not in a Docker image) use the
// Rust pinned in lab/docker/Dockerfile.app, as the Docker builds do, and not
// whatever version the runner happens to have.
test("jobs running cargo on the runner install the pinned Rust first", () => {
  const dockerfile = readFileSync(new URL("../../../lab/docker/Dockerfile.app", import.meta.url), "utf8");
  const pinned = dockerfile.match(/--default-toolchain (\d+\.\d+\.\d+)/)?.[1];
  assert.ok(pinned, "no --default-toolchain in Dockerfile.app");
  let checked = 0;
  for (const [name, text] of workflows) {
    const jobs = text.split(/^jobs:\n/m)[1] ?? "";
    for (const job of jobs.split(/^(?=  [\w-]+:\n)/m)) {
      const id = job.match(/^ {2}([\w-]+):/)?.[1];
      const lines = job.split("\n");
      const usesCargo = lines.findIndex((l) => /(^|[\s;&|(])cargo\s|scripts\/check\.sh/.test(l) && !/docker run/.test(l));
      if (!id || usesCargo < 0) continue;
      checked += 1;
      const pin = lines.findIndex((l) => l.includes("lab/docker/Dockerfile.app") && l.includes("--default-toolchain"));
      assert.ok(pin >= 0 && pin < usesCargo, `${name} ${id}: runs cargo without installing Rust ${pinned} first`);
      // The step reads the version out of the Dockerfile: its sed, run here.
      const sed = lines[pin].match(/sed -n '(s\/.*\/p)'/)?.[1];
      assert.equal(sed, "s/.*--default-toolchain \\([0-9][0-9.]*\\).*/\\1/p", `${name} ${id}: the version is not read as expected`);
      assert.ok(lines.slice(pin, usesCargo).some((l) => /rustup default "\$v"/.test(l)), `${name} ${id}: the pinned Rust is not made the default`);
    }
  }
  assert.ok(checked >= 2, `only ${checked} jobs run cargo`);
});

test("the draft script can only ever create a draft", () => {
  const script = readFileSync(new URL("../../../lab/release/publish-draft.sh", import.meta.url), "utf8");
  assert.match(script, /--draft/);
  assert.doesNotMatch(script, /gh release (edit|delete|upload)|draft=false|--latest|--discussion/, "it must not publish, edit or delete");
});

// The updater's channel (U1): latest.json is written only when the owner
// publishes a release (or names one by hand), through latest-json.mjs, into a
// fixed pre-release tagged "updates" that never becomes GitHub's latest.
test("updates.yml writes only latest.json, only for a published release", () => {
  const text = workflows.find(([n]) => n === "updates.yml")?.[1];
  assert.ok(text, "no updates.yml");
  assert.match(text, /^on:\n {2}release:\n {4}types: \[published\]\n {2}workflow_dispatch:\n/m, "on a published release, or by hand");
  assert.match(text, /^ {6}tag:\n/m, "by hand it is given a release tag");
  assert.match(text, /tag_name != 'updates'/, "the update channel's own release is never read as a version");
  assert.match(text, /lab\/release\/latest-json\.mjs/);
  const ghCalls = [...text.matchAll(/gh release (\w+)[^\n]*/g)].map((m) => m[0]);
  assert.deepEqual([...new Set(ghCalls.map((c) => c.split(" ")[2]))].sort(), ["create", "download", "upload", "view"], ghCalls.join(" | "));
  for (const c of ghCalls.filter((c) => / upload /.test(c))) assert.match(c, /^gh release upload updates "?[^ ]*latest\.json"? --clobber$/, c);
  for (const c of ghCalls.filter((c) => / create /.test(c))) {
    assert.match(c, /^gh release create updates /, c);
    assert.match(c, /--prerelease/, c);
    assert.match(c, /--latest=false/, c);
  }
  assert.doesNotMatch(text, /gh release (edit|delete)|draft=false/);
});

// The updater's signing key (U1) reaches only the step that builds the Windows installer.
test("the signing secrets are used only where the installer is built", () => {
  for (const [name, text] of workflows) {
    const uses = text.split("\n").filter((l) => /TAURI_SIGNING_PRIVATE_KEY/.test(l));
    if (name !== "release.yml") {
      assert.equal(uses.length, 0, `${name} must not use the signing key`);
      continue;
    }
    assert.deepEqual(uses.map((l) => l.trim()), [
      "TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}",
      "TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}",
    ]);
    const step = text.match(/- name: Build the Windows installer[^\n]*\n((?: {8}.*\n)+)/)?.[1] ?? "";
    assert.match(step, /TAURI_SIGNING_PRIVATE_KEY_PASSWORD/, "the build step has the key");
    assert.match(step, /createUpdaterArtifacts\\":true/, "and makes the installer's signature");
  }
});
