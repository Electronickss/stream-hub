# Proposal

## Why

Watching several live games at once currently means juggling scattered websites, player windows, and manual schedule checks. This project establishes the foundation for a single cross-platform client that knows what is on, finds the configured streams for those games, and lays them out across one or many displays. NFL is the first league because the schedule data and the likely usage are best understood there; the core is structured so NBA/NHL/MLB/MLS/CFB can be added without rewriting it.

## What Changes

- Create a greenfield Rust workspace with a shared core crate and thin native shell crates for macOS, Linux, and Windows.
- Add a schedule provider abstraction with an NFL adapter that reads the nflverse schedule dataset (the same data `nflfastR`/`nflreadr` publish) as CSV, cached locally with offline fallback.
- Add a YAML source file that maps league/season/week/game identifiers to candidate stream entries with labels and precedence. The client ships no streams; all entries are user-supplied.
- Add stream selection logic that joins the current schedule to the source file and exposes playable candidates.
- Hand selected streams off to an external player (mpv, VLC, or a configured browser command) instead of embedding a video renderer.
- Discover RedZone-labelled links from enabled aggregator presets during the Sunday NFL window and expose them as a separate channel candidate without bundling any URL.
- Add a native window layout with a grid view and per-stream pop-out windows that can be assigned to any connected display.
- Add persistent configuration and window layout state with per-OS paths.

## Capabilities

### New Capabilities

- `cross-platform-shell`: The shared Rust core runs behind native shells on macOS, Linux, and Windows, with per-OS config paths and process launching.
- `sport-schedule`: Discover games for a sport and time window through a provider interface; ship an NFL provider backed by the nflverse schedule dataset with local caching and offline fallback.
- `stream-source-registry`: Load, validate, and query a user-maintained YAML file of stream candidates, match entries to schedule games, discover RedZone channel candidates during the Sunday window, and apply precedence.
- `stream-playback`: Resolve a chosen stream candidate to a playable URL and launch an external player with per-OS command handling and user overrides.
- `multi-display-windowing`: Enumerate connected displays, arrange external player windows into a grid, and pop any stream into its own window placed on a chosen display.

### Modified Capabilities

None. No existing specs.

## Impact

- New repository with a Rust workspace, CI for macOS/Linux/Windows, and OpenSpec artifacts under `openspec/`.
- New runtime dependencies: `serde`, `serde_yaml`, `reqwest`, `csv`, `chrono`, `tokio`, and windowing crates selected in design.
- External systems: nflverse schedule data over HTTPS; locally installed external media players; OS display/window APIs.
- No existing code, APIs, or users are affected.
