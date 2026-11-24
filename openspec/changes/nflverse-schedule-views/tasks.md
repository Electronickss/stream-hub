# Tasks

## 1. Version and configuration baseline

- [x] 1.1 Bump the workspace version in `Cargo.toml` and refresh `Cargo.lock` to `0.1.2`; verify `cargo metadata --no-deps --format-version 1` reports `0.1.2` for every member and `git diff --check` is clean.
- [x] 1.2 Add `schedule.lookahead_days`, `view.mode`, and `assets.enabled` with serde defaults while keeping `CONFIG_VERSION` at 1; verify `config_defaults_include_view_and_assets` and `existing_v1_config_still_loads` pass.
- [x] 1.3 Reject invalid stored view modes and out-of-range lookahead on load with a diagnostic; verify `invalid_view_mode_falls_back_to_list` and `invalid_lookahead_falls_back_to_default` pass.

## 2. Configurable lookahead

- [x] 2.1 Add a core `games_in_lookahead(games, now, days)` helper using local date boundaries and replace the hard-coded seven-day filter in the shell; verify `default_lookahead_is_seven_days`, `shorter_and_longer_lookahead_boundaries`, and `lookahead_uses_local_date_boundaries` pass.
- [x] 2.2 Wire the Settings lookahead control to save accepted 1-30 values and refresh immediately; verify `change_window_saves_and_refreshes` and `lookahead_control_rejects_out_of_range` pass.
- [x] 2.3 Change status text to report the configured day count and total games; verify `status_reports_configured_lookahead` passes.

## 3. NFLverse team assets in core

- [x] 3.1 Define `TeamAsset`/`TeamAssets` and map the nflverse team CSV columns for colors, square logo, and wordmark by uppercase abbreviation; verify `team_asset_fixture_maps_nflverse_columns` and `assets_join_by_abbreviation_not_name` pass.
- [x] 3.2 Implement bounded HTTPS fetch against the pinned nflverse release with an asset-host allowlist and per-row validation; verify `asset_response_over_byte_limit_is_bounded`, `non_allowlisted_asset_host_is_ignored`, and `malformed_asset_row_keeps_valid_teams` pass.
- [x] 3.3 Cache the dataset and downloaded PNGs in the per-OS application data directory with conditional GET and last-good-cache fallback; verify `team_asset_cache_written_to_app_dir`, `conditional_asset_get_reuses_cache`, `stale_asset_cache_is_served_with_age`, and `no_asset_cache_and_no_network_returns_text_fallback` pass.
- [x] 3.4 Guarantee text fallback and ignore non-image values; verify `unknown_team_uses_neutral_fallback` and `non_image_asset_value_is_ignored` pass.

## 4. Shell views and consolidated settings

- [x] 4.1 Add `view_mode` and `selected_game_id` to `App`, persist the mode, and add the mode selector; verify `view_mode_switch_keeps_loaded_games`, `view_mode_survives_restart`, and `corrupt_view_mode_falls_back_to_list` pass.
- [x] 4.2 Replace the inline Sources panel with a Settings section containing source path, lookahead, view mode, and asset controls; verify `settings_section_exposes_all_options`, `source_path_save_clear_still_refreshes`, and `settings_collapse_keeps_schedule_visible` pass.
- [x] 4.3 Render the list view with local date, kickoff, week, game type, and team identity; verify `list_view_shows_team_and_kickoff` and `list_row_launches_best_candidate` pass.
- [x] 4.4 Render the detail view with full game metadata and ordered candidates with reasons; verify `detail_view_shows_full_game_metadata`, `detail_candidates_keep_order_and_reason`, and `detail_view_without_candidates_is_explicit` pass.
- [x] 4.5 Render the grid view as date-grouped, reflowing cards; verify `grid_groups_games_by_local_date`, `grid_reflows_at_narrow_width`, and `grid_card_launches_best_candidate` pass.
- [x] 4.6 Add `egui_extras` image support and decode cached PNGs into a bounded texture cache; verify `cached_logo_decodes_to_texture`, `undecodable_asset_shows_abbreviation`, and `rendered_logo_has_text_equivalent` pass.
- [x] 4.7 Surface stale schedule and asset state, and keep every control keyboard reachable; verify `stale_schedule_or_assets_warning_is_visible` and `all_controls_reachable_by_keyboard` pass.

## 5. Documentation and verification

- [x] 5.1 Update `docs/schedule.md` for the lookahead contract and add `docs/team-assets.md` for asset source, cache, allowlist, and fallback; verify the documented config keys match the code and no real stream URLs appear in any fixture or doc.
- [x] 5.2 Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`; verify all three exit zero with no new warnings.
- [x] 5.3 Run `cargo audit`, `cargo deny check`, `cargo run -p stream-hub-macos -- --smoke-test` (the shell crate is a library; the macOS binary is the smoke-test entry point), and `git diff --check`; verify all four pass and report the smoke-test output. Smoke output: `smoke test ok: version 1, 0 presets, 0 layout records, 0 warnings`. `cargo audit` reported 6 allowed unmaintained warnings and no vulnerabilities; `cargo deny check` reported advisories, bans, licenses, and sources ok.

## Workflow follow-up

- Request review of the change, then archive it with the OpenSpec archive workflow so the delta specs are promoted before starting follow-up changes.
