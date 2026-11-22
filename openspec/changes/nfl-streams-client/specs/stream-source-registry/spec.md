# Spec Delta

## Purpose

Lets users maintain the list of candidate streams in a human-editable YAML file that the client validates, bounds, matches to scheduled games, and orders deterministically, without letting that file choose what code runs.

## ADDED Requirements

### Requirement: YAML source file
The client MUST load stream sources from a YAML file at a user-configurable path.

#### Scenario: Custom source path
- **WHEN** the user points the client at a YAML source file outside the install directory
- **THEN** the client reads that file and uses its entries for matching

### Requirement: Validated and bounded schema
The client MUST validate the source file against a documented schema, enforce limits on file size, entry count, and YAML alias use, and report the file path and location of any malformed entry.

#### Scenario: Malformed entry
- **WHEN** a stream entry is missing a required URL
- **THEN** the client reports the file and the entry location instead of failing with an unhandled error

#### Scenario: Excessive input
- **WHEN** a source file exceeds the documented size or entry limit or uses YAML aliases
- **THEN** the client rejects the file with a typed error naming the exceeded limit

### Requirement: Player identifiers only
A per-entry `player` field MUST be an identifier that matches a player definition in trusted configuration. The source file MUST NOT be able to supply an executable path, command string, or shell fragment.

#### Scenario: Unknown player identifier
- **WHEN** a source entry names a player identifier that is not in the trusted configuration
- **THEN** the entry is skipped with a warning that names the file, entry index, and unknown identifier

### Requirement: URL scheme allowlist
Each stream URL MUST use an allowed scheme before it is passed to a player.

#### Scenario: Disallowed scheme
- **WHEN** an entry supplies a URL with a scheme outside the allowlist
- **THEN** the entry is skipped with a warning naming the file, entry index, and scheme

### Requirement: Deterministic precedence
Each stream entry MUST carry an explicit priority, and entries for the same game MUST be presented in descending priority order with a stable tie-break.

#### Scenario: Two sources for one game
- **WHEN** two entries match the same game with priorities 10 and 5
- **THEN** the priority 10 entry is always listed first and equal priorities keep file order

### Requirement: Game matching
The client MUST match stream entries to schedule games by the canonical `(league, game_id)` pair and, as a fallback, by league, season, game type, week, gameday, and team pair.

#### Scenario: Match by teams
- **WHEN** an entry specifies league, season, game type, week, gameday, and a team pair instead of a game identifier
- **THEN** it is attached to the matching scheduled game

#### Scenario: Week collision
- **WHEN** regular-season and postseason games share a week number in the same season
- **THEN** the fallback key distinguishes them by game type and does not attach the entry to the wrong game

### Requirement: No bundled streams
The distributed client MUST NOT contain any stream URLs; all playable entries MUST come from the user's source file. Documentation examples MUST use a non-URL sentinel rather than a parseable URL.

#### Scenario: Fresh install
- **WHEN** the client is installed with no source file present
- **THEN** it offers no stream candidates and explains how to create one
