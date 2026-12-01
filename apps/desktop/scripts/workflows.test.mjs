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
