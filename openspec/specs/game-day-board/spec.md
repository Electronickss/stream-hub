# game-day-board Specification

## Purpose

Gives the user one board with RedZone and game tiles so the Sunday stream is one click away without leaving the launcher.

## Requirements

### Requirement: Game-day board
The shell MUST offer a board view whose tiles are modeled as league-agnostic events, not NFL-specific tile types.

#### Scenario: Event fields
- **WHEN** the board renders
- **THEN** each tile exposes `event_id`, `league`, `kind`, `start_time`, optional home/away, `candidate_count`, and `warm_state`

#### Scenario: RedZone tile
- **WHEN** a RedZone event is available during the active channel window
- **THEN** the board shows a RedZone tile keyed by `league:season:week:redzone`

#### Scenario: Warm failure visibility
- **WHEN** an event has no eligible candidate or a failed warm pass
- **THEN** its tile shows a visible failure badge and still allows Diagnostics

### Requirement: Board launch
Board tiles MUST launch through the existing game and RedZone player paths and MUST reuse existing placement state.

#### Scenario: Launch a game tile
- **WHEN** the user clicks a game tile
- **THEN** the client launches the top eligible candidate using the same path as a schedule row

#### Scenario: Launch a RedZone tile
- **WHEN** the user clicks a RedZone tile
- **THEN** the client launches the top eligible RedZone candidate through the external player and layout path

#### Scenario: Consecutive launches
- **WHEN** the user opens a second tile while a stream is active
- **THEN** the client uses the existing multi-window placement behavior and keeps both streams tracked
