# Spec Delta

## Purpose

Gives users a supported way to install, upgrade, and remove the client on each operating system without manually placing binaries or managing files.

## ADDED Requirements

### Requirement: Native installers
The release MUST provide one native installer artifact for each supported OS: macOS, Linux, and Windows.

#### Scenario: Fresh install
- **WHEN** a user runs the installer for their OS
- **THEN** the client is installed in the OS-standard location and is launchable from the OS application menu or shell

### Requirement: Upgrade preserves user data
Installing a newer version MUST preserve configuration, source files, and saved window layouts.

#### Scenario: Upgrade
- **WHEN** a user installs a newer version over an existing one
- **THEN** their source file and layout records are unchanged and the new version starts with them

### Requirement: Clean uninstall
Uninstalling MUST remove installed application files and MUST NOT delete user configuration, source files, or layout records without asking.

#### Scenario: Uninstall
- **WHEN** a user uninstalls the client
- **THEN** application files are removed and user data remains unless the user explicitly chose to remove it

### Requirement: Installer verification
Each installer MUST be verified in CI on its target OS before release is allowed.

#### Scenario: Release gate
- **WHEN** a release artifact is produced
- **THEN** a CI job on the matching OS installs it, launches the client, and confirms the version reported matches the artifact
