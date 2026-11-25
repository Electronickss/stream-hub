# Aggregators

Aggregators are configured once in `<app_data>/config/v2/aggregators.yaml`. The registry contains landing or channel pages only; it never contains playable stream URLs, cookies, tokens, or session headers.

## Configuration

```yaml
version: 2
entries:
  - id: nflbite-home
    url: https://www.nflbite.is
    rank: 1
    enabled: true
    kind: games

  - id: nflbite-redzone
    url: https://www.nflbite.is/nfl-redzone-live-stream/
    rank: 2
    enabled: true
    kind: redzone

  - id: sportsurge-live
    url: https://v2.sportsurge.net/live-sports/
    rank: 3
    enabled: false
    kind: games
    disabled_reason: challenge_interstitial

  - id: streameast-live
    url: https://v2.streameast.ga/
    rank: 4
    enabled: false
    kind: games
    disabled_reason: sso_redirect_loop

  - id: tvsportslive-live
    url: https://tvsportslive.fr/
    rank: 5
    enabled: false
    kind: games
    disabled_reason: challenge_interstitial
```

Each entry supports:

- `id`: stable aggregator identifier.
- `url`: configured landing or channel page. It must not be a playable stream URL.
- `rank`: lower values rank first.
- `enabled`: when `false`, the client does not fetch or resolve candidates from the entry.
- `kind`: `games`, `redzone`, or `auto`.
- `disabled_reason`: optional typed reason for a researched unsupported entry.

Changing an enabled entry's URL, rank, kind, or enabled state invalidates the warm candidate cache. Old `enabled_presets` migrate to `<app_data>/config/v2/legacy-presets.json` as disabled entries with a Settings warning; `source.path` is preserved.

## Researched seed state

| Rank | ID | Kind | State | Basis |
| --- | --- | --- | --- | --- |
| 1 | `nflbite-home` | `games` | Enabled | Supported static discovery profile in `docs/site-research.md`. |
| 2 | `nflbite-redzone` | `redzone` | Enabled | Supported RedZone page discovery; not a launch-link source. |
| 3 | `sportsurge-live` | `games` | Disabled | Cloudflare challenge interstitial. |
| 4 | `streameast-live` | `games` | Disabled | Cross-domain SSO and redirect loop. |
| 5 | `tvsportslive-live` | `games` | Disabled | Cloudflare challenge interstitial. |

The gate passed with user-approved single-host scope. NFLBite is the only supported seed host. The unsupported seeds stay disabled with the reason codes above; no adapter is built for them in v0.1.3. An unknown enabled host falls back to the generic static adapter.

## Discovery contract

- Fetches use a 15s timeout, a 16MB response cap, at most 3 redirects, and at most two attempts on timeout or 5xx only.
- Discovery is two-level: landing page to first-party matchup or channel page, then page to ranked candidates.
- A warm pass fetches at most 40 stage-one links per aggregator, 12 stage-two pages per aggregator, 60 pages total, and produces at most 200 candidates.
- An enabled `redzone` or `auto` aggregator may produce RedZone channel candidates only inside the active Sunday window.
- NFLBite stage-two rows are `page` candidates for Diagnostics. Static HTML exposes no launch-ready `direct`, `manifest`, or `embed` candidate, so those rows are never auto-launched.
- Required headers come only from a researched profile or a user-imported scoped session. `Referer`, `User-Agent`, and `Origin` are allowlisted; `Cookie` comes only from session handoff and is passed through the validated player handoff, never shell interpolation.
- Playable URLs stay in memory or the versioned app-data cache. They are never written to source control.

## Ranking

Eligible candidates are ordered by:

1. Health: `Ok` before `Unknown`; `Failed` is excluded.
2. Aggregator `rank` ascending.
3. DOM order ascending.
4. Canonical URL tie-break.

Legacy YAML candidates append after all discovered candidates. A human pass permits eligibility for a challenged aggregator but is never a ranking key.

## Windowing scope

Discovered streams reuse the existing launch and windowing paths. Multi-monitor, grid, per-stream pop-out, display assignment, bounds enforcement, and layout persistence remain in scope, including when several discovered streams are active at once.

## Regression coverage

- `aggregator_seeds_are_ranked`
- `supported_aggregators_are_enabled`
- `unsupported_aggregators_are_disabled_with_reason`
- `aggregator_kind_controls_redzone_discovery`
- `disabled_aggregator_is_not_fetched`
- `seed_registry_matches_five_user_urls`
- `aggregator_change_invalidates_warm_cache`
- `profile_change_invalidates_warm_cache`
- `page_only_candidate_not_auto_launched`
- `human_pass_is_eligibility_only`
