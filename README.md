# stream-hub

`stream-hub` is a game-first NFL streams client. It fetches the NFL schedule, discovers candidate streams from built-in presets and a local YAML source file, checks candidate health, and launches the best candidate in an allowed external player. End users choose a game; stream selection stays internal.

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

The shell opens a control window. Pick a game, refresh sources, then start playback. Active windows and diagnostics are shown in the same control window. A human-test report can be submitted from the diagnostics area.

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
- `--offline`: skip runtime aggregator discovery.

For fake-player CLI tests, `play --once` starts one process and waits for it to exit.

## State locations

`stream-hub` creates state in the OS app-data location:

- macOS: `~/Library/Application Support/stream-hub` and `~/Library/Caches/stream-hub`.
- Linux: `$XDG_CONFIG_HOME/stream-hub`, `$XDG_DATA_HOME/stream-hub`, and `$XDG_CACHE_HOME/stream-hub`.
- Windows: `%APPDATA%\stream-hub` and `%LOCALAPPDATA%\stream-hub`.

Tests override this with `STREAM_HUB_DATA_DIR`.

The default config is written to `config.yaml` on first run. Set `source.path` to point at a local source file. Built-in preset IDs can be selected in `source.enabled_presets`.

## Documentation

- `docs/schedule.md`: schedule fetching, caching, and local CSV behavior.
- `docs/source-file.md`: local YAML source schema and validation rules.
- `docs/playback.md`: player allowlist, process handling, and multi-display placement.
- `examples/source.example.yaml`: safe schema example with placeholder-only stream URLs.

## Verification

```sh
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
cargo audit
git diff --check
```

OS shell smoke behavior is exercised by:

```sh
cargo test -p stream-hub-shell --test shell
```

## OpenSpec

Behavior changes follow OpenSpec deltas under `openspec/changes`. Add or update scenarios before changing behavior. When the OpenSpec CLI is available, validate with:

```sh
openspec validate nfl-streams-client --strict
```
