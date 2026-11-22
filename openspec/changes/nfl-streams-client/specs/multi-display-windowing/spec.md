# Spec Delta

## Purpose

Lets a user watch one or many games at once, either tiled in a single window or split into individual windows placed on any connected display.

## ADDED Requirements

### Requirement: Display enumeration
The client MUST enumerate all connected displays with a stable identifier, name, and pixel bounds.

#### Scenario: Three displays connected
- **WHEN** the client starts with three displays attached
- **THEN** the user can choose each display by name when assigning a window

### Requirement: Grid view
The client MUST render all active streams in a resizable grid within a single window.

#### Scenario: Four active games
- **WHEN** four streams are started in grid mode
- **THEN** all four are visible in one window and resizing the window resizes the tiles

### Requirement: Per-stream pop-out
Any active stream MUST be movable into its own native window independently of the grid.

#### Scenario: Pop one game out
- **WHEN** the user pops a stream out of the grid
- **THEN** that stream plays in a separate window while the remaining streams stay in the grid

### Requirement: Display assignment
Each pop-out window MUST be placeable on a user-chosen display and MUST stay within that display's bounds.

#### Scenario: Place on a secondary display
- **WHEN** the user assigns a pop-out window to a secondary display
- **THEN** the window opens fully inside that display's pixel bounds

### Requirement: Layout persistence
The active streams and their display assignments MUST be restored on the next start.

#### Scenario: Restart with a saved layout
- **WHEN** the client restarts after two streams were placed on different displays
- **THEN** it reopens both streams on their previously assigned displays

### Requirement: Display topology changes
When a display is disconnected, windows assigned to it MUST be moved to a remaining display rather than becoming unreachable.

#### Scenario: Unplug a monitor
- **WHEN** a display hosting a pop-out window is disconnected
- **THEN** that window is moved to the primary display and remains visible
