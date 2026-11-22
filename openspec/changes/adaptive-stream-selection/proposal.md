# Proposal

## Why

The first client picks a stream once and leaves it there, even if the connection degrades or a better source appears. On live games that means buffering during the moments that matter. NFL stays the focus; a client that knows its network headroom, its device decode budget, its observed endpoint behavior, and the actual health of mpv playback can pick a better source before the user notices a problem.

## What Changes

- Add a network capability model based on a user-configured active probe, observed throughput and RTT to the active stream endpoint where the HTTP client can provide them, and endpoint health for players that cannot report local playback health.
- Add a device capability model that estimates how many simultaneous decodes the machine can sustain.
- Add local playback metrics from mpv's IPC interface using a pinned property map with documented fallbacks for bitrate, resolution, frame rate, dropped frames, and cache state.
- Rank candidates by configured source priority plus current network headroom, with local playback metrics and device capacity used as confidence and degradation modifiers rather than as the sole ranking basis.
- Add automatic switching when conditions stay bad, with hysteresis, a cooldown, and a per-game user override.
- Expose the observed signals and the reason for each ranking in the shell so the decision is explainable.
- Preserve non-mpv playback: those streams still work, participate in network-level observation where available, and are marked as having no local playback metrics.
- Extend the versioned configuration and process lifecycle established by `nfl-streams-client` with adaptive keys and metrics endpoints; do not move shared behavior back into that change.

## Capabilities

### New Capabilities

- `network-capability`: Measure available throughput, latency, and jitter, and combine active probes with observed stream-endpoint behavior and playback health to report current headroom to other parts of the client.
- `device-capability`: Estimate local decode headroom and the number of concurrent streams the machine can sustain.
- `local-playback-metrics`: Observe per-stream quality and health from mpv's IPC interface using pinned properties and fallbacks, without requiring mpv for basic playback.
- `adaptive-selection`: Rank candidate streams from configured priority, network headroom, and available signals, and switch streams under a controlled policy.

### Modified Capabilities

- `cross-platform-shell`: Extend versioned configuration with optional adaptive keys while preserving the file format and upgrade rules from `nfl-streams-client`.
- `stream-playback`: Extend the existing child-process lifecycle so each launched player exposes a unique metrics endpoint when supported and clears it on stop, without changing launch or termination guarantees.

## Impact

- Extends `crates/stream-hub-core` with probe, endpoint-observation, device-capacity, local-metrics, and scoring modules; no new shell crates.
- New runtime dependency on mpv IPC for optional local playback metrics; mpv stays optional overall because non-mpv streams remain playable and can still use network-level signals.
- New configuration for probe interval, switch thresholds, cooldown, and per-game override.
- Additional network traffic from a small periodic probe and lightweight observation of already-open stream endpoints; all probe targets are user-configurable and no default target is shipped.
- No remote reporting of device information, stream URLs, or playback metrics.

## Dependencies

- Requires `nfl-streams-client` to be applied and archived first. Its core, source registry, process lifecycle, versioned config, and layout records are the base for this change.
