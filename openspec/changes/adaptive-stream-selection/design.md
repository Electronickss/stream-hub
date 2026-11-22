# Design

## Context

Depends on `nfl-streams-client`, which establishes the core library, YAML source registry, external player process handling, versioned configuration, and display layout records. NFL remains the only league. This change adds capability estimation and a switching policy without changing how schedules or source files are read. See `proposal.md` for motivation and the capability specs for required behavior.

Review decisions applied here: configured priority plus network headroom drives ranking; mpv-local metrics are optional and named `local-playback-metrics`; players without local metrics are still observed at the network level where possible; mpv properties and fallbacks are pinned; and no automatic switch occurs when every signal is unknown.

## Goals / Non-Goals

**Goals:**

- Keep all estimation and decision logic in the core so every shell behaves the same.
- Enable local-metric decisions only when the player actually provides metrics.
- Still produce defensible rankings for non-mpv streams using network headroom and endpoint observation.
- Make every automatic decision explainable and reversible by the user.
- Keep probe traffic opt-in and small.

**Non-Goals:**

- Predicting future network conditions.
- Measuring stream quality before a stream is opened.
- Adding a default probe endpoint, a third-party speed test, or remote reporting of device or playback data.
- Changing league coverage or the source file schema from change one.
- Requiring mpv for playback or for automatic selection.

## Decisions

### 1. Network observation

`reqwest` performs an HTTP GET against a user-configured URL, measuring time to first byte, transfer rate over a bounded byte count, and variation across a small series of samples. Default state is off: no target means no active probe. The interval is configurable with a conservative default. Probe results are stored with a timestamp so consumers can reject stale values.

For already-open streams, the core also records network-level signals from the stream endpoint: observed throughput and RTT or connection timing where the HTTP client exposes them. This observation MUST NOT modify the URL, buffer or inspect stream contents beyond existing playback, or send data to a third party. If neither local playback metrics nor endpoint signals are available, network headroom remains unknown.

Alternative considered: a built-in public speed-test endpoint. Rejected because it creates traffic the user did not choose and adds an external dependency.

### 2. Device capacity

CPU count and memory come from local OS APIs through `sysinfo`, combined with observed process CPU load to estimate available decode slots. The estimate is advisory and can be replaced by a manual value. It feeds ranking and the over-capacity warning, never a hard refusal to open a stream.

Alternative considered: a fixed per-OS constant. Rejected because hardware varies too widely to be useful.

### 3. Local playback metrics

The capability is named `local-playback-metrics` and its spec directory uses that name. Players are launched with an IPC endpoint inherited from change one's process lifecycle. On macOS and Linux this is a Unix domain socket; on Windows it is a named pipe created through a maintained Windows named-pipe crate added to the locked dependency graph. Unique endpoints prevent concurrent streams from colliding, and stale endpoints are removed before launch.

The core samples a pinned mpv property map on a fixed interval:

- Bitrate: `cache-speed`, falling back to a delta of `demuxer-cache-state.fw-bytes` over time, then unknown.
- Resolution: `video-params/w` and `video-params/h`, falling back to `width` and `height`, then unknown.
- Frame rate: `container-fps`, falling back to `estimated-vf-fps`, then unknown.
- Dropped frames: `frame-drop-count`, falling back to `decoder-frame-drop-count`, then unknown.
- Cache state: `demuxer-cache-state`, falling back to `cache-duration` and `cache-speed`, then unknown.

A property that is unavailable or returns an unsupported shape becomes an unknown metric, never zero. The map and its fallbacks are covered by a fixture test so mpv version changes are visible. A player that cannot provide IPC is marked metrics-unavailable and stays playable.

Alternative considered: parsing player log output. Rejected because it is version-dependent and fragile. Alternative considered: requiring mpv. Rejected because non-mpv playback from change one must keep working.

### 4. Ranking model

Each candidate gets a deterministic score from configurable weights over configured source priority and current network headroom as the primary inputs. Local playback metrics, network endpoint observation, and device capacity pressure modify confidence and degradation state rather than being required inputs. Missing signals reduce confidence rather than being treated as zero quality. Ties break on source priority and then file order, matching change one. The score and contributing signals are returned with the ranking so the shell can display them.

### 5. Switching state machine

Per game, the core tracks Stable, Suspect, and Switching states. Degraded samples for the configured evaluation window move Stable to Suspect. Degradation may come from local playback metrics or from network-level observation for streams without local metrics. Suspect moves to Switching only when a replacement beats the current stream by the configured margin, the cooldown has expired, sufficient signals exist, and the game is not pinned. If network capability is unknown and no stream has local metrics or endpoint observation, the client makes no automatic switch.

Switching stops the current process through change one's process lifecycle, launches the replacement, and reuses the display assignment. Any failure returns to Stable with the original stream still available where possible.

Alternative considered: immediate switching on any stall. Rejected because it would flap on brief network hiccups and interrupt key moments.

### 6. Configuration and privacy

New optional config keys cover probe target, probe interval, evaluation window, switch margin, cooldown, decode capacity override, and per-game pin or auto-switch flags. Missing keys use documented defaults. The versioned configuration rules from `cross-platform-shell` still apply. No device information is included in probe requests, no stream URL is modified, and no local playback metric is sent anywhere.

### 7. Verification

Probe tests use a local mock HTTP server with scripted latency and throughput. Endpoint-observation tests use a fake HTTP response sequence with missing timing data. Local-metric tests use fake IPC servers that emit pinned mpv property snapshots, fallback cases, and a disconnect case. Scoring and state-machine tests are table-driven with deterministic inputs, including an all-signals-unknown case. A shell test confirms display placement survives a switch.

## Risks / Trade-offs

- [mpv IPC differs on Windows] → Use the named-pipe crate, run the IPC test in the Windows CI job, and fall back to unknown metrics.
- [mpv property names drift] → Pin the property map and fallbacks in a fixture test; missing properties become unknown.
- [Probe adds traffic] → Off until the user sets a target, bounded payload, configurable interval.
- [Non-mpv streams lack local metrics] → Use network-level observation where possible and report the missing local signal.
- [Automatic switch interrupts a moment] → Evaluation window, margin, cooldown, and per-game pin.
- [Bad estimates cause wrong switches] → Show signals in the shell, allow manual capacity and full disable.
- [All signals unknown] → No automatic switch; ranking may still use configured priority but confidence stays low.
- [Stale capability data] → Timestamp every estimate and reject values older than the configured window.

## Migration Plan

Applied after `nfl-streams-client` is applied and archived. Existing config files remain valid because all new keys are optional. Rollback is a config change: disable automatic switching and remove the probe target. No data migration is needed.

## Open Questions

- Exact default weight and threshold values can be tuned after field testing without changing the specs or task order.
