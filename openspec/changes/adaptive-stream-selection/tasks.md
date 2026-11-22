# Tasks

## 1. Configuration and capability types

- [ ] 1.1 Add optional config keys for probe target, probe interval, evaluation window, switch margin, cooldown, decode capacity override, and per-game pin flags, and verify an old config file still loads with defaults
- [ ] 1.2 Define shared `NetworkCapability`, `DeviceCapability`, and `StreamSample` types in the core, and verify a round-trip serialization test passes

## 2. Network capability

- [ ] 2.1 Implement the active probe against the configured target with throughput, latency, and jitter measurement, and verify a mock HTTP server test produces expected values
- [ ] 2.2 Implement probe scheduling and a no-target no-traffic path, and verify no request is sent when the target is empty
- [ ] 2.3 Implement timestamped capability storage with stale-value rejection, and verify a test rejects a sample older than the configured window
- [ ] 2.4 Implement probe failure isolation with a degraded or unknown state, and verify playback continues in an unreachable-target test
- [ ] 2.5 Document probe configuration and privacy behavior in `docs/network.md`, and verify no default target appears in shipped config

## 3. Device capability

- [ ] 3.1 Implement local CPU and memory detection with an estimated decode slot count, and verify a test runs without elevated privileges on all three CI targets
- [ ] 3.2 Implement the manual capacity override and the over-capacity warning input, and verify a test shows the warning only above the chosen limit
- [ ] 3.3 Add a test asserting no device information is included in probe or stream requests, and verify it passes
- [ ] 3.4 Document the override in `docs/device.md`, and verify the documented key loads in the CLI reference shell

## 4. Stream telemetry

- [ ] 4.1 Launch mpv with an IPC endpoint on macOS and Linux using a Unix socket, and verify a fake IPC server test receives a connection
- [ ] 4.2 Implement the Windows named-pipe IPC endpoint, and verify the connection test passes in the Windows CI job
- [ ] 4.3 Implement periodic sampling of bitrate, resolution, frame rate, dropped frames, and cache state, and verify a scripted sample test records all five fields
- [ ] 4.4 Implement the rolling sample window and trend report, and verify a degrading-sequence test reports degradation
- [ ] 4.5 Implement telemetry-unavailable and stale labels for non-mpv or disconnected players, and verify playback continues in both cases
- [ ] 4.6 Document telemetry fields and limits in `docs/telemetry.md`, and verify the example output matches the sampled fields

## 5. Adaptive selection policy

- [ ] 5.1 Implement deterministic candidate scoring from priority, headroom, stability, and capacity pressure, and verify a table-driven test produces the expected ranking
- [ ] 5.2 Implement confidence handling for missing signals, and verify that a no-telemetry case ranks on priority and headroom and reports the missing signal
- [ ] 5.3 Implement the Stable/Suspect/Switching state machine with the evaluation window, margin, and cooldown, and verify tests cover a brief stall, a sustained stall, a marginal candidate, and a cooldown block
- [ ] 5.4 Implement the sufficient-signal guard that blocks automatic switching, and verify a no-network-no-telemetry test makes no switch
- [ ] 5.5 Implement per-game pin and auto-switch override, and verify a pinned stream is never switched
- [ ] 5.6 Implement switch execution that stops the old process, launches the replacement, and reuses the display assignment, and verify a shell test keeps placement on a secondary display
- [ ] 5.7 Implement decision output for the shell with ranking, signals, switch reason, and previous stream, and verify the CLI prints it after a scripted switch

## 6. Integration verification

- [ ] 6.1 Run an end-to-end CLI flow with a mock probe server and fake mpv IPC that forces a switch, and verify the replacement player receives the expected URL and display
- [ ] 6.2 Run `openspec validate adaptive-stream-selection --strict` and verify it reports no errors
- [ ] 6.3 Re-read every spec requirement and confirm at least one passing test or observable shell behavior exists for each scenario

## Workflow follow-up

- Apply this change only after `nfl-streams-client` has been applied.
- Archive the change after review is satisfied, using the OpenSpec archive workflow.
- Verify the archived result with `openspec status`.
