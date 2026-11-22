# Spec Delta

## Purpose

Gives users a supported way to install, upgrade, and remove the client on each operating system, with installer verification anchored to the installed CLI version.

## ADDED Requirements

### Requirement: Native installers
The release MUST provide one native installer artifact for each supported OS: macOS, Linux, and Windows. Each artifact MUST install the native shell and the `stream-hub-cli` reference shell.

#### Scenario: Fresh install
- **WHEN** a user runs the installer for their OS
- **THEN** the client and CLI are installed in OS-standard locations and are launchable from the OS application menu or shell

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
Each installer MUST be verified in CI on its target OS before release is allowed. Verification MUST install the artifact, run the installed `stream-hub-cli --version`, and compare the reported version to the release tag.

#### Scenario: Release gate
- **WHEN** a release artifact is produced
- **THEN** a CI job on the matching OS installs it, runs `stream-hub-cli --version`, and confirms the reported version matches the artifact tag

#### Scenario: Version mismatch
- **WHEN** the installed CLI reports a version different from the artifact tag
- **THEN** the release gate fails before the artifact is published
