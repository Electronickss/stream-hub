# Spec Delta

## Purpose

Extends external player detection and launch behavior so playback is gated only when no supported player exists, while honoring manual overrides and keeping mpv optional.

## MODIFIED Requirements

### Requirement: Player detection and override
The client MUST detect supported players available on the system and MUST allow the user to override the launch command with a template defined in trusted configuration. At least one supported player MUST be available before playback; mpv MUST NOT be required when another supported player is available.

#### Scenario: Override the default
- **WHEN** the user sets a custom player command template in trusted configuration
- **THEN** that command is used for all launches instead of any detected default

#### Scenario: VLC available without mpv
- **WHEN** VLC is detected and mpv is not
- **THEN** playback is allowed and the shell reports that mpv-specific local playback metrics are unavailable

#### Scenario: No supported player
- **WHEN** no supported player is detected and no manual override is configured
- **THEN** playback is blocked by the dependency preflight and the shell offers install or manual-path options

### Requirement: Launch failure reporting
If no player is available or a launch fails, the client MUST report the failure to the user without terminating the application.

#### Scenario: Player not installed
- **WHEN** the configured player executable cannot be found
- **THEN** the client shows an actionable error and remains running so another stream can be selected

#### Scenario: Preflight blocks launch
- **WHEN** a stream launch is attempted while no supported player is available
- **THEN** the launch is not attempted, the dependency report is shown, and the application remains running
