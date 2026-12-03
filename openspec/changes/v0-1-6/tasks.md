# Tasks

## Testing policy

- Every spec scenario MUST have at least one automated test or observable shell behavior.
- Bugs follow red-green: reproduce with a failing regression test, apply the smallest correct fix, then verify the same test passes.
- If a bug reveals missing behavior, add the spec scenario first, then write the failing test.
- No task is complete while a known bug lacks a passing regression test. Record the regression test name in the task or pull request.
- Before reporting done, run all available tests, lint/typecheck commands, and `git diff --check`. If `openspec` is unavailable, say so and do not claim validation.

## 1. Agent Workflow Documentation

- [x] 1.1 Create root-level AGENTS.md file confirming it exists and has proper structure
- [x] 1.2 Update CLAUDE.md to point to AGENTS.md
- [x] 1.3 Verify AGENTS.md contains all required sections (Project, Change order, Spec discipline, Testing policy, Invariants, Worktree workflow, Workflow)
- [x] 1.4 Run cargo check to confirm no compilation errors from documentation changes

## 2. Detail View Navigation

- [x] 2.1 Add "Back to Games" button in `ui_game_detail()` function
- [x] 2.2 Verify button clears selected_game_id and switches view mode to List
- [x] 2.3 Test navigation: inspect a game, click "Back to Games", returns to game list
- [x] 2.4 Run cargo check -p stream-hub-shell to confirm compilation
- [x] 2.5 Add regression test verifying the back navigation flow (`back_to_games_returns_to_list_from_detail_view`)

## 3. Self-Generating Default Config

- [x] 3.1 Add `save_default_config()` method to `App` struct
- [x] 3.2 Add `generate_default_config` field to `SettingsControlState` struct
- [x] 3.3 Add "Generate Default Config" button in Settings UI (after "Warm now")
- [x] 3.4 Implement config generation handler in `ui_settings()`
- [x] 3.5 Verify default config is written to OS app data directory with sensible defaults
- [x] 3.6 Run cargo check -p stream-hub-shell to confirm compilation
- [x] 3.7 Add regression test verifying default config generation (`generate_default_config_button_writes_config_file`)

## Workflow follow-up

- Archive this change after review is satisfied, using the OpenSpec archive workflow, so its delta specs are promoted into `openspec/specs/` before either follow-up change is applied.
- Verify the archived result with `openspec status` and confirm the delta specs were promoted into `openspec/specs/`.