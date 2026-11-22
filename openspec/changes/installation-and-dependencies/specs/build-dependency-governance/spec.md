# Spec Delta

## Purpose

Extends the dependency governance established by `nfl-streams-client` with automated update proposals and a release software bill of materials, without redefining the inherited lockfile, MSRV, audit, or license gates.

## MODIFIED Requirements

### Requirement: Locked dependency graph
The repository MUST commit `Cargo.lock` and all builds MUST use it.

#### Scenario: Reproducible build
- **WHEN** a release build runs from a clean checkout
- **THEN** it resolves the exact dependency versions recorded in `Cargo.lock`

### Requirement: Pinned minimum Rust version
The repository MUST declare a minimum supported Rust version and CI MUST build against it.

#### Scenario: MSRV check
- **WHEN** CI runs on the declared minimum Rust version
- **THEN** the workspace builds successfully

### Requirement: Vulnerability gate
CI MUST fail when a dependency has a known vulnerability above the configured severity threshold.

#### Scenario: Vulnerable dependency
- **WHEN** an audit finds a dependency with a vulnerability at or above the threshold
- **THEN** the build fails and the report names the dependency and advisory

### Requirement: License gate
CI MUST fail when a dependency has a license outside the allowed set.

#### Scenario: Disallowed license
- **WHEN** a dependency declares a license not in the allowed set
- **THEN** the build fails and the report names the dependency and license

## ADDED Requirements

### Requirement: Automated update proposals
Dependency updates MUST arrive as automated pull requests rather than silent lockfile changes on release branches.

#### Scenario: New crate version
- **WHEN** a direct dependency publishes a compatible update
- **THEN** an automated pull request is opened with the change and CI results attached

#### Scenario: GitHub Actions update
- **WHEN** a GitHub Action used by the repository publishes a compatible update
- **THEN** an automated pull request is opened in the same grouped update flow

### Requirement: Release software bill of materials
Each release MUST include a software bill of materials listing shipped dependencies and their versions.

#### Scenario: Release artifact set
- **WHEN** a release is published
- **THEN** its artifacts include the native installer and a CycloneDX software bill of materials for that OS
