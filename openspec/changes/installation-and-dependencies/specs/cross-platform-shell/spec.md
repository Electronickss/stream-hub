# Spec Delta

## Purpose

Extends the application-directory rules from `nfl-streams-client` so native installers and upgrades preserve user data at the same OS-specific paths.

## MODIFIED Requirements

### Requirement: Per-OS application directories
Each shell MUST store configuration, cache, and logs in the user-appropriate application data directory for its operating system. Native installers and upgrades MUST preserve those directories and MUST NOT relocate or overwrite user data.

#### Scenario: First run creates state in the OS location
- **WHEN** the client runs for the first time on any supported OS
- **THEN** it creates its configuration and cache files under that OS's application data directory and nowhere in the install directory

#### Scenario: Installer upgrade preserves directories
- **WHEN** a native installer upgrades an existing installation
- **THEN** the configuration, cache, and log paths remain unchanged and existing user data is still read by the new version
