// latest.json, the file MercuryChat's updater reads (U1, 9 Dec 2026), for a
// published release. .github/workflows/updates.yml runs it when the owner
// presses Publish, and uploads the result to the fixed "updates" release:
//   https://github.com/armysarge/mercurychat/releases/download/updates/latest.json
// Windows gets the release's installer and its signature (made with the
// owner's key by the release workflow); Linux only learns of the version, so
// its entry leads to the release page.
//   node lab/release/latest-json.mjs <version> <installer .sig file> <pub date> [current latest.json]
// With a current latest.json naming a newer version, nothing is written and
// it exits 3: publishing an older release never takes users back.
// Tests: node --test apps/desktop/scripts/latestJson.test.mjs
import { existsSync, readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const REPO = "https://github.com/armysarge/mercurychat";
const SEMVER = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/;

function parse(v) {
  const m = SEMVER.exec(String(v).replace(/^v/, ""));
  if (!m) throw new Error(`${JSON.stringify(v)} is not a version`);
  return { core: [Number(m[1]), Number(m[2]), Number(m[3])], pre: m[4] ? m[4].split(".") : [] };
}

/** Semantic-versioning order: a pre-release sorts before its release. */
export function newer(current, offered) {
  const a = parse(current);
  const b = parse(offered);
  for (let i = 0; i < 3; i++) if (a.core[i] !== b.core[i]) return b.core[i] > a.core[i];
  if (!a.pre.length || !b.pre.length) return a.pre.length > 0 && b.pre.length === 0;
  for (let i = 0; i < Math.max(a.pre.length, b.pre.length); i++) {
    const x = a.pre[i];
    const y = b.pre[i];
    if (x === undefined) return true;
    if (y === undefined) return false;
    if (x === y) continue;
    const nx = /^\d+$/.test(x);
    const ny = /^\d+$/.test(y);
    if (nx && ny) return Number(y) > Number(x);
    if (nx !== ny) return nx;
    return y > x;
  }
  return false;
}

export function latestJson({ version, pubDate, windows }) {
  const v = String(version).replace(/^v/, "");
  parse(v);
  if (Number.isNaN(Date.parse(pubDate)) || !/^\d{4}-\d\d-\d\dT/.test(pubDate)) throw new Error(`${JSON.stringify(pubDate)} is not a date`);
  const signature = (windows?.signature ?? "").trim();
  if (!signature) throw new Error("no Windows installer signature: the updater would refuse the installer");
  const page = `${REPO}/releases/tag/v${v}`;
  return {
    version: v,
    notes: `What is new: ${page}`,
    pub_date: pubDate,
    platforms: {
      "windows-x86_64": { url: `${REPO}/releases/download/v${v}/MercuryChat_${v}_x64-setup.exe`, signature },
      "linux-x86_64": { url: page, signature: "" },
    },
  };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const [version, sigFile, pubDate, currentFile] = process.argv.slice(2);
  if (!version || !sigFile || !pubDate) {
    console.error("usage: node latest-json.mjs <version> <installer .sig file> <pub date> [current latest.json]");
    process.exit(2);
  }
  if (currentFile && existsSync(currentFile)) {
    const current = JSON.parse(readFileSync(currentFile, "utf8")).version;
    if (current && newer(version, current)) {
      console.error(`latest.json already offers ${current}, newer than ${version}: left as it is`);
      process.exit(3);
    }
  }
  const json = latestJson({ version, pubDate, windows: { signature: readFileSync(sigFile, "utf8") } });
  process.stdout.write(`${JSON.stringify(json, null, 2)}\n`);
}
