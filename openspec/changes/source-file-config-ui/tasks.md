# Tasks

## 1. Specify source path configuration UI

- [x] 1.1 Add the in-app source path scenarios to the `stream-source-registry` delta spec
- [x] 1.2 Add regression tests before implementation: `source_path_from_input_accepts_absolute_and_tilde_paths`, `source_path_from_input_treats_blank_as_none`, `source_path_from_input_rejects_relative_paths`, and `source_path_save_persists_config`
- [x] 1.3 Update `.openspec.yaml` with the `nfl-streams-client` dependency

## 2. Implement source path parsing and persistence

- [x] 2.1 Add a core helper that parses blank, absolute, and `~/...` source path input and rejects relative paths
- [x] 2.2 Add a typed config error for invalid source paths
- [x] 2.3 Persist path changes with the existing `config::save` API

## 3. Implement shell Sources panel

- [x] 3.1 Add `source_path_input` state initialized from `config.source.path`
- [x] 3.2 Add Sources panel with text field, Save, and Clear controls
- [x] 3.3 Clear stale warnings on refresh and report save/refresh status
- [x] 3.4 Update `docs/source-file.md` with the in-app configuration workflow

## 4. Verify

- [x] 4.1 Run the full local gate: fmt, tests, clippy, audit gates, OpenSpec validation, and `git diff --check`
  - Passed locally: `cargo fmt --all -- --check`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo audit`, `cargo deny check`, `openspec validate --all --strict`, `git diff --check`, and the macOS `--smoke-test`.
  - Re-verified on 2026-11-30 after the v0.1.3 release; `cargo audit` and `cargo deny check` now run locally as well as in CI.
- [ ] 4.2 Verify in a packaged app that saving a path refreshes candidates without restarting
  - Blocked on a packaged build containing the warm-runtime fix: v0.1.3 DMG refresh panicked with `Cannot start a runtime from within a runtime`; the debug build now loads 15 games without the panic.
  - Automated shell coverage passes via `source_path_save_clear_still_refreshes`, but the manual packaged-app check still needs a rebuilt DMG.
- [x] 4.3 Record regression test names and verification evidence in the PR description (PR #7)

## 5. Fix regressions found during verification

- [x] 5.1 Preserve config diagnostics across source refresh; regression test `refresh_replaces_source_warnings_without_dropping_config_warnings`
- [x] 5.2 Leave in-memory config unchanged when saving fails; regression test `failed_source_path_save_leaves_config_unchanged`
