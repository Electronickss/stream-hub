# Playback and windowing

## Player allowlist

The client launches external players directly; it never builds a shell command from a URL.

Allowed player IDs:

- `mpv`
- `vlc`
- `browser`

Executable resolution checks configured command names against `PATH` before launching. Custom commands are stored as a program plus argument vector. The `{url}` placeholder is replaced in-place with the exact candidate URL.

## Process handling

- Each game gets its own player process registry entry.
- Playback starts through a controlled `std::process::Command` invocation.
- Stopping one game reaps only that game's process.
- The CLI `play --once` mode waits for one fake player and then exits cleanly.

## Multi-display placement

The shell enumerates displays through `winit` before playback. Active windows are reconciled when the display topology changes. Disconnected displays fall back to the primary display or to tiled placement.

For mpv, placement args are:

- `--screen=N` for the selected screen.
- `--geometry=WxH+X+Y` for tiled placement.

The shell detects the window backend from the GUI display handle. For mpv, the shell can query the player window ID over the JSON IPC socket and call the native Win32, AppKit, or Xlib placement API. Wayland and missing IPC details are recorded as manual placement with user guidance. VLC and browser launches use the default placement of the target player or OS.

Window size is clamped to a usable range. Layout state is persisted in the OS app-data directory and restored on startup. Pop-out mode places each stream independently. External grid mode arranges the launched player windows into non-overlapping tiles; it does not embed video in the control window.

## GUI behavior

The native shell is game-first:

1. Refresh the schedule and source candidates.
2. Pick a game, or start RedZone during the Sunday window when a healthy channel feed is available.
3. The client selects and launches the best candidate automatically.
4. Choose pop-out or external grid layout and the target display.
5. The control window shows active windows, diagnostics, placement status, and human-test reporting.

End users never choose a raw stream URL.

## Dropping .app into Applications folder

Users can drop their preferred media player `.app` bundle into `/Applications/` (or any folder in the system `$PATH`) and it will be auto-detected by player name when configuring the config.yaml `player.commands.*` entries. The config ships with defaults for `vlc`, `mpv`, and `browser` commands, but any `.app` placed in a $PATH-resolvable location will appear as an option.

Configuration example:

```yaml
player:
  preferred: vlc
  commands:
    vlc:
      program: vlc
      args:
      - '{url}'
    mpv:
      program: mpv
      args:
      - --force-window=yes
      - '{url}'
    browser:
      program: open
      args:
      - '{url}'
```

## Regression coverage

- `build_command_passes_url_byte_for_byte`
- `executable_detection_uses_fake_path`
- `concurrent_players_can_be_stopped_individually`
- `placement_args_are_added_for_mpv`
- `layout_math_and_disconnect_fallback`
- `layout_state_persists_and_restores`
- `play_auto_selects_and_reaps_fake_player`
- `smoke_test_creates_os_state_without_network`
- `mpv_window_id_parses_ipc_response`
- `window_backend_kind_is_serialized`
- `window_backend_is_detected_from_display_handle`
- `native_placement_reports_backend_for_supported_platforms`
- `wayland_placement_uses_manual_status`
- `grid_bounds_and_manual_fallback_cover_all_active_streams`
- `redzone_control_requires_window_and_healthy_candidate`
