# Spec Delta

## Purpose

Allows the application to generate and write its own default configuration file with sensible defaults, accessible from the Settings UI.

## ADDED Requirements

### Requirement: Default config generation
The application MUST provide a method to write a default configuration file with sensible default values. The user chooses the destination through a native Save dialog prefilled with `config.yaml` in the OS app data directory.

#### Scenario: Generate default config from UI
- **GIVEN** the user is in the Settings panel
- **WHEN** the user clicks "Generate Default Config"
- **THEN** a native Save dialog opens prefilled with `config.yaml` in the OS app data directory
- **WHEN** the user confirms a destination
- **THEN** the application calls `save_default_config()` which writes a YAML config file to the chosen path
- **AND** the status message indicates "Default configuration written to <chosen path>"
- **AND** when the chosen path is the active config path, `reload_config_warnings()` and `refresh_with_notice()` are called

#### Scenario: Cancel default config generation
- **GIVEN** the user is in the Settings panel
- **WHEN** the user clicks "Generate Default Config"
- **AND** the user cancels the Save dialog
- **THEN** no config file is written
- **AND** the status message indicates the generation was cancelled

#### Scenario: Default config contains sensible values
- **GIVEN** the default config is written
- **WHEN** the config file is read
- **THEN** it must contain at minimum: `version: 1`, `lookahead_days: 7`, `max_staleness_hours: 48`, `timeout_seconds: 15`, `max_response_bytes: 16777216`, player commands for mpv, vlc, and browser

### Requirement: save_default_config method
The App struct MUST have a `save_default_config(&mut self)` method that prompts for a destination and writes default configuration there.

#### Scenario: Method writes the chosen config file
- **GIVEN** the App has a `DefaultConfigSaver` that returns a chosen path
- **WHEN** `save_default_config()` is called
- **THEN** `stream_hub_core::config::write_default_config_to(&path)` is invoked
- **AND** on success, the App status is set to "Default configuration written to <path>"
- **AND** when the chosen path equals the active config path, `reload_config_warnings()` and `refresh_with_notice()` are called

#### Scenario: Method handles cancellation
- **GIVEN** the App has a `DefaultConfigSaver` that returns no path
- **WHEN** `save_default_config()` is called
- **THEN** no file is written
- **AND** the App status indicates the generation was cancelled

### Requirement: Settings UI button
The Settings UI MUST include a "Generate Default Config" button that triggers config generation.

#### Scenario: Button appears in Settings
- **GIVEN** the user is viewing the Settings panel
- **WHEN** the UI renders the settings collapsing section
- **THEN** a "Generate Default Config" button appears after the "Warm now" button
- **AND** when clicked, it calls `save_default_config()` on the App