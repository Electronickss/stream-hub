# Source file

The source file is local, untrusted input. It is validated before use and cannot execute shell commands or launch arbitrary programs.

## Schema

```yaml
version: 1
defaults:
  priority: 5
  player: mpv
streams:
  - id: unique-stream-id
    league: nfl
    game_id: "2026_01_KC_BAL"
    url: REPLACE_WITH_STREAM_URL
    label: KC at BAL
    priority: 10
    player: mpv
```

`version` must be `1`.

`defaults.priority` and `defaults.player` apply to entries that omit those fields.

Each stream supports:

- `id`: required stable identifier.
- `league`: defaults to `nfl`.
- `game_id`: preferred game match.
- `season`, `game_type`, `week`, `gameday`, `home`, `away`: fallback game match fields.
- `url`: stream URL or `REPLACE_WITH_STREAM_URL`.
- `label`: optional display label.
- `priority`: higher values rank first.
- `player`: optional allowlisted player ID.

## Validation rules

- YAML aliases are rejected.
- Files larger than `source.max_bytes` are rejected.
- More than `source.max_entries` streams are rejected.
- Only `http`, `https`, and `REPLACE_WITH_STREAM_URL` are accepted as URLs.
- Player IDs are limited to `mpv`, `vlc`, and `browser`.
- Malformed entries are skipped with actionable warnings; valid entries still load.
- Manual playable entries are treated as healthy until a real health check overrides them.

No real stream URLs are committed to this repository. Copy `examples/source.example.yaml` to a local ignored file and replace the sentinel there.

## Presets and discovery

Built-in presets are described in the CLI `presets` command. Runtime discovery probes enabled preset landing pages and extracts candidate links from discovered HTML. Discovery results are combined with manual entries, health checked, and ranked.

Preset test reports are stored in the OS data directory and can be forwarded to an operator HTTPS endpoint configured under `feedback.endpoint`. If no endpoint is configured, reports are printed for manual forwarding.

## Ranking

Candidates are ranked by:

1. Health.
2. Human pass reports.
3. Priority.
4. Origin and file order for deterministic tie-breaking.

`candidates` shows the ranked list for a game. `play` uses the top candidate unless `--candidate` selects one explicitly.

## Regression coverage

- `yaml_source_loads_with_sentinel_and_warnings`
- `example_source_file_matches_schema`
- `yaml_aliases_are_rejected`
- `malformed_entries_are_skipped_with_actionable_warnings`
- `preset_candidates_have_no_real_stream_urls`
- `discovery_health_checks_and_auto_selects`
- `human_test_report_persists_and_bias_selection`
- `precedence_is_deterministic`
