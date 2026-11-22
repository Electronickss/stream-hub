# Spec Delta

## Purpose

Turns a selected stream candidate into playback using a media player the user already has, keeping the Rust client free of a built-in video renderer and managing the player process for its whole lifetime.

## ADDED Requirements

### Requirement: External player handoff
The client MUST launch an external player process with the resolved stream URL as its argument.

#### Scenario: Start a stream
- **WHEN** the user selects a stream candidate
- **THEN** the configured external player starts with that URL and the stream becomes visible

### Requirement: Player detection and override
The client MUST detect supported players available on the system and MUST allow the user to override the launch command with a template defined in trusted configuration.

#### Scenario: Override the default
- **WHEN** the user sets a custom player command template in trusted configuration
- **THEN** that command is used for all launches instead of any detected default

### Requirement: Launch failure reporting
If no player is available or a launch fails, the client MUST report the failure to the user without terminating the application.

#### Scenario: Player not installed
- **WHEN** the configured player executable cannot be found
- **THEN** the client shows an actionable error and remains running so another stream can be selected

### Requirement: Unmodified URL passthrough
The client MUST pass the stream URL to the player without transcoding, proxying, or rewriting it, and MUST NOT interpolate a shell command.

#### Scenario: Source-specific URL
- **WHEN** a source entry contains a URL with query parameters
- **THEN** the player receives that exact URL unchanged

### Requirement: Concurrent playback
The client MUST support launching and tracking several player processes at the same time.

#### Scenario: Two games at once
- **WHEN** the user starts two streams
- **THEN** two independent player processes are running and each can be stopped individually

### Requirement: Process lifecycle
Each launched player MUST have a unique IPC endpoint, and stopping a stream MUST terminate its whole process tree, wait to reap the direct child, and remove its endpoint before the stream is considered stopped. Child processes MUST be killed when the client exits where the platform supports it.

#### Scenario: Stop one of two streams
- **WHEN** one of two playing streams is stopped
- **THEN** its process tree is terminated, its child is reaped, its endpoint is removed, and the other stream keeps playing

#### Scenario: Launch with stale endpoint
- **WHEN** a stale endpoint file or pipe name remains from a previous run
- **THEN** the client removes or replaces it before launching so the new stream receives a usable endpoint
