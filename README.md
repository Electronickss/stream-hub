# stream-hub

`stream-hub` is a game-first football streams client. It loads NFL and college football schedules, discovers candidate streams (with an optional local YAML fallback), checks candidate health, and launches the best healthy candidate in an allowed external player. You pick a game (or RedZone during the Sunday window); stream selection stays internal.

## Using the app

1. **Install / launch**
   - Download the asset for your OS from the GitHub Release for the version you want (`.dmg` on macOS, raw binary on Linux/Windows). See [Releases](#releases).
   - Or run from source (see [Contributing](CONTRIBUTING.md)):
     ```sh
     cargo run -p stream-hub-macos    # or -linux / -windows
     ```
2. **First run.** The app creates a config in your OS app-data directory (see [State locations](#state-locations)) and writes a default `config.yaml`. No real stream URLs are bundled.
3. **Pick a league and game.** Use **Settings** to choose league filter (`NFL`, `CFB`, or `Both`), lookahead window, view mode (list/detail/grid/board), and team assets. The game list shows upcoming games; select a game to see details/candidates.
4. **Start playback.** Press play/watch for the selected game (or RedZone when available). The app picks the best healthy candidate and launches it in your configured player (`mpv`, `vlc`, or browser). Use pop-out or external grid layout to place player windows across displays.
5. **Sources & discovery.** Aggregator discovery is the normal path. You can also set a local source YAML (Settings → source file) as a manual fallback; see `docs/source-file.md`. Use Refresh to reload schedule/sources.
6. **Diagnostics / reports.** The control window shows active windows and diagnostics. You can submit a human-test report from diagnostics; report forwarding failures do not discard the local report.

## Using the CLI

The CLI is a headless reference shell:

```sh
cargo run -p stream-hub-cli -- games --season 2026
cargo run -p stream-hub-cli -- candidates 2026_01_KC_BAL
cargo run -p stream-hub-cli -- play 2026_01_KC_BAL
cargo run -p stream-hub-cli -- presets
cargo run -p stream-hub-cli -- layout
```

Global options: `--schedule-file PATH`, `--source-file PATH`, `--league nfl|cfb|both` (defaults to `schedule.league_filter`), `--offline`. For fake-player tests, `play --once` starts one process and waits for it to exit.

## State locations

`stream-hub` creates state in the OS app-data location:

- macOS: `~/Library/Application Support/stream-hub` and `~/Library/Caches/stream-hub`.
- Linux: `$XDG_CONFIG_HOME/stream-hub`, `$XDG_DATA_HOME/stream-hub`, and `$XDG_CACHE_HOME/stream-hub`.
- Windows: `%APPDATA%\stream-hub` and `%LOCALAPPDATA%\stream-hub`.

Tests override this with `STREAM_HUB_DATA_DIR`.

The default config is written to `config.yaml` on first run. Aggregator discovery uses `config/v2/aggregators.yaml`; `source.path` remains available as a deprecated compatibility fallback.

## Documentation

- `docs/schedule.md`: schedule fetching, caching, local CSV behavior, league filter, view modes, board, and the RedZone time window.
- `docs/source-file.md`: local YAML source schema, channel entries, validation rules, and ranking.
- `docs/aggregators.md`: ranked aggregator registry, supported entries, unsupported reasons, and session handoff.
- `docs/site-research.md`: redacted site profiles and bounded static-HTML research evidence.
- `docs/playback.md`: player allowlist, process handling, and native multi-display placement.
- `docs/team-assets.md`: team colors, logos, and wordmarks from the nflverse dataset.
- `TESTING.md`: test philosophy, conventions, and verification commands.
- `CONTRIBUTING.md`: development, verification, and PR/release workflow.
- `examples/source.example.yaml`: safe schema example with placeholder-only stream URLs.

## Development

See [CONTRIBUTING.md](CONTRIBUTING.md) for the full workflow. Quick verification:

```sh
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/verify-audit.sh
cargo deny check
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

Versioning note: releases use three-part versions (`x.y.z`). The release workflow takes the version from the tag name (`vX.Y.Z`) for tagged builds.

## OpenSpec

Behavior changes follow OpenSpec deltas under `openspec/changes`. Add or update scenarios before changing behavior. When the OpenSpec CLI is available, validate with `openspec validate <change-id> --strict`.
