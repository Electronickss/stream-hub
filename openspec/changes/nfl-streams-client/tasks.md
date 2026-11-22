# Tasks

## Testing policy

- Every bug found during implementation MUST follow red-green: reproduce it with a failing automated test, implement the smallest correct fix, then verify that the same test passes.
- If a bug reveals behavior that is not captured in a spec scenario, add that scenario to the relevant delta spec before implementing the fix; the new scenario is the red test.
- No task is complete while a known bug lacks a passing regression test. Record the regression test name in the task or pull request.

## 1. Workspace, toolchain, and governance foundations

- [ ] 1.1 Create the Cargo workspace with `crates/stream-hub-core`, `crates/stream-hub-cli`, and the three shell crate directories, and verify `cargo metadata --no-deps` lists every member
- [ ] 1.2 Add the core dependencies (`tokio`, `reqwest`, `serde`, `yaml_serde`, `csv`, `chrono`, `chrono-tz`, `dirs`, `thiserror`, `process-wrap`) and verify `cargo build -p stream-hub-core` succeeds with no warnings
- [ ] 1.3 Add a `rust-toolchain.toml` pinning the MSRV and a `.gitignore` for `target/` and local config, and verify a clean clone contains no build artifacts; this change owns the toolchain file
- [ ] 1.4 Commit `Cargo.lock` and verify a clean-checkout release build resolves the same versions
- [ ] 1.5 Add `cargo audit` and `cargo deny` configuration with a documented severity threshold and license allowlist, wire both into CI on every pull request, and verify a known-bad fixture fails each gate
- [ ] 1.6 Document the required Rust version, config version, and OpenSpec commands in `README.md`, and verify the commands run from a fresh shell with OpenSpec on `PATH`

## 2. Sport schedule core

- [ ] 2.1 Define the league-neutral `Game` type (including `league`, `game_type`, and `gameday`) and `ScheduleProvider` trait in the core and verify a compile-time test asserts a mock provider satisfies the trait
- [ ] 2.2 Implement the NFL nflverse CSV adapter with column mapping and a checked-in season fixture, and verify the adapter test produces the expected game ids, teams, game type, week, and kickoff
- [ ] 2.3 Interpret `gametime` in Eastern time and convert to local with `chrono-tz`, and verify a DST-boundary test and a missing-`gametime` typed error
- [ ] 2.4 Implement date-range filtering against the dataset's Eastern/gameday date while displaying local kickoffs, and verify a Sunday window keeps the same games for a Pacific and a Tokyo user
- [ ] 2.5 Implement schedule caching with fetch age, offline fallback, conditional GET, timeout, byte cap, and maximum staleness, and verify tests cover fresh fetch, stale cache, no cache with no network, and a capped response
- [ ] 2.6 Document the schedule cache location, fetch contract, and staleness behavior in `docs/schedule.md`, and verify the documented path and thresholds match the code

## 3. Stream source registry core

- [ ] 3.1 Define and document the versioned YAML source schema with `version`, `defaults`, and `streams`, including allowlisted player identifiers, URL scheme allowlist, and file/entry/alias bounds, and verify `docs/source-file.md` contains a complete example that parses
- [ ] 3.2 Implement YAML loading with typed errors that include file path and list index, and verify the malformed-entry fixture produces an actionable error
- [ ] 3.3 Implement validation that skips invalid entries with warnings while keeping valid ones, and verify a mixed valid/invalid fixture yields one usable entry
- [ ] 3.4 Implement game matching by `(league, game_id)` with the `(league, season, game_type, week, gameday, home, away)` fallback, and verify tests cover both paths, a week-18 game-type collision, and an unmatched entry
- [ ] 3.5 Implement deterministic precedence sorting by descending priority then file order, and verify a tie case preserves file order
- [ ] 3.6 Add a test asserting the core and shipped artifacts contain no real stream URLs, using a non-URL sentinel in the example file, and verify it passes on an empty source path

## 4. Stream playback core

- [ ] 4.1 Implement player detection for mpv and VLC on `PATH` with a user command override defined in trusted config, and verify tests use a fake `PATH` and a fake config to exercise detection and override
- [ ] 4.2 Implement process launch with byte-for-byte URL passthrough, an allowed URL scheme check, and no shell interpolation, and verify a test captures the exact argument vector
- [ ] 4.3 Implement the child-process lifecycle with a unique IPC endpoint per stream, stale endpoint cleanup, process-group/Job-Object termination, wait-and-reap, and kill-on-parent-death where supported, and verify tests cover a missing executable, stopping one of two processes, and endpoint removal
- [ ] 4.4 Implement typed launch and stop failures that include player id and stream id, and verify no failure terminates the application
- [ ] 4.5 Document the player override syntax and allowlist in `docs/playback.md`, and verify the documented template launches in the CLI shell

## 5. CLI reference shell

- [ ] 5.1 Build `stream-hub-cli` commands to list games, list candidates, and play a candidate using the core, and verify each command runs against local fixtures
- [ ] 5.2 Add CLI output for schedule fetch age, stale labels, and skipped source warnings, and verify a stale-cache run shows the age and warnings
- [ ] 5.3 Add a `--version` command usable by installer CI, and verify it reports the crate version
- [ ] 5.4 Add an integration test that starts with no source file and shows the guidance message, and verify it exits cleanly with no candidates

## 6. Native shells and display handling

- [ ] 6.1 Create the winit control window in the Linux shell with an injectable display provider, a visible game list, and player-native geometry as the first placement path, and verify it starts with fake displays in CI
- [ ] 6.2 Implement Win32 `SetWindowPos` placement with frame read-back in the Windows shell, and verify a placement-math test with fake display bounds keeps a window fully inside its target and reports `verified`
- [ ] 6.3 Implement macOS placement with mpv-native geometry first and Accessibility-based `kAXPositionAttribute`/`kAXSizeAttribute` as best-effort, requesting permission explicitly, and verify a test reports `manual` when permission is unavailable and `verified` only when the frame matches
- [ ] 6.4 Implement grid and independently positioned layout state with a versioned JSON record per stream, and verify a persistence test restores two streams to their prior displays after a restart
- [ ] 6.5 Implement display-disconnect fallback to the primary display, and verify a test with a removed monitor reassigns the affected record
- [ ] 6.6 Implement the Wayland fallback that records intent and asks for manual placement, and verify the shell reports `manual` rather than success

## 7. Cross-platform CI and docs

- [ ] 7.1 Add a GitHub Actions matrix that builds and tests macOS, Linux, and Windows on every push, with the audit, deny, and lockfile gates from tasks 1.4-1.5, and verify all three jobs report success on a test branch
- [ ] 7.2 Add a release workflow that produces three shell artifacts, and verify a dry run lists one artifact per OS
- [ ] 7.3 Document build and run steps for each OS in `README.md`, and verify the commands succeed on the runner for that OS
- [ ] 7.4 Add an example source file with a non-URL sentinel value such as `REPLACE_WITH_STREAM_URL` and verify it passes the schema validation test and the no-URL test

## 8. Integration verification

- [ ] 8.1 Run an end-to-end CLI flow from a fixture schedule and source file through candidate selection to a fake player launch, and verify the fake player receives the expected URL and that its process is reaped
- [ ] 8.2 Run `openspec validate nfl-streams-client --strict` and verify it reports no errors
- [ ] 8.3 Re-read every spec requirement and confirm at least one passing test or observable shell behavior exists for each scenario
- [ ] 8.4 Audit all bugs found during implementation and verify each has a named regression test that failed before the fix and passes now

## Workflow follow-up

- Archive this change after review is satisfied, using the OpenSpec archive workflow, so its delta specs are promoted into `openspec/specs/` before either follow-up change is applied.
- Verify the archived result with `openspec status` and confirm the delta specs were promoted into `openspec/specs/`.
