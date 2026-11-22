# Tasks

## 1. Dependency detection core

- [ ] 1.1 Define the `DependencyStatus` type with name, purpose, install command, manual link, and detected path, and verify a round-trip serialization test passes
- [ ] 1.2 Implement injectable detection across `PATH`, OS registry or package database, and known install locations, and verify tests use fake filesystem fixtures for all three OS layouts
- [ ] 1.3 Implement the per-OS command table for mpv and required OS components, and verify a test asserts every missing component has a command and a manual link
- [ ] 1.4 Implement the manual executable path override and verify a test marks a component satisfied from a supplied path

## 2. Consent-gated provisioning

- [ ] 2.1 Implement command generation without shell interpolation and verify a test captures the exact argument vector
- [ ] 2.2 Implement an injectable command runner that records the command and simulates success and failure, and verify both paths produce the expected result
- [ ] 2.3 Implement consent as a required argument with no default approval, and verify a test shows no command runs when consent is denied
- [ ] 2.4 Implement elevated-privilege labeling before consent, and verify a test refuses to run a privileged command without explicit confirmation
- [ ] 2.5 Implement post-provision re-check and reporting, and verify an install-success test marks the component satisfied and an install-failure test keeps manual instructions visible

## 3. First-run shell flow

- [ ] 3.1 Add the dependency status panel to the Linux shell and verify it lists present and missing components using fake detection fixtures
- [ ] 3.2 Add the panel to the Windows shell and verify the same fixture produces the same status list
- [ ] 3.3 Add the panel to the macOS shell and verify the same fixture produces the same status list
- [ ] 3.4 Implement blocking behavior for critical missing components and dismissible behavior for optional ones, and verify playback is blocked only by critical items
- [ ] 3.5 Implement triggering on first start and after upgrade, and verify the panel appears once per version and not on every launch
- [ ] 3.6 Document the first-run flow in `docs/setup.md`, and verify its screenshots or text match the implemented panel labels

## 4. Native packaging

- [ ] 4.1 Add the macOS `.dmg` packaging recipe and verify a CI job produces an artifact that installs and launches on the macOS runner
- [ ] 4.2 Add the Linux `.deb` and `.rpm` recipes and verify CI produces both artifacts that install and launch on the Linux runner
- [ ] 4.3 Add the Windows `.msi` WiX recipe and verify a CI job produces an artifact that installs and launches on the Windows runner
- [ ] 4.4 Implement upgrade behavior that preserves config, source, and layout files, and verify a test installs a newer version over an older one without data loss
- [ ] 4.5 Implement uninstall behavior that removes application files and keeps user data unless explicitly opted out, and verify a test checks both outcomes
- [ ] 4.6 Implement version verification at release time, and verify a test compares the installed client version to the artifact tag

## 5. Build dependency governance

- [ ] 5.1 Commit `Cargo.lock` and verify a clean-checkout release build resolves the same versions
- [ ] 5.2 Pin the MSRV in `rust-toolchain.toml` and verify CI builds the workspace on that version
- [ ] 5.3 Add Dependabot configuration for Cargo and GitHub Actions with weekly grouped updates, and verify a test run lists both ecosystems
- [ ] 5.4 Add `cargo audit` to CI with a configured severity threshold, and verify a test with a known vulnerable fixture fails the gate
- [ ] 5.5 Add `cargo deny` with a documented license allowlist, and verify a test with a disallowed license fixture fails the gate
- [ ] 5.6 Add CycloneDX software bill of materials generation to the release workflow, and verify each OS artifact set includes one
- [ ] 5.7 Document the dependency policy and update process in `CONTRIBUTING.md`, and verify the documented commands run locally

## 6. Integration verification

- [ ] 6.1 Run an end-to-end flow with no player installed through prompt, consent, fake install, re-check, and successful playback, and verify every step is observable
- [ ] 6.2 Run `openspec validate installation-and-dependencies --strict` and verify it reports no errors
- [ ] 6.3 Re-read every spec requirement and confirm at least one passing test or observable shell behavior exists for each scenario

## Workflow follow-up

- Apply this change after `nfl-streams-client`; it can be applied before or after `adaptive-stream-selection`.
- Archive the change after review is satisfied, using the OpenSpec archive workflow.
- Verify the archived result with `openspec status`.
