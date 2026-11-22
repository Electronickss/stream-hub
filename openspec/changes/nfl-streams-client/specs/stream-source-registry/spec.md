# Spec Delta

## Purpose

Lets users maintain the list of candidate streams in a human-editable YAML file that the client validates, matches to scheduled games, and orders deterministically.

## ADDED Requirements

### Requirement: YAML source file
The client MUST load stream sources from a YAML file at a user-configurable path.

#### Scenario: Custom source path
- **WHEN** the user points the client at a YAML source file outside the install directory
- **THEN** the client reads that file and uses its entries for matching

### Requirement: Validated schema
The client MUST validate the source file against a documented schema and report the file path and location of any malformed entry.

#### Scenario: Malformed entry
- **WHEN** a stream entry is missing a required URL
- **THEN** the client reports the file and the entry location instead of failing with an unhandled error

### Requirement: Deterministic precedence
Each stream entry MUST carry an explicit priority, and entries for the same game MUST be presented in descending priority order with a stable tie-break.

#### Scenario: Two sources for one game
- **WHEN** two entries match the same game with priorities 10 and 5
- **THEN** the priority 10 entry is always listed first and equal priorities keep file order

### Requirement: Game matching
The client MUST match stream entries to schedule games by the stable game identifier and, as a fallback, by season plus week plus team pair.

#### Scenario: Match by teams
- **WHEN** an entry specifies a season, week, and team pair instead of a game identifier
- **THEN** it is attached to the matching scheduled game

### Requirement: No bundled streams
The distributed client MUST NOT contain any stream URLs; all playable entries MUST come from the user's source file.

#### Scenario: Fresh install
- **WHEN** the client is installed with no source file present
- **THEN** it offers no stream candidates and explains how to create one
