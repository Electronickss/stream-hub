# Spec Delta

## Purpose

Tells the user exactly which runtime components are missing before playback is attempted, distinguishing a missing supported player from an absent optional mpv installation.

## ADDED Requirements

### Requirement: First-run dependency check
On first start, and after each upgrade, the client MUST check for its required runtime components and report each as present or missing. At least one supported external player MUST be treated as critical; mpv MUST be treated as optional and only needed for local playback metrics.

#### Scenario: First start on a clean machine
- **WHEN** the client starts for the first time without any supported player installed
- **THEN** it reports that no supported player is available before any stream is selected and blocks playback

#### Scenario: VLC installed without mpv
- **WHEN** VLC is installed and mpv is absent
- **THEN** playback is allowed and the client reports that local playback metrics are unavailable

### Requirement: Actionable missing-component report
For each missing component, the client MUST state what it is used for and the exact command or step that resolves it.

#### Scenario: No supported player
- **WHEN** no supported player is found
- **THEN** the client explains that a player is needed for playback and shows the correct install command for each supported option on that OS

#### Scenario: mpv absent
- **WHEN** mpv is not found but another supported player is available
- **THEN** the client explains that mpv is only needed for local playback metrics and does not block playback

### Requirement: Re-check before playback
The client MUST re-check required components when a stream is launched and report a stale or missing dependency instead of silently failing.

#### Scenario: Player removed after setup
- **WHEN** the only supported player was present at first run but has since been uninstalled
- **THEN** launching a stream reports that no supported player is available and does not crash

### Requirement: Manual override path
The user MUST be able to supply a path to an existing player executable instead of installing another copy.

#### Scenario: Custom player location
- **WHEN** the user points the client at a player binary outside the standard install path
- **THEN** the dependency check treats the supported-player requirement as satisfied and playback uses the supplied path

### Requirement: Optional component dismissal
Optional missing components MUST be dismissible with a remembered choice.

#### Scenario: Dismiss mpv notice
- **WHEN** the user dismisses the optional mpv notice
- **THEN** playback continues and the notice does not reappear until the next version upgrade or until the user changes the choice
