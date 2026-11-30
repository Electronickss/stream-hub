# session-handoff Specification

## Purpose

Adds a manual exception path for challenged aggregators without automating solving, reading arbitrary browser profiles, or exposing session material in logs or source control.

## Requirements

### Requirement: Manual human check
The client MUST open a blocked aggregator for human intervention and MUST require explicit confirmation before attempting session reuse.

#### Scenario: Open configured site
- **WHEN** the user selects `Solve check` for an aggregator
- **THEN** the client opens that aggregator's configured URL in the default browser and records that a manual check was requested

#### Scenario: No automated solving
- **WHEN** a site presents a challenge
- **THEN** the client does not attempt to solve it, bypass it, or drive the browser automatically

#### Scenario: Explicit completion
- **WHEN** the user selects `I solved it`
- **THEN** the client reveals the scoped session input and keeps the configured aggregator associated with the retry

### Requirement: Scoped session capture
The client MUST accept only a manually supplied, scoped cookie header and MUST reject malformed or oversized input.

#### Scenario: Valid cookie header
- **WHEN** the user pastes a `name=value; ...` cookie header of at most 8KB with valid token characters
- **THEN** the client parses it for the selected aggregator and canonical host only

#### Scenario: Invalid or oversized header
- **WHEN** the pasted header is malformed or exceeds 8KB
- **THEN** the client rejects it, leaves existing session state unchanged, and shows an actionable message

#### Scenario: No cookie logging
- **WHEN** session parsing, storage, or retry succeeds or fails
- **THEN** diagnostics log only aggregator id, host, byte length, and result, never cookie names or values

### Requirement: Session storage and lifecycle
Session secrets MUST be stored only in the OS keyring, MUST expire, MUST be deletable, and MUST remain isolated per aggregator and host.

#### Scenario: Scoped key
- **WHEN** a session is stored for an aggregator
- **THEN** its key includes app name, aggregator id, and canonical host so two aggregators on the same host do not share a session

#### Scenario: Keyring unavailable
- **WHEN** no keyring backend is available
- **THEN** the client shows that session persistence is unavailable and does not fall back to plaintext storage

#### Scenario: Expiry and deletion
- **WHEN** a session is older than 24 hours or the user selects `Delete session`
- **THEN** the client removes the secret and its non-secret expiry metadata and stops using it

### Requirement: Retry after session import
A successful session import MUST invalidate warm data and trigger a bounded retry for the affected aggregator.

#### Scenario: Import invalidates cache
- **WHEN** a scoped session is stored successfully
- **THEN** warm candidate cache is invalidated so pre-session candidates are not reused

#### Scenario: Retry blocked aggregator
- **WHEN** the user retries the aggregator after a valid session import
- **THEN** discovery runs with the scoped session and candidates become available without exposing the session in logs or repo files
