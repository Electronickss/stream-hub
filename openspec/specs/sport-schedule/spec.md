# sport-schedule Specification

## Purpose

Provides stable game identity and kickoff timing so the client can show what is live, upcoming, or finished for a sport before any stream is chosen.

## Requirements

### Requirement: Schedule provider interface
The system MUST expose one provider interface through which sport-specific schedule sources are queried.

#### Scenario: Adding a second league
- **WHEN** a provider for another league is registered
- **THEN** the rest of the client queries it through the same interface without changes to source matching, selection, or playback

### Requirement: NFL provider uses nflverse schedule data
The NFL provider MUST obtain schedule games from the nflverse published schedule dataset and map each row into a normalized game record.

#### Scenario: Load a season schedule
- **WHEN** the NFL provider is asked for a season
- **THEN** it returns normalized games carrying season, week, game type, home team, away team, and the stable nflverse game identifier

#### Scenario: Load the published nflverse dataset
- **WHEN** the NFL provider fetches the published dataset containing multiple seasons and historical rows with blank kickoff times
- **THEN** it ignores rows outside the requested season and rows without a usable kickoff, and returns normalized games for the requested season

### Requirement: Kickoff time normalization
Kickoff times MUST be interpreted in the dataset's Eastern time zone and exposed to the user in their local time zone.

#### Scenario: Cross-timezone kickoff
- **WHEN** a game with a 16:25 Eastern kickoff is viewed by a user in Pacific time
- **THEN** the displayed kickoff is 13:25 Pacific and the game is treated as upcoming until that instant

### Requirement: Date-range query
The system MUST return only games whose kickoff falls within a requested local date range.

#### Scenario: Sunday window
- **WHEN** the user requests the coming Sunday
- **THEN** only games kicking off inside that local date boundary are returned

### Requirement: Upcoming game window
The shell MUST show only games kicking off between the user's local date and a configurable number of days after it, using the persisted lookahead setting.

#### Scenario: Next seven days
- **WHEN** the loaded schedule contains games across a full season and the lookahead is at its default
- **THEN** the game list shows only games whose local kickoff falls in the next seven days

#### Scenario: Shorter lookahead
- **WHEN** the user sets the lookahead to two days
- **THEN** the game list shows only games whose local kickoff falls from the user's local today through two days from today

#### Scenario: Longer lookahead
- **WHEN** the user sets the lookahead to thirty days
- **THEN** the game list includes games up to thirty local days from today and excludes games beyond that boundary

#### Scenario: Lookahead follows local boundaries
- **WHEN** a game kicks off just after midnight local time on the last included day
- **THEN** that game is included even when its Eastern kickoff date is the previous day

### Requirement: Schedule cache and offline fallback
Fetched schedule data MUST be cached locally, and the last successful cache MUST be served when the data source is unreachable, with its fetch age exposed to the user.

#### Scenario: Source unreachable
- **WHEN** the nflverse dataset cannot be reached but a previous cache exists
- **THEN** the client shows the cached games and indicates when they were last fetched

#### Scenario: No cache and no network
- **WHEN** the dataset is unreachable and no cache exists
- **THEN** the client reports that the schedule is unavailable and does not crash or invent games

### Requirement: Sunday channel window
The client MUST derive a Sunday afternoon channel window from the loaded NFL schedule and expose whether that window is active. The window MUST be inactive outside Sunday or when the loaded schedule has no Sunday regular-season games.

#### Scenario: Sunday afternoon with games
- **WHEN** the current Eastern time is between 13:00 and 20:00 on a Sunday with regular-season games
- **THEN** the Sunday channel window is active

#### Scenario: Outside the Sunday window
- **WHEN** the current Eastern time is outside 13:00 to 20:00 on Sunday or the schedule has no Sunday regular-season games
- **THEN** the Sunday channel window is inactive
