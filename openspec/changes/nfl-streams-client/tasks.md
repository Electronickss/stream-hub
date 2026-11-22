# Tasks

## 1. Workspace and toolchain

- [ ] 1.1 Create the Cargo workspace with `crates/stream-hub-core`, `crates/stream-hub-cli`, and the three shell crate directories, and verify `cargo metadata --no-deps` lists every member
- [ ] 1.2 Add the pinned core dependencies (`tokio`, `reqwest`, `serde`, `serde_yaml`, `csv`, `chrono`, `chrono-tz`, `dirs`) and verify `cargo build -p stream-hub-core` succeeds with no warnings
- [ ] 1.3 Add a `rust-toolchain.toml` and `.gitignore` for `target/` and local config, and verify a clean clone contains no build artifacts
- [ ] 1.4 Document the required Rust version and the OpenSpec commands in `README.md`, and verify the commands run from a fresh shell with OpenSpec on `PATH`

## 2. Sport schedule core

- [ ] 2.1 Define the league-neutral `Game` type and `ScheduleProvider` trait in the core and verify a compile-time test asserts a mock provider satisfies the trait
- [ ] 2.2 Implement the NFL nflverse CSV adapter with column mapping and a checked-in season fixture, and verify the adapter test produces the expected game ids, teams, week, and kickoff
- [ ] 2.3 Implement Eastern-to-local kickoff conversion with `chrono-tz` and verify a DST-boundary test returns the expected local times
- [ ] 2.4 Implement date-range filtering against local dates and verify a test with a Sunday window excludes Saturday and Monday games
- [ ] 2.5 Implement schedule caching in the OS app data directory with fetch age and offline fallback, and verify tests cover a fresh fetch, a stale cache, and no cache with no network
- [ ] 2.6 Document the schedule cache location and refresh behavior in `docs/schedule.md`, and verify the documented path matches the code's resolved path

## 3. Stream source registry core

- [ ] 3.1 Define and document the YAML source schema with `version`, `defaults`, and `streams`, and verify `docs/source-file.md` contains a complete example that parses
- [ ] 3.2 Implement YAML loading with typed errors that include file path and list index, and verify the malformed-entry fixture produces an actionable error
- [ ] 3.3 Implement validation that skips invalid entries with warnings while keeping valid ones, and verify a mixed valid/invalid fixture yields one usable entry
- [ ] 3.4 Implement game matching by `game_id` with the season/week/team fallback, and verify tests cover both paths and an unmatched entry
- [ ] 3.5 Implement deterministic precedence sorting by descending priority then file order, and verify a tie case preserves file order
- [ ] 3.6 Add a test asserting the core and shipped artifacts contain no stream URLs, and verify it passes on an empty source path

## 4. Stream playback core

- [ ] 4.1 Implement player detection for mpv and VLC on `PATH` with a user command override, and verify tests use a fake `PATH` to exercise detection and override
- [ ] 4.2 Implement process launch with byte-for-byte URL passthrough and no shell interpolation, and verify a test captures the exact argument vector
- [ ] 4.3 Implement a child-process registry with per-stream stop and typed launch failures, and verify tests cover a missing executable and stopping one of two processes
- [ ] 4.4 Document the player override syntax in `docs/playback.md`, and verify the documented template launches in the CLI shell

## 5. CLI reference shell

- [ ] 5.1 Build `stream-hub-cli` commands to list games, list candidates, and play a candidate using the core, and verify each command runs against local fixtures
- [ ] 5.2 Add CLI output for schedule fetch age and skipped source warnings, and verify a stale-cache run shows the age and warnings
- [ ] 5.3 Add an integration test that starts with no source file and shows the guidance message, and verify it exits cleanly with no candidates

## 6. Native shells and display handling

- [ ] 6.1 Create the winit control window in the Linux shell with display enumeration and a visible game list, and verify it starts on the Linux CI runner and lists detected monitors
- [ ] 6.2 Implement Win32 window placement in the Windows shell and verify a placement-math test with fake display bounds keeps a window fully inside its target
- [ ] 6.3 Implement AppKit frame placement in the macOS shell and verify a placement-math test with fake display bounds matches the Windows result
- [ ] 6.4 Implement grid and pop-out layout state with a JSON record per stream, and verify a persistence test restores two streams to their prior displays after a restart
- [ ] 6.5 Implement display-disconnect fallback to the primary display, and verify a test with a removed monitor reassigns the affected record
- [ ] 6.6 Implement the Wayland fallback that records intent and asks for manual placement, and verify the shell reports the fallback state rather than success

## 7. Cross-platform CI and docs

- [ ] 7.1 Add a GitHub Actions matrix that builds and tests macOS, Linux, and Windows on every push, and verify all three jobs report success on a test branch
- [ ] 7.2 Add a release workflow that produces three shell artifacts, and verify a dry run lists one artifact per OS
- [ ] 7.3 Document build and run steps for each OS in `README.md`, and verify the commands succeed on the runner for that OS
- [ ] 7.4 Add an example source file with placeholder URLs only and verify it passes the schema validation test

## 8. Integration verification

- [ ] 8.1 Run an end-to-end CLI flow from a fixture schedule and source file through candidate selection to a fake player launch, and verify the fake player receives the expected URL
- [ ] 8.2 Run `openspec validate nfl-streams-client --strict` and verify it reports no errors
- [ ] 8.3 Re-read every spec requirement and confirm at least one passing test or observable shell behavior exists for each scenario

## Workflow follow-up

- Archive the change after review is satisfied, using the OpenSpec archive workflow.
- Verify the archived result with `openspec status` and confirm the delta specs were promoted into `openspec/specs/`.
