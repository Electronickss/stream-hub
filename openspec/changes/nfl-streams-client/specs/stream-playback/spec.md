# Spec Delta

## Purpose

Turns a selected stream candidate into playback using a media player the user already has, keeping the Rust client free of a built-in video renderer.

## ADDED Requirements

### Requirement: External player handoff
The client MUST launch an external player process with the resolved stream URL as its argument.

#### Scenario: Start a stream
- **WHEN** the user selects a stream candidate
- **THEN** the configured external player starts with that URL and the stream becomes visible

### Requirement: Player detection and override
The client MUST detect supported players available on the system and MUST allow the user to override the launch command with a template.

#### Scenario: Override the default
- **WHEN** the user sets a custom player command template
- **THEN** that command is used for all launches instead of any detected default

### Requirement: Launch failure reporting
If no player is available or a launch fails, the client MUST report the failure to the user without terminating the application.

#### Scenario: Player not installed
- **WHEN** the configured player executable cannot be found
- **THEN** the client shows an actionable error and remains running so another stream can be selected

### Requirement: Unmodified URL passthrough
The client MUST pass the stream URL to the player without transcoding, proxying, or rewriting it.

#### Scenario: Source-specific URL
- **WHEN** a source entry contains a URL with query parameters
- **THEN** the player receives that exact URL unchanged

### Requirement: Concurrent playback
The client MUST support launching and tracking several player processes at the same time.

#### Scenario: Two games at once
- **WHEN** the user starts two streams
- **THEN** two independent player processes are running and each can be stopped individually
