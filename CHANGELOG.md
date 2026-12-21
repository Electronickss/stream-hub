# Changelog

## [0.2.4] - 2026-12-21

### Fixed
- Fixed NFLBite discovery missing live games when stream links were served from the `links.nflbite.run` companion host.
- Set the macOS release bundle minimum system version and deployment target to 10.15.

## [0.2.3] - 2026-12-20

### Fixed
- Fixed warm macOS/browser stream launches being cleared immediately after the browser handoff launcher exited.

## [0.2.2] - 2026-12-15

### Added
- Core models for network capability probing, device decode capacity, stream telemetry sampling, and adaptive selection policy (scaffold; not yet wired into playback).

### Fixed
- Corrected release version metadata to use `0.2.2` (no fourth version digit).
- Updated documentation for the league filter and current release workflow behavior.
- Cleared finished external player sessions from the control window so stopped/ended streams no longer appear active.

## [0.2.1] - 2026-12-06

### Added
- You can now load college football schedules alongside NFL games and filter the schedule to NFL, CFB, or both from Settings, `config.yaml`, or the CLI `--league` flag.
- The CLI now uses your saved league filter when `--league` is omitted, so the headless view matches the app.

### Fixed
- A local `--schedule-file` used with `--league cfb` now warns that local files contain NFL games only instead of returning a silent empty schedule.
- League filter values in `config.yaml` are accepted case-insensitively and normalized instead of being reset to `both`.
- Malformed entries in a source YAML file are skipped with an actionable warning naming the entry, while the rest of the file still loads.
- When both leagues load, the app now says which league is stale or served from cache.

## [0.1.7] - 2026-12-04

### Fixed
- "Generate Default Config" now opens a native Save dialog prefilled with `config.yaml` and writes to the path you choose; cancelling leaves your files unchanged.
- When discovery finds no streams, the Diagnostics panel now explains why (no aggregators enabled, no pages fetched, or pages fetched without matching candidates) instead of showing an empty game detail.
- The layout persistence test no longer races other tests over the shared data directory.


## [0.1.8] - 2026-12-04

### Added
- Broad diagnostic logging across config, schedule, team assets, and resolver; log file at logs/stream-hub.log with 1 MiB rotation and component-level messages.
## [0.1.6] - 2026-12-03

### Added
- You can now leave the game detail view and return to the game list with a "Back to Games" button.
- You can now write a default configuration file from the Settings panel with a "Generate Default Config" button.

## [0.1.4] - 2026-11-30

### Fixed
- The packaged app no longer panics while refreshing the schedule and sources. Warm discovery now runs on a scoped worker thread instead of nesting Tokio runtimes.

## [0.1.3] - 2026-11-25

### Added
- You can now find live stream candidates from supported static HTML pages with aggregator-first discovery, ranked by health, source rank, and page order.
- You can now preload candidate lists through manual warm passes, the 10:30-13:00 CT warm window, or the 11:00 CT in-app trigger, with fresh, stale, warming, missing, and failed states.
- You can now import a session manually to unlock discovered streams that require a cookie, without showing or storing the cookie in the UI.
- The app now launches the best healthy discovered candidate automatically, with up to three fallbacks and a `Choose stream` override if you want to pick yourself.

### Changed
- Discovered streams now participate in the existing list, grid, board, detail, and multi-monitor launch flows.
- Discovery now seeds the researched target list into app config and keeps fetches on first-party, public HTTP targets.
- Warm cache writes now deduplicate candidates, retain the newest record, and avoid stale day files.

### Fixed
- Session headers are now scoped per aggregator and host, and cookies are no longer passed through player arguments.
- Discovery redirects, stage-two links, embeds, health probes, and playback now reject private network targets and avoid sending session headers to off-host URLs.

## [0.1.11] - 2026-12-04

### Added
- Over/Under and Total lines displayed in game detail view for stream candidates
- Monitor names displayed in display selection combo box
- .app bundles in /Applications/ auto-detected as player options
- Football icon added to app native window's title bar
