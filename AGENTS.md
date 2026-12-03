# AGENTS.md

## Project

- Greenfield Rust workspace for `stream-hub`: a cross-platform client that discovers scheduled games, selects user-configured streams, and arranges external media players across displays.
- Product behavior lives in `openspec/changes/*`. Read the relevant proposal, design, tasks, and delta specs before coding.
- No implementation code exists yet; keep changes aligned with the OpenSpec artifacts.

## Change order

- Apply and archive `nfl-streams-client` before `adaptive-stream-selection` or `installation-and-dependencies`.
- Follow-up changes declare `dependencies: [nfl-streams-client]` in `.openspec.yaml` and declare MODIFIED capabilities from change one.
- After implementation review, archive via the OpenSpec archive workflow so delta specs are promoted before applying follow-ups.

## Spec discipline

- If new behavior is needed, add a scenario to the relevant delta spec first.
- Preserve OpenSpec delta sections: `ADDED`, `MODIFIED`, `REMOVED`, `RENAMED`.
- A `MODIFIED` block MUST carry the full requirement and every surviving scenario from the main spec.
- Do not move shared behavior into an earlier change just because a later change needs it; declare the capability as MODIFIED in the later change.

## Testing policy

- Every spec scenario MUST have at least one automated test or observable shell behavior.
- Bugs follow red-green: reproduce with a failing regression test, apply the smallest correct fix, then verify the same test passes.
- If a bug reveals missing behavior, add the spec scenario first, then write the failing test.
- No task is complete while a known bug lacks a passing regression test. Record the regression test name in the task or pull request.
- Before reporting done, run all available tests, lint/typecheck commands, and `git diff --check`. If `openspec` is unavailable, say so and do not claim validation.

## Invariants

- No real stream URLs in source, fixtures, docs, or tests. Use `REPLACE_WITH_STREAM_URL` as the sentinel.
- Source YAML is untrusted: allowlisted player identifiers only, no paths/commands, URL scheme allowlist, and bounded file size, entry count, and alias use.
- Never use shell interpolation for player or command launches; pass URLs byte-for-byte.
- External player children must be terminated as a process tree, reaped, and have IPC/endpoint state cleaned up.
- Any supported player satisfies playback; mpv is optional and only needed for local playback metrics.
- Configuration and layout state are versioned and stored in per-OS application data directories.
- `Cargo.lock`, MSRV pinning, `cargo audit`, and `cargo deny` belong to `nfl-streams-client`; later changes verify and extend them rather than re-owning them.

## Worktree workflow

- This AGENTS.md update is the last direct write to `main`. From this point on, agents MUST NOT edit, stage, commit, stash, clean, or otherwise write in the main worktree at `/Users/nick/git/stream-hub`.
- For every write task, create a linked worktree outside the repo with a new feature branch based on the latest `origin/main`:
  - worktree path: `../stream-hub-worktrees/<task-id>`
  - branch name: `feat/<task-id>` for features or `fix/<task-id>` for bug fixes
- Work only inside the assigned worktree. Never write to `/Users/nick/git/stream-hub` itself.
- One worktree, one branch, one PR, one logical change. Do not reuse another agent's worktree or branch.
- The branch/PR name is the claim: before starting, check `git worktree list`, `git branch --list 'feat/*' 'fix/*'`, and `gh pr list --state open`. If another agent has claimed the same change, capability, file set, or task id, stop and ask rather than proceeding. These checks are what keep parallel agents from clomping on each other.
- Commit only on the feature branch, push that branch, and open a PR with `--base main`. Never push directly to `main`.
- If `main` is dirty, or a unique worktree/branch cannot be created, stop and report. Do not clean, stash, reset, or commit from `main` to make room.
- Before PR, pull or rebase onto the latest `main` and resolve conflicts inside the feature branch. Do not force-push shared branches.

## Workflow

- Prefer editing existing OpenSpec artifacts over creating new ones.
- Keep changes scoped to the active task and call out any spec drift immediately.
- Prefer small reviewable PRs; mention the OpenSpec change and affected capabilities in the PR description.
