# Design

## Context

Greenfield repository. The proposal records the product boundaries; the specs record the observable behavior. This document fixes the technical choices that shape the workspace and the implementation tasks. User decisions already made: YAML source file, external player handoff, grid plus per-display pop-out, nflverse schedule data, and one Rust core with native shells for macOS, Linux, and Windows.

## Goals / Non-Goals

**Goals:**

- One platform-agnostic Rust core consumed by three OS shells.
- Schedule data obtained without requiring R or Python on the user's machine.
- Source file treated as untrusted input: validated, bounded, and never executed.
- Deterministic game-to-stream matching with clear diagnostics.
- Multi-display layout that survives restarts and display changes.
- A CI matrix that proves all three targets build.

**Non-Goals:**

- Bundling, hosting, proxying, or transcoding any stream.
- Embedding a video decoder in the client.
- Leagues other than NFL in this change.
- Accounts, sync, telemetry, or mobile targets.

## Decisions

### 1. Workspace layout

Cargo workspace with `crates/stream-hub-core` holding all behavior, and `shells/macos`, `shells/linux`, `shells/windows` holding native window and process integration. A small `crates/stream-hub-cli` target is built first as a headless reference shell so core behavior is testable before any GUI work.

Alternative considered: one cross-platform GUI crate with `cfg` branches. Rejected because the user chose native per-OS shells, and display placement depends on OS window APIs that differ substantially.

### 2. Schedule adapter reads nflverse CSV directly

nflfastR and nflfastpy are R and Python packages; no maintained Rust equivalent exists. Their schedule data is published as CSV in the nflverse data releases and refreshes every five minutes in season. The core fetches that CSV with `reqwest`, parses with `csv`, normalizes into a league-neutral `Game`, and caches it in the OS app data directory with the fetch timestamp. On fetch failure it serves the last cache and reports its age. `chrono` plus `chrono-tz` handle Eastern-to-local conversion.

Alternative considered: shelling out to R or Python. Rejected because it adds a runtime dependency the specs forbid. Alternative considered: ESPN API. Rejected for now because the user asked for nflverse data; the provider interface keeps that door open.

### 3. YAML sources plus runtime aggregator discovery

A user-maintained YAML source file has `version`, `defaults`, and a `streams` list. Each entry has a stable id, league, either `game_id` or `season`/`week`/`home`/`away`, a `url`, a `label`, and an integer `priority`. An optional `player` field is an allowlisted identifier, never a path or command. URLs must use http(s) and are passed byte-for-byte. Parsing uses `yaml_serde`; validation reports file path and list index, skips invalid entries, and keeps valid ones usable.

Two built-in presets (`sportsurge`, `nflbite`) are enabled as runtime discovery sources. Discovery fetches each landing page, extracts bounded http(s) links, associates them with games using team/date labels, and health-checks each link with a bounded request. Discovered URLs live only in memory for the session; no URL is written to the repository, fixtures, docs, or tests. User YAML entries and discovered entries share one candidate model.

Alternative considered: M3U. Rejected because it carries too little schedule metadata for game matching. Alternative considered: persisting scraped URLs. Rejected because volatile aggregator output should not become user-maintained state.

### 4. Matching, health testing, and automatic selection

A match index is built from the schedule per refresh. Entries resolve first by stable `game_id`, then by the `season`/`week`/team pair (including game type). Candidates are health-tested for allowed scheme, successful bounded HTTP response, and stable game association. Score is priority, human-test pass, health, then freshness; ties keep discovery order. The shell starts the top-ranked healthy candidate when a game is selected, while keeping the reason available for diagnostics and manual override.

RedZone is modelled as a channel candidate instead of a game: its stable identifier is `NFL_REDZONE`, it bypasses game matching, and the shell exposes it only when the loaded schedule has Sunday regular-season games and the current Eastern time is inside the 13:00-20:00 window. Discovery recognizes RedZone labels on links from already-enabled aggregator presets; the client ships no RedZone URL and keeps any discovered URL in memory for the session. A source entry may also declare `channel: redzone` to supply a user-owned URL.

### 5. External player process management

`std::process::Command` launches the configured player with the URL appended, with no shell interpolation by default. Detection checks mpv then VLC on `PATH`; a user command template takes precedence. The core owns a registry of launched child processes, supports stopping them individually, and reports launch errors as typed errors. URLs are passed through byte-for-byte.

Alternative considered: libmpv embedded rendering. Rejected because it conflicts with the chosen external-player model; can be a later change if in-window video is wanted.

### 6. Windows and displays

`winit` provides the shell control window, monitor enumeration, and resize events. Per-shell modules place windows with OS APIs: Win32 `SetWindowPos` on Windows, AppKit frame setting on macOS, and X11 move/resize on Linux. Wayland cannot reliably move another application's window, so on Wayland the client records the intended display and asks the user to place the player window, without claiming success. Each active stream has a layout record of stream id, mode (grid or pop-out), and target display id, persisted as JSON in the app data directory. On a monitor disconnect, affected records fall back to the primary display.

The control window is the conductor: it lists games as the primary choice, starts the best healthy candidate automatically on selection, shows which player process belongs to which tile, and owns layout controls. Player output lives in the external player's window; the shell arranges those windows into the grid or onto a chosen display. This keeps the external-player constraint intact while still giving a multiview result.

### 7. Verification strategy

Core unit tests use checked-in fixture CSV and YAML files, including a malformed source fixture and a stale-cache case. Schedule and matching tests use a local mock HTTP server rather than live nflverse calls. Each shell gets a placement-math test with fake display bounds. GitHub Actions builds and tests on `macos-latest`, `ubuntu-latest`, and `windows-latest`.

## Risks / Trade-offs

- [nflverse CSV schema changes] → Pin a fixture in tests, keep the adapter narrow, and surface a typed parse error instead of a panic.
- [Wayland forbids moving other windows] → Detect the compositor path, fall back to user placement, and persist the intended assignment.
- [External player window handles are not stable] → Re-acquire on failure and never block stream selection on window placement.
- [User source URLs expire] → Show per-candidate status and let the user reorder or replace entries without code changes.
- [Kickoff time and DST errors] → Use `chrono-tz` and include a DST boundary test.
- [Community schedule data is not authoritative] → Treat it as a convenience cache, keep the offline fallback, and show fetch age.

## Migration Plan

No migration: the repository is new. First implementation ships as `v0.1.0`; the archive step for this change promotes these delta specs into `openspec/specs/`.

## Open Questions

- Whether the control window needs a visual config editor or YAML-only editing can stay for v0.1 does not affect the specs or task order, so it can be decided after the core is usable.
