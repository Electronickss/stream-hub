# candidate-resolution Specification

## Purpose

Resolves ranked, launch-ready stream candidates from researched aggregator profiles and caches them for the Sunday click without storing playable URLs in source control.

## Requirements

### Requirement: Profile-driven resolver
The client MUST use a generic static-HTML adapter by default and a researched per-host adapter when a matching site profile exists.

#### Scenario: Known host
- **WHEN** an enabled aggregator host has a supported researched profile
- **THEN** the resolver uses that profile's selectors, path patterns, redirect policy, and media MIME rules

#### Scenario: Unknown host
- **WHEN** an enabled aggregator host has no supported profile
- **THEN** the resolver uses the generic static-HTML adapter and records that no host profile was found

#### Scenario: Unsupported host
- **WHEN** a host profile has an unsupported verdict
- **THEN** the resolver does not fetch candidates from it and reports the recorded reason

### Requirement: Bounded discovery
Runtime discovery MUST be bounded and MUST NOT write extracted stream URLs to source-controlled files.

#### Scenario: Request bounds
- **WHEN** the resolver fetches an aggregator page
- **THEN** the request uses a 15s timeout, 16MB response cap, at most 3 redirects, and at most two attempts on timeout or 5xx only

#### Scenario: Page bounds
- **WHEN** a warm pass runs
- **THEN** it fetches at most 40 stage-one links per aggregator, 12 stage-two pages per aggregator, 60 total pages, and produces at most 200 candidates

#### Scenario: Ephemeral URLs
- **WHEN** a playable URL is discovered
- **THEN** it is held in memory or the versioned app-data cache and is never written to source, fixtures, docs, or tests

### Requirement: Matchup and channel mapping
The resolver MUST map stage-one links to schedule games or RedZone channel events and MUST keep unmapped links out of clickable matchups.

#### Scenario: Two-team matchup
- **WHEN** stage-one link text or title contains two distinct team aliases that match a scheduled game
- **THEN** stage-two candidates are attached to that game key

#### Scenario: RedZone event
- **WHEN** a `redzone` or `auto` aggregator exposes a RedZone-labelled link during the active Sunday channel window
- **THEN** the resolver creates a channel event keyed as `league:season:week:redzone`

#### Scenario: Unmatched link
- **WHEN** a stage-one link cannot be matched to a schedule game or RedZone event
- **THEN** it is listed under Unmatched diagnostics and is not clickable as a known matchup

### Requirement: Stream extraction and launch contract
A candidate MUST be launch-ready only when the resolver has resolved its kind and all required launch inputs.

#### Scenario: Direct media candidate
- **WHEN** a stream link is a direct media URL with an accepted MIME type
- **THEN** the resolver creates a `direct` candidate that can be launched by the configured player

#### Scenario: Manifest candidate
- **WHEN** a stream link is an `m3u8` or `mpd` manifest
- **THEN** the resolver creates a `manifest` candidate and records the manifest type for health probing

#### Scenario: Embed candidate
- **WHEN** a researched profile identifies a one-level embed follow that yields a stream
- **THEN** the resolver follows it once and creates a `direct` or `manifest` candidate, or marks the source unsupported if no stream is found

#### Scenario: Page-only candidate
- **WHEN** a stream page cannot be resolved to a launch-ready URL without JS or automation
- **THEN** the resolver creates a `page` candidate that is only available through `Open page` diagnostics and is never auto-launched

#### Scenario: Scoped launch headers
- **WHEN** a profile or scoped session requires a referrer, origin, user-agent, or cookie for playback
- **THEN** the player handoff receives only allowlisted header behavior and does not interpolate values into a shell command

### Requirement: Candidate health and ranking
The client MUST test and rank candidates deterministically before automatic selection.

#### Scenario: Health states
- **WHEN** a candidate is discovered
- **THEN** its health starts `Unknown`, becomes `Ok` after a bounded successful HEAD or Range GET with an accepted media/HTML MIME type, and becomes `Failed` on timeout, final non-success status, challenge token, bad scheme, or player rejection

#### Scenario: Bounded probes
- **WHEN** a warm pass checks candidate health
- **THEN** it probes at most 40 candidates with concurrency 4 and a 3s timeout, leaving unprobed candidates `Unknown`

#### Scenario: Rank order
- **WHEN** a game has multiple eligible candidates
- **THEN** the client orders healthy before unknown, then aggregator rank ascending, then DOM order ascending, then canonical URL tie-break, with legacy YAML candidates last

#### Scenario: Human pass is eligibility only
- **WHEN** an aggregator requires a human-passed session
- **THEN** the session permits eligibility but never changes ranking order

### Requirement: Warm cache and click behavior
The client MUST cache ranked candidates for the Sunday click and MUST tie click behavior to an explicit warm state.

#### Scenario: Warm triggers
- **WHEN** the app launches between 10:30 and 13:00 `America/Chicago`, an open app crosses 11:00 CT, or the user selects `Warm now`
- **THEN** the client starts a bounded warm pass using the injectable clock

#### Scenario: Cache record
- **WHEN** a warm pass writes cache
- **THEN** the record includes schema version, generated time, window, timezone, event key/kind, candidate identity, rank reason, health, human-pass state, `warm_state`, and RFC3339 expiry

#### Scenario: Expiry and caps
- **WHEN** cache expiry or caps are evaluated
- **THEN** expiry is kickoff + 30 minutes or generated time + 90 minutes without kickoff, and overflow drops oldest failed, then stale, then old-day fresh records while preserving today's fresh records before 13:00 CT

#### Scenario: Click with fresh or stale cache
- **WHEN** the user clicks a matchup with `Fresh` cache
- **THEN** the top candidate launches immediately; with `Stale` cache it launches immediately and refreshes in the background with visible status

#### Scenario: Click while warming, missing, or failed
- **WHEN** the user clicks a matchup with `Warming`, `Missing`, or `Failed` cache
- **THEN** the client starts or waits on a bounded warm pass for at most 8 seconds, launches automatically if ready, and otherwise shows progress plus Diagnostics

#### Scenario: Launch fallback
- **WHEN** launching a candidate fails
- **THEN** that candidate is marked `Failed` and up to three eligible candidates are tried in order before an actionable error is shown
