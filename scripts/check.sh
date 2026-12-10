#!/usr/bin/env bash
# The gate every change passes before it is committed (docs/DEVELOPING.md).
# CI runs the same script.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --all --check
# Test hooks must never reach a shipped crate (they carry an arbitrary-payload path).
if grep -rn "test-hooks" src-tauri/Cargo.toml tools/*/Cargo.toml; then
  echo "test-hooks must not be enabled outside mc-core's own dev-dependencies" >&2
  exit 1
fi
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --features mc-core/sim
# The workspace build turns the simulator on (src-tauri enables it); check the
# core without it too, so the cfg(not(feature = "sim")) path keeps compiling.
cargo clippy -p mc-core --all-targets -- -D warnings
# A release build has no simulator (M5 §5.6): the shell builds without it, and a
# stored simulator profile reads as unavailable.
cargo check -p mercurychat --no-default-features
cargo test -p mc-core --test profile
# The bundle build's check that Mercury's transmissions stay under the limit.
bash lab/docker/test-check-mercury-limits.sh
# The bundle build skips a Mercury patch once Mercury has it upstream.
bash lab/docker/test-mercury-patches.sh
node apps/desktop/scripts/check-i18n.mjs
# Themes: contrast (WCAG AA/AAA), no colour literals outside the theme files, apply.ts unit tests.
node apps/desktop/scripts/check-contrast.mjs
node apps/desktop/scripts/check-colours.mjs --self-test
node apps/desktop/scripts/check-colours.mjs
node --test apps/desktop/scripts/apply.test.mjs
# Desktop notifications: the pure decision (notify.ts).
node --test apps/desktop/scripts/notify.test.mjs
node --test apps/desktop/scripts/chatExtras.test.mjs
# The station strip's tuning arithmetic (freqStep.ts).
node --test apps/desktop/scripts/freqStep.test.mjs
# Settings → Rig: which boxes show, which PTT choices fit (rigForm.ts).
node --test apps/desktop/scripts/rigForm.test.mjs
node --test apps/desktop/scripts/heardRun.test.mjs
# The Map: Maidenhead locators to positions, and the grid lines (map/maidenhead.ts).
node --test apps/desktop/scripts/maidenhead.test.mjs
node --test apps/desktop/scripts/trustedForm.test.mjs
node --test apps/desktop/scripts/linkSecurity.test.mjs
# Callsigns Mercury cannot place calls or send a CQ from (callsignLimit.ts).
node --test apps/desktop/scripts/callsignLimit.test.mjs
# Quick messages first in the composer's macro menu (quick.ts).
node --test apps/desktop/scripts/quick.test.mjs
node --test apps/desktop/scripts/transfers.test.mjs
node --test apps/desktop/scripts/wizard.test.mjs
node --test apps/desktop/scripts/third-party.test.mjs
node --test apps/desktop/scripts/logExport.test.mjs
# The latest broadcasts: the list, its dates and S/N (broadcastList.ts).
node --test apps/desktop/scripts/broadcastList.test.mjs
node --test apps/desktop/scripts/onAir.test.mjs
node --test apps/desktop/scripts/onAirLog.test.mjs
# Waiting for a clear channel: its clocks and the Now cell (channelWait.ts).
node --test apps/desktop/scripts/channelWait.test.mjs
# The station ID notice during a link: when it shows, and its clock (stationId.ts).
node --test apps/desktop/scripts/stationId.test.mjs
# The app tour: its steps, when it is offered, what ends it, and where its spotlight and card go (tour.ts).
node --test apps/desktop/scripts/tour.test.mjs
# Asking before Call and Ping go on the air (callConfirm.ts).
node --test apps/desktop/scripts/callConfirm.test.mjs
# Updates (U1): the words and the notice for what the shell found (updates.ts).
node --test apps/desktop/scripts/updates.test.mjs
# This computer and the tray (A1): the settings rule and the tooltip (desktop.ts).
node --test apps/desktop/scripts/desktop.test.mjs
node --test apps/desktop/scripts/chimes.test.mjs
node --test apps/desktop/scripts/waterfallLook.test.mjs
node --test apps/desktop/scripts/spectrumView.test.mjs
# The counters beside Heard, Broadcasts and Chats (badges.ts).
node --test apps/desktop/scripts/badges.test.mjs
# Diagnostics on the rail only for development builds and pre-releases.
node --test apps/desktop/scripts/buildKind.test.mjs
node --test apps/desktop/scripts/voiceMode.test.mjs
# The GitHub workflows: read-only token, actions pinned by commit.
node --test apps/desktop/scripts/workflows.test.mjs
# The text of a GitHub release, and the script that creates it as a draft (never published).
node --test apps/desktop/scripts/releaseNotes.test.mjs
# The updater's latest.json, written when a release is published (U1).
node --test apps/desktop/scripts/latestJson.test.mjs
bash lab/release/test-publish-draft.sh
npm --prefix apps/desktop run build

# The UI's TypeScript contract is generated from the Rust types by `cargo test`
# (ts-rs); what is committed must match what the code generates.
b=apps/desktop/src/bindings
if ! git diff --quiet -- "$b" || [ -n "$(git ls-files --others --exclude-standard -- "$b")" ]; then
  echo "UI bindings in $b are out of date: commit what cargo test generated" >&2
  exit 1
fi
