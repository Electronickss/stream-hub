# Spec Delta

## Purpose

Allows the application to generate and write its own default configuration file with sensible defaults, accessible from the Settings UI.

## ADDED Requirements

### Requirement: Default config generation
The application MUST provide a method to write a default configuration file to the OS app data directory with sensible default values.

#### Scenario: Generate default config from UI
- **GIVEN** the user is in the Settings panel
- **WHEN** the user clicks "Generate Default Config"
- **THEN** the application calls `save_default_config()` which writes a YAML config file
- **AND** the status message indicates "Default configuration written to config file"
- **AND** the config file is written to the OS app data directory

#### Scenario: Default config contains sensible values
- **GIVEN** the default config is written
- **WHEN** the config file is read
- **THEN** it must contain at minimum: `version: 1`, `lookahead_days: 7`, `max_staleness_hours: 48`, `timeout_seconds: 15`, `max_response_bytes: 16777216`, player commands for mpv, vlc, and browser

### Requirement: save_default_config method
The App struct MUST have a `save_default_config(&mut self)` method that writes default configuration.

#### Scenario: Method writes config file
- **GIVEN** the App has a valid config directory
- **WHEN** `save_default_config()` is called
- **THEN** `stream_hub_core::config::write_default_config()` is invoked
- **AND** on success, the App status is set to "Default configuration written to config file"
- **AND** `reload_config_warnings()` and `refresh_with_notice()` are called

### Requirement: Settings UI button
The Settings UI MUST include a "Generate Default Config" button that triggers config generation.

#### Scenario: Button appears in Settings
- **GIVEN** the user is viewing the Settings panel
- **WHEN** the UI renders the settings collapsing section
- **THEN** a "Generate Default Config" button appears after the "Warm now" button
- **AND** when clicked, it calls `save_default_config()` on the App