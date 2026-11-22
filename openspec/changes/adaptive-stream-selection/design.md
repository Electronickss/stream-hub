# Design

## Context

Depends on `nfl-streams-client`, which establishes the core library, YAML source registry, external player process handling, and display layout records. NFL remains the only league. This change adds capability estimation and a switching policy without changing how schedules or source files are read. See `proposal.md` for motivation and the capability specs for required behavior.

## Goals / Non-Goals

**Goals:**

- Keep all estimation and decision logic in the core so every shell behaves the same.
- Enable telemetry-driven decisions only when the player actually provides telemetry.
- Make every automatic decision explainable and reversible by the user.
- Keep probe traffic opt-in and small.

**Non-Goals:**

- Predicting future network conditions.
- Measuring stream quality before a stream is opened.
- Adding a default probe endpoint or sending device data anywhere.
- Changing league coverage or the source file schema from change one.

## Decisions

### 1. Probe design

`reqwest` performs an HTTP GET against a user-configured URL, measuring time to first byte, transfer rate over a bounded byte count, and variation across a small series of samples. Default state is off: no target means no probe. The interval is configurable with a conservative default. Probe results are stored with a timestamp so consumers can reject stale values.

Alternative considered: a built-in public speed-test endpoint. Rejected because it creates traffic the user did not choose and adds an external dependency.

### 2. Device capacity

CPU count and memory come from local OS APIs through `sysinfo`, combined with observed process CPU load to estimate available decode slots. The estimate is advisory and can be replaced by a manual value. It feeds ranking and the over-capacity warning, never a hard refusal to open a stream.

Alternative considered: a fixed per-OS constant. Rejected because hardware varies too widely to be useful.

### 3. mpv IPC telemetry

Players are launched with an IPC endpoint. On macOS and Linux this is a Unix domain socket; on Windows it is a named pipe. The core samples documented mpv properties for bitrate, frame size, frame rate, dropped frames, and cache state on a fixed interval, keeping a bounded rolling window per stream. A player that cannot provide IPC is marked telemetry-unavailable and stays playable.

Alternative considered: parsing player log output. Rejected because it is version-dependent and fragile. Alternative considered: requiring mpv. Rejected because non-mpv playback from change one must keep working.

### 4. Ranking model

Each candidate gets a deterministic score from configurable weights over: source priority, observed bitrate relative to measured headroom, telemetry stability, and device capacity pressure. Missing signals reduce confidence rather than being treated as zero quality. Ties break on source priority and then file order, matching change one. The score and contributing signals are returned with the ranking so the shell can display them.

### 5. Switching state machine

Per game, the core tracks Stable, Suspect, and Switching states. Degraded samples for the configured evaluation window move Stable to Suspect. Suspect moves to Switching only when a replacement beats the current stream by the configured margin, the cooldown has expired, signals are sufficient, and the game is not pinned. Switching stops the current process and launches the replacement; any failure returns to Stable with the original stream still available where possible.

Alternative considered: immediate switching on any stall. Rejected because it would flap on brief network hiccups and interrupt key moments.

### 6. Configuration and privacy

New optional config keys cover probe target, probe interval, evaluation window, switch margin, cooldown, decode capacity override, and per-game pin or auto-switch flags. Missing keys use documented defaults. No device information is included in probe requests, and no stream URL is modified.

### 7. Verification

Probe tests use a local mock HTTP server with scripted latency and throughput. Telemetry tests use a fake IPC server that emits scripted samples, including a disconnect case. Scoring and state-machine tests are table-driven with deterministic inputs. A shell test confirms display placement survives a switch.

## Risks / Trade-offs

- [mpv IPC differs on Windows] → Implement both socket transports and run the IPC test in the Windows CI job.
- [Probe adds traffic] → Off until the user sets a target, bounded payload, configurable interval.
- [Automatic switch interrupts a moment] → Evaluation window, margin, cooldown, and per-game pin.
- [Bad estimates cause wrong switches] → Show signals in the shell, allow manual capacity and full disable.
- [Many streams have no bitrate metadata] → Prefer observed telemetry, rank unknown candidates lower but still selectable.
- [Stale capability data] → Timestamp every estimate and reject values older than the configured window.

## Migration Plan

Applied after `nfl-streams-client` is applied. Existing config files remain valid because all new keys are optional. Rollback is a config change: disable automatic switching and remove the probe target. No data migration is needed.

## Open Questions

- Exact default weight and threshold values can be tuned after field testing without changing the specs or task order.
