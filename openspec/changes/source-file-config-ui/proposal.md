# Proposal

## Why

The client loads games, but a fresh install has no source file configured and no way to set one from the application. Users must edit `config.yaml` by hand before any game has a playable candidate, which makes the app look broken even when the schedule is correct.

## What Changes

- Add a Sources panel to the shell with a text field for the YAML source file path and Save/Clear buttons.
- Parse absolute paths and `~/...` paths, persist the value to versioned config, and refresh candidates immediately.
- Reject relative paths with an actionable message because app bundles can start from unpredictable working directories.
- Clear stale source diagnostics when configuration changes so old-path warnings disappear.
- Document the in-app workflow and add regression tests for path parsing, persistence, and refresh behavior.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `stream-source-registry`: Adds in-app configuration of the user-configurable source file path while preserving the no-bundled-streams rule.

## Impact

- Touches core config parsing, shell UI state, shell refresh handling, docs, and OpenSpec artifacts.
- Adds no dependencies and ships no stream URLs.
- Existing `config.yaml` files remain valid; `source.path` keeps the same key and type.
