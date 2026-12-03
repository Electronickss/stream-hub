# Proposal

## Why

The initial implementation (v0.1.4) established the core client functionality for discovering games, selecting streams, and managing external players. This change is released as v0.1.6 and focuses on polishing the user experience, improving agent workflow documentation, and adding the ability for the application to generate its own default configuration file.

## What Changes

- **AGENTS.md navigation**: Create root-level AGENTS.md file and update CLAUDE.md to point to it, establishing clear agent workflow boundaries
- **Detail view exit**: Add a "Back to Games" button in the detail/inspection view so users can navigate back to the game list from game detail mode
- **Self-generating settings**: Add the ability for the application to write its own default configuration file with sensible defaults, including a "Generate Default Config" button in the Settings UI

## Capabilities

- `agent-workflow`: Clear separation between AGENTS.md (project-level) and CLAUDE.md (agent-level documentation pointing to AGENTS.md)
- `detail-view-navigation`: Users can exit game inspection mode via a back button, returning to the game list view
- `self-generating-config`: Application can write its own default configuration file with sensible defaults, accessible from the Settings UI

## Impact

- New root-level AGENTS.md file (already exists, confirmed structure)
- Modified CLAUDE.md to reference AGENTS.md
- Added navigation button in game detail UI
- Added default config generation capability with UI controls
- No existing code, APIs, or users are affected beyond the existing v0.1.4 base

## Dependencies

This change depends on `nfl-streams-client` (change one) for the core client foundation.