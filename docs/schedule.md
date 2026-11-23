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
```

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

The shell's game list shows games with local kickoff dates from today through seven days from today. Kickoff times are converted from Eastern time to the local zone with `chrono`.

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
