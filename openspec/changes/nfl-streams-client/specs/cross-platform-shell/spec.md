# Spec Delta

## Purpose

Keeps one Rust implementation of scheduling, source parsing, selection, and playback behavior usable from native shells on macOS, Linux, and Windows without a shared runtime dependency, with versioned configuration that survives upgrades.

## ADDED Requirements

### Requirement: Shared core library
All scheduling, source parsing, selection, and playback-command behavior MUST live in a platform-agnostic Rust library that each shell consumes.

#### Scenario: Shells share behavior
- **WHEN** the macOS, Linux, and Windows shells are built
- **THEN** each links the same core library and exposes the same source-file and schedule behavior

### Requirement: Supported platforms
The client MUST build and start on macOS, Linux, and Windows.

#### Scenario: Build matrix passes
- **WHEN** the release build is run for macOS, Linux, and Windows targets
- **THEN** all three shells compile and start without platform-specific feature flags from the user

### Requirement: Per-OS application directories
Each shell MUST store configuration, cache, and logs in the user-appropriate application data directory for its operating system.

#### Scenario: First run creates state in the OS location
- **WHEN** the client runs for the first time on any supported OS
- **THEN** it creates its configuration and cache files under that OS's application data directory and nowhere in the install directory

### Requirement: Versioned configuration
The configuration file MUST carry an explicit version, apply documented defaults for missing keys, ignore unknown keys with a warning, and reject unsupported versions with an actionable error.

#### Scenario: Older config upgrades silently
- **WHEN** a config file from an earlier version is loaded with a subset of keys
- **THEN** missing keys take their documented defaults and the file loads without errors

#### Scenario: Unsupported version
- **WHEN** a config file declares a version the client does not support
- **THEN** the client reports the file path and supported versions and does not guess at its meaning

### Requirement: No external language runtime
Core behavior MUST NOT require an R or Python installation at runtime.

#### Scenario: Run on a clean machine
- **WHEN** the client starts on a machine with no R or Python installed
- **THEN** schedule and source-file behavior works normally
