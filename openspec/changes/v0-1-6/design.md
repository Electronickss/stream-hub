# Design

## Context

This change builds on the v0.1.4 foundation which established the core Rust workspace for stream-hub: a cross-platform client that discovers scheduled games, selects user-configured streams, and arranges external media players across displays. The v0.1.4 release fixed the warm discovery runtime issue and completed the initial feature set.

## Goals

- Establish clear agent workflow boundaries with root-level AGENTS.md and CLAUDE.md pointing to it
- Polish the user experience by adding navigation out of game detail mode
- Add self-service configuration generation so users can quickly set up defaults

## Non-Goals

- Bundling, hosting, proxying, or transcoding any stream
- Embedding a video decoder in the client
- Leagues other than NFL in this change
- Accounts, sync, or usage analytics
- Mobile targets
- Executing any executable path or command string taken from the source file

## Design Decisions

### 1. CLAUDE.md → AGENTS.md Linking
- CLAUDE.md at repo root simply references AGENTS.md for all agent workflow documentation
- This establishes a single source of truth for agent behavior and project conventions
- Any agent writing to the repo must follow AGENTS.md guidelines

### 2. Detail View Back Button
- Added "Back to Games" button in `ui_game_detail()` function
- When clicked: clears `selected_game_id` and switches view mode to `ViewMode::List`
- Placement: bottom of the detail view, below the stream candidate options
- Behavior: Non-destructive; does not clear any saved state, config, or session data

### 3. Self-Generating Default Config
- Added `save_default_config()` method to `App` struct
- Uses `stream_hub_core::config::write_default_config()` to write config to OS app data dir
- Default config includes: version (1), lookahead_days (7), max_staleness_hours (48), timeout_seconds (15), max_response_bytes (16MB), player commands for mpv/vlc/browser
- "Generate Default Config" button added in Settings UI, appears after "Warm now" button
- On first run or when config is missing, users can generate a working config without needing to manually create one

## Migration Plan

No migration required: this is a new change on top of v0.1.4. After review, archive via the OpenSpec archive workflow so delta specs are promoted before applying follow-up changes.