# Design

## Context

Depends on `nfl-streams-client` for the shell and core structure. This change adds packaging and dependency handling around that code without changing stream behavior. See `proposal.md` for motivation and the capability specs for required behavior.

## Goals / Non-Goals

**Goals:**

- One release pipeline that produces a verifiable native artifact per OS.
- Missing runtime dependencies detected before playback, with a fix the user explicitly approves.
- Build dependencies locked, audited, license-checked, and updated in reviewable pull requests.

**Non-Goals:**

- Bundling mpv or other players inside the installer.
- Silent installation of any software.
- Changing stream sources, scheduling, or adaptive selection behavior.
- Supporting OS versions already outside their vendor's support window.

## Decisions

### 1. Packaging per OS

macOS ships a `.dmg` produced in the macOS runner. Linux ships `.deb` and `.rpm` using `cargo-deb` and `cargo-generate-rpm`. Windows ships an `.msi` built with WiX in the Windows runner. Release jobs install each artifact, launch the client, and compare the reported version to the tag.

Alternative considered: a single cross-platform installer framework. Rejected because it fights each OS's conventions for install location, uninstall, and application menus.

### 2. Dependency detection in the core

A detection module checks `PATH`, OS registry or package database, and known install locations. It returns a status per component with its purpose, the exact install command for that OS, and a manual instructions link. Detection is pure and injectable so tests can supply a fake filesystem and environment.

Alternative considered: shelling out to package managers for detection. Rejected because availability and output formats vary too much to be reliable.

### 3. Consent-gated provisioning

The core produces command text and expected verification checks; the shell renders the prompt and only executes after an explicit per-component confirmation. Commands run without shell string interpolation. Any command needing elevated privileges is labeled before consent. After execution the detector re-runs and reports the real result. Manual instructions and a manual executable path are always offered.

Alternative considered: auto-installing during the installer. Rejected because the user asked for prompting and because silent software installation is a trust problem.

### 4. First-run flow

Each shell opens a dependency status panel on first start and after upgrade. Critical missing components block playback with a clear explanation. Optional components are reported but dismissible with a remembered choice. The panel never runs a command on its own.

### 5. Build dependency governance

`Cargo.lock` is committed and used for all builds. `rust-toolchain.toml` pins the MSRV, and CI builds on it. Dependabot opens weekly grouped pull requests for Cargo and GitHub Actions. `cargo audit` gates known vulnerabilities above a configured severity, and `cargo deny` gates licenses against an allowlist with recorded justifications. The release workflow generates a CycloneDX software bill of materials per OS.

Alternative considered: manual quarterly updates. Rejected because vulnerabilities do not follow a schedule.

### 6. Verification strategy

Detection tests use fake `PATH` and filesystem fixtures per OS. Provisioning tests use an injectable command runner that records the command and simulates success or failure. Installer tests run in the matching CI runner and check install, launch, version, and uninstall. Governance checks run on every pull request.

## Risks / Trade-offs

- [macOS signing and notarization need credentials] → Unsigned artifacts for development; release notarization enabled when credentials are configured, documented either way.
- [WiX and Linux packaging add CI complexity] → Keep recipes small, test each on its native runner, and pin the packaging tools.
- [Install commands differ across OS versions] → Per-OS command table with tests and a manual path for every case.
- [Users may not want extra software] → Nothing installs without explicit consent; manual path override is always present.
- [Audit and license gates can block releases late] → Run them on every pull request, not only at release time.
- [Dependabot pull request noise] → Weekly grouped updates with CI results attached.

## Migration Plan

Applied after `nfl-streams-client`. Users who installed that change manually keep their config because paths are unchanged; the installer detects existing data and does not overwrite it. Rollback is an OS-level uninstall, which preserves user data by design.

## Open Questions

- Notarization credentials may not be available initially; this affects release polish but not the specs or task order.
