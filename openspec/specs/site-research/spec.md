# site-research Specification

## Purpose

Turns any site URL the user lists into evidence, a redacted fixture set, and a versioned parser profile before implementation, so stream extraction is based on observed site behavior rather than guesswork.

## Requirements

### Requirement: User-supplied research targets
The client MUST maintain a versioned research target list and MUST treat every URL added by the user as a required research target before parser implementation. The initial list MUST contain the five user-supplied URLs: `https://www.nflbite.is`, `https://www.nflbite.is/nfl-redzone-live-stream/`, `https://v2.sportsurge.net/live-sports/`, `https://v2.streameast.ga/`, and `https://tvsportslive.fr/`.

#### Scenario: Add a research target
- **WHEN** the user adds a candidate site URL to the research target list before implementation
- **THEN** that site becomes a required research target and no parser adapter is implemented until its profile exists

#### Scenario: No arbitrary web search
- **WHEN** research runs
- **THEN** it follows only the supplied URLs and their first-party links and does not perform open-ended web search, JS rendering, browser automation, or challenge solving

### Requirement: Bounded site research
Research fetches MUST be bounded by the runtime discovery limits and MUST record evidence without exposing secrets or playable URLs in source control.

#### Scenario: Bounded capture
- **WHEN** a research target exceeds the timeout, response byte limit, or redirect limit
- **THEN** research stops for that target, records a typed failure, and continues with other targets

#### Scenario: Redacted evidence
- **WHEN** research captures HTML, headers, or redirect chains
- **THEN** playable stream URLs, cookie values, tokens, and session headers are redacted before any artifact is written to the repository

#### Scenario: First-party follow-up only
- **WHEN** a research target links to an off-host login, ad, social, or unknown domain
- **THEN** research does not fetch that URL and records it as excluded

### Requirement: Site profile artifact
Each distinct researched host MUST have a versioned site profile that a parser adapter can consume as data.

#### Scenario: Required profile fields
- **WHEN** research completes for a host
- **THEN** the profile records canonical URL shapes, landing/matchup/RedZone/stream path patterns, DOM selectors, link-label vocabulary, redirect behavior, challenge markers, accepted media MIME types, required header behavior, and a supported/unsupported verdict

#### Scenario: Profile selects adapter
- **WHEN** a configured aggregator host matches a researched profile
- **THEN** the resolver uses that profile's host adapter while an unknown host uses the generic static adapter

#### Scenario: Unsupported verdict
- **WHEN** a site requires JS execution, multi-step automation, or undisclosed credentials to reach a stream
- **THEN** the profile records `unsupported` with a reason and no adapter is built for that site in this change

### Requirement: Minimum supported site gate
The research gate MUST pass when at least one distinct host exposes static discovery and stage-two page candidates without JS, browser automation, or undisclosed credentials. Unsupported researched sites MUST NOT block implementation of supported sites.

#### Scenario: Single supported host accepted
- **WHEN** only one distinct host passes static discovery and stage-two research while other targets are unsupported with reasons
- **THEN** the gate passes for that supported host, unsupported entries are disabled with reasons, and the generic adapter remains available for unknown hosts

### Requirement: Launch-ready stream research
Research MUST identify how to produce a launch-ready candidate for each supported site: direct media, manifest, one-level embed indirection, or diagnostic-only page.

#### Scenario: Direct or manifest stream
- **WHEN** a site exposes an `m3u8`, `mpd`, or direct video URL
- **THEN** the profile records the URL pattern, accepted MIME type, and any required referrer or user-agent behavior

#### Scenario: Embed indirection
- **WHEN** a site exposes a watch page that leads to a stream after one bounded follow
- **THEN** the profile records the selector or path pattern for that follow and the resolver allows exactly one follow

#### Scenario: Required headers
- **WHEN** a researched site requires a referrer, origin, or user-agent for playback
- **THEN** the profile records the allowlisted header behavior and the launch contract passes it to the player without shell interpolation
