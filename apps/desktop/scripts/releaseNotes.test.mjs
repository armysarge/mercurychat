// Unit tests for lab/release/release-notes.mjs: the text of a GitHub release.
// Run from the repo root: node --test apps/desktop/scripts/releaseNotes.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { buildInfo, notes, unreleasedSections } from "../../../lab/release/release-notes.mjs";

const CHANGELOG = `# Planning changes

## Unreleased: encryption key (first step)

- **Settings → Encryption:** a key.
- Nothing is encrypted yet.

## Unreleased: pre-beta audit fixes

- **A crash was removed.**

## 0.11 — 24 November 2026 (M5)

- Old news that must not be in the notes.
`;
const BUILD = "target=windows-x64\nhamlib_version=4.7.2\nmercury_version=v1.9.26\nmercury_commit=834d91bbd9380d93fdac29039cb1591a2d5d7859\n";

test("only the Unreleased sections are taken, in order, each with its bullets", () => {
  const s = unreleasedSections(CHANGELOG);
  assert.deepEqual(s.map((x) => x.title), ["encryption key (first step)", "pre-beta audit fixes"]);
  assert.match(s[0].body, /Nothing is encrypted yet/);
  assert.doesNotMatch(s.map((x) => x.body).join("\n"), /Old news/);
});

test("a changelog with nothing unreleased is refused: a release with no news is a mistake", () => {
  assert.throws(() => unreleasedSections("# Planning changes\n\n## 0.11 — old\n\n- x\n"), /Unreleased/);
});

test("the build file's key=value lines are read, comments and blanks ignored", () => {
  const b = buildInfo("# a comment\n\ntarget=windows-x64\nhamlib_version=4.7.2\nmercury_commit=abc\n");
  assert.equal(b.hamlib_version, "4.7.2");
  assert.equal(b.mercury_commit, "abc");
});

test("the notes carry the version, the honest caveats, the news, the modem versions and the checksum how-to", () => {
  const text = notes({ changelog: CHANGELOG, build: buildInfo(BUILD), version: "0.5.0-beta.1" });
  assert.match(text, /^# MercuryChat 0\.5\.0-beta\.1 \(beta\)/);
  assert.match(text, /not yet (been )?tested on the air beyond one radio/i);
  assert.match(text, /IC-7300/);
  assert.match(text, /not code-signed|unknown publisher/i, "the unsigned Windows installer is declared");
  assert.match(text, /existing modem/i, "the existing-modem limit is declared");
  assert.match(text, /rigctld[^.]*does not yet turn away/i, "the rigctld limit is declared");
  assert.match(text, /Hamlib has been told/i);
  assert.match(text, /built-in radio control/i, "the protected alternative is named");
  // The updater (U1): Windows installs, Linux is told; the version before it is updated by hand once.
  assert.match(text, /On Windows, MercuryChat updates itself from this version/, "the updater is declared");
  assert.match(text, /On Linux it tells you/);
  assert.match(text, /0\.5\.0-beta\.2 or older/);
  assert.doesNotMatch(text, /does not update itself/);
  assert.match(text, /in the clear unless you turn encryption on/i, "clear by default is declared");
  assert.match(text, /broadcasts always go out in the clear/i);
  assert.match(text, /may be illegal where you are/i);
  assert.match(text, /own Mercury must be 1\.9\.27 or newer/i);
  assert.match(text, /libsodium/, "what the modem is built with is named");
  assert.match(text, /### encryption key \(first step\)/);
  assert.match(text, /Nothing is encrypted yet/);
  assert.match(text, /Mercury v1\.9\.26/);
  assert.match(text, /834d91bbd938/);
  assert.match(text, /Hamlib 4\.7\.2/);
  assert.match(text, /sha256sum -c SHA256SUMS/);
  assert.match(text, /GPL-3\.0-or-later/);
  assert.doesNotMatch(text, /Old news/);
});

test("a build file without the modem versions is refused: the notes must not guess them", () => {
  assert.throws(() => notes({ changelog: CHANGELOG, build: buildInfo("target=windows-x64\n"), version: "0.5.0-beta.1" }), /mercury_version/);
});

test("the notes never use attribution lines or the words 'Generated with'", () => {
  const text = notes({ changelog: CHANGELOG, build: buildInfo(BUILD), version: "0.5.0-beta.1" });
  assert.doesNotMatch(text, /generated with|co-authored/i);
});
