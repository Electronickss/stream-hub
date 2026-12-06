## ADDED Requirements

### Requirement: CFB provider uses cfbfastR schedule data
The CFB provider MUST obtain college football schedule games from the published cfbfastR / SportsDataverse per-season schedule dataset and map each row into a normalized game record.

#### Scenario: Load a college football season
- **WHEN** the CFB provider is asked for a season
- **THEN** it returns normalized games carrying season, week, game type, home team, away team, and the stable ESPN game identifier

#### Scenario: Compressed published dataset
- **WHEN** the CFB provider receives the gzipped per-season CSV release
- **THEN** it decompresses within the configured byte limit and ignores rows outside the requested season or without a usable kickoff

#### Scenario: Missing team abbreviation
- **WHEN** a row has no team abbreviation
- **THEN** the normalized game uses the full team name for that side instead of failing the row

### Requirement: League filter limits the loaded schedule
The system MUST expose a league filter with values `nfl`, `cfb`, and `both` that selects which schedule providers are queried for the lookahead window, MUST default to `both`, and MUST persist the accepted value in versioned configuration.

#### Scenario: NFL only
- **WHEN** the league filter is `nfl`
- **THEN** only NFL games are fetched, matched, and shown in the lookahead window

#### Scenario: CFB only
- **WHEN** the league filter is `cfb`
- **THEN** only college football games are fetched, matched, and shown in the lookahead window

#### Scenario: Both leagues
- **WHEN** the league filter is `both`
- **THEN** games from both providers are merged and shown in kickoff order within the lookahead window

#### Scenario: Corrupt stored league filter
- **WHEN** the stored league filter is not `nfl`, `cfb`, or `both`
- **THEN** the client falls back to `both`, records a warning, and leaves the schedule usable

#### Scenario: Stored league filter differs by case
- **WHEN** the stored league filter is `NFL`, `CFB`, or `BOTH`
- **THEN** the client normalizes it to lowercase, applies the selected filter, and does not replace it with `both`

#### Scenario: CLI league flag omitted
- **WHEN** the CLI is run without `--league`
- **THEN** it applies the persisted `schedule.league_filter`; an explicit `--league` overrides it

#### Scenario: Local schedule file cannot satisfy the selected league
- **WHEN** a local nflverse-style `--schedule-file` is used with `--league cfb`
- **THEN** the CLI warns that local schedule files contain NFL games only instead of silently returning an empty schedule

### Requirement: Partial schedule availability
When both leagues are requested and one provider fails, the system MUST serve the games from the provider that succeeded and surface a warning naming the unavailable league instead of failing the whole schedule.

#### Scenario: CFB source unreachable
- **WHEN** the league filter is `both`, the NFL fetch succeeds, and the CFB fetch fails
- **THEN** the schedule shows the NFL games and a warning that college football is unavailable

#### Scenario: NFL source unreachable
- **WHEN** the league filter is `both`, the CFB fetch succeeds, and the NFL fetch fails
- **THEN** the schedule shows the college football games and a warning that the NFL schedule is unavailable

#### Scenario: Both sources unreachable
- **WHEN** both providers fail and no usable cache exists
- **THEN** the client reports that the schedule is unavailable and does not invent games
