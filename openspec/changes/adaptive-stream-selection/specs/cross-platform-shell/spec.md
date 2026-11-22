# Spec Delta

## Purpose

Extends the versioned configuration established by `nfl-streams-client` with optional adaptive-selection keys while preserving its format and upgrade rules.

## MODIFIED Requirements

### Requirement: Versioned configuration
The configuration file MUST carry an explicit version, apply documented defaults for missing keys, ignore unknown keys with a warning, and reject unsupported versions with an actionable error. When adaptive selection is applied, the same configuration file MUST also accept optional adaptive keys for probe target, probe interval, evaluation window, switch margin, cooldown, decode capacity override, and per-game pin or auto-switch flags without changing the file version.

#### Scenario: Older config upgrades silently
- **WHEN** a config file from an earlier version is loaded with a subset of keys
- **THEN** missing keys take their documented defaults and the file loads without errors

#### Scenario: Unsupported version
- **WHEN** a config file declares a version the client does not support
- **THEN** the client reports the file path and supported versions and does not guess at its meaning

#### Scenario: Adaptive keys are optional
- **WHEN** the adaptive change is applied to a config file that contains no adaptive keys
- **THEN** documented adaptive defaults are used and automatic switching remains disabled until the user enables it
