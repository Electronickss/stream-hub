# schedule-views Specification

## Purpose

Lets a user scan the same loaded NFL schedule as a compact list, a focused game detail, or a dense grid, with a user-controlled lookahead and team identity that stays readable without images.

## Requirements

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

### Requirement: List view
The list view MUST show one compact row per game with local kickoff date and time, week, game type, and both teams identified by abbreviation and team asset.

#### Scenario: Scan the day's slate
- **WHEN** the list view renders games from several local dates
- **THEN** each row shows its own local date and time and the away and home team abbreviations with available logo or color accents

#### Scenario: Launch from a row
- **WHEN** the user activates a game row
- **THEN** the client launches the best ordered stream candidate for that game using the existing start-stream behavior

### Requirement: Detail view
The detail view MUST show full information for one selected game and the ordered stream candidates for that game with their match reasons.

#### Scenario: Inspect a game
- **WHEN** the user selects a game in detail view
- **THEN** the view shows season, week, game type, local gameday, local kickoff, both teams, and the stable game identifier

#### Scenario: Pick a candidate
- **WHEN** a selected game has multiple ordered candidates
- **THEN** every candidate is listed in precedence order with its reason and can be launched independently

#### Scenario: No candidates
- **WHEN** the selected game has no configured source candidates
- **THEN** the detail view says no streams are configured and leaves the game information visible

### Requirement: Grid view
The grid view MUST arrange games as responsive cards, group them by local kickoff date, and keep each card's team identity and kickoff readable at narrow window widths.

#### Scenario: Dense game day
- **WHEN** many games share the same local date
- **THEN** they appear together under one date heading in columns that reflow with the window width

#### Scenario: Narrow window
- **WHEN** the native window is narrowed
- **THEN** cards reflow without clipping team abbreviations or kickoff times and a horizontal scrollbar is not required

#### Scenario: Activate a card
- **WHEN** the user activates a game card
- **THEN** the client launches the best ordered stream candidate for that game

### Requirement: Lookahead control
The shell MUST expose the configured lookahead as a bounded control, accept whole values from 1 through 30, persist accepted values, refresh the visible games immediately, and reject out-of-range values with an actionable message.

#### Scenario: Change the window
- **WHEN** the user changes the lookahead from seven to fourteen days
- **THEN** the setting is saved, the status reports the new day count, and games outside the new window disappear

#### Scenario: Reject an out-of-range value
- **WHEN** the user enters zero, a negative number, a fraction, or a value above thirty
- **THEN** the setting and visible games stay unchanged and the shell explains the accepted range

### Requirement: Accessible and honest presentation
Every view MUST be fully keyboard reachable, MUST give image-backed team identity a text equivalent, and MUST surface warnings for stale schedule or asset data instead of silently presenting it as current.

#### Scenario: Keyboard-only flow
- **WHEN** a user navigates with the keyboard only
- **THEN** they can reach the mode control, lookahead control, each game, the active stream controls, and the diagnostics without a pointer

#### Scenario: Image without a text label
- **WHEN** a logo or wordmark is rendered
- **THEN** the adjacent abbreviation or accessible label conveys the same team identity

#### Scenario: Stale data warning
- **WHEN** either the schedule or team assets are served from a stale cache
- **THEN** the schedule view shows a visible warning while continuing to display the cached games
