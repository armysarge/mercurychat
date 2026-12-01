#!/usr/bin/env bash
# Tests for mercury-patches.sh: a patch merged upstream is skipped once the
# Mercury being built contains that upstream commit, and applied otherwise.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=mercury-patches.sh
. "$here/mercury-patches.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fails=0
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: got '$2', want '$3'"; fails=$((fails + 1)); fi; }

g() { git -C "$work/m" -c user.name=t -c user.email=t@t "$@"; }
git init -q "$work/m"
g commit -q --allow-empty -m base
base=$(g rev-parse HEAD)
g commit -q --allow-empty -m "the fix, merged upstream"
fix=$(g rev-parse HEAD)
g commit -q --allow-empty -m later

MERCURY_PATCHES_UPSTREAM="0003-web-client-guard.patch=$fix 0009-other.patch=$base"
check "the upstream commit of a listed patch" "$(patch_upstream 0003-web-client-guard.patch)" "$fix"
check "a patch with no upstream commit" "$(patch_upstream 0001-pr565-bind-address.patch)" ""

g checkout -q "$fix"
patch_in_mercury "$work/m" 0003-web-client-guard.patch && r=skip || r=apply
check "Mercury at the upstream commit: skipped" "$r" skip
g checkout -q "$base"
patch_in_mercury "$work/m" 0003-web-client-guard.patch && r=skip || r=apply
check "Mercury before the upstream commit: applied" "$r" apply
patch_in_mercury "$work/m" 0001-pr565-bind-address.patch && r=skip || r=apply
check "a patch never merged upstream: applied" "$r" apply
MERCURY_PATCHES_UPSTREAM="0003-web-client-guard.patch=0123456789abcdef0123456789abcdef01234567"
patch_in_mercury "$work/m" 0003-web-client-guard.patch && r=skip || r=apply
check "an upstream commit Mercury's history lacks: applied" "$r" apply
unset MERCURY_PATCHES_UPSTREAM
patch_in_mercury "$work/m" 0003-web-client-guard.patch && r=skip || r=apply
check "no upstream list at all: applied" "$r" apply

[ $fails = 0 ] && echo "test-mercury-patches: all passed" || { echo "test-mercury-patches: $fails failed"; exit 1; }
