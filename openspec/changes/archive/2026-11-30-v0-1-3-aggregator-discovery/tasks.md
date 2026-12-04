# Tasks

## 1. Version, worktree, and OpenSpec baseline

- [x] 1.1 Verify a fresh linked worktree is based on `origin/main` `b72a82b7b7e69dc76793847ed2a1842df8891430`; verify `git status --short --branch` and `git diff --check` are clean before edits.
- [x] 1.2 Bump workspace version in `Cargo.toml` and refresh `Cargo.lock` to `0.1.3`; verify `cargo metadata --no-deps --format-version 1` reports `0.1.3` for every member.
- [x] 1.3 Run `openspec validate v0-1-3-aggregator-discovery --strict` and `openspec status --change v0-1-3-aggregator-discovery`; verify all artifacts are complete.
- [x] 1.4 Recheck disk headroom; if less than 10 GiB free, stop and clean before builds, browser fixtures, or new dependencies.

## 2. Site research and parser profiles

- [x] 2.1 Define `<app_data>/config/v2/research-targets.yaml` and seed it with the five user-supplied URLs, including NFLBite home, NFLBite RedZone, Sportsurge live, StreamEast live, and TVSportsLive live; verify additional user-supplied URLs are accepted before implementation and that no URL is required to be a playable stream.
- [x] 2.2 Run bounded live research for every target using first-party links only, the 15s/16MB/3-redirect caps, and no JS rendering, browser automation, arbitrary web search, or challenge solving; verify `research_target_fetch_is_bounded` and `research_stays_within_supplied_hosts` pass.
- [x] 2.3 Record one site profile per distinct host in `docs/site-research.md` and machine-readable fixtures under `docs/site-research/fixtures/` with canonical URL shapes, landing/matchup/RedZone/stream path patterns, DOM selectors, link-label vocabulary, redirect chain, challenge markers, media MIME types, required headers/referrer/user-agent behavior, and a supported/unsupported verdict; verify `site_profile_schema_is_complete` passes.
- [x] 2.4 Capture redacted HTML/header fixtures for every supported target; verify no playable stream URL, cookie value, token, or session header appears in source, docs, fixtures, or tests via `research_fixtures_are_redacted`.
- [x] 2.5 Classify launch paths as `direct`, `manifest`, `embed`, or `page`, and mark unsupported when JS execution, multi-step automation, or undisclosed credentials are required; verify `unsupported_site_has_reason` and `no_adapter_for_unsupported_site` pass.
- [x] 2.6 Implement the generic static-HTML adapter plus one small per-host adapter for each supported researched profile; verify `generic_adapter_is_default`, `profile_selects_host_adapter`, `unknown_host_uses_generic_adapter`, and `profile_is_data_not_executable_code` pass.
- [x] 2.7 Implement stream extraction with at most one embed/manifest follow, accepted MIME types, scoped headers/referrer/user-agent, and validated player handoff; verify `direct_media_becomes_launch_ready`, `m3u8_manifest_becomes_launch_ready`, `mpd_manifest_becomes_launch_ready`, `embed_follow_resolves_stream`, `embed_follow_is_bounded`, `required_referrer_is_passed_to_player`, `cookie_header_comes_only_from_session`, and `headers_are_not_shell_interpolated` pass.
- [x] 2.8 Gate implementation on research evidence: the two NFLBite entries count as one supported host with static discovery and stage-two page candidates; Sportsurge, StreamEast, and TVSportsLive are unsupported and disabled with reasons; user approved single-host scope.

## 3. Feasibility gates

- [x] 3.1 Verify `keyring` store/retrieve/delete on macOS with a fake cookie; if unavailable, add a visible unavailable state and keep manual solving without persistence.
- [x] 3.2 Verify the profile-driven parser can launch a fixture stream end to end with the configured player template; verify `fixture_stream_launch_contract_passes` and no real stream URL is committed.
- [x] 3.3 Verify the release asset/checksum commands are available in the workflow before implementation starts.

## 4. Aggregator registry and config migration

- [x] 4.1 Define `AggregatorEntry {id, url, rank, enabled, kind}` and load `<app_data>/config/v2/aggregators.yaml`; verify `aggregator_seeds_are_ranked`, `supported_aggregators_are_enabled`, `unsupported_aggregators_are_disabled_with_reason`, `aggregator_kind_controls_redzone_discovery`, and `disabled_aggregator_is_not_fetched` pass.
- [x] 4.2 Seed `nflbite-home` games rank 1, `nflbite-redzone` redzone rank 2, `sportsurge-live` games rank 3, `streameast-live` games rank 4, and `tvsportslive-live` games rank 5; enable the two NFLBite entries and disable the other three with researched reasons; verify `seed_registry_matches_five_user_urls` passes without any playable stream URL in source.
- [x] 4.3 Preserve `source.path` and migrate `enabled_presets` into `<app_data>/config/v2/legacy-presets.json` as disabled entries with a Settings warning; verify `legacy_presets_are_disabled_after_migration` and `source_path_survives_v2_migration` pass.
- [x] 4.4 Invalidate warm cache on aggregator config change or site profile change; verify `aggregator_change_invalidates_warm_cache` and `profile_change_invalidates_warm_cache` pass.

## 5. Discovery, matching, health, and ranking

- [x] 5.1 Implement bounded HTTP fetch with 15s timeout, 16MB cap, 3 redirects, two attempts on timeout/5xx only, and page caps; verify `oversized_aggregator_response_is_bounded`, `redirect_limit_enforced`, `timeout_retry_is_once`, and `fourxx_is_not_retried` pass.
- [x] 5.2 Implement static-anchor rejection, canonicalization, dedupe, and DOM order indexing; verify `unsafe_schemes_are_rejected`, `ad_and_social_links_are_rejected`, `relative_url_resolves_against_base`, `tracking_params_are_stripped`, `duplicate_candidate_keeps_best_origin`, and `dom_order_is_stable` pass.
- [x] 5.3 Map stage-one matchup text using team asset aliases and schedule game keys; verify `two_team_link_matches_game`, `alias_matches_full_team_name`, `missing_schedule_match_is_unmatched`, and `redzone_link_uses_channel_key` pass.
- [x] 5.4 Implement stage-two watch/stream detection, profile extraction, and page-only candidates; verify `watch_link_becomes_candidate`, `profile_selector_extracts_stream`, `page_without_stream_link_is_page_only`, and `page_only_candidate_not_auto_launched` pass.
- [x] 5.5 Implement health state machine with HEAD/Range GET fallback, accepted MIME list, challenge detection, 40-probe cap, concurrency 4, and 3s probe timeout; verify `head_fallback_uses_range_get`, `hls_content_type_is_ok`, `challenge_marks_failed`, `health_probes_are_capped`, and `unprobed_candidate_stays_unknown` pass.
- [x] 5.6 Implement eligibility and strict ranking; verify `failed_candidate_excluded`, `unknown_ranks_after_ok`, `aggregator_rank_beats_dom_order`, `dom_order_beats_url_tiebreak`, `legacy_yaml_ranks_last`, and `human_pass_is_eligibility_only` pass.

## 6. Warm cache and click behavior

- [x] 6.1 Define warm cache schema and per-OS app-data path; verify `warm_cache_has_schema_version_and_expiry`, `cache_written_to_app_dir`, and `corrupt_cache_is_ignored_with_warning` pass.
- [x] 6.2 Implement launch-window trigger, in-app 11:00 CT timer, and manual `Warm now`; verify `launch_in_window_starts_warm`, `open_app_crosses_1100_starts_warm`, `outside_window_does_not_auto_warm`, `manual_warm_now_starts_pass`, `cst_and_cdt_boundaries_use_central_time` pass with an injectable clock.
- [x] 6.3 Implement expiry as kickoff + 30 or generated_at + 90 without kickoff; verify `afternoon_game_cache_survives_until_kickoff_plus_thirty`, `short_window_cache_uses_90_minute_floor`, and `expired_cache_is_stale` pass.
- [x] 6.4 Implement caps and drop-oldest overflow order; verify `cache_caps_enforced_on_write`, `old_failed_dropped_first`, `today_fresh_not_dropped_before_1300_ct`, and `seven_day_cleanup` pass.
- [x] 6.5 Implement click state machine for `Fresh`, `Stale`, `Warming`, `Missing`, and `Failed`; verify `fresh_click_launches_immediately`, `stale_click_launches_and_refreshes`, `warming_click_waits_eight_seconds_then_launches`, `missing_click_starts_bounded_warm`, and `failed_click_shows_progress_and_diagnostics` pass.
- [x] 6.6 Implement launch fallback chain; verify `failed_player_marks_candidate_and_tries_next`, `three_failures_show_error`, `choose_stream_override_launches_selected_candidate`, and `concurrent_launches_still_work` pass.

## 7. Team identity and game-day board

- [x] 7.1 Extend team asset aliases for discovered matchup text and verify all 32 NFL teams resolve; verify `all_32_nfl_team_aliases_resolve`, `unknown_alias_uses_abbreviation_fallback`, and `matchup_card_shows_full_team_identity` pass.
- [x] 7.2 Add `board` as the fourth schedule view mode without removing list/detail/grid; verify `board_mode_added_without_breaking_modes`, `board_mode_survives_restart`, and `board_keyboard_reachable` pass.
- [x] 7.3 Render board tiles with league-agnostic event fields and warm state; verify `redzone_tile_uses_channel_event`, `game_tile_shows_teams_and_candidate_count`, `warm_failure_badge_visible`, and `board_model_has_no_nfl_only_tile_type` pass.
- [x] 7.4 Launch board tiles through existing game/RedZone paths; verify `board_game_tile_launches_top_candidate`, `board_redzone_tile_launches_top_candidate`, and `second_board_tile_uses_existing_placement_state` pass.
- [x] 7.5 Preserve grid and multi-monitor behavior for discovered streams; verify `discovered_stream_launch_from_grid_uses_player_handoff`, `multiple_discovered_streams_keep_independent_display_assignment`, `discovered_stream_bounds_persist_across_restart`, and `display_topology_change_keeps_discovered_streams_reachable` pass.

## 8. Source file UI

- [x] 8.1 Replace `Save` with `Choose file` using an injectable chooser; verify `source_row_shows_choose_file_not_save`, `choose_file_persists_path_and_refreshes`, and `cancel_choose_file_is_noop` pass.
- [x] 8.2 Commit typed absolute and `~/...` paths on Enter with validation; verify `typed_absolute_path_commits_on_enter`, `typed_home_path_commits_on_enter`, `relative_path_is_rejected`, `missing_path_is_rejected`, and `invalid_extension_is_rejected` pass.
- [x] 8.3 Keep `Clear` immediate and helper text explicit; verify `clear_still_removes_source_path` and `source_helper_text_mentions_enter` pass.

## 9. Session handoff

- [x] 9.1 Add `Solve check` and `I solved it` controls wired to configured aggregator URLs; verify `solve_check_opens_configured_url`, `solve_check_uses_default_browser_externally`, and `no_automated_solving` pass.
- [x] 9.2 Parse and validate cookie headers with 8KB cap and token validation; verify `cookie_header_parses`, `oversized_cookie_header_rejected`, `malformed_cookie_pair_rejected`, and `cookie_value_never_logged` pass.
- [x] 9.3 Store and delete scoped secrets through keyring with non-secret expiry metadata; verify `session_key_includes_aggregator_and_host`, `shared_host_sessions_are_isolated`, `session_expiry_after_24_hours`, `delete_session_removes_secret_and_metadata`, and `keyring_unavailable_shows_status` pass.
- [x] 9.4 Invalidate warm cache and retry after import; verify `session_import_invalidates_warm_cache`, `session_import_triggers_bounded_retry`, and `blocked_aggregator_can_launch_after_manual_session` pass.

## 10. Documentation, verification, and release

- [x] 10.1 Add `docs/aggregators.md`, `docs/site-research.md`, and fixture redaction guidance; update source/schedule docs for registry, parser profiles, warm cache, board, Choose file, and manual session handoff. Verify docs contain no playable stream URLs and match config keys.
- [x] 10.2 Run the full verification gate: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo audit`, `cargo deny check`, `cargo run -p stream-hub-macos -- --smoke-test`, `git diff --check`, plus strict OpenSpec validate/status.
- [x] 10.3 Verify release workflow produces tag `v0.1.3` with `SHA256SUMS` and four platform assets; verify asset names with `gh release view v0.1.3 --json assets --jq '.assets[].name'` and checksums with `shasum -a 256 -c SHA256SUMS`.
  - Release run `46479256180` published https://github.com/Electronickss/stream-hub/releases/tag/v0.1.3 with `SHA256SUMS`, both macOS DMGs, the Linux binary, and the Windows executable.
  - `shasum -a 256 -c SHA256SUMS` matched all four assets.
- [x] 10.4 Follow up after implementation: request review, then archive the change with the OpenSpec archive workflow so delta specs are promoted.

## Workflow follow-up

- Do not start implementation before the research and feasibility gates in sections 2 and 3 pass.
- Keep all playable URLs in fixtures as sentinels such as `REPLACE_WITH_STREAM_URL`.
