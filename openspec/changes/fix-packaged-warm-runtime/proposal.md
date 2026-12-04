# Proposal

## Why

The v0.1.3 packaged app starts warm discovery from inside the refresh runtime, which starts a second Tokio runtime and panics. The schedule view then shows `Could not load schedule or sources: refresh thread panicked` instead of games.

## What Changes

- Run network warm discovery on a scoped worker thread so it never nests a Tokio runtime inside the refresh runtime.
- Add a regression test that calls `NetworkWarmRunner` from inside an existing runtime.
- Release the fix as `v0.1.4` with a rebuilt macOS DMG.

## Capabilities

No spec-level behavior changes. This restores behavior already required by the schedule and shell specs.

## Impact

- `crates/stream-hub-shell/src/lib.rs`
- `Cargo.toml`, `Cargo.lock`, `VERSION`, and `CHANGELOG.md`
- Release artifacts and the packaged macOS app
