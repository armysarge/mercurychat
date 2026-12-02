# Contributing to MercuryChat

Thank you for wanting to help. MercuryChat is an early alpha chat app for amateur radio, built on the Mercury HF modem. It is written by one person so far, and every kind of help matters: code, translations, radio definitions, testing on a real rig, documentation and bug reports.

By taking part you agree to the [code of conduct](CODE_OF_CONDUCT.md). Your contributions are licensed under the project's [GPL-3.0-or-later](LICENSE) licence.

## Ways to help, from smallest

| You can | How |
| --- | --- |
| **Review or add a translation** | Spanish, French and Brazilian Portuguese are machine drafts, and more languages are wanted. See [Translations](#translations). No coding needed beyond editing a JSON file. |
| **Add your radio** | If your radio is not in the built-in list, write its command definition. See [Radios](#radios). |
| **Test on the air** | Try a build with a real radio and tell us what happened, good or bad. Use the "Radio or on-air report" issue form. |
| **Report a bug** | Use the bug form. The diagnostics file (Settings → About → Prepare a diagnostics file) helps a lot, and it never contains messages, files or your password. |
| **Fix a bug or build a feature** | Look for issues labelled [`good first issue`](https://github.com/armysarge/mercurychat/labels/good%20first%20issue) or [`help wanted`](https://github.com/armysarge/mercurychat/labels/help%20wanted). For anything bigger, open an issue first so we agree on the approach before you spend time on it. |
| **Improve the docs** | Anything unclear in the README or here is a bug. |

Security problems: do not open a public issue. Read [SECURITY.md](SECURITY.md).

## Radio rules

MercuryChat transmits. Please keep these in mind:

- Only transmit where your licence allows it, on frequencies and modes it allows.
- Never run a test that keys a real radio into an antenna unless you are licensed and on a frequency you may use. Use a dummy load, or Hamlib's dummy rig, whenever you can.
- Tests in this repository must never need a radio. Real-rig results go in an issue or in the pull request text, not in the test suite.

## Setting up

You need Rust (1.89 or later, through [rustup](https://rustup.rs); on Windows the MSVC build tools), Node.js 20 or later, and on Linux the packages named in [`.github/workflows/ci.yml`](.github/workflows/ci.yml) (`libwebkit2gtk-4.1-dev librsvg2-dev libssl-dev libxdo-dev libasound2-dev`).

```bash
git clone https://github.com/armysarge/mercurychat
cd mercurychat
npm --prefix apps/desktop ci
npx tauri dev
```

The app has a built-in simulator, so you can try chat, files and the rest of the interface with two instances on one computer and no radio: give each its own data folder with the `MC_DATA_DIR` environment variable.

## The check gate

Every change must pass this, and CI runs the same script on Windows, Linux and Linux ARM:

```bash
bash scripts/check.sh
```

It runs `cargo fmt --check` (120 columns), `cargo clippy` with warnings as errors, the Rust tests, the translation and theme checks, and the UI build. A pull request that fails it cannot be merged. CI takes about 15 minutes, so run the gate locally first.

## How the code is laid out

| Path | What it holds |
| --- | --- |
| `crates/mch-protocol` | The on-air message format between two MercuryChat stations (frames, beacons) |
| `crates/mercury-adapter` | Talking to the Mercury modem, and the built-in radio (CAT) control and server |
| `crates/mc-storage` | The SQLite database and its migrations |
| `crates/mc-core` | The application logic: sessions, chat, files, discovery, rig control, logging |
| `crates/mercury-contract` | Tests that check what MercuryChat relies on from Mercury itself |
| `src-tauri` | The desktop shell (Tauri 2) |
| `apps/desktop` | The user interface (Vue 3 and TypeScript) |
| `lab` | Docker and Windows labs for modem, radio and simulated-channel tests |
| `packaging` | Linux package definitions |

## How we work

- **Tests first.** A bug fix starts with a test that fails for the right reason. A feature comes with tests for what it must do and for the bad input it must survive.
- **Anything that depends on Mercury needs a contract test** in `crates/mercury-contract`, so a Mercury update that changes behaviour is caught.
- **Treat every byte from the air, a file name, a callsign and a URL as untrusted.** Check sizes before allocating. Show text as text, never as HTML.
- **Keep changes small and focused.** One topic per pull request. Do not mix a reformat with a fix.
- **No new dependency without a reason** in the pull request text. We prefer few, well-known crates, and every dependency is audited (`cargo audit`).
- **Commit messages** say what changed for the user in one clear first line, in the present tense, followed by the reason if it is not obvious.
- **The user interface** follows the existing design: calm, readable at a glance, friendly to newcomers. New screens need all four languages for any new text (English is the source; see below).

## Translations

All screen text lives in `apps/desktop/src/i18n/locales/`: `en.json` (the source of truth), `es.json`, `fr.json` and `pt-BR.json`.

- **To fix or improve a language:** edit its JSON file and keep the `{placeholders}` exactly as they are. Run `node apps/desktop/scripts/check-i18n.mjs`, which checks that every key and placeholder matches English.
- **To add a language:** copy `en.json` to the new language tag (for example `de.json`), translate it, and add the language to `LANGUAGE_SETTINGS`, `LOCALES`, `NATIVE_NAMES` and `closest()` in `apps/desktop/src/i18n/locale.ts` and to the imports in `apps/desktop/src/i18n/index.ts`. Add it to `DRAFT_LOCALES` until a second native speaker has read it. The core keeps its own list too: add the tag to `UI_LANGUAGES` in `crates/mc-core/src/app/service.rs` and to the lists in `crates/mc-core/tests/ui_language.rs`.
- Radio and ham terms (QSO, CQ, QSY, SNR, callsign, grid) are usually kept as they are used on the air in your language.

## Radios

MercuryChat can control a radio itself, without Hamlib, from a small text definition. The built-in radios are in [`crates/mercury-adapter/src/cat/builtin.mccat`](crates/mercury-adapter/src/cat/builtin.mccat); each one is a `[Radio name]` section with the PTT, mode and frequency commands. Users can also import their own file in Settings.

To add a radio:

1. Write its section from the maker's published CAT manual, and check it against Hamlib's driver for the same radio.
2. Add a test in the same style as the existing radios in `crates/mercury-adapter/src/cat/server.rs` (a fake radio that records what was sent).
3. In the pull request, say honestly whether it was **tried on a real radio**. A definition that was not is welcome, and is labelled that way in the app. Only the Icom IC-7300 has been tried on air so far.

## Pull requests

1. Fork, then create a branch from `main`.
2. Make the change with its tests, and run `bash scripts/check.sh`.
3. Open the pull request and fill in the template. CI must pass.
4. Review is by conversation: expect questions and requests for changes. Nobody is graded.

If something here is wrong or missing, tell us or fix it in a pull request.
