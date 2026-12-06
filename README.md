# stream-hub

`stream-hub` is a game-first NFL streams client. It fetches the NFL schedule, discovers candidate streams from researched aggregators with the local YAML source file retained as a manual fallback, checks candidate health, and launches the best candidate in an allowed external player. End users choose a game, or RedZone during the Sunday channel window; stream selection stays internal.

## Layout

- `crates/stream-hub-core`: schedule, source validation, discovery, ranking, playback, reports, and layout logic.
- `crates/stream-hub-cli`: headless reference shell.
- `crates/stream-hub-shell`: shared native GUI shell.
- `shells/macos`, `shells/linux`, `shells/windows`: OS entrypoints.

## Requirements

- Rust 1.100.0, pinned in `rust-toolchain.toml`.
- One of `mpv`, `vlc`, or browser launch support for the target OS.

## Build and run

Build every target:

```sh
cargo build --workspace
```

Run the native shell for the current OS:

```sh
cargo run -p stream-hub-macos
cargo run -p stream-hub-linux
cargo run -p stream-hub-windows
```

The shell opens a control window. Pick a game, refresh sources, then start playback. Active player windows and diagnostics are shown in the same control window. Pop-out mode places each external player independently; external grid mode tiles the player windows. A human-test report can be submitted from the diagnostics area, and forwarding failures do not discard the local report.

Run the CLI reference shell:

```sh
cargo run -p stream-hub-cli -- games --season 2026
cargo run -p stream-hub-cli -- candidates 2026_01_KC_BAL
cargo run -p stream-hub-cli -- play 2026_01_KC_BAL
cargo run -p stream-hub-cli -- presets
cargo run -p stream-hub-cli -- layout
```

Global options:

- `--schedule-file PATH`: parse a local nflverse-style schedule CSV instead of fetching.
- `--source-file PATH`: load a local YAML source file instead of the configured path.
- `--league nfl|cfb|both`: select which leagues to load; defaults to `schedule.league_filter`.
- `--offline`: skip runtime aggregator discovery.

For fake-player CLI tests, `play --once` starts one process and waits for it to exit.

## State locations

`stream-hub` creates state in the OS app-data location:

- macOS: `~/Library/Application Support/stream-hub` and `~/Library/Caches/stream-hub`.
- Linux: `$XDG_CONFIG_HOME/stream-hub`, `$XDG_DATA_HOME/stream-hub`, and `$XDG_CACHE_HOME/stream-hub`.
- Windows: `%APPDATA%\stream-hub` and `%LOCALAPPDATA%\stream-hub`.

Tests override this with `STREAM_HUB_DATA_DIR`.

The default config is written to `config.yaml` on first run. Aggregator discovery uses `config/v2/aggregators.yaml`; `source.path` remains available as a deprecated compatibility fallback.

## Documentation

- `docs/schedule.md`: schedule fetching, caching, local CSV behavior, view modes, board, and the RedZone time window.
- `docs/source-file.md`: local YAML source schema, channel entries, validation rules, and ranking.
- `docs/aggregators.md`: ranked aggregator registry, supported entries, unsupported reasons, and session handoff.
- `docs/site-research.md`: redacted site profiles and bounded static-HTML research evidence.
- `docs/playback.md`: player allowlist, process handling, and native multi-display placement.
- `docs/team-assets.md`: team colors, logos, and wordmarks from the nflverse dataset.
- `TESTING.md`: test philosophy, conventions, and verification commands.
- `examples/source.example.yaml`: safe schema example with placeholder-only stream URLs.

## Verification

```sh
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/verify-audit.sh
cargo deny check
openspec validate v0-1-3-aggregator-discovery --strict
git diff --check
```

OS shell smoke behavior is exercised by:

```sh
cargo test -p stream-hub-shell --test shell
```

## Releases

Pushing a tag matching `v*` runs `.github/workflows/release.yml` and publishes assets on the GitHub Release for that version. macOS arm64 and x64 ship as `stream-hub-aarch64-apple-darwin.dmg` and `stream-hub-x86_64-apple-darwin.dmg`; each disk image contains `Stream Hub.app` with the release version in its metadata. Linux x64 and Windows x64 ship as raw binaries.

Every push to `main` runs the same build in artifact-only mode. It produces unsigned macOS DMGs and Linux/Windows binaries and uploads them as workflow artifacts named `stream-hub-<target>-<run-number>`. Main-branch builds do not create a tag, bump a version, or publish a GitHub Release; the macOS metadata uses the workspace version and the workflow run number as the build version.

Open the macOS `.dmg`, drag `Stream Hub.app` to Applications, then launch it. The app is unsigned, so the first launch may require a right-click and `Open` instead of a double-click. Each release also includes a `SHA256SUMS` file for verifying downloaded assets. Re-running the workflow for an existing release replaces the attached assets.

For verification without publishing, dispatch the Release workflow manually and leave `publish` as `false`; it builds and uploads workflow artifacts only. Use `publish: draft` with an existing `tag` to create a draft release.

## OpenSpec

Behavior changes follow OpenSpec deltas under `openspec/changes`. Add or update scenarios before changing behavior. When the OpenSpec CLI is available, validate with:

```sh
openspec validate v0-1-3-aggregator-discovery --strict
```
