#!/usr/bin/env bash
# Creates a DRAFT pre-release on GitHub from a built release folder (the
# workflow's `package` job lays it out). It never publishes: the owner reads the
# draft and presses Publish. Refuses when the tag is not v<folder version>, when
# any version in the repository differs, when the tag already has a release, or
# when the installer is missing.
#   GH_TOKEN=... bash lab/release/publish-draft.sh <release folder>/<version> <tag>
# Tests: bash lab/release/test-publish-draft.sh (a stub `gh`, no network).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=${RELEASE_ROOT:-$(cd "$here/../.." && pwd)}
dir=${1:?usage: publish-draft.sh <release folder>/<version> <tag>}
tag=${2:?usage: publish-draft.sh <release folder>/<version> <tag>}
fail() { echo "FAIL $*" >&2; exit 1; }

version=$(basename "$dir")
[ "$tag" = "v$version" ] || fail "the tag $tag is not v$version (the release folder's version)"

# Every version in the repository must be the one being released.
for f in src-tauri/tauri.conf.json package.json apps/desktop/package.json; do
  v=$(node -p "require(process.argv[1]).version" "$root/$f")
  [ "$v" = "$version" ] || fail "$f says version $v, not $version"
done
cargo=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)
[ "$cargo" = "$version" ] || fail "Cargo.toml says version $cargo, not $version"

# What a release needs to contain.
exe="MercuryChat_${version}_x64-setup.exe"
[ -f "$dir/$exe" ] || fail "the Windows installer $exe is not in $dir"
# Its signature, made with the owner's updater key (U1): without it no copy of
# MercuryChat would take this version as an update.
[ -f "$dir/$exe.sig" ] || fail "the installer's signature $exe.sig is not in $dir"
for f in THIRD-PARTY.md LICENSE BUILD-windows-x64.txt BUILD-linux-amd64.txt; do
  [ -f "$dir/$f" ] || fail "$f is not in $dir"
done
ls "$dir"/linux-amd64/*.deb >/dev/null 2>&1 || fail "no .deb in $dir/linux-amd64"
ls "$dir"/arch/*.pkg.tar.zst >/dev/null 2>&1 || fail "no Arch package in $dir/arch"
ls "$dir"/source/* >/dev/null 2>&1 || fail "no sources in $dir/source"

# A tag that already has a release, draft or published, is never touched.
if gh release list --limit 200 --json tagName --jq '.[].tagName' | grep -qx "$tag"; then
  fail "a release for $tag already exists (draft or published); nothing was changed"
fi

# The assets, flat, with a checksum file that verifies them where they land.
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp "$dir/$exe" "$dir/$exe.sig" "$dir"/linux-amd64/*.deb "$dir"/arch/*.pkg.tar.zst "$dir"/source/* \
   "$dir/THIRD-PARTY.md" "$dir/LICENSE" "$stage/"
# The BUILD-*.txt files stay in the workflow artifact (the notes below read them); they are not release assets.
# GitHub rewrites any character outside letters, digits, dot, dash and underscore in an
# asset's name (the "~" of a Debian beta version becomes "."), so the files get those names
# here, before the checksums are made: SHA256SUMS must name what can be downloaded.
for f in "$stage"/*; do
  name=$(basename "$f"); safe=$(printf '%s' "$name" | tr -c 'A-Za-z0-9._
-' '.')
  [ "$name" = "$safe" ] || mv -- "$f" "$stage/$safe"
done
# A SHA256SUMS copied in from the package must not be listed in the new one (it could never verify).
rm -f "$stage/SHA256SUMS"
( cd "$stage" && sha256sum -- * > "$stage.sums" && mv "$stage.sums" SHA256SUMS )

notes="$stage.notes.md"
node "$here/release-notes.mjs" "$root/CHANGELOG.md" "$dir/BUILD-windows-x64.txt" "$version" > "$notes"

# Pre-release while the version has a suffix or is below 1.0.
pre=()
case "$version" in 0.*|*-*) pre=(--prerelease) ;; esac

gh release create "$tag" "$stage"/* \
  --draft "${pre[@]}" \
  --target "${GITHUB_SHA:-$(git -C "$root" rev-parse HEAD)}" \
  --title "MercuryChat $version (beta)" \
  --notes-file "$notes"
rm -f "$notes"
echo "A DRAFT release for $tag was created. Read it on GitHub, then press Publish yourself."
