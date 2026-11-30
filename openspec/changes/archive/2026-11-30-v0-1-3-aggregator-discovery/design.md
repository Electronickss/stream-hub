# Design

## Context

The v0.1.2 client has NFLverse schedule data, team assets, list/detail/grid views, source path persistence, candidate ranking, health checks, human preset reports, external player handoff, and layout persistence. Discovery is static anchor scraping with hardcoded presets, no cookies, no JS rendering, and no browser automation. The current source UI has Save/Clear in the Source file row. Disk headroom is 15 GiB, so work starts from a fresh linked worktree at `origin/main` and avoids cache-heavy steps until implementation.

## Goals / Non-Goals

**Goals:**

- Make the 11:45 CT Sunday click launch the expected stream without per-game YAML maintenance.
- Research every site the user lists and turn that evidence into versioned parser profiles before writing adapters.
- Configure ranked aggregator sites once and discover candidates at runtime.
- Keep RedZone plus games launchable from one board using existing player placement.
- Preserve team identity as correctness, including all 32 NFL teams and RedZone as a channel event.
- Keep human checks manual, scoped, and out of source control.

**Non-Goals:**

- No OS scheduler, background wake, browser automation, JS rendering, embedded playback, new leagues, live scores, radio sync, or full self-healing.
- No bundled or committed playable stream URLs.
- No reading arbitrary browser profiles or decrypting browser cookie stores.
- No automatic solving, paywall bypass, or remote reporting.
- No new Linux/Windows smoke harness in this change; the existing macOS smoke test remains the runtime check and the release asset matrix is verified in CI.

## Decisions

### Site research is a separate, user-supplied gate

Maintain a versioned research target list at `<app_data>/config/v2/research-targets.yaml` and mirror non-secret findings in `docs/site-research.md`. The list starts with the five user-supplied aggregator URLs: `https://www.nflbite.is`, `https://www.nflbite.is/nfl-redzone-live-stream/`, `https://v2.sportsurge.net/live-sports/`, `https://v2.streameast.ga/`, and `https://tvsportslive.fr/`; the user may add any other site URLs they want the client to support. Research is bounded to those supplied URLs and their first-party follow-ups, uses the same timeout/redirect/byte caps as runtime discovery, and is user-initiated. No arbitrary web search, JS rendering, or browser automation is used.

For every target, research MUST produce a site profile with: host and canonical URL shapes; landing, matchup, RedZone, and stream/embed path patterns; DOM selectors and link-label vocabulary; redirect chain behavior; challenge markers; direct media types and manifest shapes; required headers, referrer, and user-agent behavior; one supported/unsupported verdict with a reason; and redacted HTML/fixture samples. Real playable stream URLs and cookie values are redacted before anything is written to the repo.

### Parser profiles drive adapters, not ad-hoc scraping

`candidate-resolution` uses a generic static-HTML adapter as the default and selects a small per-host adapter when a researched profile exists. A profile is versioned data, not executable page code. It declares selectors, path/label patterns, max discovery depth, redirect policy, accepted media MIME types, and whether one embed/manifest follow is required. The adapter resolves `direct`, `manifest`, `embed`, and `page` candidates; `page` candidates are diagnostic-only and never auto-launched.

A candidate is launch-ready only when it has a canonical URL, a resolved candidate kind, a validated player handoff, and any required referrer/user-agent/headers supplied by the site profile or the user's scoped session. Headers are restricted to an allowlist (`Referer`, `User-Agent`, `Origin`, `Cookie` only from session handoff), are never sourced from arbitrary fetched HTML, and are never interpolated into a shell command. If a site needs JS execution, multi-step automation, or undisclosed credentials, the profile marks it unsupported and the shell shows the reason plus manual `Solve check` / legacy YAML fallback.

### One versioned aggregator registry

Use `<app_data>/config/v2/aggregators.yaml` with entries `{id, url, rank, enabled, kind}`. Seed all five user-supplied URLs with explicit kinds: `nflbite-home` games rank 1, `nflbite-redzone` redzone rank 2, `sportsurge-live` games rank 3, `streameast-live` games rank 4, and `tvsportslive-live` games rank 5. Enable the researched supported NFLBite entries; disable researched unsupported entries with a reason. `auto` means an entry may produce both games and RedZone candidates. Config changes invalidate the warm cache. Existing `source.path` is preserved; old `enabled_presets` move to `<app_data>/config/v2/legacy-presets.json` as disabled entries with a Settings warning and never become aggregators.

### Source file UI

Replace `Save` with `Choose file` in the old slot. Picker selection persists `source.path` and refreshes. Typed paths commit on Enter only when absolute or `~/...`, existing, and `.yaml`/`.yml`; invalid input leaves config unchanged and shows the existing status error. Cancel is a no-op. `Clear` immediately clears the path. An injectable chooser abstraction keeps kittest-independent of native dialogs.

### Bounded two-level discovery

Fetch each enabled aggregator landing page with a 15s timeout, 16MB response cap, at most 3 redirects, and at most two attempts per URL (initial plus one retry on timeout/5xx with 250ms jitter; no retry on 4xx or challenge). Parse static anchors only. Reject anchors without href or whose scheme is not http(s), including `javascript:`, `mailto:`, and `data:`.

Reject links whose href or normalized text contains `login`, `signin`, `signup`, `register`, `donate`, `advert`, `ads`, `sponsor`, `promo`, `twitter`, `facebook`, `instagram`, `tiktok`, `youtube`, `discord`, `telegram`. Reject anchors inside `nav`, `footer`, `header`, `aside`, `form`, or class/id containing `ad`, `ads`, `sponsor`, `promo`, `social`, `nav-footer`.

Canonicalize by resolving relative URLs against the page base, lowercasing host, stripping fragments and `utm_*`, `fbclid`, `gclid`, `ref`, and `source`; keep all other path/query data. Stage-one selection accepts a link when normalized text/title contains schedule team abbreviations/full names, a week/date cue, or a RedZone token from a `redzone`/`auto` aggregator. Matchup text with two distinct teams maps to the schedule game by game key; RedZone links use `league:season:week:redzone`; anything else goes to Unmatched diagnostics. Stage-two selection accepts watch/stream-like href path or text tokens (`watch`, `stream`, `live`, `game`, `match`, `embed`, `player`, `full`, `hd`, `link`, `server`) after rejection. The selected profile then extracts launch-ready candidates in this order: direct media URL with accepted MIME type, manifest URL (`m3u8`/`mpd`) that passes health probing, one embed/manifest follow using the profile's selector or path pattern, then `page` fallback. Dedupe by canonical URL plus normalized label; preserve first DOM order.

Required headers/referrer/user-agent come only from the site profile or scoped session handoff and are passed to the player through the validated player handoff path, never through shell interpolation. If extraction needs JS, multi-step automation, or undisclosed credentials, record `Unsupported` with the reason.

Bounds per warm pass: 40 stage-one links per aggregator, 12 stage-two pages per aggregator, 60 total fetched pages, 200 total candidates, and at most one embed/manifest follow per candidate. Pages with no stream link become `candidate_kind: page`, available only via `Open page` in Diagnostics, not auto-launch.

### Eligibility, health, and ranking

Auto-launch eligible candidates must use http(s), an allowlisted player handoff shape, a non-ad host, and `health != Failed`. Sort: healthy before unknown, aggregator rank ascending, DOM order ascending, canonical URL tie-break. Legacy YAML candidates append after all discovered candidates. Human pass is eligibility-only for challenged aggregators and never a ranking key.

Health starts `Unknown`. `Ok` requires successful HEAD, or Range GET when HEAD returns 405/501/403 or times out, with 2xx/3xx and an accepted content type: `text/html`, `application/xhtml+xml`, `application/vnd.apple.mpegurl`, `application/x-mpegURL`, `application/dash+xml`, or `video/*`. Timeout after retry, 4xx/5xx for the final response, challenge token, bad scheme, or player rejection sets `Failed`. Cap health probes at 40 per warm pass with concurrency 4 and a 3s probe timeout; unprobed candidates remain `Unknown`.

### Warm cache and click behavior

Triggers: launch between 10:30 and 13:00 `America/Chicago`, in-app timer when an open app crosses 11:00 CT, and manual `Warm now`. No OS scheduler. The UI says CT and tests use an injectable clock through CST and CDT.

Cache path: `<app_data>/cache/aggregator/v1/<YYYY-MM-DD>.json`. Fields include schema version, generated_at, window, timezone, event key/kind, candidate identity, aggregator rank, `rank_reason`, health, human-pass state, `warm_state`, and RFC3339 `expires_at`. `warm_state` is `Missing`, `Warming`, `Fresh`, `Stale`, or `Failed`; `rank_reason` is `health`, `aggregator_rank`, `dom_order`, `canonical_url`, or `legacy_yaml`.

Expiry is kickoff + 30 minutes; events without kickoff use generated_at + 90 minutes. Corrupt cache is ignored with a warning. Config/schema/session import invalidates cache. Caps are enforced at write time: 5MB total, 7 days retention, 200 candidates per day, 60 pages per pass. Overflow drops oldest `Failed`, then `Stale`, then old-day `Fresh` records; never drop today's `Fresh` records before 13:00 CT.

Click behavior is tied to warm state:
- `Fresh`: launch immediately.
- `Stale`: launch from stale cache immediately and start background refresh with a visible "refreshing" status.
- `Warming`: wait up to 8 seconds for readiness, launch automatically if ready, otherwise show progress and Diagnostics.
- `Missing` or `Failed`: start a bounded warm pass, wait up to 8 seconds, launch if ready, otherwise show progress and Diagnostics. A click never starts a separate full live-discovery path with a 15s timeout.

Launch failure sets that candidate `Failed` and tries up to 3 eligible candidates in rank order; total failure shows a visible error with Diagnostics and `Solve check`.

### Team identity and board

Use the v0.1.2 team asset map plus aliases (abbreviations, full names, common nicknames) to parse discovered matchup text and render identity. All 32 NFL teams must resolve. RedZone events use `kind: redzone` with optional home/away and are exempt from team match filtering.

Add a fourth schedule view mode, `board`, with league-agnostic event fields `{event_id, league, kind, start_time, home?, away?, candidate_count, warm_state}`. Board tiles reuse game-first launch, RedZone launch, external player handoff, grid compatibility, per-stream pop-out, display assignment, bounds enforcement, layout persistence, and display topology handling. Existing list/detail/grid modes remain unchanged.

### Session handoff

`Solve check` opens the configured aggregator URL in the default browser. After manual solving, `I solved it` confirms completion and reveals an advanced `Paste session cookie for this aggregator` field. Parse `name=value; ...`, cap at 8KB, validate standard token characters, and reject malformed input. Session key is `(aggregator_id, canonical_host)`, so the two NFLBite seeds keep separate jars even though they share a host.

Store the secret cookie header through the `keyring` crate under service/account derived from app name, aggregator id, and host. Store non-secret expiry in `<app_data>/sessions/v1/<aggregator_id>.json`. If keyring is unavailable, show "unavailable on this platform" and do not fall back to plaintext. Lifetime is 24 hours with `Delete session`. Never log cookie values; diagnostics log only aggregator id, host, byte length, and success/failure. Successful import invalidates warm cache and triggers a bounded retry. This is user-presented session reuse for their own configured site, not circumvention.

### Feasibility gate and verification

Before implementation code, research every URL in the user-supplied research target list. The five user-supplied URLs are the initial list; any URL the user adds before implementation becomes a required research target. The two NFLBite entries count as one host. For each target, produce a redacted profile and fixture set. If a target cannot yield a launch-ready stream path without JS, automation, or undisclosed credentials, mark it unsupported and do not build an adapter for it in v0.1.3. At least one distinct host must expose static discovery and stage-two page candidates; unsupported entries stay disabled with a reason and remain available through manual session handoff or legacy YAML only. Verify keyring store/retrieve/delete with a fake cookie on macOS before session implementation; if unavailable, ship manual solving without persistence.

Bounded research gate status on 2026-11-24: PASS with user-approved single-host scope. NFLBite yielded static discovery and stage-two page candidates, so it is supported and enabled. Sportsurge and TVSportsLive returned Cloudflare challenges; StreamEast entered a cross-domain SSO redirect loop. Those three are unsupported and disabled with reasons for v0.1.3. Multi-monitor, grid, per-stream pop-out, display assignment, bounds enforcement, and layout persistence remain in scope.

Verification:
 `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo audit`, `cargo deny check`, `cargo run -p stream-hub-macos -- --smoke-test`, `openspec validate v0-1-3-aggregator-discovery --strict`, `openspec status --change v0-1-3-aggregator-discovery`, `git diff --check`, and release asset/checksum checks after tag publish.

## Risks / Trade-offs

- [Aggregators change DOM or use JS] → Bounded static discovery, fixtures, explicit no-candidates state, and a pre-implementation spike.
- [Warm cache goes stale] → Expiry after kickoff + 30, background refresh on stale click, visible warm failures, and manual `Warm now`.
- [Session cookie is sensitive] → Keyring-only secret storage, 8KB validation, scoped keys, 24h expiry, deletion, no logs, no repo writes.
- [Board broadens scope] → League-agnostic data fields only, no new resolver, and reuse of existing launch/placement state.
- [Legacy YAML confuses ranking] → Deprecated, disabled preset migration, lowest-priority compatibility only, and Settings warning.

## Migration Plan

Config v2 adds `aggregators.yaml`, `legacy-presets.json`, and session metadata. `source.path` and layout state remain valid. Old enabled presets become disabled legacy presets with a warning. Roll out with tag `v0.1.3`; rollback to `v0.1.2` leaves new files inert.

## GSTACK REVIEW REPORT

Reviewed against the repository at `origin/main` and three adversarial design-review rounds. Final design review scored 7/10. Remaining review notes were resolved in this OpenSpec design: explicit seed kinds, matchup-text mapping, bounded health probes, warm `Warming`/`Failed` behavior, kickoff-based expiry, cap drop order, explicit scheme wording, MIME list, session expiry metadata, and no new Linux/Windows smoke harness in scope.
