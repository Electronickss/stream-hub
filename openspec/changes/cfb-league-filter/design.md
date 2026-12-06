# Design

## CFB data source

College football is not in the nflverse `games.csv`. The provider uses the published cfbfastR / SportsDataverse release:

```
https://github.com/sportsdataverse/sportsdataverse-data/releases/download/cfb_schedules/cfb_schedules_{season}.csv.gz
```

The release is public, versioned, requires no API key, and carries one row per ESPN game. It is a per-season gzipped CSV (the NFL provider reads one multi-season plain CSV), so the CFB provider fetches a season URL and decompresses before parsing.

Relevant columns:

| Column | Mapping |
| --- | --- |
| `game_id` | `Game.game_id` (ESPN id) |
| `season` | `Game.season` |
| `season_type` | `Game.game_type`: `regular` → `REG`, `postseason`/`playoff` → `POST`, else uppercased |
| `week` | `Game.week` |
| `start_date` | `Game.kickoff_utc` (RFC 3339 UTC) and `Game.gameday` (Eastern date) |
| `home_abbreviation` / `away_abbreviation` | preferred team identifiers |
| `home_team` / `away_team` | team identifier fallback when the abbreviation is empty (many FCS/lower-division rows have none) |

`Game.league` is `cfb`. `gameday` is derived in Eastern time to stay consistent with the NFL provider's gameday semantics; the lookahead window still uses local kickoff instants.

## Why not the API key path

The cfbfastR release is the stable public artifact of the same data. It avoids storing an API key, keeps the untrusted-input invariants (bounded bytes, allowlisted parse), and fits the existing provider/cache shape.

## Gzip handling and bounds

Reqwest does not auto-decompress `.csv.gz` release assets because the body is not sent with `Content-Encoding: gzip`. The provider detects the gzip magic bytes, decompresses with `flate2`, and caps decompressed bytes at the same `max_response_bytes` budget used for the HTTP body (checked with `Read::take(limit + 1)`), so a compressed payload cannot expand unbounded. Plain CSV is accepted too, which keeps fixtures simple.

## League filter

`LeagueFilter` is a config enum (`Nfl`, `Cfb`, `Both`) stored at `schedule.league_filter` and serialized lowercase. The default is `Both`. Stored values are matched case-insensitively and normalized to lowercase; values outside those names are replaced with `both` and reported as a config warning, matching the existing lookahead/view sanitization style.

The filter selects which providers are queried:

- `Nfl`: only `NflScheduleProvider`.
- `Cfb`: only `CfbScheduleProvider`.
- `Both`: both, concurrently, then merged.

Filtering at fetch time (rather than loading both and hiding rows) keeps an NFL-only user from paying for the CFB request and keeps discovery, candidates, and the board operating on exactly the shown leagues.

## Partial availability

A shared `fetch_league_schedule` helper runs the selected providers and merges snapshots. A lazy variant, `fetch_league_schedule_lazy`, constructs only the providers the filter needs, so an unused provider's HTTP client cannot fail a filtered load. With `Both`:

- both succeed → merge games, sort by kickoff UTC, and add league-labelled warnings when either side is stale or served from cache.
- one succeeds → return that snapshot plus a warning naming the failed league; its own stale/cache warning is preserved.
- one provider cannot be constructed → treat it like a failed league and serve the other; only both failing produces a typed `AllLeaguesUnavailable` error.

Merged `fetched_at` is the oldest of the two, and the merged snapshot is stale if either source is stale, so status/age never under-reports staleness.

## Wiring

- Core exposes the provider, parser, `LeagueFilter`, `merge_snapshots`, `fetch_league_schedule`, and `fetch_league_schedule_lazy`.
- Shell `load_data_with_services` uses the lazy helper with the persisted filter; warnings flow into the existing notice list.
- CLI adds an optional global `--league` argument; an explicit value overrides config, while omission applies `schedule.league_filter`.
- Local `--schedule-file` input is still parsed as the NFL fixture format and warns when the selected league cannot be satisfied.

## Testing

- Parser fixture: gzip and plain CSV, abbreviation fallback, season filtering, TBD kickoff.
- Provider fixture: local HTTP server serving gzip bytes, cache reuse, bounded decompression.
- Filter: each enum value selects the expected leagues; corrupt config sanitizes to `both`.
- Partial availability: one provider failing yields the other plus a warning; both failing errors.
- Shell: control render/persistence and refresh trigger.
- CLI: `--league` narrows output.
