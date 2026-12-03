# Spec Delta

## Purpose

Establishes clear agent workflow boundaries and documentation conventions for the stream-hub project.

## ADDED Requirements

### Requirement: CLAUDE.md points to AGENTS.md
The CLAUDE.md file at the repo root MUST point to AGENTS.md for all agent workflow documentation.

#### Scenario: CLAUDE.md references AGENTS.md
- **GIVEN** a CLAUDE.md file exists at the repo root
- **WHEN** an agent reads CLAUDE.md
- **THEN** the content must contain a reference to AGENTS.md and instruct readers to consult it for agent workflow

### Requirement: AGENTS.md project structure
The AGENTS.md file at the repo root MUST contain all required sections documenting the project.

#### Scenario: AGENTS.md has complete structure
- **GIVEN** an AGENTS.md file exists
- **WHEN** the file is read
- **THEN** it must contain sections: Project, Change order, Spec discipline, Testing policy, Invariants, Worktree workflow, and Workflow

## MODIFIED Requirements

None.