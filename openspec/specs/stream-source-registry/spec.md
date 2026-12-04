# stream-source-registry Specification

## Purpose

Lets users maintain the list of candidate streams in a human-editable YAML file that the client validates, matches to scheduled games, and orders deterministically.

## Requirements

### Requirement: YAML source file
The client MUST load stream sources from a YAML file at a user-configurable path, and the Settings section MUST expose that path with `Choose file`, Enter commit, and `Clear` instead of a Save button.

#### Scenario: Custom source path
- **WHEN** the user points the client at a YAML source file outside the install directory
- **THEN** the client reads that file and uses its entries for matching

#### Scenario: Choose file in the application
- **WHEN** the user selects `Choose file` and picks a YAML file
- **THEN** the client persists the path to versioned configuration and refreshes candidates from that file

#### Scenario: Enter commits a typed path
- **WHEN** the user types an absolute or `~/...` path that exists and ends in `.yaml` or `.yml` and presses Enter
- **THEN** the client persists the path and refreshes candidates

#### Scenario: Clear source path immediately
- **WHEN** the user selects `Clear`
- **THEN** the client removes the configured path, refreshes candidates, and explains that no source file is configured

#### Scenario: Reject invalid typed path
- **WHEN** the user presses Enter with a relative path, missing path, or non-YAML extension
- **THEN** the client leaves the configured path unchanged and reports the validation rule

#### Scenario: Cancel does nothing
- **WHEN** the user cancels the file chooser
- **THEN** the configured path and candidate list remain unchanged

### Requirement: Validated schema
The client MUST validate the source file against a documented schema and report the file path and location of any malformed entry.

#### Scenario: Malformed entry
- **WHEN** a stream entry is missing a required URL
- **THEN** the client reports the file and the entry location instead of failing with an unhandled error

### Requirement: Deterministic precedence
Discovered candidates MUST be ranked ahead of legacy YAML entries, and each source class MUST be deterministic.

#### Scenario: Two sources for one game
- **WHEN** two legacy YAML entries match the same game with priorities 10 and 5
- **THEN** the priority 10 entry is always listed first and equal priorities keep file order

#### Scenario: Discovered entries beat legacy entries
- **WHEN** a game has both discovered candidates and legacy YAML entries
- **THEN** all eligible discovered candidates precede all legacy entries

#### Scenario: Ranked aggregator order
- **WHEN** discovered candidates come from aggregators with ranks 1 and 3
- **THEN** rank 1 precedes rank 3 among candidates with the same health state

### Requirement: Game matching
The client MUST match stream entries to schedule games by the stable game identifier and, as a fallback, by season plus week plus team pair.

#### Scenario: Match by teams
- **WHEN** an entry specifies a season, week, and team pair instead of a game identifier
- **THEN** it is attached to the matching scheduled game

### Requirement: No bundled streams
The distributed client MUST NOT contain any playable stream URLs. Runtime-discovered URLs MUST remain in memory or a short-lived app-data cache and MUST NOT be written to source control.

#### Scenario: Fresh install
- **WHEN** the client is installed with no source file and no completed discovery
- **THEN** it offers no playable candidates and explains how aggregator discovery or a source file is configured

#### Scenario: Discovered URL stays out of source control
- **WHEN** runtime discovery extracts a playable URL
- **THEN** the URL is stored only in memory or the versioned cache under OS app-data

### Requirement: Built-in source presets
v0.1.2 presets MUST remain readable as deprecated legacy configuration, while v0.1.3 seeded aggregators MUST be enabled ranked discovery inputs.

#### Scenario: Select an aggregator preset
- **WHEN** the user selects a legacy `sportsurge` or `nflbite` preset
- **THEN** the client shows the aggregator name, opens its landing page on request, and can write a starter source file whose entries contain `REPLACE_WITH_STREAM_URL`

#### Scenario: Preset is not a stream source
- **WHEN** a legacy preset is selected without any user-supplied URLs
- **THEN** the client offers no playable candidates and explains that discovery or copied URLs are required

#### Scenario: Legacy presets migrate disabled
- **WHEN** v0.1.2 config contains enabled presets
- **THEN** they migrate as disabled legacy entries with a warning and do not become enabled aggregators

#### Scenario: Seeded aggregators are active
- **WHEN** a fresh v0.1.3 config is created
- **THEN** the five user-supplied aggregators are ranked without requiring a source file, with researched supported entries enabled and unsupported entries disabled with a reason

### Requirement: Human-tested preset reporting
The client MUST let a user record a human pass/fail test for a preset, persist the result in versioned state, and forward pass results to a configured operator endpoint when one is set.

#### Scenario: Forward a passing test
- **WHEN** a user records a passing human test for a preset and an operator endpoint is configured
- **THEN** the client persists the report, sends the preset id and result to that endpoint over HTTPS, and reports delivery success or failure without terminating

#### Scenario: No operator endpoint
- **WHEN** a user records a test and no operator endpoint is configured
- **THEN** the client persists the report and prints it for manual forwarding without attempting a network request

### Requirement: Runtime aggregator discovery
The client MUST fetch configured aggregator landing pages at runtime, use researched site profiles, extract launch-ready stream candidates, and associate those candidates with scheduled games or channel events.

#### Scenario: Discover from two aggregators
- **WHEN** multiple enabled aggregators are reachable
- **THEN** the client fetches them within bounded limits, merges their candidates, and groups results by game or channel without storing URLs in source control

#### Scenario: Unreachable aggregator
- **WHEN** one aggregator cannot be reached
- **THEN** candidates from other aggregators remain usable and the failure is reported as a warning

#### Scenario: Profile-guided extraction
- **WHEN** a researched profile identifies selectors or path patterns for stream pages
- **THEN** the resolver uses them to extract a launch-ready direct, manifest, or embed candidate

#### Scenario: Unsupported site
- **WHEN** a researched profile marks a site unsupported
- **THEN** the client does not implement or run an adapter for it and reports the reason

### Requirement: Candidate health testing
Before selection, the client MUST test candidates using the profile-aware health state machine and MUST exclude unhealthy candidates from automatic selection.

#### Scenario: Unhealthy candidate skipped
- **WHEN** one discovered candidate returns a non-success status and another returns success for the same game
- **THEN** only the successful candidate is eligible for automatic selection

#### Scenario: Disallowed scheme skipped
- **WHEN** a landing page contains a candidate with a non-http(s) scheme
- **THEN** the client ignores it and records a diagnostic without launching a player

#### Scenario: Required playback header missing
- **WHEN** a profile requires a referrer or user-agent that is not available from profile data or scoped session state
- **THEN** the candidate is not launch-ready and is excluded from automatic selection

### Requirement: Automatic stream selection
When a user chooses a game, the client MUST choose the highest-ranked eligible candidate using the warm state contract, start playback without asking the user to pick a stream, and keep the chosen candidate and reason available.

#### Scenario: Auto-select for a game
- **WHEN** a user selects a game with several eligible candidates
- **THEN** the client starts the top-ranked candidate and reports the game, chosen candidate, and reason

#### Scenario: No healthy candidate
- **WHEN** a game has no eligible candidate
- **THEN** the client reports that no stream is available for that game and leaves the application running

#### Scenario: Launch fallback
- **WHEN** the top candidate fails to launch
- **THEN** the client marks it failed and tries up to three eligible candidates before showing an actionable error

#### Scenario: Manual override
- **WHEN** the user chooses `Choose stream` in the detail view
- **THEN** the client launches the selected eligible candidate regardless of automatic rank

### Requirement: RedZone channel discovery
During the active Sunday channel window, the client MUST extract RedZone-labelled links from enabled `redzone` or `auto` aggregators and expose them as channel candidates separate from game candidates.

#### Scenario: RedZone appears during the window
- **WHEN** an enabled aggregator landing page contains a link labelled RedZone during the active Sunday window
- **THEN** the client creates a health-tested RedZone channel candidate that the user can start from the board or control window

#### Scenario: RedZone appears outside the window
- **WHEN** the same link appears outside the active Sunday window
- **THEN** the client creates no RedZone candidate and reports no error

#### Scenario: Manual RedZone entry
- **WHEN** a legacy source entry declares `channel: redzone` with an allowed URL
- **THEN** the client validates it without game identifiers and exposes it as the same channel candidate type
