# Testing

## Philosophy

Tests should prove user-visible behavior, not implementation trivia. Every bug fix gets a regression test. Conditional branches, error paths, and empty/boundary states get explicit coverage. The goal is 100% coverage of code paths that can change what the user sees.

## Framework

Rust built-in test harness (stable toolchain pinned in `rust-toolchain.toml`).

Integration tests live in:

- `crates/stream-hub-core/tests/`
- `crates/stream-hub-cli/tests/`
- `crates/stream-hub-shell/tests/`

See `CONTRIBUTING.md` for the full development/PR workflow.

Unit tests live next to the code they cover. Shell UI tests use `egui_kittest`; network behavior uses fake local HTTP servers and checked-in fixtures.

## Commands

```bash
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo audit
cargo deny check
cargo run -p stream-hub-macos -- --smoke-test
```

## Conventions

- Name tests after the behavior they prove.
- Put shared helpers at the top of the integration test file.
- Use fixtures for static third-party HTML/CSV/asset payloads; never commit real stream URLs, cookie values, or session headers.
- Prefer typed errors and assert on user-facing diagnostics.
- Keep launch/player command tests strict about argv and allowlisted headers.
- UI tests must cover keyboard reachability and visible status text.
