# Design

## Context

The current shell (`crates/stream-hub-shell/src/lib.rs`) renders one `egui::CentralPanel` with a heading, status, layout controls, a Sources panel, RedZone button, a fixed-height `ScrollArea` of game buttons, and active stream controls. `games_for_upcoming_window` hard-codes a seven-day local window. Team identity comes only from abbreviations in `schedule::Game`. Core already owns schedule fetching, conditional requests, byte limits, staleness tracking, and per-OS cache paths; the shell owns all rendering. No image decoding dependency exists today. Version 0.1.1 shipped in-app source path configuration.

## Goals / Non-Goals

**Goals:**

- Make the loaded schedule scannable as list, detail, and grid without changing how streams are launched.
- Make the visible date window configurable and persisted with safe defaults.
- Add real NFL team colors, logos, and wordmarks from nflverse with graceful degradation.
- Put every configurable option in one Settings section inside the existing window.
- Ship as v0.1.2 with additive config and full regression coverage.

**Non-Goals:**

- No OS-native menu bar, separate settings dialog, or new window.
- No new leagues, no scoring or live game state, no embedded video playback.
- No adaptive stream selection, which remains its own OpenSpec change.
- No bundled stream URLs, R/Python runtime, or changes to player launch guarantees.

## Decisions

### Core fetches and caches assets; shell only decodes and renders

A new `team_assets` module in `stream-hub-core` fetches the published nflverse `teams_colors_logos.csv`, validates rows, writes a versioned cache and downloaded images under the existing per-OS application data directory, and exposes a `TeamAssets` snapshot keyed by uppercase abbreviation. The shell receives that snapshot and never performs network I/O. This reuses the schedule cache and error patterns instead of duplicating them in three native shells. Alternative rejected: shell-level fetching, which would triplicate cache and offline logic.

### Reuse the bounded conditional-fetch pattern

Team asset requests use HTTPS, a pinned nflverse release URL, the same timeout and response byte limit style as schedule fetches, `If-None-Match` / `If-Modified-Since`, typed errors, and last-good-cache fallback with exposed age. Each image URL is checked against an allowlist of nflverse-published asset hosts before any request. A bad row disables only that team's image; valid rows survive. Alternative rejected: fetching arbitrary URLs from the dataset, which would let a compromised dataset drive outbound requests.

### Additive config under the existing version

`Config` gains `schedule.lookahead_days` (default 7, accepted 1-30), `view.mode` (default `list`), and `assets.enabled` (default true), all with serde defaults. `CONFIG_VERSION` stays 1 because no existing file becomes invalid. Invalid or out-of-range values are rejected at the Settings control and on load they fall back to defaults with a diagnostic, so a hand-edited file cannot blank the schedule. Alternative rejected: a config-version migration, which adds risk without a breaking change.

### One app state, three renderers

`App` gains `view_mode`, `selected_game_id`, and a `TeamAssets` snapshot. Three render functions (`ui_list`, `ui_detail`, `ui_grid`) share a small `game_summary` helper for team abbreviation, colors, kickoff, and status text. Clicking a list row or grid card keeps the existing launch-best-candidate behavior; detail view lists ordered candidates with reasons and explicit launch buttons. Refresh computes the filtered game list once using the configured lookahead, so mode switches never refetch. Alternative rejected: separate sub-app structs, which would duplicate refresh, warnings, and player state.

### Decode images once, always keep a text fallback

The shell adds `egui_extras` with image support and decodes each cached PNG into an `egui::TextureHandle` keyed by `(abbreviation, asset_kind)`. Decoded dimensions and file sizes are capped before decoding. Any missing, disallowed, unreadable, or undecodable asset renders as the team abbreviation on a neutral or team-colored chip, plus a diagnostic. Team trademarks are fetched at runtime for identification only; no image bytes are committed to the repository. Alternative rejected: bundling logos in the binary, which would go stale and grow the release artifacts.

### Settings lives in the existing panel

The existing Sources panel becomes a consolidated Settings section in the same `CentralPanel`: source file path with Save/Clear, lookahead numeric control, default view mode selector, and asset enable/refresh controls. Save and Clear keep their current persistence and refresh semantics for `source.path`. No native menu, separate dialog, or new top-level window is added, matching the requested in-app UI fit.

### Version bump is release metadata only

The workspace `version` in `Cargo.toml`, its members via `version.workspace`, `Cargo.lock`, and release-facing docs move to `0.1.2`. The existing tag-based release workflow is unchanged.

## Risks / Trade-offs

- [nflverse asset hosts change or block requests] → Pin the release URL, allowlist hosts, cache last-good data, show staleness, and fall back to abbreviations.
- [Trademark and copyright exposure from team logos] → Runtime fetch only, identification use, no image files in the repository, no redistribution in source or fixtures.
- [New image decoding dependency enlarges binaries and CVE surface] → Enable only PNG support, decode at most one texture per team and kind, and keep the existing `cargo audit` / `cargo deny` gates in CI.
- [Grid layout clips content at narrow widths] → Use wrapped horizontal rows with a fixed minimum card width, then assert no clipping in shell tests and a manual narrow-window check.
- [Large lookahead increases game count] → Keep the existing scrolling container, filter by local date once per refresh, and add a test at the 30-day boundary.
- [Hand-edited config has invalid view or lookahead values] → Clamp at the Settings boundary, fall back to defaults on load, and surface a diagnostic instead of failing startup.

## Migration Plan

Additive only. Existing version-1 config files and layout state remain valid; new keys take defaults. Roll out with the `v0.1.2` tag. Rollback is a release revert to `v0.1.1`; cached asset files are inert and can be left in place.

## GSTACK REVIEW REPORT

Reviewed with the gstack `/spec` and `/plan-eng-review` checklists against the repository at `origin/main`. Scope gate confirmed the OpenSpec plan as the review target.

- Architecture: asset fetch/cache stays in core, decoding stays in the shell; no duplicated network path across shells.
- Code quality: one `App` state with three render functions and a shared summary helper; no new abstraction layer.
- Tests: every scenario in the three delta specs is mapped to a named test in `tasks.md`; red-green is required for any bug found during implementation.
- Performance: bounded asset responses, one decode per team/kind, one game filter per refresh, retained scroll container.
- Not in scope: OS-native menus, adaptive selection, new leagues, live scores, bundled images, stream URL changes.
- What already exists: nflverse schedule provider and cache, versioned config, source path UI, `cargo audit` / `cargo deny` gates.
- Open questions: none. The File-menu idea was replaced by a single in-app Settings section per user direction.
