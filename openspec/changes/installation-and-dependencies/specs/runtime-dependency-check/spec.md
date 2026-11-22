# Spec Delta

## Purpose

Tells the user exactly which runtime components are missing before playback is attempted, so setup failures are diagnosed at install time instead of during a game.

## ADDED Requirements

### Requirement: First-run dependency check
On first start, and after each upgrade, the client MUST check for its required runtime components and report each as present or missing.

#### Scenario: First start on a clean machine
- **WHEN** the client starts for the first time without a supported player installed
- **THEN** it reports that player as missing before any stream is selected

### Requirement: Actionable missing-component report
For each missing component, the client MUST state what it is used for and the exact command or step that resolves it.

#### Scenario: Missing player
- **WHEN** mpv is not found
- **THEN** the client explains that mpv is needed for playback and telemetry and shows the correct install command for that OS

### Requirement: Re-check before playback
The client MUST re-check required components when a stream is launched and report a stale or missing dependency instead of silently failing.

#### Scenario: Player removed after setup
- **WHEN** the player was present at first run but has since been uninstalled
- **THEN** launching a stream reports the missing player with the install command and does not crash

### Requirement: Manual override path
The user MUST be able to supply a path to an existing player executable instead of installing another copy.

#### Scenario: Custom player location
- **WHEN** the user points the client at a player binary outside the standard install path
- **THEN** the dependency check treats that component as satisfied and playback uses the supplied path
