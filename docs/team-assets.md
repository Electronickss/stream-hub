# Team assets

The shell can display NFL team colors, logos, and wordmarks next to schedule games. Assets come from the published nflverse `teams_colors_logos.csv` dataset and are joined to games by normalized team abbreviation, never by team name.

## Configuration

```yaml
assets:
  enabled: true
```

- `assets.enabled` defaults to `true`.
- Turn it off in the shell's Settings section to render abbreviation text only.
- Invalid values fall back to `true` with a warning when the config is loaded.
- Existing version 1 configs without an `assets` section keep working with the default.

## Fetching and caching

The asset provider uses the configured schedule timeout and response byte limit. It sends `If-None-Match` and `If-Modified-Since` when a cached snapshot has validators; a `304 Not Modified` response reuses the cached data.

Files are stored under the application data directory:

```text
team-assets/
  teams.json
  images/
    <team>-<kind>.png
```

- The metadata cache is versioned: `teams.json` carries a `version` field set to the current schema version (`CACHE_VERSION`, currently `1`) on every write.
- A cache with a missing or mismatched version is treated as uncached: it supplies no conditional validators, the dataset is refetched, and a correctly versioned entry is written. Older unversioned caches are never silently trusted.
- The metadata cache otherwise records the fetch time, validators, and per-team asset paths.
- Duplicate CSV rows for the same team and asset kind share a single download job, so concurrent refreshes never write the same image file twice.
- If an image refresh fails, the last good cached path for that asset is kept and a warning is recorded.
- At most 128 team rows are used; extra rows are ignored with an actionable warning so a large CSV cannot amplify into unbounded download jobs.
- Any non-empty HTTP 200 response up to 4 MiB is cached with a `.png` extension; decoding at render time decides whether it is usable.
- Only `a.espncdn.com`, `upload.wikimedia.org`, `raw.githubusercontent.com`, and `github.com` are accepted as asset hosts, plus GitHub's release-asset redirect hosts (`release-assets.githubusercontent.com`, `objects.githubusercontent.com`). Redirects to any other host are stopped rather than followed.
- Malformed rows, invalid colors, oversized responses, and disallowed hosts are skipped with warnings; valid teams are still used.
- When the network fails but a cache exists, the last good cache is served as stale with a visible warning.
- When no cache and no network are available, the schedule still loads and team abbreviations are used as the text fallback.
- Team abbreviations remain visible whenever an image is shown, so the UI does not depend on images alone.

## Regression coverage

- `team_asset_fixture_maps_nflverse_columns`
- `assets_join_by_abbreviation_not_name`
- `non_allowlisted_asset_host_is_ignored`
- `malformed_asset_row_keeps_valid_teams`
- `non_image_asset_value_is_ignored`
- `unknown_team_uses_neutral_fallback`
- `asset_response_over_byte_limit_is_bounded`
- `team_asset_cache_written_to_app_dir`
- `versioned_team_asset_cache_rejects_missing_and_mismatched_schema`
- `duplicate_team_asset_rows_download_each_url_once`
- `failed_image_refresh_preserves_previous_good_paths`
- `team_asset_rows_are_bounded`
- `conditional_asset_get_reuses_cache`
- `stale_asset_cache_is_served_with_age`
- `no_asset_cache_and_no_network_returns_text_fallback`
- `cached_logo_decodes_to_texture`
- `undecodable_asset_shows_abbreviation`
- `rendered_logo_has_text_equivalent`
- `stale_schedule_or_assets_warning_is_visible`
- `github_release_asset_redirect_hosts_are_allowed`
- `team_asset_redirect_to_allowed_origin_is_followed`
- `team_asset_redirect_cannot_escape_allowed_origin`
