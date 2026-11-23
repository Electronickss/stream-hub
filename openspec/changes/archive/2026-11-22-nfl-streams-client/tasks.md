# Tasks

## 1. Workspace and toolchain

- [x] 1.1 Create the Cargo workspace with `crates/stream-hub-core`, `crates/stream-hub-cli`, and the three shell crate directories, and verify `cargo metadata --no-deps` lists every member
- [x] 1.2 Add the pinned core dependencies (`tokio`, `reqwest`, `serde`, `serde_yaml`, `csv`, `chrono`, `chrono-tz`, `dirs`) and verify `cargo build -p stream-hub-core` succeeds with no warnings
- [x] 1.3 Add a `rust-toolchain.toml` and `.gitignore` for `target/` and local config, and verify a clean clone contains no build artifacts
- [x] 1.4 Document the required Rust version and the OpenSpec commands in `README.md`; `openspec validate nfl-streams-client --strict` passes locally

## 2. Sport schedule core

- [x] 2.1 Define the league-neutral `Game` type and `ScheduleProvider` trait in the core and verify a mock provider satisfies the trait — `schedule_fixture_maps_nflverse_columns`
- [x] 2.2 Implement the NFL nflverse CSV adapter with column mapping and a checked-in season fixture — `schedule_fixture_maps_nflverse_columns`
- [x] 2.3 Implement Eastern-to-local kickoff conversion with `chrono-tz` — `eastern_kickoff_converts_to_local_zone`, `nonexistent_dst_time_is_typed_error`
- [x] 2.4 Implement date-range filtering against local dates — `sunday_window_uses_local_date_boundaries`, `missing_gametime_is_typed_error`
- [x] 2.5 Implement schedule caching in the OS app data directory with fetch age and offline fallback — `conditional_get_uses_cache_and_reports_age`, `stale_cache_is_served_when_source_fails`, `no_cache_and_no_network_is_error`
- [x] 2.6 Document the schedule cache location and refresh behavior in `docs/schedule.md`, and verify the documented path matches the code's resolved path

## 3. Stream source registry core

- [x] 3.1 Define and document the YAML source schema with `version`, `defaults`, and `streams` — `example_source_file_matches_schema`
- [x] 3.2 Implement YAML loading with typed errors that include file path and list index — `yaml_source_loads_with_sentinel_and_warnings`, `malformed_entries_are_skipped_with_actionable_warnings`
- [x] 3.3 Implement validation that skips invalid entries with warnings while keeping valid ones — `malformed_entries_are_skipped_with_actionable_warnings`
- [x] 3.4 Implement game matching by `game_id` with the season/week/team fallback — `matching_supports_stable_id_fallback_and_collisions`
- [x] 3.5 Implement deterministic precedence sorting by descending priority then file order — `precedence_is_deterministic`
- [x] 3.6 Add a test asserting the core and shipped artifacts contain no stream URLs — `preset_candidates_have_no_real_stream_urls`
- [x] 3.7 Add built-in `sportsurge` and `nflbite` presets with landing-page URLs and starter-source guidance — `preset_candidates_have_no_real_stream_urls`
- [x] 3.8 Implement runtime aggregator discovery with bounded HTML fetch/parse and warnings for an unreachable aggregator — `discovery_health_checks_and_auto_selects`
- [x] 3.9 Implement candidate health checks and score-based automatic selection — `discovery_health_checks_and_auto_selects`
- [x] 3.10 Implement versioned human-test report persistence and operator forwarding — `human_test_report_persists_and_bias_selection`
- [x] 3.11 Derive the Sunday afternoon RedZone window from loaded NFL games — `redzone_window_requires_sunday_afternoon`
- [x] 3.12 Discover RedZone-labelled links only during that window and keep them separate from game candidates — `redzone_discovery_is_window_gated`, `redzone_candidates_survive_matching`
- [x] 3.13 Accept manual `channel: redzone` source entries without game identifiers — `manual_redzone_entry_is_valid`

## 4. Stream playback core

- [x] 4.1 Implement player detection for mpv and VLC on `PATH` with a user command override — `executable_detection_uses_fake_path`
- [x] 4.2 Implement process launch with byte-for-byte URL passthrough and no shell interpolation — `build_command_passes_url_byte_for_byte`
- [x] 4.3 Implement a child-process registry with per-stream stop and typed launch failures — `concurrent_players_can_be_stopped_individually`, `play_auto_selects_and_reaps_fake_player`
- [x] 4.4 Document the player override syntax in `docs/playback.md`, and verify the documented template launches in the CLI shell — `placement_args_are_added_for_mpv`
- [x] 4.5 Query mpv window handles over its JSON IPC socket without blocking playback on IPC failure — `mpv_window_id_parses_ipc_response`
- [x] 4.6 Verify forwarding failures are non-fatal after a report is persisted locally — `report_forward_failure_remains_non_fatal`

## 5. CLI reference shell

- [x] 5.1 Build `stream-hub-cli` commands to list games, list candidates, and auto-play the best candidate for a game — `play_auto_selects_and_reaps_fake_player`
- [x] 5.2 Add CLI output for schedule fetch age, stale schedule state, and skipped source warnings — `conditional_get_uses_cache_and_reports_age`, `missing_source_shows_guidance_and_exits_cleanly`
- [x] 5.3 Add an integration test that starts with no source file and shows the guidance message — `missing_source_shows_guidance_and_exits_cleanly`
- [x] 5.4 Offer a RedZone start control only during the Sunday window with a healthy candidate — `redzone_control_requires_window_and_healthy_candidate`

## 6. Native shells and display handling

- [x] 6.1 Create the shared winit/eframe control window with display enumeration and a visible game list — `smoke_test_creates_os_state_without_network`
- [x] 6.2 Native Win32 window placement uses the queried player window handle — `native_placement_reports_backend_for_supported_platforms`
- [x] 6.3 Native AppKit frame placement uses the queried player window handle — `native_placement_reports_backend_for_supported_platforms`
- [x] 6.4 Implement grid and pop-out layout state with a JSON record per stream — `layout_state_persists_and_restores`
- [x] 6.5 Implement display-disconnect fallback to the primary display — `layout_math_and_disconnect_fallback`
- [x] 6.6 Wayland fallback records manual placement and shows user guidance — `wayland_placement_uses_manual_status`
- [x] 6.7 Make the control window game-first with an advanced diagnostics view — `play_auto_selects_and_reaps_fake_player`
- [x] 6.8 Arrange external player windows into grid tiles while retaining manual guidance when placement is unavailable — `grid_bounds_and_manual_fallback_cover_all_active_streams`
- [x] 6.9 Detect the window backend from the GUI context and record it in serialized placement state — `window_backend_kind_is_serialized`, `window_backend_is_detected_from_display_handle`

## 7. Cross-platform CI and docs

- [x] 7.1 Add a GitHub Actions matrix that builds and tests macOS, Linux, and Windows on every push; verified by CI runs `45074575999` and `45078531370`
- [x] 7.2 Add a release workflow that publishes four uniquely named shell artifacts to GitHub Releases on `v*` tags, including macOS arm64 and x64; raw-binary packaging verified by release runs `45078534837` and `45080168502`
- [x] 7.3 Document build and run steps for each OS in `README.md`, and verify the commands succeed on the runner for that OS
- [x] 7.4 Add an example source file with placeholder URLs only and verify it passes the schema validation test — `example_source_file_matches_schema`
- [x] 7.5 Add Intel macOS (`x86_64-apple-darwin`) to CI and release matrices; verified by CI run `45078531370` and release build run `45078534837`
- [x] 7.6 Package macOS release builds as versioned `.dmg` files containing `Stream Hub.app`; verified by draft release run `45089647286`, public release run `45089956602`, and local launch of the public Intel app bundle

## 8. Integration verification

- [x] 8.1 Run an end-to-end CLI flow from a fixture schedule and source file through candidate selection to a fake player launch — `play_auto_selects_and_reaps_fake_player`
- [x] 8.2 Run `openspec validate nfl-streams-client --strict` and verify it reports no errors; passes locally
- [x] 8.3 Re-read every spec requirement and confirm at least one passing test or observable shell behavior exists for each scenario; see regression coverage sections in `docs/`
- [x] 8.4 Fix native shell startup to enumerate displays from the active eframe frame; verified by `displays_from_headless_frame_are_empty` and local macOS launch without an event loop recreation error

## 9. Schedule loading repair

- [x] 9.1 Use the published nflverse schedule release URL — `default_schedule_url_uses_published_nflverse_release`
- [x] 9.2 Filter fetched rows to the requested season and skip historical rows without kickoff times — `fetch_season_filters_published_dataset`
- [x] 9.3 Preserve HTTP status details when no cache exists — `http_status_error_is_reported_without_cache`
- [x] 9.4 Show only games in the next seven local days — `upcoming_games_are_limited_to_seven_days`
- [x] 9.5 Update schedule docs for the live feed shape and the upcoming-game window

## Bug regression ledger

- Manual playable YAML entries were ineligible because health was `Unknown`; covered by `malformed_entries_are_skipped_with_actionable_warnings` and `discovery_health_checks_and_auto_selects`.
- Fake `mpv` PATH fixture reused `sleep`, which was not available on every runner; covered by `play_auto_selects_and_reaps_fake_player`.
- Stable `game_id` precedence was not deterministic against fallback matching; covered by `precedence_is_deterministic`.
- Clipboard/display-topology regressions were not found; layout fallback is covered by `layout_math_and_disconnect_fallback`.
- Report forwarding failures aborted before the local report was preserved; covered by `report_forward_failure_remains_non_fatal`.
- RedZone candidates were not represented as a channel and were dropped by game matching; covered by `redzone_discovery_is_window_gated` and `redzone_candidates_survive_matching`.
- External-player grid placement had no backend-aware fallback; covered by `wayland_placement_uses_manual_status` and `grid_bounds_and_manual_fallback_cover_all_active_streams`.
- Linux placement called Xlib function-pointer fields as methods; covered by the Linux matrix in CI run `45074575999`.
- Windows IPC used a nonexistent Tokio named-pipe client type and imported a Unix-only config helper; covered by the Windows matrix in CI run `45074575999`.
- Native shells created and discarded a winit event loop before eframe startup, which failed on macOS with `EventLoop can't be recreated`; covered by `displays_from_headless_frame_are_empty`, the single GUI event loop scenario, PR check run `45083623888`, and the public `v0.1.0` Intel app bundle launch.
- macOS release binaries opened in TextEdit from Finder; covered by the DMG packaging scenario and the public `v0.1.0` DMGs, which mount `Stream Hub.app` with version `0.1.0`.
- The default schedule URL returned HTTP 404; covered by `default_schedule_url_uses_published_nflverse_release`.
- The published dataset's historical rows have blank kickoff times and were rejected before season filtering; covered by `fetch_season_filters_published_dataset`.
- HTTP status errors were collapsed into a generic unavailable error with no cache; covered by `http_status_error_is_reported_without_cache`.
- The shell showed every loaded game instead of the upcoming window; covered by `upcoming_games_are_limited_to_seven_days`.

## Workflow follow-up

- Draft publish verification for `v0.0.0-draft-test` passed in release run `45080168502`; no public release was created.
- Native shell fix passed PR checks in run `45083623888`; draft release `v0.0.0-draft-fix` passed release run `45084023479`. The tag-triggered public publish run `45083938043` was cancelled before publication.
- The `v0.0.0-draft-fix` Intel asset has SHA-256 `95d9ed66b1e454a30050b00e7bf7340499097543163015184d89d4255974f62d`; `--smoke-test` passed and a normal launch stayed alive without an event loop recreation error.
- Public release `v0.1.0` passed release run `45089956602` and is live at https://github.com/Electronickss/stream-hub/releases/tag/v0.1.0 with both macOS DMGs, Linux binary, Windows binary, and `SHA256SUMS`.
- Public Intel DMG verification: app metadata version `0.1.0`, `--smoke-test` passed, binary launch stayed alive, and `open "Stream Hub.app"` started the app process.
- Schedule repair verified locally: the CLI returned 11 games for `2026-11-22` from the live nflverse feed and the full gate passed with 48 tests.
- Schedule repair passed PR checks in run `45112400600`; PR https://github.com/Electronickss/stream-hub/pull/4 merged as `492be0e98f141593fd319d8b2adefaf600ef5860`.
- Public release `v0.1.1` passed release run `45112735079` and is live at https://github.com/Electronickss/stream-hub/releases/tag/v0.1.1 with both macOS DMGs, Linux binary, Windows binary, and `SHA256SUMS`.
- Public `v0.1.1` verification: `SHA256SUMS` matched every asset, both DMGs mounted `Stream Hub.app` with version `0.1.1`, the ARM binary was `arm64`, and the Intel shell fetched and cached 272 live games for `2026`.
- Archived the change with `openspec archive nfl-streams-client --yes` as `2026-11-22-nfl-streams-client`.
- Verified the archived result with `openspec validate --all --strict` and `openspec validate --specs --strict`; the delta specs were promoted into `openspec/specs/`.
