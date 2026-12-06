use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_stream-hub-cli"))
}

#[test]
fn version_flag_reports_crate_version() {
    let output = cli().arg("--version").output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn missing_source_shows_guidance_and_exits_cleanly() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    let output = cli()
        .args(["--schedule-file", fixture("schedule.csv").to_str().unwrap()])
        .args(["--offline", "candidates", "2024_01_KC_BAL"])
        .output()
        .unwrap();
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no source file configured"), "{stderr}");
}

#[test]
fn league_flag_filters_local_schedule() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    for (league, expected) in [("nfl", true), ("cfb", false), ("both", true)] {
        let output = cli()
            .args(["--schedule-file", fixture("schedule.csv").to_str().unwrap()])
            .args(["--league", league, "games", "--season", "2024"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "league {league} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout.contains("2024_01_KC_BAL"),
            expected,
            "league {league} stdout: {stdout}"
        );
        if league == "cfb" {
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("local schedule files contain NFL games only"),
                "{stderr}"
            );
        }
    }
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
}

fn write_league_config(root: &std::path::Path, league: &str) {
    let dir = root.join("stream-hub");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("config.yaml"),
        format!("version: 1\nschedule:\n  league_filter: {league}\n"),
    )
    .unwrap();
}

#[test]
fn config_league_filter_is_honored_without_flag() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let temp = tempfile::tempdir().unwrap();
    write_league_config(temp.path(), "cfb");
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    let output = cli()
        .args(["--schedule-file", fixture("schedule.csv").to_str().unwrap()])
        .args(["games", "--season", "2024"])
        .output()
        .unwrap();
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("2024_01_KC_BAL"), "stdout: {stdout}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("local schedule files contain NFL games only"),
        "{stderr}"
    );
}

#[test]
fn config_league_filter_accepts_uppercase_without_resetting_to_both() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let temp = tempfile::tempdir().unwrap();
    write_league_config(temp.path(), "CFB");
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    let output = cli()
        .args(["--schedule-file", fixture("schedule.csv").to_str().unwrap()])
        .args(["games", "--season", "2024"])
        .output()
        .unwrap();
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("2024_01_KC_BAL"), "stdout: {stdout}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("invalid schedule.league_filter"),
        "{stderr}"
    );
}

#[test]
fn league_flag_rejects_invalid_value() {
    let output = cli().args(["--league", "nope", "games"]).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("invalid league"), "{stderr}");
}

#[test]
fn play_auto_selects_and_reaps_fake_player() {
    if cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let player = temp.path().join("mpv");
    fs::write(&player, "#!/bin/sh\n/bin/sleep 10\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&player, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let original_path = std::env::var_os("PATH");
    let test_path = match &original_path {
        Some(path) => format!("{}:{}", temp.path().display(), path.to_string_lossy()),
        None => temp.path().display().to_string(),
    };
    unsafe {
        std::env::set_var("STREAM_HUB_DATA_DIR", temp.path());
        std::env::set_var("PATH", &test_path);
    }
    let output = cli()
        .args(["--schedule-file", fixture("schedule.csv").to_str().unwrap()])
        .args(["--source-file", fixture("source.yaml").to_str().unwrap()])
        .args(["--offline", "play", "2024_01_KC_BAL", "--once"])
        .output()
        .unwrap();
    unsafe {
        std::env::remove_var("STREAM_HUB_DATA_DIR");
        match original_path {
            Some(path) => std::env::set_var("PATH", path),
            None => std::env::remove_var("PATH"),
        }
    }
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("playing 2024_01_KC_BAL via playable-source"),
        "{stdout}"
    );
    assert!(stdout.contains("player stopped and reaped"), "{stdout}");
    assert!(
        stdout.contains("https://example.invalid/watch?game=kc-bal&quality=high"),
        "{stdout}"
    );
}

#[test]
fn report_forward_failure_remains_non_fatal() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let config_dir = temp.path().join("stream-hub");
    fs::create_dir_all(&config_dir).unwrap();
    fs::write(
        config_dir.join("config.yaml"),
        "version: 1\nfeedback:\n  endpoint: https://127.0.0.1:1\n",
    )
    .unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    let output = cli()
        .args(["report", "rz-manual", "--result", "pass"])
        .args(["--tester", "cli", "--notes", "manual check"])
        .output()
        .unwrap();
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("\"preset\":\"rz-manual\""), "{stdout}");
    assert!(stderr.contains("could not be forwarded"), "{stderr}");
    assert!(
        temp.path()
            .join("stream-hub/reports/preset-tests.json")
            .exists()
    );
}
