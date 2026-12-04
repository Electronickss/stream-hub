# Spec Delta

## MODIFIED Requirements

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
