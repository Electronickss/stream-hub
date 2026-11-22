# Spec Delta

## Purpose

Estimates how many simultaneous streams the local machine can decode so selection can avoid overloading the device without refusing playback.

## ADDED Requirements

### Requirement: Local decode capacity estimate
The client MUST estimate available decode slots from local CPU count, memory, and observed process load without requiring elevated privileges.

#### Scenario: Capacity estimate available
- **WHEN** the client starts adaptive selection on a supported OS
- **THEN** it produces a timestamped decode-capacity estimate from local signals only

### Requirement: Manual capacity override
The user MUST be able to replace the estimated decode capacity with a manual value.

#### Scenario: Override the estimate
- **WHEN** the user sets a manual decode capacity
- **THEN** selection uses that value and the shell labels the capacity as manually configured

### Requirement: Advisory over-capacity signal
Device capacity MUST be advisory: it may lower ranking confidence and raise an over-capacity warning, but it MUST NOT prevent the user from opening a stream.

#### Scenario: Opening beyond capacity
- **WHEN** the user starts more streams than the estimated capacity
- **THEN** the client shows an over-capacity warning and still starts the stream

### Requirement: No remote device reporting
Device information MUST NOT be included in probe requests, stream requests, or local playback metric reports.

#### Scenario: Probe request contents
- **WHEN** an active probe request is sent
- **THEN** it contains no CPU, memory, process load, or other device-identifying information
