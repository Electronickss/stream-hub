# aggregator-registry Specification

## Purpose

Configures ranked aggregator sites once, with explicit kinds and migration from old presets, so discovery and ranking are driven by a small versioned registry instead of per-game YAML.

## Requirements

### Requirement: Versioned aggregator registry
The client MUST load a versioned aggregator registry from the per-OS application data directory and MUST NOT require games, teams, or playable stream URLs in that registry.

#### Scenario: Registry entry fields
- **WHEN** the registry is loaded
- **THEN** each entry exposes `id`, `url`, `rank`, `enabled`, and `kind` where `kind` is `games`, `redzone`, or `auto`

#### Scenario: Disabled aggregator
- **WHEN** an aggregator entry has `enabled: false`
- **THEN** the client does not fetch or resolve candidates from it

#### Scenario: Registry change invalidates warm data
- **WHEN** the user changes an enabled aggregator URL, rank, kind, or enabled state
- **THEN** the warm candidate cache is invalidated and a refresh is required

### Requirement: Seeded aggregators
The initial registry MUST contain the five user-provided URLs in rank order. Researched supported entries MUST be enabled; researched unsupported entries MUST be disabled with a reason.

#### Scenario: Seeded URL order
- **WHEN** the client is first installed
- **THEN** the registry contains `nflbite-home` games rank 1, `nflbite-redzone` redzone rank 2, `sportsurge-live` games rank 3, `streameast-live` games rank 4, and `tvsportslive-live` games rank 5

#### Scenario: Unsupported seed disabled
- **WHEN** a seeded URL was researched as unsupported
- **THEN** its entry has `enabled: false` and stores the typed reason without a playable stream URL

#### Scenario: No seeded stream URLs
- **WHEN** seeded aggregators are written
- **THEN** only landing or channel pages are persisted and no playable stream URL is bundled

### Requirement: Legacy preset migration
Existing v0.1.2 presets MUST migrate as disabled legacy compatibility entries and MUST NOT silently become enabled aggregators.

#### Scenario: Migrate enabled presets
- **WHEN** a v0.1.2 config contains enabled presets
- **THEN** those presets are written to `legacy-presets.json` as disabled entries and the Settings section warns that they are deprecated

#### Scenario: Preserve source path
- **WHEN** config migration runs
- **THEN** the existing `source.path` value is preserved
