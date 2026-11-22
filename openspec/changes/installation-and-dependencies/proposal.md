# Proposal

## Why

A client that needs an external player and OS display support is only as usable as its setup. Today there is no defined install path and no guarantee a supported player exists on a user's machine, so a fresh install can fail at first play. This change makes installation a first-class, per-OS experience with clear dependency checks and a governed build dependency chain built on the foundations established by `nfl-streams-client`.

## What Changes

- Produce native installers for macOS, Linux, and Windows, each with a supported install, upgrade, and uninstall path that preserves user data.
- Add a first-run dependency check that treats at least one supported external player as critical while treating mpv as optional and required only for local playback metrics.
- Show an actionable prompt with the exact install command and run it only after explicit user consent; manual instructions always remain available.
- Verify each dependency after provisioning and re-run checks before playback.
- Extend the dependency governance established in `nfl-streams-client` with automated update pull requests and a per-release software bill of materials, and verify the inherited lockfile, MSRV, audit, and license gates still run.

## Capabilities

### New Capabilities

- `native-installation`: Install, upgrade, and uninstall the client through a supported native package on each OS.
- `runtime-dependency-check`: Detect required runtime software and OS components and report their status before first use.
- `dependency-provisioning`: Guide the user through missing runtime dependencies with a concrete command, consent-gated execution, and verification.

### Modified Capabilities

- `cross-platform-shell`: Installers and upgrades preserve the versioned configuration and application data paths established by `nfl-streams-client`, and installer verification uses the CLI shell.
- `stream-playback`: Playback launch is gated by the dependency preflight when no supported player is available, while manual player overrides remain honored.
- `build-dependency-governance`: Extend the inherited lockfile, MSRV, audit, and license gates with automated update proposals and a release software bill of materials.

## Impact

- New packaging recipes per OS and a release job that produces and signs the artifacts.
- New first-run UI in every shell plus a shared detection module in the core.
- New CI configuration: Dependabot and SBOM generation, on top of the audit and license gates already owned by `nfl-streams-client`.
- No change to stream sources, schedule data, or adaptive selection behavior.

## Dependencies

- Requires `nfl-streams-client` to be applied and archived first. It supplies the shell structure, versioned config paths, CLI reference shell, process lifecycle, and foundational dependency governance.
- May be applied before or after `adaptive-stream-selection`; it does not depend on adaptive capability types.
