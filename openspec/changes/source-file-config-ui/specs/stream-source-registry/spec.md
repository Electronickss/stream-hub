# Spec Delta

## Purpose

Makes the user-configurable source file path reachable from the application so games can be matched to user-supplied streams without hand-editing config files.

## MODIFIED Requirements

### Requirement: YAML source file
The client MUST load stream sources from a YAML file at a user-configurable path, and the Settings section MUST expose that path with `Choose file`, Enter commit, and `Clear` instead of a Save button.

#### Scenario: Custom source path
- **WHEN** the user points the client at a YAML source file outside the install directory
- **THEN** the client reads that file and uses its entries for matching

#### Scenario: Choose file in the application
- **WHEN** the user selects `Choose file` and picks a YAML file
- **THEN** the client persists the path to versioned configuration and refreshes candidates from that file

#### Scenario: Enter commits a typed path
- **WHEN** the user types an absolute or `~/...` path that exists and ends in `.yaml` or `.yml` and presses Enter
- **THEN** the client persists the path and refreshes candidates

#### Scenario: Clear source path immediately
- **WHEN** the user selects `Clear`
- **THEN** the client removes the configured path, refreshes candidates, and explains that no source file is configured

#### Scenario: Reject invalid typed path
- **WHEN** the user presses Enter with a relative path, missing path, or non-YAML extension
- **THEN** the client leaves the configured path unchanged and reports the validation rule

#### Scenario: Cancel does nothing
- **WHEN** the user cancels the file chooser
- **THEN** the configured path and candidate list remain unchanged
