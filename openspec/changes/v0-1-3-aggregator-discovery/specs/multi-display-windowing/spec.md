# Spec Delta

## Purpose

Ensures the new game-day board uses the existing external player, display assignment, and layout persistence paths.

## MODIFIED Requirements

### Requirement: Game-first control window
The control window MUST present scheduled games and board tiles as the primary choice. Selecting either MUST start the best healthy discovered stream for that event without requiring the user to choose a stream or URL.

#### Scenario: Watch a game
- **WHEN** a user clicks a game in the control window
- **THEN** the client starts the top-ranked healthy candidate in a player window and shows which game that window belongs to

#### Scenario: No candidate for a game
- **WHEN** a user clicks a game with no healthy candidate
- **THEN** the control window shows an actionable message and keeps all other games playable

#### Scenario: Watch from board tile
- **WHEN** a user clicks a board game tile
- **THEN** the client uses the same launch, placement, and tracking path as clicking the game in the schedule list

### Requirement: RedZone channel control
When the Sunday channel window is active and at least one healthy RedZone candidate exists, the control window MUST offer a RedZone start control separate from the game list. The selected candidate MUST be launched through the same external player, display assignment, and layout persistence path as a game stream.

#### Scenario: Start RedZone
- **WHEN** the user clicks the RedZone control during the Sunday window
- **THEN** the client starts the top-ranked healthy RedZone candidate in an external player window and shows it in the active window list

#### Scenario: RedZone unavailable
- **WHEN** the Sunday window is inactive or no healthy RedZone candidate exists
- **THEN** the control window does not offer the RedZone start control

#### Scenario: Start RedZone from board
- **WHEN** the user clicks a RedZone board tile during the Sunday window
- **THEN** the client launches through the same RedZone channel path and reuses existing layout state

## ADDED Requirements

### Requirement: Grid and multi-display continuity
The client MUST preserve the existing grid view and multi-monitor window behavior for every discovered stream. Launching from a board tile, schedule grid, or game list MUST use the same per-stream pop-out, display assignment, bounds enforcement, layout persistence, and display topology change paths as v0.1.2 streams.

#### Scenario: Launch discovered stream from grid
- **WHEN** the user clicks a discovered game or RedZone tile while the grid view is active
- **THEN** the client launches the top-ranked healthy candidate in an external player window with the same placement and tracking state as a schedule-list launch

#### Scenario: Pop out multiple discovered streams
- **WHEN** two or more discovered streams are launched
- **THEN** each stream remains independently assignable to a display and its bounds and placement persist across restarts

#### Scenario: Display topology changes
- **WHEN** displays are added, removed, or reordered while discovered stream windows are open
- **THEN** the client keeps every stream reachable and revalidates assigned displays and bounds without discarding layout persistence
