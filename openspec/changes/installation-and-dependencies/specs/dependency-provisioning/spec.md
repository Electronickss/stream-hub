# Spec Delta

## Purpose

Turns a missing dependency report into a safe, concrete fix that the user controls, with verification that the fix actually worked and without making mpv a playback requirement.

## ADDED Requirements

### Requirement: Consent before install
The client MUST NOT install any software without explicit user consent for that specific action.

#### Scenario: User declines
- **WHEN** the user is shown an install command and declines
- **THEN** no install command runs, playback remains blocked when the missing component is critical, and manual instructions stay visible

### Requirement: One-command install prompt
For each missing component with a supported install method, the client MUST display the exact command it would run before running it, and MUST offer a choice when more than one supported player can satisfy the critical requirement.

#### Scenario: Prompt shows the command
- **WHEN** a supported missing component is detected
- **THEN** the prompt shows the full command, the package manager it uses, and what will be installed

#### Scenario: Choose a supported player
- **WHEN** no supported player is installed and more than one install option exists
- **THEN** the prompt lists each option with its command and manual link before the user chooses one

### Requirement: Provisioning verification
After a provisioning command completes, the client MUST re-run the dependency check and report success or failure.

#### Scenario: Install succeeds
- **WHEN** the install command exits successfully and the component becomes detectable
- **THEN** the client marks the component satisfied and allows playback if no other critical component is missing

#### Scenario: Install fails
- **WHEN** the install command exits with an error or the component is still missing
- **THEN** the client reports the failure and keeps the manual instructions available

### Requirement: No privilege escalation without warning
If a provisioning command requires elevated privileges, the client MUST say so before the user consents.

#### Scenario: Admin required
- **WHEN** the only supported install path needs administrator rights
- **THEN** the prompt states that explicitly, and no privileged command runs until the user confirms

### Requirement: Manual instructions always available
The client MUST always offer a manual path that does not execute any command.

#### Scenario: Offline user
- **WHEN** the user has no network access for package installation
- **THEN** they can still view each component name and a link to manual installation instructions
