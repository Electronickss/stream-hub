# Spec Delta

## Purpose

Uses existing team assets to map discovered matchup text and to guarantee recognizable identity for every NFL team and RedZone event.

## ADDED Requirements

### Requirement: Discovered matchup alias resolution
The client MUST use team abbreviations, full names, and researched common nicknames from the team asset map to associate discovered matchup text with schedule games.

#### Scenario: Two aliases resolve to one game
- **WHEN** a discovered link says `MIN @ GB` or `Vikings vs Packers`
- **THEN** both forms resolve to the same scheduled game key when that game exists

#### Scenario: Unknown alias
- **WHEN** discovered text contains a team alias not present in the asset map
- **THEN** the link is marked Unmatched and the shell keeps the raw text available in diagnostics

#### Scenario: All NFL teams covered
- **WHEN** the resolver loads team aliases
- **THEN** all 32 NFL teams resolve to their asset record before release

## MODIFIED Requirements

### Requirement: Deterministic asset fallback
Every schedule game MUST render team identity even when an asset is missing, unreadable, or still loading, and the client MUST NOT invent asset URLs or bundle stream URLs.

#### Scenario: Unknown abbreviation
- **WHEN** a game references a team abbreviation absent from the asset dataset
- **THEN** the view shows that abbreviation and team colors fall back to a neutral palette

#### Scenario: Image decode failure
- **WHEN** a cached logo or wordmark file cannot be decoded
- **THEN** the view shows the abbreviation in place of the broken image and records a diagnostic

#### Scenario: No stream URLs in assets
- **WHEN** the asset dataset, its cache, or a site profile contains a URL that is not an image, color, or researched stream candidate pattern
- **THEN** the client ignores it and never offers it as a playable stream candidate

#### Scenario: Recognizable identity
- **WHEN** a known NFL matchup renders in a schedule row or board tile
- **THEN** it shows full team identity with logo/name assets where available instead of bare abbreviations only
