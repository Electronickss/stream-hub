# Design

## Context

Depends on `nfl-streams-client` for the shell and core structure, versioned config paths, CLI reference shell, external player process lifecycle, and foundational dependency governance. This change adds packaging and dependency handling around that code without changing stream behavior. See `proposal.md` for motivation and the capability specs for required behavior.

Review decisions applied here: the lockfile, MSRV, audit, and deny gates are inherited from change one; any supported player satisfies the critical runtime requirement while mpv is optional and only needed for local playback metrics; installer CI verifies the installed CLI with `--version`.

## Goals / Non-Goals

**Goals:**

- One release pipeline that produces a verifiable native artifact per OS.
- Missing runtime dependencies detected before playback, with a fix the user explicitly approves.
- Build dependencies remain locked, audited, license-checked, and updated in reviewable pull requests.
- Installer verification proves the installed artifact starts and reports the expected version.

**Non-Goals:**

- Bundling mpv, VLC, or any other player inside the installer.
- Silent installation of any software.
- Treating mpv as required for playback.
- Changing stream sources, scheduling, or adaptive selection behavior.
- Supporting OS versions already outside their vendor's support window.
- Re-defining dependency gates already owned by `nfl-streams-client`.

## Decisions

### 1. Packaging per OS

macOS ships a `.dmg` produced in the macOS runner. Linux ships `.deb` and `.rpm` using `cargo-deb` and `cargo-generate-rpm`. Windows ships an `.msi` built with WiX in the Windows runner. Each release job installs its artifact, launches the installed `stream-hub-cli --version`, and compares the reported version to the release tag. The native shells may also be launched for smoke checks, but the CLI version command is the authoritative verification signal because it is stable across all three OS artifacts.

Alternative considered: a single cross-platform installer framework. Rejected because it fights each OS's conventions for install location, uninstall, and application menus.

### 2. Dependency detection in the core

A detection module checks `PATH`, OS registry or package database, and known install locations. It returns a status per component with its purpose, the exact install command for that OS, and a manual instructions link. Detection is pure and injectable so tests can supply a fake filesystem and environment.

The critical runtime requirement is at least one supported external player: mpv, VLC, or a configured browser command. mpv itself is optional; when absent, the shell notes that local playback metrics are unavailable. Detection MUST NOT report "mpv missing" as a playback blocker when another supported player is available.

Alternative considered: shelling out to package managers for detection. Rejected because availability and output formats vary too much to be reliable.

### 3. Consent-gated provisioning

The core produces command text and expected verification checks; the shell renders the prompt and only executes after an explicit per-component confirmation. The prompt offers a choice of supported players where more than one installation method exists. Commands run without shell string interpolation. Any command needing elevated privileges is labeled before consent. After execution the detector re-runs and reports the real result. Manual instructions and a manual executable path are always offered.

Alternative considered: auto-installing during the installer. Rejected because the user asked for prompting and because silent software installation is a trust problem.

### 4. First-run flow

Each shell opens a dependency status panel on first start and after upgrade. A missing supported player is critical and blocks playback with a clear explanation. Optional components, including mpv when another player is available, are reported but dismissible with a remembered choice. The panel never runs a command on its own.

### 5. Build dependency governance

`nfl-streams-client` owns `Cargo.lock`, `rust-toolchain.toml`, the audit gate, and the license gate. This change verifies those gates still run and extends them: Dependabot opens weekly grouped pull requests for Cargo and GitHub Actions, and the release workflow generates a CycloneDX software bill of materials per OS. This change does not re-declare the foundational lockfile, MSRV, audit, or license requirements as new behavior.

Alternative considered: duplicating governance in this change. Rejected because change one already front-loads those controls and duplicate ownership makes enforcement ambiguous.

### 6. Verification strategy

Detection tests use fake `PATH` and filesystem fixtures per OS. Provisioning tests use an injectable command runner that records the command and simulates success or failure. Installer tests run in the matching CI runner, install the artifact, check `stream-hub-cli --version` against the tag, launch and uninstall. Governance checks run on every pull request, including the inherited gates from change one.

## Risks / Trade-offs

- [macOS signing and notarization need credentials] → Unsigned artifacts for development; release notarization enabled when credentials are configured, documented either way.
- [WiX and Linux packaging add CI complexity] → Keep recipes small, test each on its native runner, and pin the packaging tools.
- [Install commands differ across OS versions] → Per-OS command table with tests and a manual path for every case.
- [Users may not want extra software] → Nothing installs without explicit consent; manual path override is always present.
- [mpv absent] → Treat it as optional and explain the missing local playback metrics signal rather than blocking playback.
- [Audit and license gates can block releases late] → They already run on every pull request from change one; verify they remain active in this change's CI.
- [Dependabot pull request noise] → Weekly grouped updates with CI results attached.

## Migration Plan

Applied after `nfl-streams-client` is applied and archived. Users who installed that change manually keep their config because paths are unchanged; the installer detects existing data and does not overwrite it. Rollback is an OS-level uninstall, which preserves user data by design.

## Open Questions

- Notarization credentials may not be available initially; this affects release polish but not the specs or task order.
