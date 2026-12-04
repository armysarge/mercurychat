#!/usr/bin/env bash
# Build the pinned libsodium, static, for one bundle target into /opt/sodium/<target>.
# Usage: build-sodium.sh <linux-amd64|windows-x64>   (needs lab/libsodium-pin.env at /pins)
set -euo pipefail
t=${1:?target}
# shellcheck disable=SC1091
. /pins/libsodium-pin.env
prefix=/opt/sodium/$t
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tarball=$work/libsodium-$LIBSODIUM_VERSION.tar.gz
curl -fsSL --retry 3 -o "$tarball" \
  "https://github.com/jedisct1/libsodium/releases/download/$LIBSODIUM_VERSION-RELEASE/libsodium-$LIBSODIUM_VERSION.tar.gz"
echo "$LIBSODIUM_SHA256  $tarball" | sha256sum -c --quiet \
  || { echo "FAIL the libsodium tarball's SHA-256 differs from lab/libsodium-pin.env" >&2; exit 1; }
tar -C "$work" -xzf "$tarball"
src=$(find "$work" -mindepth 1 -maxdepth 1 -type d | head -1)
host=()
case "$t" in
  linux-amd64) ;;
  windows-x64) host=(--host=x86_64-w64-mingw32) ;;
  *) echo "unknown target $t" >&2; exit 2 ;;
esac
(cd "$src" && ./configure --prefix="$prefix" --disable-shared --enable-static "${host[@]}" > "$work/configure.log" \
  && make -j"$(nproc)" > "$work/make.log" 2>&1 && make install > "$work/install.log") \
  || { tail -20 "$work"/*.log >&2; exit 1; }
test -f "$prefix/lib/libsodium.a"
# Its source ships beside the release, like the modem's.
mkdir -p /out/source
cp "$tarball" /out/source/
