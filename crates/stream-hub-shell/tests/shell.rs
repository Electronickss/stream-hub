use std::ptr::NonNull;
use std::sync::Mutex;

use chrono::{NaiveDate, TimeZone, Utc};
use raw_window_handle::{
    AppKitDisplayHandle, RawDisplayHandle, WaylandDisplayHandle, WindowsDisplayHandle,
    XlibDisplayHandle,
};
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
