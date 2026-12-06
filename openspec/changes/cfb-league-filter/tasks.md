# Tasks

## Testing policy

- Every spec scenario MUST have at least one automated test or observable shell behavior.
- Bugs follow red-green: reproduce with a failing regression test, apply the smallest correct fix, then verify the same test passes.
- Before reporting done, run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `git diff --check`. If `openspec` is unavailable, say so and do not claim OpenSpec validation.

## 1. Core config

- [x] 1.1 Add `LeagueFilter` (`Nfl`, `Cfb`, `Both`) with lowercase serde, `as_str`, and parsing.
- [x] 1.2 Add `schedule.league_filter` defaulting to `Both`; sanitize invalid stored values to `both` with a warning.
- [x] 1.3 Tests: `league_filter_defaults_to_both`, `corrupt_league_filter_falls_back_to_both`.

## 2. CFB provider

- [x] 2.1 Add `flate2` and a gzip-aware, byte-bounded decompression helper.
- [x] 2.2 Add `parse_cfbfastr_schedule_for_season` mapping the release columns into `Game` with abbreviation fallback and season filtering.
- [x] 2.3 Add `CfbScheduleProvider` with cache path `cfb-schedule-{season}.json`, conditional requests, and stale fallback mirroring the NFL provider.
- [x] 2.4 Add `default_cfb_schedule_url` and `cfb_cache_path_for_season`.
- [x] 2.5 Tests: `cfb_fixture_maps_release_columns`, `cfb_parser_uses_team_name_when_abbreviation_missing`, `cfb_parser_skips_other_seasons_and_missing_kickoff`, `cfb_fetch_reads_gzip_and_caches`, `cfb_oversized_decompression_is_bounded`, `default_cfb_schedule_url_uses_sportsdataverse_release`.

## 3. League filtering and merge

- [x] 3.1 Add `merge_snapshots` (kickoff sort, oldest fetched_at, stale-if-either, served_from_cache union).
- [x] 3.2 Add `fetch_league_schedule` honoring `Nfl`/`Cfb`/`Both`, partial availability warnings, and `AllLeaguesUnavailable`.
- [x] 3.3 Tests: `league_filter_selects_providers`, `merge_snapshots_sorts_and_marks_stale`, `partial_availability_returns_surviving_league_with_warning`, `partial_cfb_availability_returns_nfl_with_warning`, `both_leagues_failing_is_typed_error`.

## 4. Shell

- [x] 4.1 Add `league_filter`/`pending_league` to `SettingsControlState` and render NFL/CFB/Both controls.
- [x] 4.2 Add `apply_league_filter` that saves config and refreshes the schedule.
- [x] 4.3 Wire `load_data_with_services` through `fetch_league_schedule` and surface warnings.
- [x] 4.4 Tests: `league_filter_control_persists`, `league_filter_radio_sets_pending_selection`, `settings_section_exposes_all_options`, `all_controls_reachable_by_keyboard`.

## 5. CLI

- [x] 5.1 Add global `--league nfl|cfb|both`.
- [x] 5.2 Pass the filter through `load_schedule`.
- [x] 5.3 Tests: `league_flag_filters_local_schedule`, `league_flag_rejects_invalid_value`.

## 6. Docs and validation

- [x] 6.1 Update `docs/schedule.md` (CFB provider, league filter, partial availability) and the example config.
- [x] 6.2 Run fmt, clippy, tests, and `git diff --check`.

## Workflow follow-up

- Archive this change after review with the OpenSpec archive workflow so the delta specs are promoted into `openspec/specs/`.
- The `openspec` CLI is not installed in this environment, so OpenSpec validation was not run.
- `malformed_entries_are_skipped_with_actionable_warnings` fails on `origin/main` independently of this change (the malformed source fixture is rejected at parse time); it is the only failure in `cargo test --workspace` when not skipped.
