# Spec Delta

## Purpose

Gives the client an estimate of current network headroom from active probes, active stream endpoints, and observed playback health so stream choices can be made before playback fails.

## ADDED Requirements

### Requirement: Active network probe
The client MUST run a periodic active probe against a user-configured target to measure available throughput, latency, and jitter.

#### Scenario: Probe completes
- **WHEN** the probe interval elapses and a target is configured
- **THEN** the client records a throughput estimate, a latency sample, and a jitter sample without interrupting playback

### Requirement: No unconfigured probe traffic
The client MUST NOT send probe traffic to any target the user has not explicitly configured.

#### Scenario: No target configured
- **WHEN** the client starts with no probe target
- **THEN** it sends no probe requests and reports active-probe capacity as unknown

### Requirement: Stream endpoint observation
For an already-open stream, the client MUST record network-level throughput and RTT or connection timing to the stream endpoint where the HTTP client exposes those signals. Observation MUST NOT modify the stream URL, inspect stream contents beyond existing playback, or send data to a third party.

#### Scenario: Endpoint timing available
- **WHEN** an active stream's HTTP client exposes throughput and timing data
- **THEN** the client records an endpoint sample with its timestamp

#### Scenario: Endpoint timing unavailable
- **WHEN** an active stream's HTTP client does not expose timing or throughput data
- **THEN** the endpoint sample is recorded as unknown and playback continues

### Requirement: Passive playback signal
The client MUST include observed playback health from active streams when estimating current usable capacity. Playback health MAY come from local playback metrics or from stream-endpoint observation.

#### Scenario: Playback underperforms the probe
- **WHEN** the probe reports high throughput but active streams repeatedly stall
- **THEN** the reported usable capacity reflects the observed playback health rather than the probe alone

#### Scenario: Non-mpv stream observed at endpoint level
- **WHEN** a non-mpv stream has no local playback metrics but its endpoint shows sustained low throughput
- **THEN** the reported usable capacity reflects that endpoint observation and the missing local signal is labeled

### Requirement: Headroom reporting
The client MUST expose a current headroom estimate derived from the probe, endpoint observations, and playback signals, together with the time of the last successful sample.

#### Scenario: Read headroom
- **WHEN** another part of the client requests network capability
- **THEN** it receives the headroom estimate, latency, jitter, sample age, and the signals that contributed

### Requirement: Stale signal rejection
Network capability consumers MUST reject samples older than the configured evaluation window.

#### Scenario: Old probe sample
- **WHEN** the last successful probe is older than the configured window
- **THEN** the capability report marks headroom stale and automatic switching does not rely on it

### Requirement: Probe failure isolation
A failed probe MUST NOT stop playback or block stream selection, and MUST mark capability as degraded or unknown.

#### Scenario: Target unreachable
- **WHEN** the configured probe target cannot be reached
- **THEN** existing playback continues and the capability report shows the failure with its timestamp
