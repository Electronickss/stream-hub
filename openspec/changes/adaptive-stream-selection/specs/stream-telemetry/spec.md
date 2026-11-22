# Spec Delta

## Purpose

Observes the real quality of each playing stream so selection decisions are based on what the player is actually experiencing, not just source metadata.

## ADDED Requirements

### Requirement: Player telemetry sampling
When the active player exposes a telemetry interface, the client MUST sample bitrate, resolution, frame rate, dropped frames, and cache state from it.

#### Scenario: mpv telemetry available
- **WHEN** a stream plays in mpv with its telemetry interface available
- **THEN** the client records periodic samples of bitrate, resolution, frame rate, dropped frames, and cache state

### Requirement: Telemetry history
The client MUST retain a rolling window of recent samples for each active stream.

#### Scenario: Trend available
- **WHEN** a stream has been playing long enough to produce several samples
- **THEN** the client can report whether quality is improving, stable, or degrading over that window

### Requirement: Telemetry-unavailable streams remain playable
If the player exposes no telemetry, the stream MUST remain playable and MUST be marked as having no telemetry.

#### Scenario: Non-mpv player
- **WHEN** the user plays a stream in a player without a telemetry interface
- **THEN** playback works normally and the shell labels that stream as telemetry unavailable

### Requirement: Telemetry disconnect handling
Loss of the telemetry connection MUST be detected and reported without stopping the player.

#### Scenario: Interface disappears
- **WHEN** the telemetry interface becomes unavailable mid-playback
- **THEN** the client marks telemetry stale, keeps playback running, and reports the last sample age
