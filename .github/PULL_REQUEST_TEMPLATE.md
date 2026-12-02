## What this changes

<!-- What the user sees or what the code now does, in a few lines. Link the issue: "Fixes #123". -->

## Why

<!-- The problem it solves. For a bigger change, say where it was agreed. -->

## Checks

- [ ] `bash scripts/check.sh` passes (format, clippy, tests, translations, themes, UI build)
- [ ] A bug fix has a test that failed before the fix
- [ ] Anything that relies on Mercury has a contract test in `crates/mercury-contract`
- [ ] New screen text is in all four language files (English is the source)
- [ ] No new dependency, or the reason is given below
- [ ] Nothing here needs a real radio to test; if it was tried on a real radio, say which and what happened

## Notes for the reviewer

<!-- Anything risky, anything you were unsure about, anything left out on purpose. -->
