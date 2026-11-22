# Spec Delta

## Purpose

Estimates how much decoding work a machine can sustain so the client does not recommend or keep open more simultaneous streams than the device can handle.

## ADDED Requirements

### Requirement: Decode capacity estimate
The client MUST estimate the number of simultaneous video decodes the device can sustain using local hardware information and observed process load.

#### Scenario: Capacity reported
- **WHEN** the client initializes on a supported OS
- **THEN** it reports a decode capacity estimate using only local information and without elevated privileges

### Requirement: Concurrency warning
The client MUST surface a warning when the number of active streams exceeds the estimated decode capacity.

#### Scenario: Too many streams
- **WHEN** a user opens more streams than the estimated capacity
- **THEN** the shell warns that playback may degrade and names the active count and estimated capacity

### Requirement: User capacity override
The user MUST be able to override the estimated decode capacity with a fixed value.

#### Scenario: Override applied
- **WHEN** the user sets a manual decode capacity
- **THEN** all warnings and recommendations use that value instead of the estimate

### Requirement: No remote device data
Device capability information MUST stay on the local machine.

#### Scenario: No telemetry upload
- **WHEN** capability estimation runs
- **THEN** no device information is sent to the schedule source, probe target, or stream source
