# Spec Delta

## Purpose

Extends the external player process lifecycle established by `nfl-streams-client` so each launched player can expose a unique metrics endpoint without weakening launch, termination, or cleanup guarantees.

## MODIFIED Requirements

### Requirement: Process lifecycle
Each launched player MUST have a unique IPC endpoint, and stopping a stream MUST terminate its whole process tree, wait to reap the direct child, remove its endpoint, and clear any metrics subscription before the stream is considered stopped. Child processes MUST be killed when the client exits where the platform supports it. The endpoint MUST be usable for local playback metrics when the player supports IPC, and players without metrics support MUST remain playable.

#### Scenario: Stop one of two streams
- **WHEN** one of two playing streams is stopped
- **THEN** its process tree is terminated, its child is reaped, its endpoint is removed, its metrics subscription is cleared, and the other stream keeps playing

#### Scenario: Launch with stale endpoint
- **WHEN** a stale endpoint file or pipe name remains from a previous run
- **THEN** the client removes or replaces it before launching so the new stream receives a usable endpoint

#### Scenario: Metrics endpoint unavailable
- **WHEN** a player cannot provide an IPC metrics interface
- **THEN** the client still launches the stream, labels local metrics unavailable, and keeps normal process lifecycle behavior

#### Scenario: Metrics connection open during stop
- **WHEN** a stream with an active metrics connection is stopped
- **THEN** the connection is closed before the endpoint is removed and the stream is reported as stopped
