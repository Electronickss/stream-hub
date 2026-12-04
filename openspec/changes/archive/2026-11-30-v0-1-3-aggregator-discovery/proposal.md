# Proposal

## Why

v0.1.2 made the schedule scannable and grounded in real NFL team identity, but the source path still depends on hand-maintained per-game YAML. The user wants to configure ranked aggregator sites once, have the client discover games and stream candidates at runtime, and click a matchup at 11:45 CT on Sunday without inspecting internals or editing files.

## What Changes

- Add a user-supplied site research list and a research gate: every aggregator or site the user lists MUST be researched before a parser profile or adapter is implemented.
- Record per-site research profiles with landing/matchup/stream URL shapes, DOM selectors, redirect chains, challenge markers, media types, required headers/referrer/user-agent behavior, fixture cases, and a supported/unsupported verdict with reasons.
- Build a profile-driven parser: a generic static-HTML adapter for simple sites plus small per-host adapters for researched sites. The parser must resolve actual launch-ready streams, including direct HLS/DASH/MP4 URLs and one-level embed/manifest indirection, while never executing JavaScript or browser automation.
- Add a versioned ranked aggregator registry at `<app_data>/config/v2/aggregators.yaml`, seeded with the five user-provided URLs and explicit `kind` values: NFLBite home as `games`, NFLBite RedZone as `redzone`, Sportsurge live as `games`, StreamEast live as `games`, and TVSportsLive live as `games`. Researched supported entries are enabled; researched unsupported entries are disabled with a reason.
- Replace per-game source setup with bounded two-level static-HTML discovery driven by researched site profiles: landing page to matchup/RedZone page, then page to ranked stream candidates. Discovered URLs stay in memory or a versioned, short-lived app-data cache and are never written to source control.
- Add deterministic eligibility and ranking rules: health gate first, aggregator rank second, DOM order third, canonical URL tie-break. Legacy YAML entries remain a deprecated lowest-priority compatibility path.
- Add a launch contract: a candidate is only launch-ready when it has a canonical URL, a resolved candidate kind (`direct`, `manifest`, `embed`, or `page`), any user-consented/session-scoped headers or referrer, and a validated player handoff with no shell interpolation.
- Add warm cache-first preflight triggered by app launch in the 10:30-13:00 CT window, an in-app 11:00 CT timer, and manual `Warm now`; no OS scheduler or background wake.
- Add a game-day board with league-agnostic event tiles for RedZone plus games, using existing external player launch, placement, and layout persistence.
- Replace the source-file `Save` button with `Choose file`, keep `Clear`, and commit typed absolute or `~/...` paths on Enter through an injectable chooser.
- Add a manual human-check exception path: `Solve check` opens the configured site, `I solved it` confirms completion, and an optional scoped cookie header is stored through the keyring crate with expiry, deletion, and no logging.
- Bump the workspace version to `0.1.3`, update docs, and add automated coverage for every scenario.

## Capabilities

### New Capabilities

- `site-research`: user-supplied research targets, bounded live/recorded research, redacted fixtures, site profiles, and supported/unsupported verdicts that drive parser adapters.
- `aggregator-registry`: versioned, ranked, enabled aggregator configuration with seeded URLs, explicit kinds, and migration from old presets.
- `candidate-resolution`: site-profile-driven runtime discovery, stream extraction, health state, deterministic ranking, matchup/RedZone mapping, warm cache, and click behavior.
- `game-day-board`: a board view with RedZone and game tiles that reuse existing launch and layout behavior.
- `session-handoff`: manual human-check opening, scoped session cookie capture, keyring storage, expiry, deletion, and retry after import.
- `schedule-views`: four-mode schedule shell including `board`, with aggregator, warm, and session controls in the existing Settings section.
- `team-assets`: team asset aliases for discovered matchup text and full NFL identity coverage.

### Modified Capabilities

- `stream-source-registry`: aggregator-first discovery becomes the normal path; YAML is deprecated lowest-priority compatibility, and the source path UI uses `Choose file` plus Enter commit.
- `multi-display-windowing`: discovered streams keep grid view, per-stream pop-out, display assignment, bounds enforcement, layout persistence, and display topology handling; board tiles reuse game-first and RedZone launch behavior.

## Impact

- Core: site profile schema, aggregator config, profile-driven discovery resolver, stream extraction, health probes, warm cache, ranking, session metadata, migration, and tests in `crates/stream-hub-core`.
- Shell: board view, `Choose file` control, warm status, `Solve check` / `I solved it` flow, Settings additions, and tests in `crates/stream-hub-shell`.
- Docs: new `docs/aggregators.md`, `docs/site-research.md` with redacted per-site profiles and fixtures, updates to `docs/schedule.md`, `docs/sources.md` or equivalent, and release notes describing the exception path.
- Release: `Cargo.toml` workspace version and `Cargo.lock` move to `0.1.3`; tag-driven GitHub Release workflow is unchanged.
- New dependency: `keyring` with a graceful unavailable state; no browser automation or JS runtime.
- External systems: user-configured aggregator landing pages and the OS application data directory. No remote reporting, no playable stream URLs in source, fixtures, docs, or tests.
