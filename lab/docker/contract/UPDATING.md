# When Mercury changes

Mercury is young and changes often; some releases will break what MercuryChat
relies on. The contract suite is how we find out. This page says when it runs,
how to read a failure, and what to update.

## When the contracts run

| When | What runs | Where |
|---|---|---|
| Every push and pull request | the suite against the **fake** Mercury | `scripts/check.sh`, CI (three platforms) |
| Every release build | the suite against the **real** Mercury about to ship (two stations, Docker, no radio) | `release.yml`, job `contracts`; the release's `package` and `publish` wait for it |
| Mondays, and by hand | the same, against the newest Mercury release, when it was not approved before | `mercury-watch.yml` |
| By hand, on your PC | any commit, or a bundle | `lab/docker/contract/check-mercury.sh [--latest] [--commit <sha>] [--bundle <dir>]` |

A red `contracts` job or a red `mercury-watch` run means: **do not ship that Mercury yet.**
Its summary lists every contract as `PASS`, `SKIP`, `DIVERGENCE` or `FAIL`.

## A new Mercury version: the routine

1. **Read Mercury's release notes** (`docs/RELEASE-<version>.md` in the Mercury repository), above all
   "Before you upgrade" and "Which versions talk to each other". Note anything that touches what
   MercuryChat uses: the TNC commands and their answers (port base, base+1), the KISS broadcast port,
   the WebSocket telemetry and settings messages, the ini keys, the audio and PTT options, the
   command-line options, the `-l` listen-mode table.
2. **Run the contracts** (the watch run did, or run `check-mercury.sh --latest`).
3. **Fix what is red**, in this order:
   - *Mercury is right, we were wrong:* change MercuryChat, and the **fake** in
     `crates/mercury-adapter/src/fake.rs` so the always-on tests keep catching it.
   - *Mercury looks wrong:* add the contract to `divergences.txt` with a note in `lab/upstream/`,
     and tell the Mercury authors. A listed contract that passes again fails with `DIVERGENCE-FIXED`:
     take it off the list.
   - *A deliberate Mercury change:* update the contract (`crates/mercury-contract/tests/contracts/`) and
     the fake together, so both targets agree on the new behaviour. A contract must never pass on the
     fake and fail on the real Mercury.
4. **Fixtures that move with Mercury:** `tests/fixtures/mercury-listen-modes.txt` (frame sizes per mode;
   step 1b of `check-mercury.sh` compares it, and a difference means `kiss.rs` and `beacon.rs` need
   the new sizes).
   - **libsodium** (`lab/libsodium-pin.env`, version and SHA-256) is what Mercury encrypts with. Both
     bundle builds build it static from that tarball and ship its source; Mercury's own Windows build
     leaves it out, so `lab/docker/build-bundle.sh` passes `CRYPTO_CFLAGS`/`CRYPTO_LDFLAGS` itself.
     If a Mercury renames them, it is built without encryption and refuses to start with a key:
     the encryption contracts go red (on Linux; try the Windows build by hand).
5. **Pin and approve:** `lab/mercury-pin.env` (the tested commit), `lab/release/approved-modem.txt`
   (the approved line, added by the release run), and the `MERCURY_PATCHES_UPSTREAM` line when a patch has
   been merged upstream.
6. **Say it in the release notes** when the minimum Mercury changes (below).

## New behaviour needs a new contract

A contract is a short test that states one thing MercuryChat depends on (`tests/contracts/*.rs`).
They run on the fake and on real Mercury, so adding one is writing it once and making the fake agree.
When a Mercury release notes a change in something we use and no contract covers it, **add the contract
first**, see it fail or pass on the real Mercury, then fix the app. Keep the list below current.

## What the suite covers today

Attach and version, session (connect, pending, disconnect, abort, call to nobody), data and the KISS
broadcast frames (capacity, truncation, monitor lines, CQ frames), files over ARQ (compressed, BW500 with
chat, new frame kinds), busy and buffer, PTT per transmission, tune, telemetry (frequency, SNR, TX gain),
session encryption (`[crypto]`, `ENCRYPT`, the link lines, a missing or wrong key, app-made keys),
settings (audio config, PTT config via Hamlib, radio list), and the built-in supervisor (loopback-only ini,
foreign origin refused, web request refused, null audio ready, quit ends the process).

## Compatibility between Mercury versions (as of 1.9.27)

Mercury versions talk to each other only within a group: 1.9.27 alone, 1.9.25 and 1.9.26 together,
1.9.20 to 1.9.24 together, older ones apart. The built-in modem is always the same version on both ends of a MercuryChat
pair that installed the same release, but an operator on an older release, or on an own Mercury, may sit
in another group and then **cannot connect at all**. Say the minimum Mercury in the release notes and
re-read the group table in each Mercury release.

## Reviewed

| Mercury | Reviewed | Result |
|---|---|---|
| 1.9.25 | 22 Nov 2026 | the pin; all contracts pass |
| 1.9.26 | 3 Dec 2026 | all 44 contracts pass on the exact build that ships (bundle of release run 47035889630); no connect, poll or data frame changed; the TNC parser is stricter (whole-word commands, `CONNECT A B VIA C` refused, callsign limits, `DRIVELEVEL` now acts, `GATEWAY` is a no-op); `DISCONNECTED` and `CANCELPENDING` come later in some endings |
| 1.9.27 | 4 Dec 2026 | all 44 contracts pass with patches 0001 and 0002 (0002 rebased; 0003 is upstream and was removed); connects only to 1.9.27 (new PSK3 rung); `mercury -l` renames mode 16 to DATAN1 and adds 19 PSK3 and 20 PSKC, none of which MercuryChat selects; optional encryption added (off by default; needs libsodium, which the Windows build lacks) |
