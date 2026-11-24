# Spec Delta

## Purpose

Makes the user-configurable source file path reachable from the application so games can be matched to user-supplied streams without hand-editing config files.

## MODIFIED Requirements

### Requirement: YAML source file
The client MUST load stream sources from a YAML file at a user-configurable path.

#### Scenario: Custom source path
- **WHEN** the user points the client at a YAML source file outside the install directory
- **THEN** the client reads that file and uses its entries for matching

#### Scenario: Configure source path in the application
- **WHEN** the user enters an absolute YAML source path in the Sources panel and selects Save
- **THEN** the client persists the path to versioned configuration and refreshes candidates from that file

#### Scenario: Clear source path in the application
- **WHEN** the user clears the Sources panel path and selects Save
- **THEN** the client removes the configured path, refreshes candidates, and explains that no source file is configured

#### Scenario: Reject relative source path
- **WHEN** the user enters a relative path in the Sources panel and selects Save
- **THEN** the client leaves the configured path unchanged and reports that an absolute path or `~/...` path is required
