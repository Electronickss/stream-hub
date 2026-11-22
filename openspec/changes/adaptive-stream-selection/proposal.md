# Proposal

## Why

The first client picks a stream once and leaves it there, even if the connection degrades or a better source appears. On live games that means buffering during the moments that matter. NFL stays the focus; a client that knows its network headroom, its device decode budget, and the actual health of each stream can pick a better source before the user notices a problem.

## What Changes

- Add a network capability model based on a periodic active throughput/latency probe combined with observed playback health.
- Add a device capability model that estimates how many simultaneous decodes the machine can sustain.
- Add per-stream telemetry from mpv's IPC interface, including bitrate, resolution, frame rate, dropped frames, and cache state.
- Add a scoring step that ranks candidate streams against current network and device capability.
- Add automatic switching when conditions stay bad, with hysteresis, a cooldown, and a per-game user override.
- Expose the observed stats and the reason for each ranking in the shell so the decision is explainable.
- Preserve non-mpv playback: those streams still work, they just do not participate in telemetry-driven switching.

## Capabilities

### New Capabilities

- `network-capability`: Measure available throughput, latency, and jitter, and report current headroom to other parts of the client.
- `device-capability`: Estimate local decode headroom and the number of concurrent streams the machine can sustain.
- `stream-telemetry`: Observe per-stream quality and health from a running player where the player exposes it.
- `adaptive-selection`: Rank candidate streams from capability and telemetry signals, and switch streams under a controlled policy.

### Modified Capabilities

None. No archived specs exist yet; this change follows `nfl-streams-client` and should be applied after it.

## Impact

- Extends `crates/stream-hub-core` with probe, telemetry, and scoring modules; no new shell crates.
- New runtime dependency on mpv IPC for telemetry; mpv becomes the recommended player for adaptive mode but stays optional overall.
- New configuration for probe interval, switch thresholds, cooldown, and per-game override.
- Additional network traffic from a small periodic probe; all probe targets must be user-configurable.
