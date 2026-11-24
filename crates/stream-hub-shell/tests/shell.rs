use std::fs;
use std::ptr::NonNull;
use std::sync::Mutex;

use chrono::{Duration as ChronoDuration, Local, NaiveDate, TimeZone, Utc};
use raw_window_handle::{
    AppKitDisplayHandle, RawDisplayHandle, WaylandDisplayHandle, WindowsDisplayHandle,
    XlibDisplayHandle,
};
use stream_hub_core::config;
use stream_hub_core::layout::{Display, Rect, WindowBackendKind};
use stream_hub_core::source::{
    Candidate, CandidateHealth, CandidateOrigin, ChannelKind, REDZONE_GAME_ID,
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn smoke_test_creates_os_state_without_network() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    let result = stream_hub_shell::run_with_args(&["stream-hub".into(), "--smoke-test".into()]);
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    result.unwrap();
    assert!(temp.path().join("stream-hub/config.yaml").exists());
}

#[test]
fn source_path_save_persists_config() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    config::write_default_config().unwrap();
    let (mut current, _) = config::load().unwrap();
    let source_file = temp.path().join("streams.yaml");
    fs::write(&source_file, "version: 1\nstreams: []\n").unwrap();

    let status =
        stream_hub_shell::apply_source_path_input(&mut current, source_file.to_str().unwrap())
            .unwrap();

    assert!(status.contains("Source file saved"));
    assert_eq!(current.source.path.as_deref(), Some(source_file.as_path()));
    let (reloaded, _) = config::load().unwrap();
    assert_eq!(reloaded.source.path.as_deref(), Some(source_file.as_path()));
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
}

#[cfg(unix)]
#[test]
fn failed_source_path_save_leaves_config_unchanged() {
    use std::os::unix::fs::PermissionsExt;

    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    config::write_default_config().unwrap();
    let (mut current, _) = config::load().unwrap();
    let original = current.clone();
    let config_path = temp.path().join("stream-hub/config.yaml");
    let mut readonly = fs::metadata(&config_path).unwrap().permissions();
    readonly.set_mode(0o444);
    fs::set_permissions(&config_path, readonly).unwrap();

    let result = stream_hub_shell::apply_source_path_input(&mut current, "/tmp/streams.yaml");

    let mut writable = fs::metadata(&config_path).unwrap().permissions();
    writable.set_mode(0o644);
    fs::set_permissions(&config_path, writable).unwrap();
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };

    assert!(result.is_err());
    assert_eq!(current, original);
}

#[test]
fn window_backend_is_detected_from_display_handle() {
    assert_eq!(
        stream_hub_shell::window_backend_kind_from_raw(&RawDisplayHandle::Windows(
            WindowsDisplayHandle::new()
        )),
        WindowBackendKind::Win32
    );
    assert_eq!(
        stream_hub_shell::window_backend_kind_from_raw(&RawDisplayHandle::AppKit(
            AppKitDisplayHandle::new()
        )),
        WindowBackendKind::AppKit
    );
    assert_eq!(
        stream_hub_shell::window_backend_kind_from_raw(&RawDisplayHandle::Xlib(
            XlibDisplayHandle::new(None, 0)
        )),
        WindowBackendKind::X11
    );
    assert_eq!(
        stream_hub_shell::window_backend_kind_from_raw(&RawDisplayHandle::Wayland(
            WaylandDisplayHandle::new(NonNull::dangling())
        )),
        WindowBackendKind::Wayland
    );
}

#[test]
fn appkit_frame_converts_global_rect() {
    let primary = Display {
        id: "primary".into(),
        name: "Primary".into(),
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        primary: true,
    };
    let rect = Rect {
        x: 100,
        y: 80,
        width: 800,
        height: 600,
    };
    assert_eq!(
        stream_hub_shell::appkit_frame(rect, &primary),
        Rect {
            x: 100,
            y: 400,
            width: 800,
            height: 600,
        }
    );
}

#[test]
fn redzone_control_requires_window_and_healthy_candidate() {
    let game = stream_hub_core::schedule::Game {
        league: "NFL".into(),
        season: 2024,
        game_type: "REG".into(),
        week: 1,
        gameday: NaiveDate::from_ymd_opt(2024, 9, 8).unwrap(),
        kickoff_utc: Utc.with_ymd_and_hms(2024, 9, 8, 17, 0, 0).unwrap(),
        home_team: "BAL".into(),
        away_team: "KC".into(),
        game_id: "2024_01_KC_BAL".into(),
    };
    let candidate = Candidate {
        id: "redzone-001".into(),
        game_id: REDZONE_GAME_ID.into(),
        channel: Some(ChannelKind::RedZone),
        fallback_key: None,
        url: "https://example.invalid/redzone".into(),
        label: "NFL RedZone".into(),
        source_id: "redzone-001".into(),
        order: 0,
        priority: 10,
        player: None,
        origin: CandidateOrigin::Discovered {
            preset: "sportsurge".into(),
        },
        health: CandidateHealth::Healthy,
        human_pass: false,
        discovered_at: None,
        reason: "discovered RedZone".into(),
        playable: true,
    };
    let sunday = Utc.with_ymd_and_hms(2024, 9, 8, 18, 0, 0).unwrap();
    let monday = Utc.with_ymd_and_hms(2024, 9, 9, 18, 0, 0).unwrap();
    assert!(stream_hub_shell::redzone_control_available(
        std::slice::from_ref(&game),
        std::slice::from_ref(&candidate),
        sunday
    ));
    assert!(!stream_hub_shell::redzone_control_available(
        std::slice::from_ref(&game),
        std::slice::from_ref(&candidate),
        monday
    ));
    let unhealthy = Candidate {
        health: CandidateHealth::Unhealthy,
        ..candidate
    };
    assert!(!stream_hub_shell::redzone_control_available(
        &[game],
        &[unhealthy],
        sunday
    ));
}

#[test]
fn upcoming_games_are_limited_to_seven_days() {
    let now = Utc::now();
    let local_today = now.with_timezone(&Local).date_naive();
    let make_game = |id: &str, day: NaiveDate| stream_hub_core::schedule::Game {
        league: "nfl".into(),
        season: 2026,
        game_type: "REG".into(),
        week: 11,
        gameday: day,
        kickoff_utc: Local
            .from_local_datetime(&day.and_hms_opt(12, 0, 0).unwrap())
            .single()
            .unwrap()
            .with_timezone(&Utc),
        home_team: "HOME".into(),
        away_team: "AWAY".into(),
        game_id: id.into(),
    };
    let games = vec![
        make_game("past", local_today - ChronoDuration::days(1)),
        make_game("today", local_today),
        make_game("soon", local_today + ChronoDuration::days(5)),
        make_game("later", local_today + ChronoDuration::days(8)),
    ];
    let visible = stream_hub_shell::games_for_upcoming_window(&games, now);
    let ids: Vec<String> = visible.into_iter().map(|game| game.game_id).collect();
    assert_eq!(ids, vec!["today".to_owned(), "soon".to_owned()]);
}
