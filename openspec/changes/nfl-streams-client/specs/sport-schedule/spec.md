# Spec Delta

## Purpose

Provides stable game identity, bounded schedule fetches, and kickoff timing so the client can show what is live, upcoming, or finished for a sport before any stream is chosen.

## ADDED Requirements

### Requirement: Schedule provider interface
The system MUST expose one provider interface through which sport-specific schedule sources are queried.

#### Scenario: Adding a second league
- **WHEN** a provider for another league is registered
- **THEN** the rest of the client queries it through the same interface without changes to source matching, selection, or playback

### Requirement: NFL provider uses nflverse schedule data
The NFL provider MUST obtain schedule games from the nflverse published schedule dataset and map each row into a normalized game record carrying league, season, game type, week, gameday, home team, away team, and the stable nflverse game identifier.

#### Scenario: Load a season schedule
- **WHEN** the NFL provider is asked for a season
- **THEN** it returns normalized games carrying season, week, game type, home team, away team, and the stable nflverse game identifier

#### Scenario: Missing kickoff time
- **WHEN** a dataset row has no usable `gametime`
- **THEN** the provider reports a typed parse error with the row identity instead of inventing a time or panicking

### Requirement: Kickoff time normalization
Kickoff times MUST be interpreted in the dataset's Eastern time zone by combining `gameday` and `gametime`, and exposed to the user in their local time zone.

#### Scenario: Cross-timezone kickoff
- **WHEN** a game with a 16:25 Eastern kickoff is viewed by a user in Pacific time
- **THEN** the displayed kickoff is 13:25 Pacific and the game is treated as upcoming until that instant

### Requirement: Date-range query
The system MUST return games whose `gameday` falls within a requested league-local date range, independent of the user's local time zone.

#### Scenario: Same Sunday for every user
- **WHEN** a Pacific user and a Tokyo user request the same Sunday gameday
- **THEN** both receive the same set of Sunday games and each sees kickoffs converted to their own local time

### Requirement: Bounded schedule fetch
Schedule fetches MUST use conditional requests when the source supports them, a connect and total timeout, and a maximum response size.

#### Scenario: Unchanged schedule
- **WHEN** the source returns a not-modified response to a conditional request
- **THEN** the cached schedule is reused and its fetch timestamp is preserved

#### Scenario: Oversized response
- **WHEN** a response exceeds the configured byte cap
- **THEN** the fetch is aborted, the last valid cache is kept, and a typed fetch error is reported

### Requirement: Schedule cache and offline fallback
Fetched schedule data MUST be cached locally, the last successful cache MUST be served when the data source is unreachable, and fetch age MUST be exposed to the user. Data older than the configured maximum staleness MUST be labeled stale and MUST NOT be presented as current live state without a visible warning.

#### Scenario: Source unreachable
- **WHEN** the nflverse dataset cannot be reached but a previous cache exists
- **THEN** the client shows the cached games and indicates when they were last fetched

#### Scenario: Stale cache
- **WHEN** the cache is older than the maximum staleness
- **THEN** the client labels the schedule stale and includes the age in any status shown to the user

#### Scenario: No cache and no network
- **WHEN** the dataset is unreachable and no cache exists
- **THEN** the client reports that the schedule is unavailable and does not crash or invent games
