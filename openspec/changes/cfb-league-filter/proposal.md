# Proposal

## Why

The client only loads the NFL schedule, so college football games never appear even though the game-day board, lookahead window, and launch flow are league-agnostic. Users also cannot narrow the lookahead window to the sport they actually want to watch, which leaves a long off-season and bowl-season list mixing sports.

## What Changes

- **CFB schedule provider**: add a college football provider backed by the published cfbfastR/SportsDataverse per-season schedule release (`cfb_schedules_{season}.csv.gz`), mapped into the existing normalized `Game` record.
- **League filter**: add a persisted `nfl` / `cfb` / `both` filter (default `both`) that selects which providers are queried for the lookahead window.
- **Partial availability**: when both leagues are requested and one provider fails, serve the league that succeeded and warn about the other instead of failing the whole refresh.
- **Settings UI**: expose the league filter in the existing Settings section and refresh the schedule when it changes.
- **CLI**: add a `--league nfl|cfb|both` flag to the headless shell.
- **Config**: persist and sanitize `schedule.league_filter`.

## Capabilities

- `sport-schedule`: second schedule provider, league selection, partial availability.
- `schedule-views`: Settings section and league filter control.

## Impact

- `crates/stream-hub-core`: new provider, parser, league filter config, merge/fetch helper, `flate2` dependency for the gzipped release.
- `crates/stream-hub-shell`: Settings control, load/refresh wiring.
- `crates/stream-hub-cli`: `--league` flag and filtered schedule loading.
- `docs/schedule.md`, example config, and regression tests.
- Default behavior changes from NFL-only to both leagues; users can select `nfl` to restore the previous view.

## Dependencies

Depends on `nfl-streams-client` for the schedule provider interface, normalized `Game` record, lookahead window, and config plumbing.
