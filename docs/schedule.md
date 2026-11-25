# Schedule behavior

The client fetches the published nflverse `games.csv` release by default. The response contains multiple seasons; the provider keeps only the requested season and ignores historical rows without kickoff times. Games carry a stable `game_id`, season, game type, week, gameday, kickoff time, and home/away teams.

## Fetching and caching

- Requests use the configured timeout and response byte limit.
- `ETag` and `If-Modified-Since` are used for conditional requests.
- A fresh cache hit avoids re-parsing the full schedule when the server reports no change.
- If the network fails and a cached snapshot exists, the cached snapshot is served as stale with a visible warning.
- If the network returns an error status and no usable cache exists, the CLI and shell surface the HTTP status.
- If the network fails and no usable cache exists, the CLI and shell surface a typed error.

Configuration keys under `schedule`:

```yaml
schedule:
  max_staleness_hours: 48
  timeout_seconds: 15
  max_response_bytes: 16777216
  lookahead_days: 7
```

`lookahead_days` must be an integer from 1 through 30. Invalid values are replaced with the default of 7 and reported as a warning when the config is loaded.

## Views and lookahead

The shell keeps display and game-day controls in one collapsible Settings section: source file, aggregators, warm status, manual session handoff, lookahead days, default view mode, and the team-assets toggle. The default view is saved to `view.mode`:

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

Use `--schedule-file` with the CLI to parse a local nflverse-style CSV. Required columns are:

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
