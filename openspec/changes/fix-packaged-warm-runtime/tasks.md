# Tasks

## 1. Fix and regression coverage

- [x] 1.1 Reproduce the packaged refresh panic and trace it to nested Tokio runtimes.
- [x] 1.2 Run `NetworkWarmRunner` on a scoped worker thread.
- [x] 1.3 Add `network_warm_runner_runs_from_inside_an_existing_runtime`.
- [x] 1.4 Verify the debug app loads 15 games with isolated data and no refresh panic.

## 2. Release v0.1.4

- [x] 2.1 Bump workspace version to `0.1.4`, `VERSION` to `0.1.4.0`, and add the changelog entry.
- [x] 2.2 Run the full gate: fmt, tests, clippy, audit, deny, smoke, strict OpenSpec validation, and `git diff --check`.
- [x] 2.3 Build and package the x86_64 macOS app locally; launch it with isolated data and verify the schedule loads without the refresh panic.
- [ ] 2.4 Commit, push, open the PR, merge to `main`, and wait for post-merge workflows.
- [ ] 2.5 Tag `v0.1.4`, publish the release, and verify asset names and checksums.
- [ ] 2.6 Verify the packaged release DMG opens the schedule view and re-check `source-file-config-ui` task 4.2.
