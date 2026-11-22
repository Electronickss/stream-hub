# Spec Delta

## Purpose

Observes the real quality of mpv playback through its IPC interface using pinned properties and documented fallbacks, so selection decisions are based on what the player is actually experiencing without making mpv a playback requirement.

## ADDED Requirements

### Requirement: Pinned mpv property map
When mpv exposes its IPC interface, the client MUST sample a pinned property map with these fallbacks:

- bitrate: `cache-speed`, then a delta of `demuxer-cache-state.fw-bytes` over time, then unknown
- resolution: `video-params/w` and `video-params/h`, then `width` and `height`, then unknown
- frame rate: `container-fps`, then `estimated-vf-fps`, then unknown
- dropped frames: `frame-drop-count`, then `decoder-frame-drop-count`, then unknown
- cache state: `demuxer-cache-state`, then `cache-duration` and `cache-speed`, then unknown

#### Scenario: Primary properties available
- **WHEN** mpv returns all primary properties in the pinned map
- **THEN** the client records bitrate, resolution, frame rate, dropped frames, and cache state from those properties

#### Scenario: Fallback properties used
- **WHEN** mpv omits a primary property but provides its documented fallback
- **THEN** the client records the sampled field from the fallback and labels it as fallback-derived

#### Scenario: Property unavailable
- **WHEN** mpv provides neither a primary property nor its fallback
- **THEN** that field is recorded as unknown and MUST NOT be substituted with zero

### Requirement: Metrics sampling interval
The client MUST sample the pinned property map on a fixed interval and attach a timestamp to every sample.

#### Scenario: Periodic sample
- **WHEN** a stream has been playing for longer than one sampling interval
- **THEN** the client has at least one timestamped sample for it

### Requirement: Metrics history
The client MUST retain a rolling window of recent samples for each active stream.

#### Scenario: Trend available
- **WHEN** a stream has been playing long enough to produce several samples
- **THEN** the client can report whether quality is improving, stable, or degrading over that window

### Requirement: Metrics-unavailable streams remain playable
If the player exposes no IPC metrics interface, the stream MUST remain playable and MUST be marked as having no local playback metrics.

#### Scenario: Non-mpv player
- **WHEN** the user plays a stream in a player without a metrics interface
- **THEN** playback works normally and the shell labels that stream as local metrics unavailable

### Requirement: Metrics disconnect handling
Loss of the metrics connection MUST be detected and reported without stopping the player.

#### Scenario: Interface disappears
- **WHEN** the metrics interface becomes unavailable mid-playback
- **THEN** the client marks local metrics stale, keeps playback running, and reports the last sample age
