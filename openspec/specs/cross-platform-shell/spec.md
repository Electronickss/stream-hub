# cross-platform-shell Specification

## Purpose

Keeps one Rust implementation of scheduling, source parsing, and playback behavior usable from native shells on macOS, Linux, and Windows without a shared runtime dependency.

## Requirements

### Requirement: Shared core library
All scheduling, source parsing, selection, and playback-command behavior MUST live in a platform-agnostic Rust library that each shell consumes.

#### Scenario: Shells share behavior
- **WHEN** the macOS, Linux, and Windows shells are built
- **THEN** each links the same core library and exposes the same source-file and schedule behavior

### Requirement: Supported platforms
The client MUST build and start on macOS arm64, macOS x64, Linux x64, and Windows x64.

#### Scenario: Build matrix passes
- **WHEN** the release build is run for macOS arm64, macOS x64, Linux x64, and Windows x64 targets
- **THEN** all four target binaries compile and the native shells start without platform-specific feature flags from the user

### Requirement: Per-OS application directories
Each shell MUST store configuration, cache, and logs in the user-appropriate application data directory for its operating system.

#### Scenario: First run creates state in the OS location
- **WHEN** the client runs for the first time on any supported OS
- **THEN** it creates its configuration and cache files under that OS's application data directory and nowhere in the install directory

#### Scenario: Human-test reports use the OS location
- **WHEN** a user records a preset human-test result
- **THEN** the report is persisted under that OS's application data directory alongside configuration and cache files

### Requirement: No external language runtime
Core behavior MUST NOT require an R or Python installation at runtime.

#### Scenario: Run on a clean machine
- **WHEN** the client starts on a machine with no R or Python installed
- **THEN** schedule and source-file behavior works normally

### Requirement: macOS release packaging
macOS release artifacts MUST be double-clickable disk images that contain a `Stream Hub.app` bundle. The app bundle MUST carry the release version in its metadata and MUST NOT require the user to open a raw Unix binary.

#### Scenario: macOS release opens as an app
- **WHEN** a user downloads and opens the macOS release artifact
- **THEN** Finder mounts a disk image containing `Stream Hub.app`, and the app bundle reports the release tag version

### Requirement: Versioned release publication
Pushing a `v*` tag MUST publish one release artifact per supported target to the GitHub Release for that version.

#### Scenario: Tagged build publishes release assets
- **WHEN** a tag matching `v*` is pushed
- **THEN** the release workflow builds all four targets, creates the GitHub Release named for that tag, and attaches a versioned `.dmg` for each macOS target plus one uniquely named raw binary for Linux x64 and Windows x64

#### Scenario: Manual run does not publish by default
- **WHEN** the release workflow is dispatched manually without opting into publication
- **THEN** it builds and uploads workflow artifacts without creating or modifying a GitHub Release
