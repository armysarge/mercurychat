// The text of a GitHub release: what is new (the CHANGELOG's "Unreleased"
// sections, which all ship in the release being built), the honest limits, the
// modem versions inside it and how to check the download. Pure functions, so
// node can test them (apps/desktop/scripts/releaseNotes.test.mjs); the command
// line prints the notes for lab/release/publish-draft.sh:
//   node lab/release/release-notes.mjs <CHANGELOG.md> <BUILD-windows-x64.txt> <version>
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** The "## Unreleased: <title>" sections, in order, each with its body. */
export function unreleasedSections(changelog) {
  const sections = [];
  let current = null;
  for (const line of changelog.replace(/\r/g, "").split("\n")) {
    const heading = line.match(/^## (.*)$/);
    if (heading) {
      const title = heading[1].match(/^Unreleased:\s*(.+)$/);
      current = title ? { title: title[1].trim(), lines: [] } : null;
      if (current) sections.push(current);
    } else if (current) {
      current.lines.push(line);
    }
  }
  if (sections.length === 0) throw new Error("the CHANGELOG has no 'Unreleased' section: a release needs its news written first");
  return sections.map((s) => ({ title: s.title, body: s.lines.join("\n").trim() }));
}

/** A BUILD-*.txt file: key=value lines, `#` comments and blank lines ignored. */
export function buildInfo(text) {
  const info = {};
  for (const line of text.replace(/\r/g, "").split("\n")) {
    const m = line.match(/^([A-Za-z0-9_]+)=(.*)$/);
    if (m && !line.startsWith("#")) info[m[1]] = m[2].trim();
  }
  return info;
}

export function notes({ changelog, build, version }) {
  for (const key of ["mercury_version", "mercury_commit", "hamlib_version"]) {
    if (!build[key]) throw new Error(`the build file has no ${key}: the notes must not guess the modem versions`);
  }
  const news = unreleasedSections(changelog)
    .map((s) => `### ${s.title}\n\n${s.body}`)
    .join("\n\n");
  return `# MercuryChat ${version} (beta)

**This is a beta. MercuryChat has not yet been tested on the air beyond one radio (an Icom IC-7300).** Please try it, and tell us what happens, good or bad.

## Download

- **Windows:** \`MercuryChat_${version}_x64-setup.exe\`. This installer is not code-signed yet, so Windows may warn about an "unknown publisher": choose "More info", then "Run anyway", after you have checked the download (see below).
- **Debian and Ubuntu:** the \`.deb\` file.
- **Arch Linux:** the \`.pkg.tar.zst\` file.

**Updates:** On Windows, MercuryChat updates itself from this version. Once a day it asks GitHub whether a newer version is out (the request carries nothing about you), downloads it, and installs it when you press Install now or when you quit, and only while your station is idle. On Linux it tells you a new version is out. You can turn the daily check off under Settings → Updates. If you have 0.5.0-beta.2 or older, install this version by hand, once.

## What is new

${news}

## Known limits

- Only the Icom IC-7300 has been tried on a real radio. Other radios are written from their makers' manuals.
- Hamlib's \`rigctld\` (the program that controls most radios: the one inside MercuryChat, and the one you may run yourself) does not yet turn away commands sent by web pages. Hamlib has been told. MercuryChat's built-in radio control does turn them away. Until Hamlib changes this, close web pages you do not trust while you transmit through \`rigctld\`, or use the built-in radio control if your radio is on its list.
- If you use your own Mercury (an "existing modem"), our protection of the bundled Mercury does not apply to it. Keep it off a network.
- Messages and files go out in the clear unless you turn encryption on and have exchanged keys with the other station. CQ, beacons and broadcasts always go out in the clear. Encrypting amateur radio may be illegal where you are: it is in most countries.
- Keys are set up in MercuryChat for the built-in modem only. Your own Mercury must be 1.9.27 or newer (an older one is not asked to answer or place calls), and its keys are set up in its own settings.
- Encryption has not yet been tried on the air.
- The Windows installer is not code-signed yet.

## Inside this release

Mercury ${build.mercury_version} (${build.mercury_commit.slice(0, 12)}) and Hamlib ${build.hamlib_version}, built in; Mercury is built with libsodium${build.libsodium_version ? ` ${build.libsodium_version}` : ""} for encryption. The sources of all three, with our patches, are attached.

## Check your download

Put the files in one folder and run \`sha256sum -c SHA256SUMS\` (on Windows: \`certutil -hashfile <file> SHA256\` and compare with the line in \`SHA256SUMS\`). Licence: GPL-3.0-or-later. The licences of everything inside are in \`THIRD-PARTY.md\`.
`;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const [changelog, build, version] = process.argv.slice(2);
  if (!changelog || !build || !version) {
    console.error("usage: node release-notes.mjs <CHANGELOG.md> <BUILD-windows-x64.txt> <version>");
    process.exit(2);
  }
  process.stdout.write(notes({ changelog: readFileSync(changelog, "utf8"), build: buildInfo(readFileSync(build, "utf8")), version }));
}
