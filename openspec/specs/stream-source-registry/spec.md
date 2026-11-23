# stream-source-registry Specification

## Purpose

Lets users maintain the list of candidate streams in a human-editable YAML file that the client validates, matches to scheduled games, and orders deterministically.

## Requirements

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

### Requirement: Built-in source presets
The client MUST ship selectable presets for known aggregator landing pages. A preset MUST provide guidance and a starter source file with a non-URL sentinel; it MUST NOT provide or infer a playable stream URL.

#### Scenario: Select an aggregator preset
- **WHEN** the user selects the `sportsurge` or `nflbite` preset
- **THEN** the client shows the aggregator name, opens its landing page on request, and writes a starter source file whose entries contain `REPLACE_WITH_STREAM_URL`

#### Scenario: Preset is not a stream source
- **WHEN** a preset is selected without any user-supplied URLs
- **THEN** the client offers no playable candidates and explains that URLs must be copied from the landing page into the source file

### Requirement: Human-tested preset reporting
The client MUST let a user record a human pass/fail test for a preset, persist the result in versioned state, and forward pass results to a configured operator endpoint when one is set.

#### Scenario: Forward a passing test
- **WHEN** a user records a passing human test for a preset and an operator endpoint is configured
- **THEN** the client persists the report, sends the preset id and result to that endpoint over HTTPS, and reports delivery success or failure without terminating

#### Scenario: No operator endpoint
- **WHEN** a user records a test and no operator endpoint is configured
- **THEN** the client persists the report and prints it for manual forwarding without attempting a network request

### Requirement: Runtime aggregator discovery
The client MUST fetch configured aggregator landing pages at runtime, extract candidate stream links, and associate those links with scheduled games. Extracted URLs MUST NOT be written to the repository, fixtures, docs, or tests.

#### Scenario: Discover from two aggregators
- **WHEN** both the `sportsurge` and `nflbite` presets are enabled
- **THEN** the client fetches both landing pages, merges their candidates, and groups the results by game without storing any URL on disk in source control

#### Scenario: Unreachable aggregator
- **WHEN** one aggregator cannot be reached
- **THEN** candidates from the other aggregator remain usable and the failure is reported as a warning

### Requirement: Candidate health testing
Before selection, the client MUST test each discovered candidate for an allowed scheme, a successful HTTP response within bounds, and a stable game association. Unhealthy candidates MUST be excluded from automatic selection.

#### Scenario: Unhealthy candidate skipped
- **WHEN** one discovered candidate returns a non-success status and another returns success for the same game
- **THEN** only the successful candidate is eligible for automatic selection

#### Scenario: Disallowed scheme skipped
- **WHEN** a landing page contains a candidate with a non-http(s) scheme
- **THEN** the client ignores it and records a diagnostic without launching a player

### Requirement: Automatic stream selection
When a user chooses a game, the client MUST choose the highest-ranked healthy candidate automatically and start playback without asking the user to pick a stream. The chosen candidate and its ranking reason MUST remain available for diagnostics and manual override.

#### Scenario: Auto-select for a game
- **WHEN** a user selects a game with several healthy candidates
- **THEN** the client starts the top-ranked candidate and reports the game, chosen candidate, and reason

#### Scenario: No healthy candidate
- **WHEN** a game has no healthy candidate
- **THEN** the client reports that no stream is available for that game and leaves the application running

### Requirement: RedZone channel discovery
During the active Sunday channel window, the client MUST extract RedZone-labelled links from enabled aggregator landing pages and expose them as a channel candidate separate from game candidates. Outside that window it MUST NOT create RedZone candidates. The client MUST ship no RedZone URL and MUST retain runtime-discovered URLs only in memory.

#### Scenario: RedZone appears during the window
- **WHEN** an enabled aggregator landing page contains a link labelled RedZone during the active Sunday window
- **THEN** the client creates a health-tested RedZone channel candidate that the user can start from the control window

#### Scenario: RedZone appears outside the window
- **WHEN** the same link appears outside the active Sunday window
- **THEN** the client creates no RedZone candidate and reports no error

#### Scenario: Manual RedZone entry
- **WHEN** a source entry declares `channel: redzone` with an allowed URL
- **THEN** the client validates it without game identifiers and exposes it as the same channel candidate type
