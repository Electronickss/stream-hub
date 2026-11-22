# Proposal

## Why

Watching several live games at once currently means juggling scattered websites, player windows, and manual schedule checks. This project establishes the foundation for a single cross-platform client that knows what is on, finds the configured streams for those games, and lays them out across one or many displays. NFL is the first league because the schedule data and the likely usage are best understood there; the core is structured so NBA/NHL/MLB/MLS/CFB can be added without rewriting it.

## What Changes

- Create a greenfield Rust workspace with a shared core crate and thin native shell crates for macOS, Linux, and Windows.
- Add a schedule provider abstraction with an NFL adapter that reads the nflverse schedule dataset (the same data `nflfastR`/`nflreadr` publish) as CSV, cached locally with offline fallback, a bounded fetch contract, and a maximum usable staleness.
- Add a YAML source file that maps a league id plus a stable game id (or season, game type, date, and team fallback) to candidate stream entries with labels and precedence. The client ships no stream URLs; all entries are user-supplied and may only reference player identifiers allowlisted in trusted configuration.
- Add stream selection logic that joins the current schedule to the source file and exposes playable candidates with a reason for each ranking.
- Hand selected streams off to an external player (mpv, VLC, or a configured browser command) with a defined process lifecycle: no shell interpolation, process-tree termination, reaping, and per-stream IPC endpoint cleanup.
- Add a native control window that arranges external player windows into a grid or places them on any connected display, with placement verification and a manual-placement fallback where the OS forbids moving other windows.
- Add a versioned configuration file and versioned layout state with per-OS paths, documented defaults, and an upgrade policy.
- Establish reproducible builds from the start: commit `Cargo.lock`, pin the MSRV, and run `cargo audit` and `cargo deny` gates in CI in this change.

## Capabilities

### New Capabilities

- `cross-platform-shell`: The shared Rust core runs behind native shells on macOS, Linux, and Windows, with per-OS config paths, versioned configuration, and process launching.
- `sport-schedule`: Discover games for a sport and time window through a provider interface; ship an NFL provider backed by the nflverse schedule dataset with local caching, offline fallback, and bounded fetches.
- `stream-source-registry`: Load, validate, and query a user-maintained YAML file of stream candidates, matching entries to schedule games by league and game identity and applying precedence.
- `stream-playback`: Resolve a chosen stream candidate to a playable URL, launch an allowlisted external player with per-OS command handling, and manage the full child-process lifecycle.
- `multi-display-windowing`: Enumerate connected displays, arrange external player windows in a grid, and place any stream window on a chosen display with verified or explicitly attempted placement.
- `build-dependency-governance`: Establish a committed lockfile, pinned minimum Rust version, and vulnerability and license gates so all later changes inherit reproducible builds.

### Modified Capabilities

None. No existing specs.

## Impact

- New repository with a Rust workspace, CI for macOS/Linux/Windows, and OpenSpec artifacts under `openspec/`.
- New runtime dependencies: `tokio`, `reqwest`, `serde`, `yaml_serde` (maintained serde-yaml fork), `csv`, `chrono`, `chrono-tz`, `dirs`, `thiserror`, and `process-wrap`. `serde_yaml` is not used because it is unmaintained.
- New governance in this change: committed `Cargo.lock`, `rust-toolchain.toml` with MSRV, and `cargo audit` / `cargo deny` CI gates.
- External systems: nflverse schedule data over HTTPS; locally installed external media players; OS display/window APIs; Accessibility permission on macOS for best-effort placement.
- No existing code, APIs, or users are affected.
