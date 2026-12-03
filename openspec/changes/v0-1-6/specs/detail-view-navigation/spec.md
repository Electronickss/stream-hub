# Spec Delta

## Purpose

Allows users to navigate out of game inspection/detail mode back to the game list view.

## ADDED Requirements

### Requirement: Back to Games button in detail view
The application MUST provide a "Back to Games" button in the game detail/inspection view that allows users to return to the game list.

#### Scenario: User can exit detail mode
- **GIVEN** the user is viewing game detail for a specific game
- **WHEN** the user clicks "Back to Games"
- **THEN** the selected_game_id is cleared and the view mode switches to List
- **AND** the user sees the game list view with all games displayed

#### Scenario: Detail mode persists state
- **GIVEN** the user is viewing game detail
- **WHEN** the user clicks "Back to Games" and then returns to detail mode
- **THEN** the previously inspected game remains selected and detail view is restored

### Requirement: No state loss on exit
Clicking "Back to Games" MUST NOT clear any saved configuration, layout state, or session data.

#### Scenario: Config preserved on exit
- **GIVEN** the user has configured settings (source file, lookahead, view mode)
- **WHEN** the user clicks "Back to Games" and returns later
- **THEN** all previously saved configuration remains intact