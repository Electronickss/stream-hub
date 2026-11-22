# Spec Delta

## Purpose

Makes builds reproducible and dependency problems visible from the first change so later changes inherit a locked graph, a pinned toolchain, and automated audit and license checks.

## ADDED Requirements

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
