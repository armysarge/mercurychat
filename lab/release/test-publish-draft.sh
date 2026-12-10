#!/usr/bin/env bash
# Tests publish-draft.sh with a stub `gh`: nothing reaches GitHub. It must only
# ever create a DRAFT pre-release, from files whose checksums verify, for a tag
# that matches every version in the repository and is not already a release.
#   bash lab/release/test-publish-draft.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failed=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; sed 's/^/     | /' "$work/out" 2>/dev/null; sed 's/^/     gh| /' "$work/gh.log" 2>/dev/null; failed=1; }

# A stand-in repository root.
root="$work/root"; mkdir -p "$root/src-tauri" "$root/apps/desktop"
for f in src-tauri/tauri.conf.json package.json apps/desktop/package.json; do echo '{"version":"0.5.0-beta.1"}' > "$root/$f"; done
printf '[workspace.package]\nversion = "0.5.0-beta.1"\n' > "$root/Cargo.toml"
printf '# Changes\n\n## Unreleased: a thing\n\n- It does a thing.\n\n## 0.1 old\n\n- old\n' > "$root/CHANGELOG.md"

# A stand-in release folder, as the workflow's package job lays it out.
rel="$work/rel/0.5.0-beta.1"; mkdir -p "$rel/linux-amd64" "$rel/arch" "$rel/source"
echo exe > "$rel/MercuryChat_0.5.0-beta.1_x64-setup.exe"
echo sig > "$rel/MercuryChat_0.5.0-beta.1_x64-setup.exe.sig"
echo deb > "$rel/linux-amd64/MercuryChat_0.5.0~beta.1_amd64.deb"
echo arch > "$rel/arch/mercurychat-0.5.0beta.1-1-x86_64.pkg.tar.zst"
echo tp > "$rel/THIRD-PARTY.md"; echo lic > "$rel/LICENSE"; echo ap > "$rel/approved-modem.txt"
echo old > "$rel/source/SHA256SUMS"; echo src > "$rel/source/mercurychat-0.5.0-beta.1-source.zip"; echo msrc > "$rel/source/mercury-v1.9.26-source.tar.gz"
printf 'target=linux-amd64\nmercury_version=v1.9.26\nmercury_commit=834d91bbd9380d93fdac29039cb1591a2d5d7859\nhamlib_version=4.7.2\n' > "$rel/BUILD-linux-amd64.txt"
cp "$rel/BUILD-linux-amd64.txt" "$rel/BUILD-windows-x64.txt"
( cd "$rel" && find . -type f ! -name SHA256SUMS | sort | xargs sha256sum > SHA256SUMS )

# The stub: records every call; `release list` answers with $FAKE_RELEASES; `release create` keeps what it was given.
mkdir -p "$work/bin"
cat > "$work/bin/gh" <<'STUB'
#!/usr/bin/env bash
echo "gh $*" >> "$GH_LOG"
case "$1 $2" in
  "release list") printf '%s' "${FAKE_RELEASES:-}" ;;
  "release create")
    mkdir -p "$GH_UPLOADED"
    shift 2
    while [ $# -gt 0 ]; do
      case "$1" in
        --notes-file) cp "$2" "$GH_UPLOADED/.notes.md"; shift 2 ;;
        --draft|--prerelease) shift ;;
        --target|--title) shift 2 ;;
        -*) shift ;;
        *) [ -f "$1" ] && cp "$1" "$GH_UPLOADED/"; shift ;;
      esac
    done ;;
esac
STUB
chmod +x "$work/bin/gh"

run() { # <tag> [release folder]
  : > "$work/gh.log"; rm -rf "$work/uploaded"
  env PATH="$work/bin:$PATH" GH_LOG="$work/gh.log" GH_UPLOADED="$work/uploaded" RELEASE_ROOT="$root" GITHUB_SHA=0123456789abcdef0123456789abcdef01234567 \
    bash "$here/publish-draft.sh" "${2:-$rel}" "$1" > "$work/out" 2>&1
}

# 1. The happy path: one draft pre-release, with the files, flat checksums and notes.
if run v0.5.0-beta.1 \
  && [ "$(grep -c '^gh release create' "$work/gh.log")" = 1 ] \
  && grep -q -- '--draft' "$work/gh.log" && grep -q -- '--prerelease' "$work/gh.log" \
  && grep -q 'v0.5.0-beta.1' "$work/gh.log" && grep -q -- '--target 0123456789abcdef' "$work/gh.log" \
  && ls "$work/uploaded" | grep -q '^MercuryChat_0.5.0-beta.1_x64-setup.exe$' \
  && ls "$work/uploaded" | grep -q '^MercuryChat_0.5.0-beta.1_x64-setup.exe.sig$' \
  && ls "$work/uploaded" | grep -q '\.deb$' && ls "$work/uploaded" | grep -q 'pkg.tar.zst$' \
  && ls "$work/uploaded" | grep -q 'source.zip$' && ls "$work/uploaded" | grep -q 'mercury-v1.9.26-source' \
  && ls "$work/uploaded" | grep -q '^SHA256SUMS$'; then ok "creates one draft pre-release with the installers, sources and checksums"; else bad "creates one draft pre-release with the installers, sources and checksums"; fi

# 2. The uploaded checksum file verifies the uploaded files, with no folder prefixes.
if ( cd "$work/uploaded" && ! grep -q '\./\|/' SHA256SUMS && sha256sum -c SHA256SUMS >/dev/null 2>&1 ); then ok "SHA256SUMS is flat and verifies every uploaded file"; else bad "SHA256SUMS is flat and verifies every uploaded file"; fi
if ! grep -q " SHA256SUMS$" "$work/uploaded/SHA256SUMS"; then ok "SHA256SUMS does not list itself"; else bad "SHA256SUMS does not list itself"; fi

# 2b. GitHub rewrites any character outside letters, digits, dot, dash and underscore in an
#     asset's name (a "~" becomes "."), so the names uploaded, and listed in SHA256SUMS, use
#     only those characters: otherwise the checksum file names a file that cannot be downloaded.
if ! ls "$work/uploaded" | grep -q '[^A-Za-z0-9._-]' && ! grep -q '[^A-Za-z0-9._ *-]' "$work/uploaded/SHA256SUMS"    && ls "$work/uploaded" | grep -q '^MercuryChat_0.5.0.beta.1_amd64.deb$' && ! ls "$work/uploaded" | grep -q '~'; then
  ok "asset names use only characters GitHub keeps, and SHA256SUMS lists those names"
else bad "asset names use only characters GitHub keeps, and SHA256SUMS lists those names"; fi

# 2c. approved-modem.txt is the build's own bookkeeping, not part of what users download.
if ! ls "$work/uploaded" | grep -q 'approved-modem' && ! grep -q 'approved-modem' "$work/uploaded/SHA256SUMS"; then
  ok "approved-modem.txt is not uploaded"
else bad "approved-modem.txt is not uploaded"; fi

# 3. The notes say what a release must say.
if grep -q 'MercuryChat 0.5.0-beta.1 (beta)' "$work/uploaded/.notes.md" && grep -q 'It does a thing' "$work/uploaded/.notes.md" && grep -q 'Mercury v1.9.26' "$work/uploaded/.notes.md"; then ok "the notes carry the version, the news and the modem versions"; else bad "the notes carry the version, the news and the modem versions"; fi

# 4. It never publishes, edits or deletes anything.
if ! grep -qE 'release (edit|delete|upload)|draft=false|--latest' "$work/gh.log"; then ok "it never publishes, edits or deletes a release"; else bad "it never publishes, edits or deletes a release"; fi

# 5. A tag that is not v<folder version> is refused before anything is created.
if ! run v0.5.0-beta.2 && ! grep -q '^gh release create' "$work/gh.log" && grep -qi 'not v0.5.0-beta.1' "$work/out"; then ok "a tag that does not match the release folder is refused"; else bad "a tag that does not match the release folder is refused"; fi

# 6. A version that differs in any file of the repository is refused.
for f in src-tauri/tauri.conf.json package.json apps/desktop/package.json; do
  cp "$root/$f" "$work/keep"; echo '{"version":"0.5.0-beta.2"}' > "$root/$f"
  if ! run v0.5.0-beta.1 && ! grep -q '^gh release create' "$work/gh.log" && grep -q "$f" "$work/out"; then ok "a different version in $f is refused"; else bad "a different version in $f is refused"; fi
  cp "$work/keep" "$root/$f"
done
cp "$root/Cargo.toml" "$work/keep"; printf '[workspace.package]\nversion = "0.5.0-beta.2"\n' > "$root/Cargo.toml"
if ! run v0.5.0-beta.1 && ! grep -q '^gh release create' "$work/gh.log" && grep -q 'Cargo.toml' "$work/out"; then ok "a different version in Cargo.toml is refused"; else bad "a different version in Cargo.toml is refused"; fi
cp "$work/keep" "$root/Cargo.toml"

# 7. A tag that already has a release (draft or published) is refused.
if ! FAKE_RELEASES=$'v0.4.0\nv0.5.0-beta.1\n' run v0.5.0-beta.1 && ! grep -q '^gh release create' "$work/gh.log" && grep -qi 'already' "$work/out"; then ok "a tag that already has a release is refused"; else bad "a tag that already has a release is refused"; fi

# 8. Without the installer's signature (U1) the updater could not take it: refused.
mv "$rel/MercuryChat_0.5.0-beta.1_x64-setup.exe.sig" "$work/sig"
if ! run v0.5.0-beta.1 && ! grep -q '^gh release create' "$work/gh.log" && grep -qi 'setup.exe.sig' "$work/out"; then ok "a release folder without the installer's signature is refused"; else bad "a release folder without the installer's signature is refused"; fi
mv "$work/sig" "$rel/MercuryChat_0.5.0-beta.1_x64-setup.exe.sig"

# 9. A release folder with a file missing is refused (no installer, no release).
rm "$rel/MercuryChat_0.5.0-beta.1_x64-setup.exe"
if ! run v0.5.0-beta.1 && ! grep -q '^gh release create' "$work/gh.log" && grep -qi 'setup.exe' "$work/out"; then ok "a release folder without the Windows installer is refused"; else bad "a release folder without the Windows installer is refused"; fi

exit $failed
