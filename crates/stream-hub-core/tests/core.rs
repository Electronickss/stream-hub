use std::fs;
use std::path::PathBuf;

use chrono::{NaiveDate, TimeZone, Utc};
use chrono_tz::US::Pacific;
use stream_hub_core::config::{
    self, ConfigError, PlayerCommand, PlayerConfig, ScheduleConfig, SourceConfig,
};
use stream_hub_core::discovery::{self, DiscoveryHttpClient, DiscoveryHttpResponse};
use stream_hub_core::layout::{
    self, Display, LayoutMode, LayoutRecord, LayoutState, PlacementStatus, Rect, WindowBackendKind,
};
use stream_hub_core::playback::{self, LaunchRequest, PlayerManager};
use stream_hub_core::reports::{self, PresetTestReport, TestResult};
use stream_hub_core::schedule::{
    self, CacheState, NflScheduleProvider, ReqwestScheduleHttpClient, ScheduleError,
    ScheduleProvider,
};
use stream_hub_core::source::{self, CandidateHealth, STREAM_URL_SENTINEL};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn sample_games() -> Vec<schedule::Game> {
    schedule::parse_nflverse_schedule(&fs::read(fixture("schedule.csv")).unwrap()).unwrap()
}

fn http_response(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",
        body.len()
    )
}

async fn spawn_server(
    connections: usize,
    responder: impl Fn(String) -> String + Send + Sync + 'static,
) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        for _ in 0..connections {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                let read = socket.read(&mut buffer).await.unwrap();
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            let request = String::from_utf8_lossy(&request).into_owned();
            let response = responder(request);
            socket.write_all(response.as_bytes()).await.unwrap();
            let _ = socket.shutdown().await;
        }
    });
    (format!("http://{address}/schedule.csv"), handle)
}

fn schedule_settings() -> ScheduleConfig {
    ScheduleConfig {
        max_staleness_hours: 48,
        timeout_seconds: 5,
        max_response_bytes: 16 * 1024 * 1024,
    }
}

fn set_data_root(root: &std::path::Path) {
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", root) };
}

fn clear_data_root() {
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
}

#[test]
fn schedule_fixture_maps_nflverse_columns() {
    let games = sample_games();
    assert_eq!(games.len(), 4);
    let game = &games[0];
    assert_eq!(game.game_id, "2024_01_KC_BAL");
    assert_eq!(game.league, "nfl");
    assert_eq!(game.game_type, "REG");
    assert_eq!(game.week, 1);
    assert_eq!(game.home_team, "BAL");
    assert_eq!(game.away_team, "KC");
    assert_eq!(
        game.kickoff_utc,
        Utc.with_ymd_and_hms(2024, 9, 8, 20, 25, 0).unwrap()
    );
}

#[test]
fn missing_gametime_is_typed_error() {
    let bytes = fs::read(fixture("schedule-missing-time.csv")).unwrap();
    let error = schedule::parse_nflverse_schedule(&bytes).unwrap_err();
    match error {
        ScheduleError::InvalidField { field, row, .. } => {
            assert_eq!(field, "gametime");
            assert_eq!(row, 2);
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn nonexistent_dst_time_is_typed_error() {
    let bytes = fs::read(fixture("schedule-dst.csv")).unwrap();
    let error = schedule::parse_nflverse_schedule(&bytes).unwrap_err();
    assert!(matches!(error, ScheduleError::InvalidField { .. }));
}

#[test]
fn eastern_kickoff_converts_to_local_zone() {
    let games = sample_games();
    let local = games[0].kickoff_in(&Pacific);
    assert_eq!(local.format("%H:%M").to_string(), "13:25");
}

#[test]
fn sunday_window_uses_local_date_boundaries() {
    let games = sample_games();
    let snapshot = schedule::ScheduleSnapshot {
        games,
        fetched_at: Utc::now(),
        cache_state: CacheState::Fresh,
        served_from_cache: false,
    };
    let sunday = NaiveDate::from_ymd_opt(2024, 9, 8).unwrap();
    assert_eq!(snapshot.games_for_gameday(sunday).len(), 2);
    assert_eq!(
        snapshot
            .games_in_local_range(&Pacific, sunday, sunday)
            .len(),
        2
    );
}

#[tokio::test]
async fn conditional_get_uses_cache_and_reports_age() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let csv = fs::read_to_string(fixture("schedule.csv")).unwrap();
    let (url, server) = spawn_server(2, move |request| {
        if request.to_lowercase().contains("if-none-match: \"v1\"") {
            http_response("304 Not Modified", "", "")
        } else {
            http_response("200 OK", "ETag: \"v1\"\r\n", &csv)
        }
    })
    .await;
    let http = ReqwestScheduleHttpClient::new(std::time::Duration::from_secs(5)).unwrap();
    let provider = NflScheduleProvider::new(url, http, config::cache_dir(), schedule_settings());
    let first = provider.fetch_season(2024).await.unwrap();
    assert_eq!(first.games.len(), 4);
    assert!(!first.served_from_cache);
    let second = provider.fetch_season(2024).await.unwrap();
    assert!(second.served_from_cache);
    assert_eq!(second.cache_state, CacheState::Fresh);
    assert!(second.age() < std::time::Duration::from_secs(60));
    server.await.unwrap();
    clear_data_root();
}

#[tokio::test]
async fn stale_cache_is_served_when_source_fails() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let cache_path = schedule::cache_path_for_season(&config::cache_dir(), 2024);
    fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
    let old = Utc::now() - chrono::Duration::hours(72);
    let entry = serde_json::json!({
        "fetched_at": old,
        "etag": null,
        "last_modified": null,
        "games": sample_games(),
    });
    fs::write(&cache_path, serde_json::to_string(&entry).unwrap()).unwrap();
    let (url, server) =
        spawn_server(1, |_| http_response("503 Service Unavailable", "", "down")).await;
    let http = ReqwestScheduleHttpClient::new(std::time::Duration::from_secs(5)).unwrap();
    let provider = NflScheduleProvider::new(url, http, config::cache_dir(), schedule_settings());
    let snapshot = provider.fetch_season(2024).await.unwrap();
    assert_eq!(snapshot.games.len(), 4);
    assert_eq!(snapshot.cache_state, CacheState::Stale);
    assert!(snapshot.is_stale());
    server.await.unwrap();
    clear_data_root();
}

#[tokio::test]
async fn no_cache_and_no_network_is_error() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let http = ReqwestScheduleHttpClient::new(std::time::Duration::from_millis(200)).unwrap();
    let provider = NflScheduleProvider::new(
        "http://127.0.0.1:1/unreachable",
        http,
        config::cache_dir(),
        schedule_settings(),
    );
    let error = provider.fetch_season(2024).await.unwrap_err();
    assert!(matches!(
        error,
        ScheduleError::Http(_) | ScheduleError::Unavailable
    ));
    clear_data_root();
}

#[test]
fn default_schedule_url_uses_published_nflverse_release() {
    assert_eq!(
        schedule::default_schedule_url(),
        "https://github.com/nflverse/nflverse-data/releases/download/schedules/games.csv"
    );
}

#[tokio::test]
async fn fetch_season_filters_published_dataset() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let csv = "game_id,season,game_type,week,gameday,gametime,home_team,away_team\n1999_01_MIN_ATL,1999,REG,1,1999-09-12,,MIN,ATL\n2026_11_MIA_BUF,2026,REG,11,2026-11-22,13:00,BUF,MIA\n";
    let (url, server) = spawn_server(1, move |_| http_response("200 OK", "", csv)).await;
    let http = ReqwestScheduleHttpClient::new(std::time::Duration::from_secs(5)).unwrap();
    let provider = NflScheduleProvider::new(url, http, config::cache_dir(), schedule_settings());
    let snapshot = provider.fetch_season(2026).await.unwrap();
    assert_eq!(snapshot.games.len(), 1);
    assert_eq!(snapshot.games[0].season, 2026);
    assert_eq!(snapshot.games[0].game_id, "2026_11_MIA_BUF");
    server.await.unwrap();
    clear_data_root();
}

#[tokio::test]
async fn http_status_error_is_reported_without_cache() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let (url, server) = spawn_server(1, |_| http_response("404 Not Found", "", "missing")).await;
    let http = ReqwestScheduleHttpClient::new(std::time::Duration::from_secs(5)).unwrap();
    let provider = NflScheduleProvider::new(url, http, config::cache_dir(), schedule_settings());
    let error = provider.fetch_season(2026).await.unwrap_err();
    assert!(matches!(error, ScheduleError::Status { status: 404 }));
    server.await.unwrap();
    clear_data_root();
}

#[tokio::test]
async fn oversized_response_is_bounded() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let (url, server) = spawn_server(1, |_| http_response("200 OK", "", &"x".repeat(4096))).await;
    let http = ReqwestScheduleHttpClient::new(std::time::Duration::from_secs(5)).unwrap();
    let settings = ScheduleConfig {
        max_response_bytes: 128,
        ..schedule_settings()
    };
    let provider = NflScheduleProvider::new(url, http, config::cache_dir(), settings);
    let error = provider.fetch_season(2024).await.unwrap_err();
    assert!(matches!(error, ScheduleError::ResponseTooLarge { .. }));
    server.await.unwrap();
    clear_data_root();
}

#[test]
fn yaml_source_loads_with_sentinel_and_warnings() {
    let limits = SourceConfig::default();
    let load = source::load_file(&fixture("source-valid.yaml"), &limits).unwrap();
    assert_eq!(load.candidates.len(), 3);
    assert!(load.warnings.is_empty());
    assert!(load.candidates.iter().all(|candidate| !candidate.playable));
    assert!(
        load.candidates
            .iter()
            .all(|candidate| candidate.url == STREAM_URL_SENTINEL)
    );
}

#[test]
fn malformed_entries_are_skipped_with_actionable_warnings() {
    let load =
        source::load_file(&fixture("source-malformed.yaml"), &SourceConfig::default()).unwrap();
    assert_eq!(load.candidates.len(), 1);
    assert_eq!(load.candidates[0].id, "valid-entry");
    assert!(
        load.warnings
            .iter()
            .any(|warning| warning.contains("entry 0"))
    );
    assert!(
        load.warnings
            .iter()
            .any(|warning| warning.contains("entry 2"))
    );
}

#[test]
fn example_source_file_matches_schema() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/source.example.yaml");
    let load = source::load_file(&path, &SourceConfig::default()).unwrap();
    assert_eq!(load.candidates.len(), 3);
    assert!(load.warnings.is_empty());
    assert!(
        load.candidates
            .iter()
            .all(|candidate| candidate.url == STREAM_URL_SENTINEL)
    );
}

#[test]
fn yaml_aliases_are_rejected() {
    let error =
        source::load_file(&fixture("source-alias.yaml"), &SourceConfig::default()).unwrap_err();
    assert!(matches!(error, source::SourceError::AliasesDisabled { .. }));
}

#[test]
fn matching_supports_stable_id_fallback_and_collisions() {
    let games = sample_games();
    let load = source::load_file(&fixture("source-valid.yaml"), &SourceConfig::default()).unwrap();
    let mut warnings = Vec::new();
    let matched = source::match_candidates(load.candidates, &games, &mut warnings);
    assert!(warnings.is_empty());
    let by_id = matched.iter().find(|c| c.id == "via-id").unwrap();
    assert_eq!(by_id.game_id, "2024_01_KC_BAL");
    assert!(by_id.reason.contains("stable game id"));
    let by_teams = matched.iter().find(|c| c.id == "via-teams").unwrap();
    assert_eq!(by_teams.game_id, "2024_01_SF_NYG");

    let collision_games =
        schedule::parse_nflverse_schedule(&fs::read(fixture("schedule-collision.csv")).unwrap())
            .unwrap();
    let yaml = "version: 1\nstreams:\n  - id: post\n    season: 2024\n    game_type: POST\n    week: 18\n    gameday: 2024-12-29\n    home: NE\n    away: BUF\n    url: REPLACE_WITH_STREAM_URL\n";
    let collision = source::parse_str(
        yaml,
        std::path::Path::new("collision.yaml"),
        &SourceConfig::default(),
    )
    .unwrap();
    let matched = source::match_candidates(collision.candidates, &collision_games, &mut warnings);
    assert_eq!(matched[0].game_id, "2024_18_POST_COLLISION");
}

#[test]
fn precedence_is_deterministic() {
    let games = sample_games();
    let load = source::load_file(&fixture("source-valid.yaml"), &SourceConfig::default()).unwrap();
    let mut warnings = Vec::new();
    let mut matched = source::match_candidates(load.candidates, &games, &mut warnings);
    source::rank_candidates(&mut matched);
    let first = matched
        .iter()
        .find(|candidate| candidate.game_id == "2024_01_KC_BAL")
        .unwrap();
    assert_eq!(first.id, "via-id");
    assert_eq!(first.priority, 10);
    let mut tied = matched.clone();
    for candidate in &mut tied {
        candidate.priority = 7;
    }
    source::rank_candidates(&mut tied);
    assert_eq!(tied[0].id, "via-id");
}

#[derive(Default)]
struct FakeDiscoveryClient {
    responses: std::collections::HashMap<String, DiscoveryHttpResponse>,
}

impl DiscoveryHttpClient for FakeDiscoveryClient {
    async fn get(
        &self,
        url: &str,
        _max_bytes: u64,
    ) -> Result<DiscoveryHttpResponse, discovery::DiscoveryError> {
        self.responses
            .get(url)
            .cloned()
            .ok_or_else(|| discovery::DiscoveryError::Status { status: 404 })
    }
}

fn response(status: u16, body: &str) -> DiscoveryHttpResponse {
    DiscoveryHttpResponse {
        status,
        body: body.as_bytes().to_vec(),
        content_type: Some("text/html".into()),
    }
}

#[tokio::test]
async fn discovery_health_checks_and_auto_selects() {
    let games = sample_games();
    let html = fs::read_to_string(fixture("aggregator.html")).unwrap();
    let mut client = FakeDiscoveryClient::default();
    client.responses.insert(
        "https://v2.sportsurge.net/live-sports/".into(),
        response(200, &html),
    );
    client.responses.insert(
        "https://www.nflbite.is/".into(),
        response(500, "unavailable"),
    );
    for (url, status) in [
        ("https://v2.sportsurge.net/watch/kc-bal?src=sportsurge", 200),
        ("https://example.invalid/nflbite/watch?game=sf-nyg", 200),
        ("https://example.invalid/broken?game=kc-bal", 503),
    ] {
        client.responses.insert(url.into(), response(status, "ok"));
    }
    let presets = discovery::built_in_presets();
    assert_eq!(presets.len(), 2);
    let mut discovered = discovery::discover(&presets, &games, &client, 1024 * 1024).await;
    assert!(
        discovered
            .warnings
            .iter()
            .any(|warning| warning.contains("nflbite"))
    );
    assert!(
        discovered
            .candidates
            .iter()
            .all(|candidate| !candidate.url.starts_with("ftp://"))
    );
    let mut warnings = discovered.warnings.clone();
    discovery::health_check(&mut discovered.candidates, &client, 1024, &mut warnings).await;
    let healthy = discovered
        .candidates
        .iter()
        .filter(|candidate| candidate.health == CandidateHealth::Healthy)
        .count();
    assert_eq!(healthy, 2);
    let best = source::best_for_game(&discovered.candidates, "2024_01_KC_BAL").unwrap();
    assert!(best.url.contains("kc-bal"));
    assert!(best.reason.contains("health check HTTP 200"));
}

#[test]
fn human_test_report_persists_and_bias_selection() {
    let _guard = ENV_LOCK.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let report = PresetTestReport {
        id: "report-1".into(),
        preset: "sportsurge".into(),
        result: TestResult::Pass,
        tester: "nick".into(),
        notes: "human verified".into(),
        created_at: Utc::now(),
    };
    let reports = reports::record(report.clone()).unwrap();
    assert_eq!(reports.len(), 1);
    let mut candidates = vec![stream_hub_core::source::Candidate {
        id: "sportsurge-001".into(),
        game_id: "2024_01_KC_BAL".into(),
        channel: None,
        fallback_key: None,
        url: "https://example.invalid/watch".into(),
        label: "example".into(),
        source_id: "sportsurge-001".into(),
        order: 0,
        priority: 1,
        player: None,
        origin: stream_hub_core::source::CandidateOrigin::Discovered {
            preset: "sportsurge".into(),
        },
        health: CandidateHealth::Healthy,
        human_pass: false,
        discovered_at: None,
        reason: "discovered".into(),
        playable: true,
    }];
    reports::apply_to_candidates(&reports, &mut candidates);
    assert!(candidates[0].human_pass);
    let config = config::Config::default();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    assert_eq!(
        runtime
            .block_on(reports::forward(&config, &report))
            .unwrap(),
        reports::Delivery::NotConfigured
    );
    clear_data_root();
}

#[test]
fn build_command_passes_url_byte_for_byte() {
    let command = PlayerCommand::new("mpv", ["--force-window=yes", "{url}"]);
    let url = "https://example.invalid/watch?a=1&b=two%20words";
    let built = playback::build_command("mpv", &command, url, "/tmp/socket");
    let args: Vec<String> = built
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        vec![
            "--force-window=yes".to_string(),
            url.to_string(),
            "--input-ipc-server=/tmp/socket".to_string()
        ]
    );
}

#[test]
fn placement_args_are_added_for_mpv() {
    let command = PlayerCommand::new("mpv", ["{url}"]);
    let built = playback::build_command_with_placement(
        "mpv",
        &command,
        "https://example.invalid/watch",
        "/tmp/socket",
        Some(1),
        Some("1280x720+100+200"),
    );
    let args: Vec<String> = built
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        vec![
            "https://example.invalid/watch".to_string(),
            "--input-ipc-server=/tmp/socket".to_string(),
            "--screen=1".to_string(),
            "--geometry=1280x720+100+200".to_string()
        ]
    );
}

#[test]
fn executable_detection_uses_fake_path() {
    let temp = tempfile::tempdir().unwrap();
    let fake = temp.path().join("mpv");
    fs::write(&fake, "#!/bin/sh\nexit 0\n").unwrap();
    let found = playback::resolve_executable("mpv", temp.path().to_str().unwrap());
    assert_eq!(found, Some(fake));
}

#[tokio::test]
async fn concurrent_players_can_be_stopped_individually() {
    if cfg!(windows) {
        return;
    }
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let bin = temp.path().join("fake-player");
    fs::write(&bin, "#!/bin/sh\nsleep 30\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    }
    unsafe { std::env::set_var("PATH", temp.path()) };
    let mut commands = std::collections::BTreeMap::new();
    commands.insert("mpv".into(), PlayerCommand::new("fake-player", ["{url}"]));
    let config = PlayerConfig {
        preferred: Some("mpv".into()),
        commands,
    };
    let manager = PlayerManager::new(config);
    let first = manager
        .launch(LaunchRequest::new(
            "game-one",
            "https://example.invalid/watch?a=1",
        ))
        .unwrap();
    let second = manager
        .launch(LaunchRequest::new(
            "game-two",
            "https://example.invalid/watch?a=2",
        ))
        .unwrap();
    assert_eq!(manager.running().len(), 2);
    manager.stop("game-one").unwrap();
    assert_eq!(manager.running(), vec!["game-two".to_string()]);
    assert!(!std::path::Path::new(&first.endpoint).exists());
    manager.stop("game-two").unwrap();
    assert!(!std::path::Path::new(&second.endpoint).exists());
    unsafe { std::env::remove_var("PATH") };
    clear_data_root();
}

#[test]
fn preset_candidates_have_no_real_stream_urls() {
    let yaml = source::starter_source_yaml("2024_01_KC_BAL", "sportsurge");
    assert!(yaml.contains(STREAM_URL_SENTINEL));
    assert!(!source::contains_real_stream_url(&yaml));
    let html = fs::read_to_string(fixture("aggregator.html")).unwrap();
    assert!(!source::contains_real_stream_url(&html));
}

#[test]
fn layout_math_and_disconnect_fallback() {
    let primary = Display {
        id: "primary".into(),
        name: "Primary".into(),
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        primary: true,
    };
    let secondary = Display {
        id: "secondary".into(),
        name: "Secondary".into(),
        x: 1920,
        y: 0,
        width: 1280,
        height: 720,
        primary: false,
    };
    let tiles = layout::grid_bounds(primary.bounds(), 4);
    assert_eq!(tiles.len(), 4);
    assert!(tiles.iter().all(|tile| primary.contains(*tile)));
    let requested = layout::Rect {
        x: 2000,
        y: 100,
        width: 3000,
        height: 900,
    };
    let fitted = layout::fit_to_display(requested, &secondary);
    assert!(secondary.contains(fitted));
    let placement = layout::verify_placement(fitted, Some(fitted), &secondary);
    assert_eq!(placement.status, PlacementStatus::Verified);
    let state = LayoutState {
        version: layout::LAYOUT_VERSION,
        records: vec![
            LayoutRecord {
                stream_id: "one".into(),
                mode: LayoutMode::PopOut,
                display_id: "secondary".into(),
                tile: None,
                placement: None,
            },
            LayoutRecord {
                stream_id: "two".into(),
                mode: LayoutMode::Grid,
                display_id: "primary".into(),
                tile: Some(0),
                placement: None,
            },
        ],
    };
    let resolved = layout::resolve_disconnects(&state, std::slice::from_ref(&primary));
    assert_eq!(resolved.records[0].display_id, "primary");
    assert_eq!(resolved.records[1].display_id, "primary");
}

#[test]
fn window_backend_kind_is_serialized() {
    let state = LayoutState {
        version: layout::LAYOUT_VERSION,
        records: vec![LayoutRecord {
            stream_id: "one".into(),
            mode: LayoutMode::PopOut,
            display_id: "display-a".into(),
            tile: None,
            placement: Some(layout::manual_placement(
                WindowBackendKind::Wayland,
                Rect {
                    x: 0,
                    y: 0,
                    width: 640,
                    height: 360,
                },
                "place manually",
            )),
        }],
    };
    let json = serde_json::to_string(&state).unwrap();
    assert!(json.contains("\"backend\":\"Wayland\""));
    assert_eq!(serde_json::from_str::<LayoutState>(&json).unwrap(), state);
}

#[test]
fn native_placement_reports_backend_for_supported_platforms() {
    let rect = Rect {
        x: 10,
        y: 20,
        width: 640,
        height: 360,
    };
    for backend in [
        WindowBackendKind::Win32,
        WindowBackendKind::AppKit,
        WindowBackendKind::X11,
    ] {
        let placement = layout::native_placement(backend, rect, None);
        assert_eq!(placement.status, PlacementStatus::Attempted);
        assert_eq!(placement.backend, backend);
        assert_eq!(placement.requested, rect);
    }
}

#[test]
fn wayland_placement_uses_manual_status() {
    let placement = layout::manual_placement(
        WindowBackendKind::Wayland,
        Rect {
            x: 0,
            y: 0,
            width: 800,
            height: 600,
        },
        "move the player window yourself",
    );
    assert_eq!(placement.status, PlacementStatus::Manual);
    assert_eq!(placement.backend, WindowBackendKind::Wayland);
    assert!(placement.reason.unwrap().contains("player window"));
}

#[test]
fn grid_bounds_and_manual_fallback_cover_all_active_streams() {
    let display = Display {
        id: "primary".into(),
        name: "Primary".into(),
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        primary: true,
    };
    let tiles = layout::grid_bounds(display.bounds(), 4);
    assert_eq!(tiles.len(), 4);
    for (left_index, left) in tiles.iter().enumerate() {
        assert!(display.contains(*left));
        for right in tiles.iter().skip(left_index + 1) {
            assert!(
                left.x.saturating_add(left.width as i32) <= right.x
                    || right.x.saturating_add(right.width as i32) <= left.x
                    || left.y.saturating_add(left.height as i32) <= right.y
                    || right.y.saturating_add(right.height as i32) <= left.y
            );
        }
    }
    let placements: Vec<_> = tiles
        .into_iter()
        .map(|tile| {
            layout::manual_placement(
                WindowBackendKind::Wayland,
                tile,
                "place this window manually",
            )
        })
        .collect();
    assert_eq!(placements.len(), 4);
    assert!(
        placements
            .iter()
            .all(|placement| placement.status == PlacementStatus::Manual)
    );
}

#[test]
fn redzone_window_requires_sunday_afternoon() {
    let games = sample_games();
    assert!(schedule::redzone_window_active(
        &games,
        Utc.with_ymd_and_hms(2024, 9, 8, 18, 0, 0).unwrap()
    ));
    assert!(!schedule::redzone_window_active(
        &games,
        Utc.with_ymd_and_hms(2024, 9, 8, 12, 0, 0).unwrap()
    ));
    assert!(!schedule::redzone_window_active(
        &games,
        Utc.with_ymd_and_hms(2024, 9, 9, 18, 0, 0).unwrap()
    ));
    assert!(!schedule::redzone_window_active(
        &[],
        Utc.with_ymd_and_hms(2024, 9, 8, 18, 0, 0).unwrap()
    ));
}

#[tokio::test]
async fn redzone_discovery_is_window_gated() {
    let games = sample_games();
    let html = r#"<a href="https://example.invalid/redzone" title="NFL RedZone">RedZone</a>"#;
    let mut client = FakeDiscoveryClient::default();
    client.responses.insert(
        "https://v2.sportsurge.net/live-sports/".into(),
        response(200, html),
    );
    client.responses.insert(
        "https://example.invalid/redzone".into(),
        response(200, "ok"),
    );
    let presets = vec![discovery::SourcePreset::sportsurge()];
    let active = discovery::discover_at(
        &presets,
        &games,
        &client,
        1024 * 1024,
        Utc.with_ymd_and_hms(2024, 9, 8, 18, 0, 0).unwrap(),
    )
    .await;
    assert_eq!(active.candidates.len(), 1);
    assert_eq!(
        active.candidates[0].channel,
        Some(stream_hub_core::source::ChannelKind::RedZone)
    );
    assert_eq!(
        active.candidates[0].game_id,
        stream_hub_core::source::REDZONE_GAME_ID
    );
    let inactive = discovery::discover_at(
        &presets,
        &games,
        &client,
        1024 * 1024,
        Utc.with_ymd_and_hms(2024, 9, 9, 18, 0, 0).unwrap(),
    )
    .await;
    assert!(inactive.candidates.is_empty());
}

#[test]
fn redzone_candidates_survive_matching() {
    let candidate = stream_hub_core::source::Candidate {
        id: "redzone-001".into(),
        game_id: stream_hub_core::source::REDZONE_GAME_ID.into(),
        channel: Some(stream_hub_core::source::ChannelKind::RedZone),
        fallback_key: None,
        url: "https://example.invalid/redzone".into(),
        label: "NFL RedZone".into(),
        source_id: "redzone-001".into(),
        order: 0,
        priority: 10,
        player: None,
        origin: stream_hub_core::source::CandidateOrigin::Discovered {
            preset: "sportsurge".into(),
        },
        health: stream_hub_core::source::CandidateHealth::Healthy,
        human_pass: false,
        discovered_at: None,
        reason: "discovered RedZone".into(),
        playable: true,
    };
    let mut warnings = Vec::new();
    let matched = source::match_candidates(vec![candidate], &sample_games(), &mut warnings);
    assert_eq!(matched.len(), 1);
    assert!(warnings.is_empty());
    assert_eq!(matched[0].game_id, stream_hub_core::source::REDZONE_GAME_ID);
}

#[test]
fn manual_redzone_entry_is_valid() {
    let yaml = "version: 1\nstreams:\n  - id: rz-manual\n    channel: redzone\n    url: https://example.invalid/redzone\n";
    let loaded = source::parse_str(
        yaml,
        std::path::Path::new("test-source.yaml"),
        &SourceConfig::default(),
    )
    .unwrap();
    assert!(loaded.warnings.is_empty());
    assert_eq!(loaded.candidates.len(), 1);
    assert_eq!(
        loaded.candidates[0].channel,
        Some(stream_hub_core::source::ChannelKind::RedZone)
    );
    assert_eq!(
        loaded.candidates[0].game_id,
        stream_hub_core::source::REDZONE_GAME_ID
    );
}

#[test]
fn config_errors_are_actionable() {
    let _guard = ENV_LOCK.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    fs::create_dir_all(config::config_dir()).unwrap();
    fs::write(config::config_path(), "version: 99\n").unwrap();
    let error = config::load().unwrap_err();
    assert!(
        error
            .to_string()
            .contains("unsupported configuration version")
    );
    fs::write(
        config::config_path(),
        "version: 1\nfeedback:\n  endpoint: http://operator.invalid\n",
    )
    .unwrap();
    let error = config::load().unwrap_err();
    assert!(error.to_string().contains("https"));
    clear_data_root();
}

#[tokio::test]
async fn launch_error_is_typed_without_player() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let original_path = std::env::var_os("PATH");
    unsafe { std::env::set_var("PATH", temp.path()) };
    let manager = PlayerManager::new(PlayerConfig::default());
    let error = manager
        .launch(LaunchRequest::new(
            "game-one",
            "https://example.invalid/watch",
        ))
        .unwrap_err();
    unsafe {
        match original_path {
            Some(path) => std::env::set_var("PATH", path),
            None => std::env::remove_var("PATH"),
        }
    }
    assert!(error.to_string().contains("no supported player"));
}

#[test]
fn layout_state_persists_and_restores() {
    let _guard = ENV_LOCK.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let state = LayoutState {
        version: layout::LAYOUT_VERSION,
        records: vec![
            LayoutRecord {
                stream_id: "one".into(),
                mode: LayoutMode::PopOut,
                display_id: "display-a".into(),
                tile: None,
                placement: None,
            },
            LayoutRecord {
                stream_id: "two".into(),
                mode: LayoutMode::PopOut,
                display_id: "display-b".into(),
                tile: None,
                placement: None,
            },
        ],
    };
    layout::save_state(&state).unwrap();
    assert_eq!(layout::load_state().unwrap(), state);
    clear_data_root();
}

#[test]
fn source_path_from_input_accepts_absolute_and_tilde_paths() {
    let absolute = std::env::temp_dir().join("streams.yaml");
    let input = absolute.to_string_lossy();
    assert_eq!(
        config::source_path_from_input(&input).unwrap(),
        Some(absolute.clone())
    );
    if let Some(home) = dirs::home_dir() {
        assert_eq!(
            config::source_path_from_input("~/streams.yaml").unwrap(),
            Some(home.join("streams.yaml"))
        );
    }
}

#[test]
fn source_path_from_input_treats_blank_as_none() {
    assert_eq!(config::source_path_from_input("   ").unwrap(), None);
}

#[test]
fn source_path_from_input_rejects_relative_paths() {
    assert!(matches!(
        config::source_path_from_input("streams.yaml"),
        Err(ConfigError::InvalidSourcePath(_))
    ));
}
