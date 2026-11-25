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

A manual RedZone entry uses a channel instead of game identifiers:

```yaml
  - id: manual-redzone
    channel: redzone
    url: REPLACE_WITH_STREAM_URL
    label: NFL RedZone
```

`version` must be `1`.

`defaults.priority` and `defaults.player` apply to entries that omit those fields.

Each stream supports:

- `id`: required stable identifier.
- `league`: defaults to `nfl`.
- `channel`: optional channel identifier; `redzone` is currently supported and does not require game identifiers.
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

## Configure the source file in the app

Open the Sources section in the main window, select Choose file, or enter an absolute path (or `~/path/to/streams.yaml`) and press Enter. The app writes `source.path` to the versioned config file and refreshes games and candidates immediately. Clear removes the configured path and refreshes again. Relative paths are rejected because native app bundles can start from any working directory.

## Aggregators and discovery

Configured aggregators are the normal discovery path. The app loads the ranked registry from `config/v2/aggregators.yaml`, applies the researched site profiles, and extracts stream candidates from static HTML without JavaScript or browser automation. Researched unsupported entries are disabled with a reason; the built-in NFLBite profile is enabled for v0.1.3. Manual YAML remains a deprecated compatibility fallback. See `docs/aggregators.md` and `docs/site-research.md`.

Preset test reports are stored in the OS data directory and can be forwarded to an operator HTTPS endpoint configured under `feedback.endpoint`. If no endpoint is configured, reports are printed for manual forwarding. A forwarding failure is reported on stderr and does not discard the locally persisted report.

## Ranking

Candidates are ranked by:

1. Health.
2. Aggregator rank.
3. DOM order.
4. Canonical URL.
5. Legacy YAML last.

Human pass reports affect eligibility only; they no longer promote a candidate above a healthier or higher-ranked candidate.

`candidates` shows the ranked list for a game. `play` uses the top candidate unless `--candidate` selects one explicitly.

## Regression coverage

- `yaml_source_loads_with_sentinel_and_warnings`
- `source_path_from_input_accepts_absolute_and_tilde_paths`
- `source_path_from_input_treats_blank_as_none`
- `source_path_from_input_rejects_relative_paths`
- `source_path_save_persists_config`
- `failed_source_path_save_leaves_config_unchanged`
- `refresh_replaces_source_warnings_without_dropping_config_warnings`
- `example_source_file_matches_schema`
- `yaml_aliases_are_rejected`
- `malformed_entries_are_skipped_with_actionable_warnings`
- `preset_candidates_have_no_real_stream_urls`
- `discovery_health_checks_and_auto_selects`
- `human_test_report_persists_and_bias_selection`
- `precedence_is_deterministic`
- `redzone_discovery_is_window_gated`
- `redzone_candidates_survive_matching`
- `manual_redzone_entry_is_valid`
- `report_forward_failure_remains_non_fatal`
