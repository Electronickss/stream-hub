# Spec Delta

## Purpose

Ranks candidate streams against current conditions and moves playback to a better source when the current one stays bad, while keeping the user in control and avoiding constant switching.

## ADDED Requirements

### Requirement: Condition-aware ranking
The client MUST rank candidates using configured source priority and network headroom as primary inputs, with available local playback metrics, stream-endpoint observation, and device capacity pressure as modifiers.

#### Scenario: Better source available
- **WHEN** two candidates exist and one has local metrics showing a higher stable bitrate within current headroom
- **THEN** that candidate ranks above the other despite equal configured priority

#### Scenario: No local metrics
- **WHEN** neither candidate has local playback metrics but network headroom is known
- **THEN** ranking uses configured priority and network headroom and the shell says that local metrics were unavailable

#### Scenario: Endpoint observation only
- **WHEN** a candidate has no local metrics but has a stable stream-endpoint observation within headroom
- **THEN** that observation can improve its confidence without being represented as local playback quality

### Requirement: Sustained degradation trigger
The client MUST NOT switch streams until degraded conditions persist for a configured evaluation window.

#### Scenario: Brief stall ignored
- **WHEN** a stream stalls for less than the evaluation window and then recovers
- **THEN** no switch occurs

#### Scenario: Sustained stall switches
- **WHEN** a stream remains degraded beyond the evaluation window and a better candidate exists
- **THEN** the client switches to the better candidate

### Requirement: Hysteresis and cooldown
The client MUST require a replacement candidate to beat the current stream by a configured margin and MUST respect a cooldown between automatic switches.

#### Scenario: Marginal improvement rejected
- **WHEN** another candidate is only slightly better than the current stream
- **THEN** no switch occurs

#### Scenario: Cooldown enforced
- **WHEN** a switch happened recently and conditions degrade again
- **THEN** the client waits for the cooldown to expire or defers to user action

### Requirement: Sufficient signal for automatic switching
Automatic switching MUST be disabled unless the client has enough signal to make a defensible ranking.

#### Scenario: All signals unknown
- **WHEN** network capability is unknown and no active stream has local playback metrics or endpoint observation
- **THEN** the client does not switch automatically and reports that the signals are insufficient

#### Scenario: Local metrics missing but network known
- **WHEN** network headroom is known but local playback metrics are unavailable
- **THEN** automatic switching remains possible with reduced confidence and the shell identifies the missing signal

### Requirement: Per-game user override
The user MUST be able to pin a stream or disable automatic switching for an individual game.

#### Scenario: Pinned stream
- **WHEN** a game's stream is pinned and conditions degrade
- **THEN** the client does not switch and shows that the pin prevented it

### Requirement: Switch preserves placement
When a switch occurs, the client MUST reuse the display assignment and layout of the stream being replaced.

#### Scenario: Switch a popped-out stream
- **WHEN** a stream placed on a secondary display is switched
- **THEN** the replacement opens on that same display in the same window placement

### Requirement: Decision transparency
The shell MUST show the current ranking, the signals used, and the reason for any automatic switch.

#### Scenario: Explain the switch
- **WHEN** an automatic switch completes
- **THEN** the shell shows the previous stream, the new stream, and the signal that triggered the change
