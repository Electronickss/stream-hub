# Design

## Context

Greenfield repository. The proposal records the product boundaries; the specs record the observable behavior. This document fixes the technical choices that shape the workspace and the implementation tasks. User decisions already made: YAML source file, external player handoff, grid plus per-display placement, nflverse schedule data, and one Rust core with native shells for macOS, Linux, and Windows.

Review decisions applied here: the grid arranges external player windows rather than embedding video; source files may only name allowlisted players; configuration is versioned; dependency governance and the lockfile are established in this change; and the child-process lifecycle is explicit.

## Goals / Non-Goals

**Goals:**

- One platform-agnostic Rust core consumed by three OS shells.
- Schedule data obtained without requiring R or Python on the user's machine.
- Source file treated as untrusted input: validated, bounded, and never able to select an executable or command.
- Deterministic game-to-stream matching with clear diagnostics.
- Verified placement of external player windows, with an honest "attempted" state where the OS forbids it.
- Versioned configuration and layout state that survive upgrades.
- A CI matrix that proves all three targets build, with audit and license gates active from this change.

**Non-Goals:**

- Bundling, hosting, proxying, or transcoding any stream.
- Embedding a video decoder in the client.
- Leagues other than NFL in this change.
- Accounts, sync, or usage analytics. Remote reporting of device or playback data is out of scope.
- Mobile targets.
- Executing any executable path or command string taken from the source file.

## Decisions

### 1. Workspace layout

Cargo workspace with `crates/stream-hub-core` holding all behavior, and `shells/macos`, `shells/linux`, `shells/windows` holding native window and process integration. A small `crates/stream-hub-cli` target is built first as a headless reference shell so core behavior is testable before any GUI work. `rust-toolchain.toml` pins the MSRV and `Cargo.lock` is committed in this change; `cargo audit` and `cargo deny` configurations and CI gates are added here rather than deferred. The YAML parser is `yaml_serde` (the maintained fork published by the YAML organization), imported under the `serde_yaml` name if desired for call-site compatibility.

Alternative considered: one cross-platform GUI crate with `cfg` branches. Rejected because the user chose native per-OS shells, and display placement depends on OS window APIs that differ substantially.

### 2. Schedule adapter reads nflverse CSV directly

nflfastR and nflfastpy are R and Python packages; no maintained Rust equivalent exists. The core fetches the published schedule CSV with `reqwest`, parses with `csv`, and normalizes each row into a league-neutral `Game` carrying `league`, `season`, `game_type`, `week`, `gameday`, `home_team`, `away_team`, and the stable nflverse `game_id` string. `gameday` and `gametime` are combined in `America/New_York` with `chrono-tz`; a missing or unparseable `gametime` is a typed parse error, not a panic. Date-range queries are evaluated against the dataset's Eastern/gameday date so a Sunday slate is the same set for every user, while displayed kickoffs are converted to the user's local zone.

The fetch contract is bounded: conditional GET using `ETag`/`If-Modified-Since`, a connect and total timeout, a byte cap on the response, and a typed parse error on schema drift. Fetched data is cached in the OS app data directory with the fetch timestamp. On fetch failure the last cache is served with its age. Data older than a documented maximum staleness is labeled stale and must not be presented as current live state without a user-visible warning; the adaptive change consumes the same staleness signal.

Alternative considered: shelling out to R or Python. Rejected because it adds a runtime dependency the specs forbid. Alternative considered: ESPN API. Rejected for now because the user asked for nflverse data; the provider interface keeps that door open.

### 3. YAML source schema, validation, and trust boundary

Source file has a `version`, `defaults`, and a `streams` list. Each entry has a stable id, a league id, either a stable `game_id` or `season` plus `game_type`/`week`, `gameday`, `home`, and `away`, a `url`, a `label`, and an integer `priority`. An optional `player` field is an identifier (for example `mpv`, `vlc`, `browser`) that must match a player definition in trusted configuration; it is never a path, command, or shell string. URLs must use an allowed scheme and are passed through byte-for-byte. The file is bounded by a maximum byte size, maximum entry count, and disabled YAML aliases. Parsing uses `yaml_serde`; validation is a second pass that reports file path and list index for each problem. Invalid entries are skipped with a warning while valid entries remain usable.

Alternative considered: M3U. Rejected because it carries too little schedule metadata for game matching.

### 4. Matching and precedence

A match index is built from the schedule per refresh. The canonical key is `(league, game_id)`. The fallback key is `(league, season, game_type, week, gameday, home, away)`; including `game_type` prevents collisions in weeks 18 and above where regular-season and postseason games share a week number. Results sort by descending `priority`, then original file order. The chosen candidate is exposed to the shell with its label, source id, and a match reason so the UI can explain why it won.

### 5. External player process management

`std::process::Command` launches the configured player with the URL appended, with no shell interpolation. Detection checks mpv then VLC on `PATH`; a user command template defined in trusted configuration takes precedence. Only allowlisted player identifiers from the source file may override the global choice. URLs are passed through byte-for-byte.

The core owns a registry of launched child processes. Each launched player gets a unique IPC endpoint path (Unix socket or Windows named pipe) so concurrent streams cannot collide. Stale endpoint files are removed before launch. Stopping a stream terminates the whole process tree via a process group on Unix and a Job Object on Windows (using `process-wrap`), then waits to reap the child; killing the direct child alone is not sufficient. `kill_on_parent_death` is enabled where the platform supports it. Launch and stop failures are typed errors with context.

Alternative considered: libmpv embedded rendering. Rejected because it conflicts with the chosen external-player model; can be a later change if in-window video is wanted.

### 6. Windows and displays

`winit` provides the control window and monitor enumeration. The control window is the conductor: it lists games and candidates, shows which player process belongs to which tile, and owns layout controls. Player output lives in the external player's window; the shell arranges those windows into the grid or onto a chosen display. The grid is a set of computed tile bounds applied to external windows, not embedded video, and resizing the control window recomputes and reapplies those bounds.

Placement uses the player's own native geometry flags first (for example mpv `--geometry`), which avoids needing to control another process's window. Where finer placement is needed: Win32 `SetWindowPos` on Windows, X11 move/resize on Linux, and the macOS Accessibility API (`kAXPositionAttribute`/`kAXSizeAttribute`) with an explicit permission flow on macOS. AppKit frame setting is not used because it only affects windows owned by this process. On Wayland, and on macOS when Accessibility permission is denied, the client records the intended display and asks the user to place the window. Every placement reports one of `verified` (frame read back matches the requested bounds), `attempted` (API call succeeded but could not be verified), or `manual` (user placement requested); only `verified` counts as success.

Each active stream has a layout record of stream id, mode (grid or independently positioned), and target display id, persisted in versioned state in the app data directory. On a monitor disconnect, affected records fall back to the primary display.

### 7. Versioned configuration and state

Configuration is a versioned YAML file in the OS app data directory with a `version` key, documented defaults, and a migration table. Missing keys use defaults; unknown keys are ignored with a warning; an unsupported version produces an actionable error rather than silent misbehavior. Layout records are stored in a separate versioned JSON file so they can evolve independently. Installers in a later change preserve these paths unchanged.

### 8. Verification strategy

Core unit tests use checked-in fixture CSV and YAML files, including a malformed source fixture, a stale-cache case, and a missing `gametime` row. Schedule and matching tests use a local mock HTTP server that supports conditional GET rather than live nflverse calls. Display providers are injectable so placement math and monitor enumeration can be tested without real hardware; placement tests assert both computed bounds and the reported verification state. Each shell has a placement test with fake display bounds. GitHub Actions builds and tests on `macos-latest`, `ubuntu-latest`, and `windows-latest`, with audit and license gates on every pull request.

## Risks / Trade-offs

- [nflverse CSV schema changes] → Pin a fixture in tests, keep the adapter narrow, and surface a typed parse error instead of a panic.
- [macOS Accessibility permission denied] → Use player-native geometry first, then best-effort AX, and report `manual` instead of claiming success.
- [Wayland forbids moving other windows] → Detect the compositor path, fall back to user placement, and persist the intended assignment.
- [External player window handles are not stable] → Re-acquire on failure, verify frames, and never block stream selection on window placement.
- [Source file is untrusted] → Allowlisted player IDs, URL scheme allowlist, size/entry/alias bounds, and no shell interpolation.
- [Kickoff time and DST errors] → Use `chrono-tz`, combine `gameday` and `gametime`, and include a DST boundary test.
- [Stale schedule data] → Conditional fetches, fetch age, and a maximum staleness below which data is labeled stale.
- [Community schedule data is not authoritative] → Treat it as a convenience cache and show fetch age.
- [Unmaintained dependency] → Use `yaml_serde` and enforce audit/license gates from this change.

## Migration Plan

No migration: the repository is new. First implementation ships as `v0.1.0`. Archive this change after review, promoting its delta specs into `openspec/specs/`, before applying `adaptive-stream-selection` or `installation-and-dependencies`; both follow-ups declare this dependency in their change metadata.

## Open Questions

- Whether the control window needs a visual config editor or YAML-only editing can stay for v0.1 does not affect the specs or task order, so it can be decided after the core is usable.
