# Schedule behavior

The client fetches the published nflverse `games.csv` release for NFL games and the sportsdataverse `cfb_schedules_{season}.csv.gz` release for college football. Both responses contain multiple rows; each provider keeps only the requested season and ignores historical rows without kickoff times. Games carry a stable `game_id`, league, season, game type, week, gameday, kickoff time, and home/away teams.

## Fetching and caching

- Requests use the configured timeout and response byte limit.
- `ETag` and `If-Modified-Since` are used for conditional requests.
- A fresh cache hit avoids re-parsing the full schedule when the server reports no change.
- If the network fails and a cached snapshot exists, the cached snapshot is served as stale with a visible warning.
- If the network returns an error status and no usable cache exists, the CLI and shell surface the HTTP status.
- If the network fails and no usable cache exists, the CLI and shell surface a typed error.
- The CFB release is gzip-compressed but served without `Content-Encoding: gzip`; the client detects the gzip magic bytes and bounds the decompressed payload by `max_response_bytes`.
- With `league_filter: both`, one league may be served while the other fails; the surviving games load with a warning naming the unavailable league. Only when both leagues fail is the typed `AllLeaguesUnavailable` error surfaced.

Configuration keys under `schedule`:

```yaml
schedule:
  max_staleness_hours: 48
  timeout_seconds: 15
  max_response_bytes: 16777216
  lookahead_days: 7
  league_filter: both # nfl, cfb, or both
```

`lookahead_days` must be an integer from 1 through 30. Invalid values are replaced with the default of 7 and reported as a warning when the config is loaded. `league_filter` accepts `nfl`, `cfb`, or `both` case-insensitively and is normalized to lowercase; invalid values fall back to `both` with a warning. The default is `both`.

## League filter

`schedule.league_filter` (Settings: NFL, CFB, Both) selects which league providers load before the lookahead window is applied:

- `nfl` fetches only the nflverse schedule.
- `cfb` fetches only the sportsdataverse college schedule.
- `both` fetches both concurrently and merges the games in kickoff order. If either league is served stale or from cache, the load includes a league-labelled warning; the merged snapshot is conservatively marked stale when either league is stale.

The CLI exposes the same selection as a global `--league nfl|cfb|both` flag. When the flag is omitted, the CLI uses `schedule.league_filter`; the flag overrides it. With a local `--schedule-file`, the flag filters the parsed rows by league, and `--league cfb` warns because local files contain NFL rows only. Changing the setting in the shell saves the config and refreshes the schedule immediately.

## Views and lookahead

The shell keeps display and game-day controls in one collapsible Settings section: source file, aggregators, warm status, manual session handoff, lookahead days, league filter, default view mode, and the team-assets toggle. The default view is saved to `view.mode`:

```yaml
view:
  mode: list # list, detail, grid, or board
```

Changing the view keeps the loaded schedule and selected game. Collapsing Settings never hides the game area. Lookahead changes are saved immediately and take effect on the next refresh cycle; the Settings action that changes the window refreshes the schedule and any enabled team assets in the same step.

- **List** shows each game with teams and local kickoff time, plus Inspect and Watch actions.
- **Detail** shows full game metadata and ordered stream candidates with their reasons. It states explicitly when no candidates exist for a game.
- **Grid** groups games by local date into responsive cards that wrap in narrow windows.
- **Board** shows league-agnostic game and RedZone tiles with warm state and candidate counts. Board launches reuse the same external player, grid view, per-stream pop-out, display assignment, bounds enforcement, layout persistence, and display topology handling as list and grid launches.

## Local CSV input

Use `--schedule-file` with the CLI to parse a local nflverse-style CSV (NFL rows only; the flag still applies the league filter and warns when the selected league cannot be satisfied). Required columns are:

- `season`
- `game_type`
- `week`
- `gameday`
- `gametime`
- `home_team`
- `away_team`
- `game_id`

`gametime` is interpreted in Eastern time, including DST rules, and stored as UTC. Missing or invalid required values produce typed errors with the affected field and row.

## Game matching

Streams match games in this order:

1. Exact `game_id`.
2. Fallback key: league, season, game type, week, gameday, home team, and away team.

A stable `game_id` wins over the fallback key. Fallback-key collisions are reported and skipped rather than guessed.

## Time windows

By default, the shell shows games with local kickoff dates from today through seven days from today. The window is configurable from 1 through 30 days with `schedule.lookahead_days`. Past games are excluded; the current local day is always included. Kickoff times are converted from Eastern time to the local zone with `chrono`.

RedZone is a channel window, not a game. It is available when the loaded schedule contains an NFL regular-season game on the current Eastern Sunday and the current time is between 13:00 and 20:00 Eastern.

## Regression coverage

- `schedule_fixture_maps_nflverse_columns`
- `eastern_kickoff_converts_to_local_zone`
- `sunday_window_uses_local_date_boundaries`
- `nonexistent_dst_time_is_typed_error`
- `missing_gametime_is_typed_error`
- `conditional_get_uses_cache_and_reports_age`
- `stale_cache_is_served_when_source_fails`
- `no_cache_and_no_network_is_error`
- `oversized_response_is_bounded`
- `cfb_fixture_maps_release_columns`
- `cfb_parser_uses_team_name_when_abbreviation_missing`
- `cfb_parser_skips_other_seasons_and_missing_kickoff`
- `cfb_fetch_reads_gzip_and_caches`
- `cfb_oversized_decompression_is_bounded`
- `default_cfb_schedule_url_uses_sportsdataverse_release`
- `league_filter_defaults_to_both`
- `corrupt_league_filter_falls_back_to_both`
- `uppercase_league_filter_is_normalized`
- `lazy_league_selection_skips_unused_provider_builder`
- `merge_snapshots_sorts_and_marks_stale`
- `league_filter_selects_providers`
- `partial_availability_returns_surviving_league_with_warning`
- `partial_cfb_availability_returns_nfl_with_warning`
- `both_leagues_failing_is_typed_error`
- `league_filter_control_persists`
- `league_filter_radio_sets_pending_selection`
- `league_flag_filters_local_schedule`
- `league_flag_rejects_invalid_value`
- `config_league_filter_is_honored_without_flag`
- `config_league_filter_accepts_uppercase_without_resetting_to_both`
- `matching_supports_stable_id_fallback_and_collisions`
- `redzone_window_requires_sunday_afternoon`
- `default_schedule_url_uses_published_nflverse_release`
- `fetch_season_filters_published_dataset`
- `http_status_error_is_reported_without_cache`
- `upcoming_games_are_limited_to_seven_days`
- `default_lookahead_is_seven_days`
- `shorter_and_longer_lookahead_boundaries`
- `lookahead_uses_local_date_boundaries`
- `view_mode_switch_keeps_loaded_games`
- `view_mode_survives_restart`
- `corrupt_view_mode_falls_back_to_list`
- `settings_section_exposes_all_options`
- `change_window_saves_and_refreshes`
- `lookahead_control_rejects_out_of_range`
- `list_view_shows_team_and_kickoff`
- `detail_view_shows_full_game_metadata`
- `detail_candidates_keep_order_and_reason`
- `grid_groups_games_by_local_date`
- `grid_reflows_at_narrow_width`
