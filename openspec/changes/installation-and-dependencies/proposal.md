# Proposal

## Why

A client that needs an external player and OS display support is only as usable as its setup. Today there is no defined install path and no guarantee the required software exists on a user's machine, so a fresh install can fail at first play. This change makes installation a first-class, per-OS experience with clear dependency checks and a governed build dependency chain.

## What Changes

- Produce native installers for macOS, Linux, and Windows, each with a supported install, upgrade, and uninstall path.
- Add a first-run dependency check that detects required runtime components and reports exactly what is missing.
- Show an actionable prompt with the exact install command and run it only after explicit user consent; manual instructions always remain available.
- Verify each dependency after provisioning and re-run checks before playback.
- Commit `Cargo.lock`, pin a minimum supported Rust version, and add automated dependency updates.
- Add vulnerability, license, and duplicate-dependency checks as CI gates, plus a generated software bill of materials per release.

## Capabilities

### New Capabilities

- `native-installation`: Install, upgrade, and uninstall the client through a supported native package on each OS.
- `runtime-dependency-check`: Detect required runtime software and OS components and report their status before first use.
- `dependency-provisioning`: Guide the user through missing runtime dependencies with a concrete command, consent-gated execution, and verification.
- `build-dependency-governance`: Keep build dependencies pinned, audited, license-checked, and updated through automated pull requests.

### Modified Capabilities

None. No archived specs exist yet; this change should be applied after `nfl-streams-client`.

## Impact

- New packaging recipes per OS and a release job that produces and signs the artifacts.
- New first-run UI in every shell plus a shared detection module in the core.
- New CI configuration: Dependabot, `cargo audit`, `cargo deny`, and SBOM generation.
- No change to stream sources, schedule data, or adaptive selection behavior.
