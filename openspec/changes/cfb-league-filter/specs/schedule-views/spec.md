## MODIFIED Requirements

### Requirement: Consolidated settings section
The shell MUST expose every user-configurable option in a single in-app Settings section within the existing window: the source file path, lookahead days, league filter, default view mode, team asset controls, ranked aggregator registry state, `Warm now`, and human-check session controls.

#### Scenario: Configure everything in one place
- **WHEN** the user opens the Settings section
- **THEN** the source file path, lookahead days, league filter, view mode, team assets, aggregator state, warm action, and session controls are all reachable without leaving the window or editing config files by hand

#### Scenario: Source path stays supported
- **WHEN** the user chooses or clears a source file path in the Settings section
- **THEN** the value is persisted to versioned configuration and candidates refresh exactly as specified by the source-file UI

#### Scenario: Settings fit the existing UI
- **WHEN** the Settings section is collapsed
- **THEN** the schedule, board, and active stream controls remain visible in the same window with no separate dialog or OS menu required

#### Scenario: Warm and session controls are visible
- **WHEN** an aggregator is blocked or warm data is stale
- **THEN** the Settings section exposes `Warm now`, `Solve check`, and session deletion state without requiring a config file edit

#### Scenario: League filter is visible
- **WHEN** the Settings section is open
- **THEN** the league filter shows which of NFL, CFB, or Both is active

## ADDED Requirements

### Requirement: League filter control
The shell MUST expose the league filter as a control with `NFL`, `CFB`, and `Both` choices, persist an accepted change immediately, and refresh the schedule so the selected leagues are observable.

#### Scenario: Filter to college football
- **WHEN** the user chooses CFB in the league filter control
- **THEN** the setting is saved and the schedule reloads showing only college football games

#### Scenario: Return to both leagues
- **WHEN** the user chooses Both after filtering to one league
- **THEN** the setting is saved and the schedule reloads showing both NFL and college football games

#### Scenario: Filter survives restart
- **WHEN** the user selects NFL and restarts the client
- **THEN** the client opens with the NFL league filter still active
