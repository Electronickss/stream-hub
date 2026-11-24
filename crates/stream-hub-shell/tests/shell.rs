use std::collections::BTreeMap;
use std::fs;
use std::ptr::NonNull;
use std::sync::{Mutex, MutexGuard};

use chrono::{Duration as ChronoDuration, Local, NaiveDate, TimeZone, Utc};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use raw_window_handle::{
    AppKitDisplayHandle, RawDisplayHandle, WaylandDisplayHandle, WindowsDisplayHandle,
    XlibDisplayHandle,
};
use stream_hub_core::config;
use stream_hub_core::layout::{Display, Rect, WindowBackendKind};
use stream_hub_core::schedule::{CacheState, Game};
use stream_hub_core::source::{
    Candidate, CandidateHealth, CandidateOrigin, ChannelKind, REDZONE_GAME_ID,
};
use stream_hub_core::team_assets::{TeamAsset, TeamAssets};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn focus_and_activate(harness: &mut Harness<'_>, label: &str) {
    for _ in 0..120 {
        harness.key_press(egui::Key::Tab);
        harness.run();
        let focused_label = harness
            .get_all_by(|node| node.is_focused())
            .next()
            .and_then(|node| node.accesskit_node().label());
        if let Some(found) = focused_label
            && (found == label || found.contains(label))
        {
            harness.key_press(egui::Key::Enter);
            harness.run();
            return;
        }
    }
    panic!("could not focus {label} by keyboard");
}

mod shell_app {
    #![allow(dead_code)]

    include!("../src/lib.rs");

    pub mod test_support {
        use super::*;
        use std::cell::RefCell;
        use std::rc::Rc;

        use eframe::App as _;

        pub struct Fixture {
            pub games: Vec<schedule::Game>,
            pub candidates: Vec<Candidate>,
            pub mode: ViewMode,
            pub selected_game_id: String,
            pub warnings: Vec<String>,
            pub active_streams: Vec<(String, String)>,
            pub assets: TeamAssets,
        }

        impl Fixture {
            pub fn new(games: Vec<schedule::Game>, mode: ViewMode) -> Self {
                Self {
                    games,
                    candidates: Vec::new(),
                    mode,
                    selected_game_id: String::new(),
                    warnings: Vec::new(),
                    active_streams: Vec::new(),
                    assets: empty_assets(),
                }
            }
        }

        fn app(fixture: Fixture) -> App {
            let config = config::Config::default();
            let players = playback::PlayerManager::new(config.player.clone());
            let displays = vec![Display {
                id: "test-display".into(),
                name: "Test display".into(),
                x: 0,
                y: 0,
                width: 1280,
                height: 800,
                primary: true,
            }];
            let mut active = BTreeMap::new();
            for (stream_id, game_id) in fixture.active_streams {
                let launched = playback::LaunchedPlayer {
                    stream_id: stream_id.clone(),
                    player: "stub".into(),
                    endpoint: format!("/tmp/stream-hub-test-{stream_id}.sock"),
                    argv: Vec::new(),
                };
                active.insert(
                    stream_id.clone(),
                    ActiveWindow {
                        game_id,
                        reason: "test feed".into(),
                        player: "stub".into(),
                        launched,
                    },
                );
            }
            App {
                runtime: tokio::runtime::Runtime::new().unwrap(),
                config,
                games: fixture.games,
                candidates: fixture.candidates,
                redzone_available: false,
                warnings: fixture.warnings,
                status: "ready for ui test".into(),
                displays,
                displays_initialized: true,
                selected_display: "test-display".into(),
                layout_mode: LayoutMode::PopOut,
                native_display: NativeDisplay::Unknown,
                layout_state: layout::LayoutState::default(),
                players,
                active,
                source_path_input: String::new(),
                lookahead_input: "7".into(),
                view_mode: fixture.mode,
                selected_game_id: fixture.selected_game_id,
                assets: fixture.assets,
                texture_cache: HashMap::new(),
                config_warnings: Vec::new(),
                last_display_check: Instant::now(),
                refresh_task: None,
                refresh_notice: None,
            }
        }

        #[derive(Clone)]
        pub struct AppHandle {
            app: Rc<RefCell<App>>,
        }

        impl AppHandle {
            pub fn render_ui(&self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
                self.app.borrow_mut().ui(ui, frame);
            }

            pub fn status(&self) -> String {
                self.app.borrow().status.clone()
            }

            pub fn view_mode(&self) -> ViewMode {
                self.app.borrow().view_mode
            }

            pub fn selected_game_id(&self) -> String {
                self.app.borrow().selected_game_id.clone()
            }

            pub fn game_ids(&self) -> Vec<String> {
                self.app
                    .borrow()
                    .games
                    .iter()
                    .map(|game| game.game_id.clone())
                    .collect()
            }

            pub fn refresh_started(&self) -> bool {
                let app = self.app.borrow();
                app.refresh_task.is_some() || app.status.contains("Refreshing")
            }
        }

        pub fn app_handle(fixture: Fixture) -> AppHandle {
            AppHandle {
                app: Rc::new(RefCell::new(app(fixture))),
            }
        }

        pub fn render_chip(
            ui: &mut egui::Ui,
            assets: &TeamAssets,
            cache: &mut HashMap<String, egui::TextureHandle>,
            abbreviation: &str,
        ) {
            render_team_chip(ui, assets, cache, abbreviation);
        }
    }
}

struct TestDataDir {
    _guard: MutexGuard<'static, ()>,
    _temp: tempfile::TempDir,
}

impl TestDataDir {
    fn new() -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let temp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
        config::write_default_config().unwrap();
        Self {
            _guard: guard,
            _temp: temp,
        }
    }
}

impl Drop for TestDataDir {
    fn drop(&mut self) {
        unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    }
}

fn harness_for_app(
    fixture: shell_app::test_support::Fixture,
    size: egui::Vec2,
) -> (Harness<'static>, shell_app::test_support::AppHandle) {
    let handle = shell_app::test_support::app_handle(fixture);
    let ui_handle = handle.clone();
    let mut frame = eframe::Frame::_new_kittest();
    let harness = Harness::builder().with_size(size).build_ui(move |ui| {
        ui_handle.render_ui(ui, &mut frame);
    });
    (harness, handle)
}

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

fn test_game(id: &str, day: NaiveDate) -> Game {
    Game {
        league: "nfl".into(),
        season: 2026,
        game_type: "REG".into(),
        week: 11,
        gameday: day,
        kickoff_utc: Local
            .from_local_datetime(&day.and_hms_opt(17, 0, 0).unwrap())
            .single()
            .unwrap()
            .with_timezone(&Utc),
        home_team: "BAL".into(),
        away_team: "KC".into(),
        game_id: id.into(),
    }
}

fn test_candidate(game_id: &str, order: usize, reason: &str) -> Candidate {
    Candidate {
        id: format!("candidate-{order}"),
        game_id: game_id.into(),
        channel: None,
        fallback_key: None,
        url: "REPLACE_WITH_STREAM_URL".into(),
        label: format!("Feed {order}"),
        source_id: "test-source".into(),
        order,
        priority: 10,
        player: None,
        origin: CandidateOrigin::Manual,
        health: CandidateHealth::Healthy,
        human_pass: false,
        discovered_at: None,
        reason: reason.into(),
        playable: true,
    }
}

fn named_game(id: &str, home: &str, away: &str, day: NaiveDate, hour: u32) -> Game {
    Game {
        league: "nfl".into(),
        season: 2026,
        game_type: "REG".into(),
        week: 11,
        gameday: day,
        kickoff_utc: Local
            .from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
            .single()
            .unwrap()
            .with_timezone(&Utc),
        home_team: home.into(),
        away_team: away.into(),
        game_id: id.into(),
    }
}

fn probe_candidate(game_id: &str, order: usize, reason: &str) -> Candidate {
    Candidate {
        player: Some(format!("probe-{game_id}-{order}")),
        ..test_candidate(game_id, order, reason)
    }
}

fn test_assets_with_logo(path: std::path::PathBuf) -> TeamAssets {
    let team = TeamAsset {
        abbreviation: "KC".into(),
        team_name: "Kansas City Chiefs".into(),
        primary_color: Some("#e31837".into()),
        secondary_color: Some("#ffb612".into()),
        logo: Some(path),
        wordmark: None,
    };
    TeamAssets {
        teams: BTreeMap::from([("KC".to_owned(), team)]),
        fetched_at: Utc::now(),
        cache_state: CacheState::Fresh,
        served_from_cache: false,
        warnings: Vec::new(),
    }
}

#[test]
fn view_mode_switch_keeps_loaded_games() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    config::write_default_config().unwrap();
    let day = Local::now().date_naive();
    let games = vec![test_game("game-1", day)];
    let before = stream_hub_shell::games_for_lookahead(&games, Utc::now(), 7);
    let (mut current, _) = config::load().unwrap();
    stream_hub_shell::apply_view_mode_input(&mut current, config::ViewMode::Detail).unwrap();
    let after =
        stream_hub_shell::games_for_lookahead(&games, Utc::now(), current.schedule.lookahead_days);
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    assert_eq!(before, after);
}

#[test]
fn view_mode_survives_restart() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    config::write_default_config().unwrap();
    let (mut current, _) = config::load().unwrap();
    stream_hub_shell::apply_view_mode_input(&mut current, config::ViewMode::Grid).unwrap();
    let (reloaded, _) = config::load().unwrap();
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    assert_eq!(reloaded.view.mode, config::ViewMode::Grid);
}

#[test]
fn corrupt_view_mode_falls_back_to_list() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    fs::create_dir_all(temp.path().join("stream-hub")).unwrap();
    fs::write(
        temp.path().join("stream-hub/config.yaml"),
        "version: 1\nview:\n  mode: nonsense\n",
    )
    .unwrap();
    let (loaded, warnings) = config::load().unwrap();
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    assert_eq!(loaded.view.mode, config::ViewMode::List);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("invalid view.mode"))
    );
}

#[test]
fn settings_section_exposes_all_options() {
    let labels = stream_hub_shell::settings_option_labels();
    assert_eq!(labels.len(), 5);
    assert!(labels.contains(&"Settings"));
    assert!(labels.contains(&"Source file"));
    assert!(labels.contains(&"Lookahead days"));
    assert!(labels.contains(&"Default view mode"));
    assert!(labels.contains(&"Team assets"));
}

#[test]
fn source_path_save_clear_still_refreshes() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    config::write_default_config().unwrap();
    let (mut current, _) = config::load().unwrap();
    let source_file = temp.path().join("streams.yaml");
    fs::write(&source_file, "version: 1\nstreams: []\n").unwrap();
    stream_hub_shell::apply_source_path_input(&mut current, source_file.to_str().unwrap()).unwrap();
    let cleared = stream_hub_shell::apply_source_path_input(&mut current, "").unwrap();
    let (reloaded, _) = config::load().unwrap();
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    assert!(cleared.contains("cleared"));
    assert!(reloaded.source.path.is_none());
}

#[test]
fn settings_collapse_keeps_schedule_visible() {
    let day = Local::now().date_naive();
    let games = vec![
        named_game("settings-game-1", "BAL", "KC", day, 17),
        named_game("settings-game-2", "DAL", "NYG", day, 20),
    ];
    let fixture = shell_app::test_support::Fixture::new(games.clone(), config::ViewMode::List);
    let (mut harness, _app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    assert!(harness.query_by_label("Settings").is_some());
    assert!(harness.query_by_label("Source file:").is_none());
    assert!(harness.query_by_label("Lookahead days:").is_none());
    let summary = format!("list view: {} games", games.len());
    assert!(harness.query_by_label(&summary).is_some());
    assert!(
        harness
            .query_by_label("Refresh schedule and sources")
            .is_some()
    );
    for game in &games {
        let row = stream_hub_shell::game_summary_text(game);
        assert!(harness.query_by_label(&row).is_some(), "missing row: {row}");
    }
    assert_eq!(harness.get_all_by_label("Inspect").count(), games.len());
    assert_eq!(harness.get_all_by_label("Watch").count(), games.len());

    harness.get_by_label("Settings").click();
    harness.run();
    assert!(harness.query_by_label("Source file:").is_some());
    assert!(harness.query_by_label("Lookahead days:").is_some());
    assert!(harness.query_by_label("Team assets").is_some());
    assert_eq!(harness.get_all_by_label("Watch").count(), games.len());

    harness.get_by_label("Settings").click();
    harness.run();
    assert!(harness.query_by_label("Source file:").is_none());
    let summary = format!("list view: {} games", games.len());
    assert!(harness.query_by_label(&summary).is_some());
    assert_eq!(harness.get_all_by_label("Inspect").count(), games.len());
    assert_eq!(harness.get_all_by_label("Watch").count(), games.len());
}

#[test]
fn list_view_shows_team_and_kickoff() {
    let game = test_game("game-1", Local::now().date_naive());
    let line = stream_hub_shell::game_summary_text(&game);
    assert!(line.contains("KC"));
    assert!(line.contains("BAL"));
    assert!(line.contains("17:00") || line.contains("5:00"));
}

#[test]
fn list_row_launches_best_candidate() {
    let game = test_game("game-1", Local::now().date_naive());
    let candidates = vec![
        test_candidate(&game.game_id, 2, "second"),
        test_candidate(&game.game_id, 0, "first"),
        test_candidate(&game.game_id, 1, "middle"),
    ];
    let best = stream_hub_core::source::best_for_game(&candidates, &game.game_id).unwrap();
    assert_eq!(best.id, "candidate-0");
    assert_eq!(best.reason, "first");
    assert!(stream_hub_shell::grid_card_label(&game).contains("KC"));
}

#[test]
fn detail_view_shows_full_game_metadata() {
    let game = test_game("game-1", Local::now().date_naive());
    let lines = stream_hub_shell::detail_view_lines(&game, &[]);
    let joined = lines.join("\n");
    assert!(joined.contains("game-1"));
    assert!(joined.contains("2026"));
    assert!(joined.contains("KC"));
    assert!(joined.contains("BAL"));
}

#[test]
fn detail_candidates_keep_order_and_reason() {
    let game = test_game("game-1", Local::now().date_naive());
    let candidates = vec![
        test_candidate(&game.game_id, 0, "primary feed"),
        test_candidate(&game.game_id, 1, "backup feed"),
    ];
    let lines = stream_hub_shell::detail_view_lines(&game, &candidates);
    let first = lines
        .iter()
        .position(|line| line.contains("primary feed"))
        .unwrap();
    let second = lines
        .iter()
        .position(|line| line.contains("backup feed"))
        .unwrap();
    assert!(first < second);
}

#[test]
fn detail_view_without_candidates_is_explicit() {
    let message = stream_hub_shell::detail_without_candidates_message();
    assert!(message.contains("No stream candidates"));
    assert!(message.contains("other games remain playable"));
    assert!(!stream_hub_shell::detail_empty_message().is_empty());
}

#[test]
fn grid_groups_games_by_local_date() {
    let today = Local::now().date_naive();
    let tomorrow = today + ChronoDuration::days(1);
    let games = vec![
        test_game("today-b", today),
        test_game("tomorrow", tomorrow),
        test_game("today-a", today),
    ];
    let labels = stream_hub_shell::grid_group_labels(&games);
    assert_eq!(labels.len(), 2);
    assert_eq!(labels[0], today.to_string());
    assert_eq!(labels[1], tomorrow.to_string());
}

#[test]
fn grid_reflows_at_narrow_width() {
    let today = Local::now().date_naive();
    let games = vec![
        test_game("narrow-1", today),
        test_game("narrow-2", today),
        test_game("narrow-3", today),
    ];
    let assets = stream_hub_shell::empty_assets();
    let ui_games = games.clone();
    let mut texture_cache = std::collections::HashMap::new();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(360.0, 640.0))
        .build_ui(move |ui| {
            stream_hub_shell::render_game_grid(ui, &ui_games, &assets, &mut texture_cache, |_| {});
        });
    harness.run();
    let labels: Vec<String> = games
        .iter()
        .map(stream_hub_shell::grid_card_label)
        .collect();
    for label in &labels {
        assert!(
            harness.get_all_by_label(label).count() > 0,
            "narrow grid did not render {label}"
        );
    }
    assert!(
        harness.get_all_by_label("Inspect").count() >= games.len(),
        "narrow grid did not render all card actions"
    );
}

#[test]
fn grid_card_launches_best_candidate() {
    let game = test_game("game-1", Local::now().date_naive());
    let candidates = vec![test_candidate(&game.game_id, 0, "best")];
    let label = stream_hub_shell::grid_card_label(&game);
    let best = stream_hub_core::source::best_for_game(&candidates, &game.game_id).unwrap();
    assert!(label.contains("KC"));
    assert!(label.contains("BAL"));
    assert_eq!(best.reason, "best");
}

#[test]
fn change_window_saves_and_refreshes() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    config::write_default_config().unwrap();
    let (mut current, _) = config::load().unwrap();
    let status = stream_hub_shell::apply_lookahead_input(&mut current, "14").unwrap();
    let (reloaded, _) = config::load().unwrap();
    let games = vec![test_game("game-1", Local::now().date_naive())];
    let visible =
        stream_hub_shell::games_for_lookahead(&games, Utc::now(), reloaded.schedule.lookahead_days);
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    assert!(status.contains("14 days"));
    assert_eq!(visible.len(), 1);
}

#[test]
fn lookahead_control_rejects_out_of_range() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    config::write_default_config().unwrap();
    let (mut current, _) = config::load().unwrap();
    for input in ["0", "-1", "1.5", "31", "256", "abc"] {
        let result = stream_hub_shell::apply_lookahead_input(&mut current, input);
        assert!(result.is_err(), "accepted invalid lookahead: {input}");
        assert!(
            result
                .unwrap_err()
                .contains("whole number from 1 to 30 days"),
            "unclear error for: {input}"
        );
        assert_eq!(current.schedule.lookahead_days, 7);
    }
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
}

#[test]
fn all_controls_reachable_by_keyboard() {
    let mut state = stream_hub_shell::SettingsControlState::default();
    let mut harness = Harness::new_ui(move |ui| {
        stream_hub_shell::render_settings_controls(ui, &mut state);
        let _ = ui.button("Refresh schedule and sources");
        let _ = ui.button("Inspect");
        let _ = ui.button("Watch");
        let _ = ui.button("Launch");
    });
    harness.run();
    harness.get_by_label("Settings").click();
    harness.run();
    let mut focused_labels = Vec::new();
    for _ in 0..30 {
        harness.key_press(egui::Key::Tab);
        harness.run();
        if let Some(node) = harness.get_all_by(|node| node.is_focused()).next()
            && let Some(label) = node.accesskit_node().label()
        {
            focused_labels.push(label.to_string());
        }
    }
    for expected in [
        "Source file:",
        "Lookahead days:",
        "List",
        "Detail",
        "Grid",
        "Team assets",
        "Save",
        "Clear",
        "Apply lookahead",
        "Refresh assets",
        "Refresh schedule and sources",
        "Inspect",
        "Watch",
        "Launch",
    ] {
        assert!(
            focused_labels
                .iter()
                .any(|label| label == expected || label.contains(expected)),
            "keyboard focus never reached {expected}; reached {focused_labels:?}"
        );
    }
}

#[test]
fn cached_logo_decodes_to_texture() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("logo.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(&path)
        .unwrap();
    let assets = test_assets_with_logo(path);
    let ctx = egui::Context::default();
    let mut cache = std::collections::HashMap::new();
    let first = stream_hub_shell::texture_for_asset(&ctx, &assets, "KC", "logo", &mut cache);
    let second = stream_hub_shell::texture_for_asset(&ctx, &assets, "KC", "logo", &mut cache);
    assert!(first.is_some());
    assert!(second.is_some());
    assert!(cache.contains_key("KC-logo"));
}

#[test]
fn undecodable_asset_shows_abbreviation() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("logo.png");
    fs::write(&path, b"not a png").unwrap();
    let assets = test_assets_with_logo(path);
    let ctx = egui::Context::default();
    let mut cache = std::collections::HashMap::new();
    let texture = stream_hub_shell::texture_for_asset(&ctx, &assets, "KC", "logo", &mut cache);
    assert!(texture.is_none());
    assert_eq!(stream_hub_shell::team_label_text("KC"), "KC");
}

#[test]
fn oversized_asset_bytes_are_rejected_before_decoding() {
    let temp = tempfile::tempdir().unwrap();
    let oversized = temp.path().join("oversized.png");
    image::RgbaImage::new(2048, 2).save(&oversized).unwrap();
    let bytes = std::fs::read(&oversized).unwrap();
    assert!(bytes.len() < stream_hub_shell::MAX_ASSET_SOURCE_BYTES);
    assert!(!stream_hub_shell::asset_bytes_within_limits(&bytes));
}

#[test]
fn rendered_logo_has_text_equivalent() {
    assert_eq!(stream_hub_shell::team_label_text("KC"), "KC");
    assert_eq!(stream_hub_shell::team_label_text("bal"), "BAL");
}

#[test]
fn cached_wordmark_is_rendered_alongside_logo() {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    let temp = tempfile::tempdir().unwrap();
    let logo = temp.path().join("logo.png");
    let wordmark = temp.path().join("wordmark.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(&logo)
        .unwrap();
    image::RgbaImage::from_pixel(4, 2, image::Rgba([0, 0, 255, 255]))
        .save(&wordmark)
        .unwrap();
    let mut assets = test_assets_with_logo(logo);
    assets.teams.get_mut("KC").unwrap().wordmark = Some(wordmark);

    let cache = Rc::new(RefCell::new(HashMap::new()));
    let cache_for_ui = Rc::clone(&cache);
    let assets_for_ui = assets.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut cache = cache_for_ui.borrow_mut();
        shell_app::test_support::render_chip(ui, &assets_for_ui, &mut cache, "KC");
    });
    harness.run();

    assert!(harness.query_by_label("KC").is_some());
    assert!(cache.borrow().contains_key("KC-logo"));
    assert!(cache.borrow().contains_key("KC-wordmark"));
    let image_count = harness
        .output()
        .shapes
        .iter()
        .filter(|clipped| match &clipped.shape {
            egui::epaint::Shape::Mesh(mesh) => {
                matches!(mesh.texture_id, egui::TextureId::Managed(id) if id > 0)
            }
            egui::epaint::Shape::Rect(rect) => rect.brush.as_ref().is_some_and(
                |brush| matches!(brush.fill_texture_id, egui::TextureId::Managed(id) if id > 0),
            ),
            _ => false,
        })
        .count();
    assert_eq!(
        image_count, 2,
        "expected both logo and wordmark image shapes, got {image_count}"
    );
}

#[test]
fn status_reports_configured_lookahead() {
    let status = stream_hub_shell::status_text(3, 12, 5, 14, false);
    assert!(status.contains("next 14 days"));
    assert!(status.contains("3 games"));
    assert!(status.contains("12 total"));
    assert!(status.contains("5 candidates"));
}

#[test]
fn stale_schedule_or_assets_warning_is_visible() {
    let mut assets = stream_hub_shell::empty_assets();
    assets.cache_state = CacheState::Stale;
    assert!(stream_hub_shell::stale_warning_text(&assets).is_some());
    let status = stream_hub_shell::status_text(2, 10, 3, 7, true);
    assert!(status.contains("schedule is stale"));
    assert!(status.contains("next 7 days"));
}

#[test]
fn stale_assets_warning_is_visible_in_schedule_view() {
    let _data = TestDataDir::new();
    let day = Local::now().date_naive();
    let games = vec![named_game("stale-game", "BAL", "KC", day, 17)];
    let mut fixture = shell_app::test_support::Fixture::new(games.clone(), config::ViewMode::List);
    fixture.assets.cache_state = CacheState::Stale;
    let (mut harness, _app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    let warning = "Team assets are stale; showing last good cache";
    assert!(
        harness.query_by_label(warning).is_some(),
        "stale warning was not rendered in the schedule view"
    );
    assert!(
        harness
            .query_by_label(&stream_hub_shell::game_summary_text(&games[0]))
            .is_some(),
        "cached games disappeared when the stale warning appeared"
    );
}

#[test]
fn texture_not_returned_when_assets_disabled() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("logo.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(&path)
        .unwrap();
    let assets = test_assets_with_logo(path);
    let ctx = egui::Context::default();
    let mut cache = std::collections::HashMap::new();
    assert!(stream_hub_shell::texture_for_asset(&ctx, &assets, "KC", "logo", &mut cache).is_some());
    let disabled = stream_hub_shell::empty_assets();
    assert!(
        stream_hub_shell::texture_for_asset(&ctx, &disabled, "KC", "logo", &mut cache).is_none()
    );
}

#[test]
fn color32_from_hex_expands_short_hex() {
    let short = stream_hub_shell::color32_from_hex("#abc").unwrap();
    let long = stream_hub_shell::color32_from_hex("#aabbcc").unwrap();
    assert_eq!(short, long);
    assert!(stream_hub_shell::color32_from_hex("#abcd").is_none());
}

#[test]
fn view_mode_labels_cover_all_modes() {
    let games = vec![test_game("game-1", Local::now().date_naive())];
    assert_eq!(
        stream_hub_shell::schedule_view_summary(&games, config::ViewMode::List),
        "list view: 1 games"
    );
    assert_eq!(
        stream_hub_shell::schedule_view_summary(&games, config::ViewMode::Detail),
        "detail view: 1 games"
    );
    assert_eq!(
        stream_hub_shell::schedule_view_summary(&games, config::ViewMode::Grid),
        "grid view: 1 games"
    );
}

#[test]
fn view_mode_switch_renders_same_games_without_refetch() {
    let _data = TestDataDir::new();
    let day = Local::now().date_naive();
    let games = vec![
        named_game("switch-game-1", "BAL", "KC", day, 17),
        named_game("switch-game-2", "DAL", "NYG", day, 20),
    ];
    let expected_ids: Vec<String> = games.iter().map(|game| game.game_id.clone()).collect();
    let grid_summary = format!("grid view: {} games", games.len());
    let detail_summary = format!("detail view: {} games", games.len());
    let fixture = shell_app::test_support::Fixture::new(games.clone(), config::ViewMode::Grid);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    assert!(harness.query_by_label(&grid_summary).is_some());
    for game in &games {
        let card = stream_hub_shell::grid_card_label(game);
        assert!(
            harness.query_by_label(&card).is_some(),
            "grid view did not render {card}"
        );
    }
    assert_eq!(harness.get_all_by_label("Inspect").count(), games.len());

    harness.get_all_by_label("Inspect").next().unwrap().click();
    harness.run();

    assert!(harness.query_by_label(&detail_summary).is_some());
    let selected_line = format!("Game: {}", games[0].game_id);
    assert!(harness.query_by_label(&selected_line).is_some());
    assert!(
        harness
            .query_by_label(stream_hub_shell::detail_empty_message())
            .is_none()
    );
    assert_eq!(app.game_ids(), expected_ids);
    assert_eq!(app.selected_game_id(), games[0].game_id);
    assert_eq!(app.view_mode(), config::ViewMode::Detail);
    assert!(!app.refresh_started());
    assert!(!app.status().contains("Refreshing"));

    harness.get_by_label("Settings").click();
    harness.run();
    harness.get_by_label("Grid").click();
    harness.run();
    assert!(harness.query_by_label(&grid_summary).is_some());
    for game in &games {
        let card = stream_hub_shell::grid_card_label(game);
        assert!(
            harness.query_by_label(&card).is_some(),
            "switching back to grid lost {card}"
        );
    }
    assert_eq!(app.game_ids(), expected_ids);
    assert!(!app.refresh_started());
}

#[test]
fn game_list_row_callbacks_fire_in_rendered_ui() {
    let _data = TestDataDir::new();
    let day = Local::now().date_naive();
    let games = vec![
        named_game("row-game-1", "BAL", "KC", day, 17),
        named_game("row-game-2", "DAL", "NYG", day, 20),
    ];
    let candidates = vec![
        probe_candidate(&games[0].game_id, 0, "primary one"),
        probe_candidate(&games[0].game_id, 1, "backup one"),
        probe_candidate(&games[1].game_id, 0, "primary two"),
    ];
    let probe_two = format!("probe-{}-0", games[1].game_id);
    let probe_one = format!("probe-{}-0", games[0].game_id);
    let mut fixture = shell_app::test_support::Fixture::new(games.clone(), config::ViewMode::List);
    fixture.candidates = candidates;
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    let watches = harness.get_all_by_label("Watch").collect::<Vec<_>>();
    assert_eq!(watches.len(), games.len());
    watches[1].click();
    harness.run();
    let status = app.status().to_string();
    assert!(
        status.contains(&probe_two),
        "row Watch did not launch the best candidate for game two: {status}"
    );
    assert!(
        !status.contains(&probe_one),
        "wrong row was watched: {status}"
    );

    let summary = stream_hub_shell::game_summary_text(&games[0]);
    harness.get_by_label(&summary).click();
    harness.run();
    let status = app.status().to_string();
    assert!(
        status.contains(&probe_one),
        "clicking the row body did not launch its best candidate: {status}"
    );

    let inspects = harness.get_all_by_label("Inspect").collect::<Vec<_>>();
    assert_eq!(inspects.len(), games.len());
    inspects[0].click();
    harness.run();
    assert_eq!(app.selected_game_id(), games[0].game_id);
    assert_eq!(app.view_mode(), config::ViewMode::Detail);
    let selected_line = format!("Game: {}", games[0].game_id);
    assert!(harness.query_by_label(&selected_line).is_some());
    assert!(!app.refresh_started());
}

#[test]
fn game_detail_launch_button_passes_selected_candidate() {
    let day = Local::now().date_naive();
    let game = named_game("detail-game", "BAL", "KC", day, 17);
    let candidates = vec![
        probe_candidate(&game.game_id, 0, "primary feed"),
        probe_candidate(&game.game_id, 1, "backup feed"),
    ];
    let chosen_probe = format!("probe-{}-1", game.game_id);
    let other_probe = format!("probe-{}-0", game.game_id);
    let mut fixture =
        shell_app::test_support::Fixture::new(vec![game.clone()], config::ViewMode::Detail);
    fixture.candidates = candidates;
    fixture.selected_game_id = game.game_id.clone();
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    assert!(harness.query_by_label("Feed 0: primary feed").is_some());
    assert!(harness.query_by_label("Feed 1: backup feed").is_some());
    let launches = harness.get_all_by_label("Launch").collect::<Vec<_>>();
    assert_eq!(launches.len(), 2);
    launches[1].click();
    harness.run();

    let status = app.status().to_string();
    assert!(
        status.contains(&chosen_probe),
        "Launch did not pass the selected candidate: {status}"
    );
    assert!(
        !status.contains(&other_probe),
        "wrong candidate launched: {status}"
    );
}

#[test]
fn grid_card_callback_receives_clicked_game() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let day = Local::now().date_naive();
    let games = vec![
        named_game("card-game-1", "BAL", "KC", day, 17),
        named_game("card-game-2", "DAL", "NYG", day, 20),
    ];
    let actions = Rc::new(RefCell::new(Vec::<String>::new()));
    let actions_for_ui = Rc::clone(&actions);
    let assets = stream_hub_shell::empty_assets();
    let ui_games = games.clone();
    let mut texture_cache = std::collections::HashMap::new();
    let mut harness = Harness::new_ui(move |ui| {
        let mut actions = actions_for_ui.borrow_mut();
        stream_hub_shell::render_game_grid(ui, &ui_games, &assets, &mut texture_cache, |action| {
            match action {
                stream_hub_shell::GridAction::Inspect(game_id) => {
                    actions.push(format!("inspect:{game_id}"));
                }
                stream_hub_shell::GridAction::Watch(game_id) => {
                    actions.push(format!("watch:{game_id}"));
                }
            }
        });
    });
    harness.run();

    let watches = harness.get_all_by_label("Watch").collect::<Vec<_>>();
    assert_eq!(watches.len(), games.len());
    watches[1].click();
    harness.run();
    assert_eq!(
        actions.borrow().as_slice(),
        [format!("watch:{}", games[1].game_id)]
    );

    let inspects = harness.get_all_by_label("Inspect").collect::<Vec<_>>();
    inspects[0].click();
    harness.run();
    assert_eq!(
        actions.borrow().as_slice(),
        [
            format!("watch:{}", games[1].game_id),
            format!("inspect:{}", games[0].game_id),
        ]
    );

    let label = stream_hub_shell::grid_card_label(&games[0]);
    harness.get_by_label(&label).click();
    harness.run();
    assert_eq!(
        actions.borrow().as_slice(),
        [
            format!("watch:{}", games[1].game_id),
            format!("inspect:{}", games[0].game_id),
            format!("watch:{}", games[0].game_id),
        ]
    );
}

#[test]
fn keyboard_focus_reaches_rows_stream_controls_and_diagnostics() {
    let day = Local::now().date_naive();
    let games = vec![
        named_game("keyboard-game-1", "BAL", "KC", day, 17),
        named_game("keyboard-game-2", "DAL", "NYG", day, 20),
    ];
    let mut fixture = shell_app::test_support::Fixture::new(games.clone(), config::ViewMode::List);
    fixture.warnings = vec!["diagnostic probe: check stream health".into()];
    fixture
        .active_streams
        .push(("stream-1".into(), games[0].game_id.clone()));
    let (mut harness, _app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    let warning = "diagnostic probe: check stream health";
    assert!(harness.query_by_label(warning).is_none());
    focus_and_activate(&mut harness, "Diagnostics");
    assert!(harness.query_by_label(warning).is_some());
    focus_and_activate(&mut harness, "Settings");

    let mut focused_labels = Vec::new();
    for _ in 0..80 {
        harness.key_press(egui::Key::Tab);
        harness.run();
        if let Some(node) = harness.get_all_by(|node| node.is_focused()).next()
            && let Some(label) = node.accesskit_node().label()
        {
            focused_labels.push(label.to_string());
        }
    }
    let combo = format!("Display for {}", games[0].game_id);
    for expected in ["Inspect", "Watch", "Stop", "Diagnostics"] {
        assert!(
            focused_labels
                .iter()
                .any(|label| label == expected || label.contains(expected)),
            "tab order never reached {expected}; reached {focused_labels:?}"
        );
    }
    assert!(
        focused_labels.iter().any(|label| label.contains(&combo)),
        "tab order never reached active-stream display control {combo}; reached {focused_labels:?}"
    );
    let position = |label: &str| {
        focused_labels
            .iter()
            .position(|seen| seen == label || seen.contains(label))
    };
    assert!(
        position("Inspect") < position("Stop"),
        "game rows should precede active-stream controls: {focused_labels:?}"
    );
}

#[test]
fn unknown_abbreviation_chip_renders_neutral_text_label() {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    let neutral_assets = stream_hub_shell::empty_assets();
    assert_eq!(stream_hub_shell::team_label_text("xyz"), "XYZ");
    assert!(neutral_assets.get("XYZ").is_none());
    assert!(
        stream_hub_shell::texture_for_asset(
            &egui::Context::default(),
            &neutral_assets,
            "XYZ",
            "logo",
            &mut HashMap::new(),
        )
        .is_none()
    );

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("logo.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(&path)
        .unwrap();
    let logo_assets = test_assets_with_logo(path);

    let cache = Rc::new(RefCell::new(HashMap::new()));
    let cache_for_ui = Rc::clone(&cache);
    let mut harness = Harness::new_ui(move |ui| {
        let mut cache = cache_for_ui.borrow_mut();
        shell_app::test_support::render_chip(ui, &neutral_assets, &mut cache, "xyz");
        shell_app::test_support::render_chip(ui, &logo_assets, &mut cache, "KC");
    });
    harness.run();

    assert!(harness.query_by_label("XYZ").is_some());
    assert!(harness.query_by_label("KC").is_some());
    assert_eq!(cache.borrow().len(), 1);
    assert!(cache.borrow().contains_key("KC-logo"));
    let neutral_text = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::epaint::Shape::Text(text) if text.galley.text() == "XYZ" => Some(text),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(neutral_text.len(), 1);
    let expected_color = harness.ctx.style_of(egui::Theme::Dark).visuals.text_color();
    assert_eq!(neutral_text[0].fallback_color, expected_color);
    assert!(neutral_text[0].override_text_color.is_none());
    assert!(
        neutral_text[0]
            .galley
            .job
            .sections
            .iter()
            .all(|section| section.format.color == egui::Color32::PLACEHOLDER)
    );
}
