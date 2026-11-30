# multi-display-windowing Specification

## Purpose

Lets a user watch one or many games at once by arranging external player windows into a grid or placing individual player windows on any connected display.

## Requirements

### Requirement: Display enumeration
The client MUST enumerate all connected displays with a stable identifier, name, and pixel bounds.

#### Scenario: Three displays connected
- **WHEN** the client starts with three displays attached
- **THEN** the user can choose each display by name when assigning a window

### Requirement: Single GUI event loop
The shell MUST enumerate connected displays and run the control window on the same GUI event loop. It MUST NOT create and discard an event loop before opening the control window.

#### Scenario: Native shell launch
- **WHEN** a user launches a native shell release binary
- **THEN** the control window opens without an event loop recreation error

### Requirement: Grid view
The client MUST arrange all active external player windows into a non-overlapping grid on the chosen display. The client MUST NOT embed a video decoder in the control window.

#### Scenario: Four active games
- **WHEN** four streams are started in grid mode
- **THEN** all four player windows are assigned non-overlapping tiles on the chosen display where native placement is available

#### Scenario: Grid placement unavailable
- **WHEN** the platform does not allow the client to move player windows
- **THEN** each stream keeps its intended grid tile and the control window shows manual placement guidance

### Requirement: Per-stream pop-out
Any active stream MUST be movable into its own native player window independently of the grid.

#### Scenario: Pop one game out
- **WHEN** the user pops a stream out of the grid
- **THEN** that stream plays in a separate window while the remaining streams keep their grid assignments

### Requirement: Display assignment
Each pop-out window MUST be placeable on a user-chosen display and MUST stay within that display's bounds where native placement is available.

#### Scenario: Place on a secondary display
- **WHEN** the user assigns a pop-out window to a secondary display
- **THEN** the window opens fully inside that display's pixel bounds

### Requirement: Window backend detection
The shell MUST detect the active native window backend from the GUI context and record whether player windows can be placed with a native API.

#### Scenario: Native backend available
- **WHEN** the shell runs on Win32, AppKit, or X11
- **THEN** native placement is attempted for launched player windows and the placement record names the backend

#### Scenario: Wayland backend
- **WHEN** the shell runs on Wayland
- **THEN** the client records that native placement is unavailable and shows manual placement guidance instead of claiming automatic placement

### Requirement: Bounds enforcement
Player pop-outs MUST stay within the target display. The client MUST verify placement after the player window opens and report a failure when the window is outside the display bounds.

#### Scenario: Within bounds
- **WHEN** a player window is placed inside the target display
- **THEN** the placement record is marked verified

#### Scenario: Outside bounds
- **WHEN** a player window reports coordinates outside the target display
- **THEN** the client reports a placement failure and retains the layout record

#### Scenario: Native placement unavailable
- **WHEN** the compositor or player does not allow the client to move a player window
- **THEN** the client marks the placement as manual, persists the intended display and bounds, and does not report the placement as verified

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
