# Tasks

## Testing policy

- Every bug found during implementation MUST follow red-green: reproduce it with a failing automated test, implement the smallest correct fix, then verify that the same test passes.
- If a bug reveals behavior that is not captured in a spec scenario, add that scenario to the relevant delta spec before implementing the fix; the new scenario is the red test.
- No task is complete while a known bug lacks a passing regression test. Record the regression test name in the task or pull request.

## 1. Configuration and capability types

- [ ] 1.1 Add optional config keys for probe target, probe interval, evaluation window, switch margin, cooldown, decode capacity override, and per-game pin flags to the versioned configuration from `cross-platform-shell`, and verify an old config file still loads with defaults
- [ ] 1.2 Define shared `NetworkCapability`, `DeviceCapability`, `EndpointSample`, and `StreamSample` types in the core, and verify a round-trip serialization test passes

## 2. Network capability and endpoint observation

- [ ] 2.1 Implement the active probe against the configured target with throughput, latency, and jitter measurement, and verify a mock HTTP server test produces expected values
- [ ] 2.2 Implement probe scheduling and a no-target no-traffic path, and verify no request is sent when the target is empty
- [ ] 2.3 Implement timestamped capability storage with stale-value rejection, and verify a test rejects a sample older than the configured window
- [ ] 2.4 Implement network-level observation of already-open stream endpoints for throughput and RTT or connection timing where the HTTP client exposes them, without modifying URLs or inspecting stream content, and verify a test reports unknown when timing data is unavailable
- [ ] 2.5 Implement probe and endpoint-observation failure isolation with a degraded or unknown state, and verify playback continues in an unreachable-target test
- [ ] 2.6 Document probe and endpoint-observation configuration and privacy behavior in `docs/network.md`, and verify no default target appears in shipped config

## 3. Device capability

- [ ] 3.1 Implement local CPU and memory detection with an estimated decode slot count, and verify a test runs without elevated privileges on all three CI targets
- [ ] 3.2 Implement the manual capacity override and the over-capacity warning input, and verify a test shows the warning only above the chosen limit
- [ ] 3.3 Add a test asserting no device information is included in probe, endpoint, or stream requests, and verify it passes
- [ ] 3.4 Document the override in `docs/device.md`, and verify the documented key loads in the CLI reference shell

## 4. Local playback metrics

- [ ] 4.1 Reuse the unique IPC endpoint from change one's process lifecycle for macOS and Linux with a Unix socket, and verify a fake IPC server test receives a connection
- [ ] 4.2 Add a maintained Windows named-pipe dependency to the lockfile, implement the Windows IPC endpoint, and verify the connection test passes in the Windows CI job
- [ ] 4.3 Implement socket and named-pipe permission checks with actionable errors, and verify tests cover a permission-denied endpoint and a stale endpoint replacement
- [ ] 4.4 Pin the mpv property map and fallbacks for bitrate (`cache-speed` → `demuxer-cache-state.fw-bytes` delta → unknown), resolution (`video-params/w`/`h` → `width`/`height` → unknown), frame rate (`container-fps` → `estimated-vf-fps` → unknown), dropped frames (`frame-drop-count` → `decoder-frame-drop-count` → unknown), and cache state (`demuxer-cache-state` → `cache-duration`/`cache-speed` → unknown), and verify a fixture test exercises every primary, fallback, and unknown path
- [ ] 4.5 Implement periodic sampling of the pinned fields and a rolling window, and verify a degrading-sequence test reports degradation
- [ ] 4.6 Implement metrics-unavailable and stale labels for non-mpv or disconnected players, and verify playback continues in both cases
- [ ] 4.7 Document local metric fields, units, fallbacks, and limits in `docs/local-metrics.md`, and verify the example output matches the sampled fields

## 5. Adaptive selection policy

- [ ] 5.1 Implement deterministic candidate scoring from configured source priority and network headroom as primary inputs, with local metrics, endpoint observation, and capacity pressure as modifiers, and verify a table-driven test produces the expected ranking
- [ ] 5.2 Implement confidence handling for missing signals, and verify that a non-mpv stream with known network headroom ranks without local metrics and reports the missing signal
- [ ] 5.3 Implement the Stable/Suspect/Switching state machine with the evaluation window, margin, and cooldown, and verify tests cover a brief stall, a sustained stall, a marginal candidate, and a cooldown block
- [ ] 5.4 Implement the sufficient-signal guard that blocks automatic switching when network capability is unknown and no stream has local metrics or endpoint observation, and verify the all-signals-unknown test makes no switch
- [ ] 5.5 Implement per-game pin and auto-switch override, and verify a pinned stream is never switched
- [ ] 5.6 Implement switch execution that stops the old process through change one's process lifecycle, clears its IPC endpoint and metrics subscription, launches the replacement, and reuses the display assignment, and verify a shell test keeps placement on a secondary display
- [ ] 5.7 Implement decision output for the shell with ranking, signals, switch reason, and previous stream, and verify the CLI prints it after a scripted switch

## 6. Integration verification

- [ ] 6.1 Run an end-to-end CLI flow with a mock probe server and fake mpv IPC that forces a switch, and verify the replacement player receives the expected URL and display
- [ ] 6.2 Run an end-to-end CLI flow with a non-mpv player, endpoint observation only, and a forced switch, and verify the decision output names the missing local-metrics signal
- [ ] 6.3 Run `openspec validate adaptive-stream-selection --strict` and verify it reports no errors
- [ ] 6.4 Re-read every spec requirement and confirm at least one passing test or observable shell behavior exists for each scenario
- [ ] 6.5 Audit all bugs found during implementation and verify each has a named regression test that failed before the fix and passes now

## Workflow follow-up

- Apply this change only after `nfl-streams-client` has been applied and archived; the dependency is declared in `.openspec.yaml`.
- Archive the change after review is satisfied, using the OpenSpec archive workflow.
- Verify the archived result with `openspec status`.
