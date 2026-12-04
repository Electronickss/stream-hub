# Spec Delta

## Purpose

Gives the schedule view stable, locally cached team identity from the published nflverse team dataset so games remain recognizable while the client is offline or the source is stale.

## ADDED Requirements

### Requirement: NFLverse team asset source
The client MUST obtain team colors, square logos, and wordmarks from the published nflverse team dataset and map every row to its team abbreviation.

#### Scenario: Load the published team dataset
- **WHEN** the team asset provider loads the nflverse team data release
- **THEN** it exposes each team's primary colors, logo URL, and wordmark URL keyed by that team's abbreviation

#### Scenario: Team name is not the join key
- **WHEN** a team's displayed name changes between releases while its abbreviation stays the same
- **THEN** schedule games still resolve to that team's assets by abbreviation

### Requirement: Bounded team asset fetch
Team asset requests MUST be HTTPS-only, limited to the published nflverse asset hosts, bounded by a configured timeout and response byte limit, and MUST reject malformed rows without discarding valid ones.

#### Scenario: Oversized asset response
- **WHEN** the team dataset response exceeds the configured byte limit
- **THEN** the client stops reading, reports a typed error, and keeps the last usable cache

#### Scenario: Malformed team row
- **WHEN** one team row has a missing or non-URL logo field
- **THEN** that team is treated as having no logo while the remaining teams still receive assets

#### Scenario: Non-allowlisted asset host
- **WHEN** a team row points its logo at a host outside the configured nflverse asset hosts
- **THEN** that logo is ignored and no request is made to the host

### Requirement: Team asset cache and offline fallback
Fetched team assets MUST be cached in the per-OS application data directory, fetched conditionally using validators, and the last successful cache MUST be served with a visible staleness signal when the source is unreachable.

#### Scenario: First successful fetch
- **WHEN** the provider fetches the team dataset successfully
- **THEN** it writes a versioned cache under the OS application data directory and uses it for the session

#### Scenario: Conditional fetch is unchanged
- **WHEN** the server reports that the cached team dataset has not changed
- **THEN** the client reuses the cached assets without re-downloading the full dataset

#### Scenario: Source unreachable with a cache
- **WHEN** the nflverse team data cannot be reached but a previous cache exists
- **THEN** the client uses the cached assets and reports their age in diagnostics

#### Scenario: No cache and no network
- **WHEN** the team data is unreachable and no usable cache exists
- **THEN** the schedule view still renders games using text fallbacks and reports that team assets are unavailable

### Requirement: Deterministic asset fallback
Every schedule game MUST render team identity even when an asset is missing, unreadable, or still loading, and the client MUST NOT invent asset URLs or bundle stream URLs.

#### Scenario: Unknown abbreviation
- **WHEN** a game references a team abbreviation absent from the asset dataset
- **THEN** the view shows that abbreviation and team colors fall back to a neutral palette

#### Scenario: Image decode failure
- **WHEN** a cached logo or wordmark file cannot be decoded
- **THEN** the view shows the abbreviation in place of the broken image and records a diagnostic

#### Scenario: No stream URLs in assets
- **WHEN** the asset dataset or its cache contains a URL that is not an image or color value
- **THEN** the client ignores it and never offers it as a playable stream candidate
