# Spec Delta

## Purpose

Adds a board mode and aggregator/session controls to the existing schedule shell without removing the v0.1.2 list, detail, and grid views.

## MODIFIED Requirements

### Requirement: Schedule view modes
The shell MUST offer exactly four schedule view modes, `list`, `detail`, `grid`, and `board`, with `list` as the default, and MUST keep the active mode in the versioned configuration across restarts.

#### Scenario: Switch between modes
- **WHEN** the user chooses grid, then detail, then board
- **THEN** the shell renders each mode over the same loaded games without refetching the schedule

#### Scenario: Mode survives restart
- **WHEN** the user selects board and restarts the client
- **THEN** the client opens the schedule in board mode

#### Scenario: Corrupt stored mode
- **WHEN** the stored mode is not one of the four supported values
- **THEN** the client falls back to list, records a diagnostic, and leaves the game list usable

### Requirement: Consolidated settings section
The shell MUST expose every user-configurable option in a single in-app Settings section within the existing window: the source file path, lookahead days, default view mode, team asset controls, ranked aggregator registry state, `Warm now`, and human-check session controls.

#### Scenario: Configure everything in one place
- **WHEN** the user opens the Settings section
- **THEN** the source file path, lookahead days, view mode, team assets, aggregator state, warm action, and session controls are all reachable without leaving the window or editing config files by hand

#### Scenario: Source path stays supported
- **WHEN** the user chooses or clears a source file path in the Settings section
- **THEN** the value is persisted to versioned configuration and candidates refresh exactly as specified by the source-file UI

#### Scenario: Settings fit the existing UI
- **WHEN** the Settings section is collapsed
- **THEN** the schedule, board, and active stream controls remain visible in the same window with no separate dialog or OS menu required

#### Scenario: Warm and session controls are visible
- **WHEN** an aggregator is blocked or warm data is stale
- **THEN** the Settings section exposes `Warm now`, `Solve check`, and session deletion state without requiring a config file edit
