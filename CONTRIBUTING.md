# Contributing to stream-hub

Thanks for contributing. Keep changes small, tested, and aligned with the OpenSpec change that owns the behavior.

## Before you start

- Read `AGENTS.md` for repo workflow and invariants.
- Read the relevant OpenSpec change under `openspec/changes/` before changing behavior.
- Never commit real stream URLs, cookies, tokens, or session headers. Use `REPLACE_WITH_STREAM_URL` in examples/tests.

## Development setup

Requirements:

- Rust `1.100.0` (pinned by `rust-toolchain.toml`)
- A supported player for manual playback checks: `mpv`, `vlc`, or a browser

Build:

```sh
cargo build --workspace
```

Run locally:

```sh
cargo run -p stream-hub-macos    # macOS
cargo run -p stream-hub-linux    # Linux
cargo run -p stream-hub-windows  # Windows
cargo run -p stream-hub-cli -- games --season 2026
```

## Making changes

- Prefer editing existing code and OpenSpec artifacts over adding parallel implementations.
- Add or update a delta spec scenario before changing behavior.
- Follow existing naming/style in the touched crate; do not add comments unless asked.
- Keep player launches argv-based (no shell interpolation) and keep source/config parsing bounded.

## Tests and verification

Run the checks relevant to your change before opening a PR:

```sh
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/verify-audit.sh
cargo deny check
git diff --check
```

If `openspec` is installed, also run:

```sh
openspec validate <change-id> --strict
```

Testing expectations:

- Every spec scenario has an automated test or observable shell behavior.
- Bug fixes include a failing regression test first, then the fix.
- Use fake local HTTP servers/fixtures for network behavior; keep fixtures sanitized.
- Record the regression test name in the PR.

## Branches, commits, and PRs

- Do not write directly to `main`; use a feature worktree/branch.
- Branch naming: `feat/<task-id>` or `fix/<task-id>`.
- One logical change per branch/PR.
- Commit with a concise message matching repo style; do not amend/rewrite shared history unless asked.
- PRs should name the OpenSpec change/capabilities affected, list verification run, and note any missing tool (e.g. `openspec` not installed).

## Releases (maintainers)

- Version metadata lives in `VERSION` and `Cargo.toml` (`[workspace.package].version`); keep them aligned and use three-part versions (`x.y.z`).
- Update `CHANGELOG.md` with the release section before tagging.
- Pushing a `v*` tag runs `.github/workflows/release.yml` and publishes assets to the GitHub Release for that tag.
- If a release run fails, fix the issue on `main`, move/recreate the tag to the intended commit, and re-run/push as appropriate. Do not publish assets manually without checksums.
