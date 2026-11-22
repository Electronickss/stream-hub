# Spec Delta

## Purpose

Lets a user arrange several external player windows into a grid or place any one of them on a chosen display, with an honest account of what the OS allowed the client to verify.

## ADDED Requirements

### Requirement: Display enumeration
The client MUST enumerate all connected displays with a stable identifier, name, and pixel bounds.

#### Scenario: Three displays connected
- **WHEN** the client starts with three displays attached
- **THEN** the user can choose each display by name when assigning an external player window

### Requirement: Control window
The client MUST provide a native control window that lists active streams and lets the user choose grid or per-display placement for each one.

#### Scenario: Start the control window
- **WHEN** the user opens the client with two active streams
- **THEN** the control window lists both streams and exposes a placement choice for each

### Requirement: Grid arrangement
The client MUST compute a tile for each active stream and apply those tiles to the corresponding external player windows. The grid MUST NOT require embedding video in the control window.

#### Scenario: Four active games
- **WHEN** four external player streams are started in grid mode
- **THEN** each player window is positioned and sized to one of four computed tiles and all four remain visible

#### Scenario: Resize the control window
- **WHEN** the control window is resized while four streams are tiled
- **THEN** the tile bounds are recomputed and reapplied to the external player windows

### Requirement: Player-native geometry first
Placement MUST first use the external player's own geometry or window-size options where available, rather than assuming the client can move another process's window.

#### Scenario: mpv opens on target display
- **WHEN** a stream is assigned to a secondary display and the player supports native geometry
- **THEN** the client launches or updates the player with geometry targeting that display before attempting OS window moves

### Requirement: Per-stream display assignment
Any active stream MUST be independently placeable on a user-chosen display and MUST stay within that display's pixel bounds when placement is verified.

#### Scenario: Place on a secondary display
- **WHEN** the user assigns an external player window to a secondary display
- **THEN** the window is moved and sized to bounds fully inside that display's pixel bounds

### Requirement: Placement verification states
Every placement attempt MUST report one of `verified`, `attempted`, or `manual`. Only a read-back match between requested and actual bounds MAY be reported as `verified`; where the OS forbids moving or inspecting another process's window, the client MUST report `manual` and ask the user to place the window.

#### Scenario: Frame read-back matches
- **WHEN** the client moves a player window and the OS reports bounds matching the requested bounds
- **THEN** the placement is reported as `verified`

#### Scenario: macOS Accessibility unavailable
- **WHEN** macOS Accessibility permission is not granted
- **THEN** the client shows the intended display assignment and reports `manual` rather than claiming success

#### Scenario: Wayland compositor restrictions
- **WHEN** a Wayland compositor does not allow the client to move or inspect another process's window
- **THEN** the client records the intended display, asks the user to place the window, and reports `manual`

### Requirement: Versioned layout persistence
The active streams, their layout mode, and their display assignments MUST be restored from a versioned layout record on the next start.

#### Scenario: Restart with a saved layout
- **WHEN** the client restarts after two streams were placed on different displays
- **THEN** it restores both layout records and attempts to reopen or reapply the streams on their previously assigned displays

### Requirement: Display topology changes
When a display is disconnected, layout records assigned to it MUST fall back to the primary display rather than becoming unreachable.

#### Scenario: Unplug a monitor
- **WHEN** a display hosting an assigned stream is disconnected
- **THEN** that stream's layout record targets the primary display and the user is told that the assignment changed

### Requirement: Testable placement
Display providers MUST be injectable so placement math and reported verification states can be tested without physical monitors.

#### Scenario: Fake displays in CI
- **WHEN** a shell placement test runs with fake display bounds
- **THEN** it asserts the computed bounds and the reported `verified`, `attempted`, or `manual` state without touching real windows
