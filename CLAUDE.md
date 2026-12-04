# CLAUDE.md

See `AGENTS.md` for agent workflow and project documentation.

## Testing

Run `cargo test --workspace` before every commit. Integration tests live in `crates/stream-hub-core/tests/`, `crates/stream-hub-cli/tests/`, and `crates/stream-hub-shell/tests/`; shell UI tests use `egui_kittest`.

See `TESTING.md` for philosophy, conventions, and the full verification command set.

Coverage goal: 100% of user-visible code paths. Add a regression test for every bug fix. Cover conditional branches, error paths, retry/fallback paths, and empty/boundary states explicitly.
