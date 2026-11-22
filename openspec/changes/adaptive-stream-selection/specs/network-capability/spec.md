# Spec Delta

## Purpose

Gives the client an estimate of current network headroom so stream choices can be made before playback actually fails, using both measured capacity and what real playback is achieving.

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
- **THEN** it sends no probe requests and reports network capacity as unknown

### Requirement: Passive playback signal
The client MUST include observed playback health from active streams when estimating current usable capacity.

#### Scenario: Playback underperforms the probe
- **WHEN** the probe reports high throughput but active streams repeatedly stall
- **THEN** the reported usable capacity reflects the observed playback health rather than the probe alone

### Requirement: Headroom reporting
The client MUST expose a current headroom estimate derived from the probe and playback signals, together with the time of the last successful probe.

#### Scenario: Read headroom
- **WHEN** another part of the client requests network capability
- **THEN** it receives the headroom estimate, latency, jitter, and probe age

### Requirement: Probe failure isolation
A failed probe MUST NOT stop playback or block stream selection, and MUST mark capability as degraded or unknown.

#### Scenario: Target unreachable
- **WHEN** the configured probe target cannot be reached
- **THEN** existing playback continues and the capability report shows the failure with its timestamp
