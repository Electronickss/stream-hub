# Design

The app already has a versioned config file and `config::save`, but no caller. This change wires those together instead of introducing a settings subsystem or a new file-dialog dependency.

## Source path input

The Sources panel uses a single-line text field plus Save and Clear buttons. A path is valid when it is absolute after optional `~/` or `~\` expansion. Blank input clears `source.path`. Relative paths are rejected because native app bundles can start from any working directory.

## Persistence and refresh

Save writes the whole config through `config::save`, then calls the existing `refresh()` path. Refresh clears previous warnings before extending new ones, so changing from a bad path to a good one removes stale diagnostics. Schedule cache is unchanged because it stores only games.

## Boundaries

- No new crates, no native file picker, no stream URLs in code or docs.
- Source YAML remains untrusted and is still validated by `source::load_file`.
- Player configuration and active player processes are untouched by source path changes.

## Tests

- Core: path input parsing for blank, absolute, tilde, and relative values.
- Shell: Save/Clear helper persists config and produces the expected status and refresh state.
- Docs: in-app configuration steps replace manual `config.yaml` editing as the primary workflow.
