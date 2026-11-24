# Proposal

## Why

The schedule window is the client's primary surface, but it renders a single flat list of buttons with a hard-coded seven-day window and team abbreviations only. Users scanning a full slate cannot quickly tell matchups apart, inspect a game before launching a stream, or choose between a compact list and a denser wall of games. With v0.1.1's in-app source configuration shipped, the schedule view is the weakest remaining part of the daily flow; v0.1.2 makes it scannable, configurable, and visually grounded in real NFL team identity.

## What Changes

- Add a configurable local-date lookahead (`schedule.lookahead_days`, default 7, accepted range 1-30) persisted in the versioned config and adjustable from the shell; replace the hard-coded seven-day game filter and its status text.
- Add an NFLverse team asset provider that reads the published `teams_colors_logos.csv` dataset for team colors, square logos, and wordmarks. Fetching is bounded, conditional, cached in the per-OS application data directory, and falls back to the last good cache with a visible staleness warning.
- Render team colors, logos, and wordmarks in the schedule view with a deterministic text fallback when an asset is missing, malformed, or unavailable. Assets are keyed by the team abbreviations already present in schedule rows; no stream URLs are bundled or inferred.
- Add three schedule view modes: `list` (compact rows), `detail` (one selected game with full metadata and its ordered stream candidates), and `grid` (responsive game cards). The selected mode persists in config and every mode remains reachable by keyboard.
- Consolidate every user-configurable option into one in-app Settings section that fits the existing window: source file path, lookahead days, default view mode, and team asset controls. No OS-native menu or separate dialog is introduced.
- Bump the workspace version to `0.1.2`, update the schedule/config documentation, and add automated coverage for every new scenario.

## Capabilities

### New Capabilities

- `team-assets`: Fetch, validate, cache, and expose NFL team colors, logos, and wordmarks from the nflverse team dataset, with bounded fetches, offline fallback, and explicit missing-asset behavior.
- `schedule-views`: Present the loaded games as list, detail, or grid, driven by a configurable local-date lookahead and enriched with team assets, while preserving stream launch behavior.

### Modified Capabilities

- `sport-schedule`: Replace the fixed seven-day upcoming game window with a bounded, user-configurable local-date lookahead.

## Impact

- Core: new team asset module and cache, config field, configurable date filtering, and new tests in `crates/stream-hub-core`.
- Shell: three view modes with selection state, image decoding for cached PNG assets, a consolidated Settings section that also hosts the existing source path control, and new tests in `crates/stream-hub-shell`.
- Docs: `docs/schedule.md` gains the lookahead contract; new `docs/team-assets.md` documents asset source, cache, and fallback behavior.
- Release: `Cargo.toml` workspace version and `Cargo.lock` move to `0.1.2`; existing `config.yaml` files stay valid because new keys have defaults.
- New dependency: `egui_extras` with image support in the shell for decoding cached PNG assets; no R or Python runtime is introduced.
- External systems: nflverse team data release over HTTPS and the per-OS application data directory. No remote reporting and no real stream URLs in source, fixtures, docs, or tests; fixtures use `REPLACE_WITH_STREAM_URL`.
