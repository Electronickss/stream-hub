# Changelog

## [0.1.3.0] - 2026-11-25

### Added
- Aggregator-first discovery now finds live stream candidates from supported static HTML pages and ranks them by health, source rank, and page order.
- Manual warm passes, the 10:30-13:00 CT warm window, and the 11:00 CT in-app trigger now preload candidate lists with fresh, stale, warming, missing, and failed states.
- Manual session import now unlocks discovered streams that require a cookie, without showing or storing the cookie in the UI.
- The app now launches the best healthy discovered candidate automatically, with up to three fallbacks and a `Choose stream` override.

### Changed
- Discovered streams now participate in the existing list, grid, board, detail, and multi-monitor launch flows.
- Discovery now seeds the researched target list into app config and keeps fetches on first-party, public HTTP targets.
- Warm cache writes now deduplicate candidates, retain the newest record, and avoid stale day files.

### Fixed
- Session headers are now scoped per aggregator and host, and cookies are no longer passed through player arguments.
- Discovery redirects, stage-two links, embeds, health probes, and playback now reject private network targets and avoid sending session headers to off-host URLs.
