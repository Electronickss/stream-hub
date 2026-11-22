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

Window size is clamped to a usable range. Layout state is persisted in the OS app-data directory and restored on startup. VLC and browser launches use the default placement of the target player or OS.

## GUI behavior

The native shell is game-first:

1. Refresh the schedule and source candidates.
2. Pick a game.
3. The client selects and launches the best candidate automatically.
4. The control window shows active windows, diagnostics, and human-test reporting.

End users never choose a raw stream URL.

## Regression coverage

- `build_command_passes_url_byte_for_byte`
- `executable_detection_uses_fake_path`
- `concurrent_players_can_be_stopped_individually`
- `placement_args_are_added_for_mpv`
- `layout_math_and_disconnect_fallback`
- `layout_state_persists_and_restores`
- `play_auto_selects_and_reaps_fake_player`
- `smoke_test_creates_os_state_without_network`
