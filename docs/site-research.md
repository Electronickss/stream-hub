# Site research

Site research is the gate before parser adapters are built. The findings below were captured on 2026-11-24 with `curl` only: static HTML, a 15s timeout, a 16MB response cap, at most 3 redirects, and first-party follow-ups only. No JavaScript rendering, browser automation, web search, challenge solving, custom user-agent, cookies, or auth headers were used. No playable stream URLs were captured.

## Scope and gate

The user approved single-host scope. The two NFLBite URLs count as one researched host. NFLBite is supported and enabled. Sportsurge, StreamEast, and TVSportsLive are unsupported and disabled with reasons.

Multi-monitor, grid, per-stream pop-out, display assignment, bounds enforcement, and layout persistence remain in scope for discovered streams. They reuse the existing window and layout paths; site research does not narrow that behavior.

| Target | Observed result | Verdict | Candidate kinds |
| --- | --- | --- | --- |
| `nflbite-home` | HTTP 200 static HTML, title `Reddit NFL Streams Free \| NFLBITE`, ~62,827 bytes | Supported, high confidence | First-party event `page` candidates |
| `nflbite-redzone` | HTTP 200 static HTML, title `NFL RedZone Live Streams - NFLbite`, ~14,361 bytes | Supported, high confidence | RedZone discovery page only |
| `sportsurge-live` | HTTP 403 Cloudflare interstitial | Unsupported, high confidence | None |
| `streameast-live` | Cross-domain SSO handoff followed by redirect cycle; curl exit 47 at the 3-redirect cap | Unsupported, high confidence | None |
| `tvsportslive-live` | HTTP 403 Cloudflare interstitial | Unsupported, high confidence | None |

## NFLBite profile

`docs/site-research/fixtures/nflbite.profile.json` is the machine-readable profile for the host. Both configured NFLBite targets share this profile; the home target discovers game pages and the RedZone target discovers the channel page.

### Home discovery

The home page is static HTML with matchup cards and 32 team links. Stage-one event hrefs resolve to first-party event pages under the same host. No off-host media links were used as discovery inputs.

Observed selectors:

- `a[href*="/teams/"][href$="-live-stream/"]` for team and matchup links.
- `a[href*="-vs-"]` for two-team matchup links.
- `div.hover-box.pointer` for matchup cards.
- `p.bg-light-gray.rounded-pill` for status and label pills.
- `img.team-logo-img` for team logos.
- `h3` for matchup headings.

Observed navigation paths:

- `/nflstreams/`
- `/live-scores/`
- `/nfl-redzone-live-stream/`
- `/teams/<Team-Slug>-live-stream/`
- `/teams/`
- `/nflnews/`
- `/news/<slug>/<id>`
- `/date/yesterday`
- `/date/tomorrow`

Stage-two event pages contain a static table with columns for streamer, status, quality, lang, ads, coverage, and support. Hidden inputs are paired with `view(id)` row handlers. The static HTML contains no `m3u8`, `mpd`, or direct media URL, so extracted rows are `page` candidates for Diagnostics only. They are never auto-launched.

Header behavior: no special request headers, user-agent, cookies, referrer requirement, or origin requirement were observed. The runtime uses default headers only. A `Cookie` value is sent only when the user explicitly imports a scoped session for this aggregator; research fixtures store `<redacted>` and never a real value.

Verdict: supported for bounded static discovery and `page` candidates, high confidence. The host adapter records page candidates; it does not claim a launch-ready stream from static HTML.

### RedZone page

The RedZone URL returns a static information page with prose blocks, `#Date-time`, `h4`, and `p.bg-light-gray.rounded-pill`. It has no event links and no stage-two media. Canonical and `og:url` values point at the `nflbite.to` mirror; this is recorded as stale mirror configuration, not as a request target. The configured `www.nflbite.is` host remains the request host.

Header behavior matches the home page: no special headers or challenge. Verdict: supported for RedZone page discovery, not a launch-link source, high confidence.

## Unsupported profiles

### Sportsurge live

`https://v2.sportsurge.net/live-sports/` returns HTTP 403 with a Cloudflare interstitial titled `Just a moment...`. Response markers include `cf-mitigated: challenge`, `__cf_chl*` fields, `cdn-cgi/challenge`, and `challenges.cloudflare.com`. There is no static content to parse and no first-party event page was reached.

Verdict: unsupported, high confidence. Reason code: `challenge_interstitial`. Do not build an adapter for this target in v0.1.3.

### StreamEast live

`https://v2.streameast.ga/` returns a 302 to a cross-domain SSO handoff, then a first-party `/connect.php?redirect=<redacted>` hop, then a redirect cycle. The fetch stopped with curl exit 47 at the 3-redirect cap; no HTTP 200 body was observed. This is an SSO/gate redirect cycle, not a Cloudflare challenge.

Verdict: unsupported, high confidence for the verdict. Reason code: `sso_redirect_loop`. Do not build an adapter for this target in v0.1.3.

### TVSportsLive

`https://tvsportslive.fr/` returns HTTP 403 with the same Cloudflare interstitial markers as Sportsurge: `Just a moment...`, `cf-mitigated: challenge`, `__cf_chl*`, `cdn-cgi/challenge`, and `challenges.cloudflare.com`. No static content was available.

Verdict: unsupported, high confidence. Reason code: `challenge_interstitial`. Do not build an adapter for this target in v0.1.3.

## Fixture and profile files

All files under `docs/site-research/fixtures/` are parseable JSON with `schema_version: 1`. Profile records use `kind: "site_profile"`; capture records use `kind: "capture_fixture"`. Playable URLs, cookie values, tokens, and session headers are represented by `<redacted>`, `example.invalid`, or sentinel strings.

| File | Purpose |
| --- | --- |
| `nflbite.profile.json` | Supported host profile for home and RedZone URLs. |
| `nflbite-home.landing.fixture.json` | Redacted home-page capture with selectors, nav paths, and team-link count. |
| `nflbite-event.fixture.json` | Redacted stage-two capture with table columns and hidden-input handler shape. |
| `nflbite-redzone.landing.fixture.json` | Redacted RedZone capture with mirror canonical note. |
| `sportsurge-live.profile.json` | Unsupported challenge profile with reason code. |
| `sportsurge-live.challenge.fixture.json` | Redacted challenge response markers. |
| `streameast-live.profile.json` | Unsupported SSO redirect profile with reason code. |
| `streameast-live.redirect.fixture.json` | Redacted redirect chain and curl exit condition. |
| `tvsportslive-live.profile.json` | Unsupported challenge profile with reason code. |
| `tvsportslive-live.challenge.fixture.json` | Redacted challenge response markers. |

## Regression coverage

- `research_target_fetch_is_bounded`
- `research_stays_within_supplied_hosts`
- `site_profile_schema_is_complete`
- `research_fixtures_are_redacted`
- `unsupported_site_has_reason`
- `no_adapter_for_unsupported_site`
- `page_only_candidate_not_auto_launched`
