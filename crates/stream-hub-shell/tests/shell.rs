use std::collections::BTreeMap;
use std::fs;
use std::ptr::NonNull;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveDate, TimeZone, Utc};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use raw_window_handle::{
    AppKitDisplayHandle, RawDisplayHandle, WaylandDisplayHandle, WindowsDisplayHandle,
    XlibDisplayHandle,
};
use stream_hub_core::aggregator::AggregatorRegistry;
use stream_hub_core::config;
use stream_hub_core::layout::{Display, Rect, WindowBackendKind};
use stream_hub_core::resolver::{self, CandidateKind, DiscoveredCandidate, EventKind};
use stream_hub_core::schedule::{CacheState, Game};
use stream_hub_core::site_profile;
use stream_hub_core::source::{
    Candidate, CandidateHealth, CandidateOrigin, ChannelKind, REDZONE_GAME_ID,
};
use stream_hub_core::team_assets::{TeamAsset, TeamAssets};
use stream_hub_core::warm_cache::{self, WarmState};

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
        use std::sync::Mutex;

        use eframe::App as _;

        #[derive(Clone, Default)]
        pub struct TestLauncher {
            attempts: Arc<Mutex<Vec<LaunchRequest>>>,
            stop_calls: Arc<Mutex<Vec<String>>>,
            failures: Arc<Mutex<BTreeMap<String, String>>>,
            finished: Arc<Mutex<Vec<String>>>,
        }

        impl TestLauncher {
            pub fn fail_player(&self, player: &str, error: &str) {
                self.failures
                    .lock()
                    .unwrap()
                    .insert(player.to_owned(), error.to_owned());
            }

            pub fn attempts(&self) -> Vec<LaunchRequest> {
                self.attempts.lock().unwrap().clone()
            }

            pub fn stop_calls(&self) -> Vec<String> {
                self.stop_calls.lock().unwrap().clone()
            }

            pub fn finish_stream(&self, stream_id: &str) {
                self.finished.lock().unwrap().push(stream_id.to_owned());
            }
        }

        impl PlayerLauncher for TestLauncher {
            fn launch(&self, request: LaunchRequest) -> Result<LaunchedPlayer, String> {
                let player = request.player.clone().unwrap_or_else(|| "stub".to_owned());
                self.attempts.lock().unwrap().push(request.clone());
                if let Some(error) = self.failures.lock().unwrap().get(&player) {
                    return Err(error.clone());
                }
                Ok(LaunchedPlayer {
                    stream_id: request.stream_id.clone(),
                    player,
                    endpoint: "test-endpoint".into(),
                    argv: Vec::new(),
                })
            }

            fn stop(&self, stream_id: &str) -> Result<(), String> {
                self.stop_calls.lock().unwrap().push(stream_id.to_owned());
                Ok(())
            }

            fn finished(&self) -> Vec<String> {
                std::mem::take(&mut *self.finished.lock().unwrap())
            }
        }

        #[derive(Clone, Default)]
        pub struct TestChooser {
            choice: Arc<Mutex<Option<PathBuf>>>,
        }

        impl TestChooser {
            pub fn set_choice(&self, path: Option<PathBuf>) {
                *self.choice.lock().unwrap() = path;
            }
        }

        impl SourceFileChooser for TestChooser {
            fn choose(&self) -> Option<PathBuf> {
                self.choice.lock().unwrap().clone()
            }
        }

        #[derive(Clone, Default)]
        pub struct TestConfigSaver {
            path: Arc<Mutex<Option<PathBuf>>>,
        }

        impl TestConfigSaver {
            pub fn set_path(&self, path: Option<PathBuf>) {
                *self.path.lock().unwrap() = path;
            }
        }

        impl DefaultConfigSaver for TestConfigSaver {
            fn save_path(&self, _suggested: &Path) -> Option<PathBuf> {
                self.path.lock().unwrap().clone()
            }
        }

        #[derive(Clone, Default)]
        pub struct TestUrlOpener {
            urls: Arc<Mutex<Vec<String>>>,
            error: Arc<Mutex<Option<String>>>,
        }

        impl TestUrlOpener {
            pub fn set_error(&self, error: Option<String>) {
                *self.error.lock().unwrap() = error;
            }

            pub fn urls(&self) -> Vec<String> {
                self.urls.lock().unwrap().clone()
            }
        }

        impl UrlOpener for TestUrlOpener {
            fn open(&self, url: &str) -> Result<(), String> {
                if let Some(error) = self.error.lock().unwrap().clone() {
                    return Err(error);
                }
                self.urls.lock().unwrap().push(url.to_owned());
                Ok(())
            }
        }

        #[derive(Clone)]
        pub struct TestClock {
            now: Arc<Mutex<DateTime<Utc>>>,
        }

        impl Default for TestClock {
            fn default() -> Self {
                Self {
                    now: Arc::new(Mutex::new(Utc::now())),
                }
            }
        }

        impl TestClock {
            pub fn set(&self, now: DateTime<Utc>) {
                *self.now.lock().unwrap() = now;
            }
        }

        impl Clock for TestClock {
            fn now(&self) -> DateTime<Utc> {
                *self.now.lock().unwrap()
            }
        }

        #[derive(Clone, Default)]
        pub struct TestWarmRunner {
            requests: Arc<Mutex<Vec<WarmRequest>>>,
            outcome: Arc<Mutex<Option<WarmOutcome>>>,
            error: Arc<Mutex<Option<String>>>,
        }

        impl TestWarmRunner {
            pub fn set_outcome(&self, outcome: Option<WarmOutcome>) {
                *self.outcome.lock().unwrap() = outcome;
            }

            pub fn set_error(&self, error: Option<String>) {
                *self.error.lock().unwrap() = error;
            }

            pub fn requests(&self) -> Vec<WarmRequest> {
                self.requests.lock().unwrap().clone()
            }
        }

        impl WarmDiscoveryRunner for TestWarmRunner {
            fn run(&self, request: &WarmRequest) -> Result<WarmOutcome, String> {
                self.requests.lock().unwrap().push(request.clone());
                if let Some(error) = self.error.lock().unwrap().clone() {
                    return Err(error);
                }
                Ok(self
                    .outcome
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or_else(|| WarmOutcome {
                        discovered: Vec::new(),
                        warnings: Vec::new(),
                        pages_fetched: 0,
                    }))
            }
        }

        #[derive(Clone, Default)]
        pub struct TestServices {
            pub launcher: TestLauncher,
            pub chooser: TestChooser,
            pub config_saver: TestConfigSaver,
            pub url_opener: TestUrlOpener,
            pub warm_runner: TestWarmRunner,
            pub clock: TestClock,
        }

        pub struct Fixture {
            pub games: Vec<schedule::Game>,
            pub candidates: Vec<Candidate>,
            pub mode: ViewMode,
            pub selected_game_id: String,
            pub warnings: Vec<String>,
            pub active_streams: Vec<(String, String)>,
            pub assets: TeamAssets,
            pub services: TestServices,
            pub warm_records: Vec<WarmRecord>,
            pub redzone_available: bool,
            pub selected_aggregator_id: String,
            pub session_store: Option<Arc<SessionStore>>,
            pub registry: Option<AggregatorRegistry>,
            pub displays: Option<Vec<Display>>,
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
                    services: TestServices::default(),
                    warm_records: Vec::new(),
                    redzone_available: false,
                    selected_aggregator_id: "nflbite-home".into(),
                    session_store: None,
                    registry: None,
                    displays: None,
                }
            }

            pub fn with_clock(self, now: DateTime<Utc>) -> Self {
                self.services.clock.set(now);
                self
            }

            pub fn with_warm_outcome(self, outcome: WarmOutcome) -> Self {
                self.services.warm_runner.set_outcome(Some(outcome));
                self
            }

            pub fn with_launch_failure(self, player: &str, error: &str) -> Self {
                self.services.launcher.fail_player(player, error);
                self
            }

            pub fn with_chosen_source(self, path: Option<PathBuf>) -> Self {
                self.services.chooser.set_choice(path);
                self
            }
        }

        fn app(fixture: Fixture, services: &TestServices) -> App {
            let config = config::Config::default();
            let displays = fixture.displays.clone().unwrap_or_else(|| {
                vec![Display {
                    id: "test-display".into(),
                    name: "Test display".into(),
                    x: 0,
                    y: 0,
                    width: 1280,
                    height: 800,
                    primary: true,
                }]
            });
            let selected_display = displays
                .iter()
                .find(|display| display.primary)
                .or_else(|| displays.first())
                .map(|display| display.id.clone())
                .unwrap_or_default();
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
            let clock: Arc<dyn Clock> = Arc::new(services.clock.clone());
            let session_store = fixture.session_store.clone().unwrap_or_else(|| {
                Arc::new(SessionStore::memory(tempfile::tempdir().unwrap().keep()))
            });
            let registry = fixture
                .registry
                .clone()
                .unwrap_or_else(AggregatorRegistry::seed);
            let profiles = site_profile::built_in_profiles();
            let config_fingerprint = registry.fingerprint();
            let profile_fingerprint = site_profile::profiles_fingerprint(&profiles);
            let now = services.clock.now();
            let launcher: Arc<dyn PlayerLauncher> = Arc::new(services.launcher.clone());
            let source_chooser: Arc<dyn SourceFileChooser> = Arc::new(services.chooser.clone());
            let config_saver: Arc<dyn DefaultConfigSaver> = Arc::new(services.config_saver.clone());
            let url_opener: Arc<dyn UrlOpener> = Arc::new(services.url_opener.clone());
            let warm_runner: Arc<dyn WarmDiscoveryRunner> = Arc::new(services.warm_runner.clone());
            let device_capability =
                stream_hub_core::device_capability::DeviceCapability::new(&config.player);
            let selection_policy =
                stream_hub_core::adaptive_selection::SelectionPolicy::new(&config);
            App {
                runtime: tokio::runtime::Runtime::new().unwrap(),
                config,
                games: fixture.games,
                candidates: fixture.candidates,
                redzone_available: fixture.redzone_available,
                warnings: fixture.warnings,
                status: "ready for ui test".into(),
                displays,
                displays_initialized: true,
                selected_display,
                layout_mode: LayoutMode::PopOut,
                native_display: NativeDisplay::Unknown,
                layout_state: layout::LayoutState::default(),
                launcher,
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
                clock,
                source_chooser,
                config_saver,
                url_opener,
                warm_runner,
                session_store,
                registry,
                profiles,
                config_fingerprint,
                profile_fingerprint,
                warm_records: fixture.warm_records,
                warm_task: None,
                warm_notice: None,
                last_warm_notice: None,
                pending_click: None,
                last_warm_check: now,
                selected_aggregator_id: fixture.selected_aggregator_id,
                session_cookie_input: String::new(),
                session_input_visible: false,
                session_status: "no session stored".into(),
                choose_stream_mode: false,
                chosen_stream_id: None,
                device_capability,
                network_capability: stream_hub_core::network_capability::NetworkCapability::new(),
                stream_telemetry: stream_hub_core::stream_telemetry::StreamTelemetry::default(),
                selection_policy,
                last_telemetry_poll: Instant::now(),
            }
        }

        #[derive(Clone)]
        pub struct AppHandle {
            app: Rc<RefCell<App>>,
            services: TestServices,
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

            pub fn set_now(&self, now: DateTime<Utc>) {
                self.services.clock.set(now);
            }

            pub fn source_path(&self) -> Option<PathBuf> {
                self.app.borrow().config.source.path.clone()
            }

            pub fn launcher_attempts(&self) -> Vec<LaunchRequest> {
                self.services.launcher.attempts()
            }

            pub fn stop_calls(&self) -> Vec<String> {
                self.services.launcher.stop_calls()
            }

            pub fn opened_urls(&self) -> Vec<String> {
                self.services.url_opener.urls()
            }

            pub fn warm_requests(&self) -> Vec<WarmRequest> {
                self.services.warm_runner.requests()
            }

            pub fn last_warm_notice(&self) -> Option<String> {
                self.app.borrow().last_warm_notice().map(str::to_owned)
            }

            pub fn warm_state(&self, event_key: &str) -> WarmState {
                let app = self.app.borrow();
                warm_state_for(&app.warm_records, event_key, app.clock.now())
            }

            pub fn pending_click(&self) -> bool {
                self.app.borrow().pending_click.is_some()
            }

            pub fn warnings(&self) -> Vec<String> {
                self.app.borrow().warnings.clone()
            }

            pub fn candidate_ids(&self) -> Vec<String> {
                self.app
                    .borrow()
                    .candidates
                    .iter()
                    .map(|candidate| candidate.id.clone())
                    .collect()
            }

            pub fn candidate_health(&self, candidate_id: &str) -> Option<CandidateHealth> {
                self.app
                    .borrow()
                    .candidates
                    .iter()
                    .find(|candidate| candidate.id == candidate_id)
                    .map(|candidate| candidate.health)
            }

            pub fn active_stream_ids(&self) -> Vec<String> {
                self.app.borrow().active.keys().cloned().collect()
            }

            pub fn layout_records(&self) -> Vec<layout::LayoutRecord> {
                self.app.borrow().layout_state.records.clone()
            }

            pub fn assign_display(&self, stream_id: &str, display_id: &str) {
                self.app.borrow_mut().assign_display(stream_id, display_id);
            }

            pub fn session_status(&self) -> String {
                self.app.borrow().session_status.clone()
            }

            pub fn session_cookie_input(&self) -> String {
                self.app.borrow().session_cookie_input.clone()
            }

            pub fn warm_record_count(&self) -> usize {
                self.app.borrow().warm_records.len()
            }
        }

        pub fn app_handle(fixture: Fixture) -> AppHandle {
            let services = fixture.services.clone();
            AppHandle {
                app: Rc::new(RefCell::new(app(fixture, &services))),
                services,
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
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    let result = stream_hub_shell::run_with_args(&["stream-hub".into(), "--smoke-test".into()]);
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    result.unwrap();
    assert!(temp.path().join("stream-hub/config.yaml").exists());
}

#[test]
fn source_path_save_persists_config() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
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

    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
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
        over_under: None,
        total: None,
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
        url: "https://example.invalid/stream".into(),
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
        over_under: None,
        total: None,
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

fn named_assets(teams: &[(&str, &str)]) -> TeamAssets {
    let teams = teams
        .iter()
        .map(|(abbreviation, team_name)| {
            (
                (*abbreviation).to_owned(),
                TeamAsset {
                    abbreviation: (*abbreviation).to_owned(),
                    team_name: (*team_name).to_owned(),
                    primary_color: None,
                    secondary_color: None,
                    logo: None,
                    wordmark: None,
                },
            )
        })
        .collect();
    TeamAssets {
        teams,
        fetched_at: Utc::now(),
        cache_state: CacheState::Fresh,
        served_from_cache: false,
        warnings: Vec::new(),
    }
}

fn sunday_game(id: &str, home: &str, away: &str) -> Game {
    Game {
        league: "nfl".into(),
        season: 2026,
        game_type: "REG".into(),
        week: 9,
        gameday: NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(),
        kickoff_utc: Utc.with_ymd_and_hms(2026, 10, 25, 17, 0, 0).unwrap(),
        home_team: home.into(),
        away_team: away.into(),
        game_id: id.into(),
    }
}

fn discovered_candidate(game: &Game, order: usize, url: &str) -> DiscoveredCandidate {
    DiscoveredCandidate {
        id: format!("discovered-{order}"),
        event_key: resolver::event_key_for_game(game),
        event_kind: EventKind::Game,
        aggregator_id: "nflbite-home".into(),
        aggregator_rank: 0,
        url: url.into(),
        label: format!("Discovered feed {order}"),
        kind: CandidateKind::Direct,
        order,
        health: CandidateHealth::Ok,
        human_pass: false,
        headers: Vec::new(),
        reason: "discovered feed".into(),
        discovered_at: Some(Utc.with_ymd_and_hms(2026, 10, 25, 15, 0, 0).unwrap()),
    }
}

fn warm_outcome(discovered: Vec<DiscoveredCandidate>) -> shell_app::WarmOutcome {
    shell_app::WarmOutcome {
        discovered,
        warnings: Vec::new(),
        pages_fetched: 1,
    }
}

fn fixture_warm_record(
    event_key: &str,
    now: DateTime<Utc>,
    state: WarmState,
) -> warm_cache::WarmRecord {
    let registry = AggregatorRegistry::seed();
    let profiles = site_profile::built_in_profiles();
    let mut record = warm_cache::record_from_candidates(
        event_key.into(),
        EventKind::Game,
        Vec::new(),
        1,
        None,
        now,
        &registry.fingerprint(),
        &site_profile::profiles_fingerprint(&profiles),
    );
    record.warm_state = state;
    record
}

fn test_display(id: &str, name: &str, primary: bool) -> Display {
    Display {
        id: id.into(),
        name: name.into(),
        x: 0,
        y: 0,
        width: 1280,
        height: 800,
        primary,
    }
}

fn fill_text(harness: &mut Harness<'_>, label: &str, text: &str) {
    harness.get_by_label(label).click();
    harness.get_by_label(label).type_text(text);
}

fn set_source_text(harness: &mut Harness<'_>, label: &str, text: &str) {
    fill_text(harness, label, text);
    harness.key_press(egui::Key::Enter);
    harness.run();
}

fn open_settings(harness: &mut Harness<'_>) {
    harness.get_by_label("Settings").click();
    harness.run();
}

fn open_session_panel(harness: &mut Harness<'_>) {
    open_settings(harness);
    harness.get_by_label("Session handoff").click();
    harness.run();
}

#[test]
fn view_mode_switch_keeps_loaded_games() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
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
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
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
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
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
    assert_eq!(labels.len(), 8);
    assert!(labels.contains(&"Settings"));
    assert!(labels.contains(&"Source file"));
    assert!(labels.contains(&"Lookahead days"));
    assert!(labels.contains(&"League filter"));
    assert!(labels.contains(&"Default view mode"));
    assert!(labels.contains(&"Team assets"));
    assert!(labels.contains(&"Warm now"));
    assert!(labels.contains(&"Session handoff"));
}

#[test]
fn source_path_save_clear_still_refreshes() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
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
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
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
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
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
fn league_filter_control_persists() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    config::write_default_config().unwrap();
    let (mut current, _) = config::load().unwrap();
    assert_eq!(current.schedule.league_filter, config::LeagueFilter::Both);
    let status =
        stream_hub_shell::apply_league_filter(&mut current, config::LeagueFilter::Cfb).unwrap();
    let (reloaded, _) = config::load().unwrap();
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    assert!(status.contains("cfb"));
    assert_eq!(current.schedule.league_filter, config::LeagueFilter::Cfb);
    assert_eq!(reloaded.schedule.league_filter, config::LeagueFilter::Cfb);
}

#[test]
fn league_filter_radio_sets_pending_selection() {
    let state = std::sync::Arc::new(Mutex::new(stream_hub_shell::SettingsControlState::default()));
    let ui_state = std::sync::Arc::clone(&state);
    let mut harness = Harness::new_ui(move |ui| {
        let mut state = ui_state.lock().unwrap_or_else(|error| error.into_inner());
        stream_hub_shell::render_settings_controls(ui, &mut state);
    });
    harness.run();
    harness.get_by_label("Settings").click();
    harness.run();
    assert_eq!(
        state.lock().unwrap().league_filter,
        config::LeagueFilter::Both
    );
    harness.get_by_label("CFB").click();
    harness.run();
    let state = state.lock().unwrap_or_else(|error| error.into_inner());
    assert_eq!(state.league_filter, config::LeagueFilter::Cfb);
    assert_eq!(state.pending_league, Some(config::LeagueFilter::Cfb));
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
    for _ in 0..40 {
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
        "NFL",
        "CFB",
        "Both",
        "List",
        "Detail",
        "Grid",
        "Board",
        "Team assets",
        "Choose file",
        "Clear",
        "Apply lookahead",
        "Refresh assets",
        "Warm now",
        "Session handoff",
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
    let _data = TestDataDir::new();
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
fn back_to_games_returns_to_list_from_detail_view() {
    let _data = TestDataDir::new();
    let day = Local::now().date_naive();
    let game = named_game("back-game", "BAL", "KC", day, 17);
    let mut fixture =
        shell_app::test_support::Fixture::new(vec![game.clone()], config::ViewMode::Detail);
    fixture.selected_game_id = game.game_id.clone();
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    assert_eq!(app.view_mode(), config::ViewMode::Detail);
    assert_eq!(app.selected_game_id(), game.game_id);

    harness.get_by_label("Back to Games").click();
    harness.run();

    assert_eq!(app.view_mode(), config::ViewMode::List);
    assert!(app.selected_game_id().is_empty());
    assert_eq!(harness.get_all_by_label("Inspect").count(), 1);
}

#[test]
fn generate_default_config_button_writes_chosen_file() {
    let _data = TestDataDir::new();
    let day = Local::now().date_naive();
    let game = named_game("config-game", "BAL", "KC", day, 17);
    let config_path = config::config_path();
    fs::remove_file(&config_path).ok();
    let fixture = shell_app::test_support::Fixture::new(vec![game], config::ViewMode::List);
    fixture
        .services
        .config_saver
        .set_path(Some(config_path.clone()));
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();
    assert!(!config_path.exists());

    open_settings(&mut harness);
    harness.run();
    harness.get_by_label("Generate Default Config").click();
    harness.run();

    assert!(
        config_path.exists(),
        "Generate Default Config did not write {}",
        config_path.display()
    );
    let written = fs::read_to_string(&config_path).unwrap();
    assert!(
        written.contains("version: 1"),
        "written config missing version: {written}"
    );
    assert!(
        app.status().contains("Default configuration written to"),
        "status did not report config write path: {}",
        app.status()
    );
}

#[test]
fn generate_default_config_cancel_writes_nothing() {
    let _data = TestDataDir::new();
    let day = Local::now().date_naive();
    let game = named_game("config-cancel-game", "BAL", "KC", day, 17);
    let config_path = config::config_path();
    fs::remove_file(&config_path).ok();
    let fixture = shell_app::test_support::Fixture::new(vec![game], config::ViewMode::List);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    open_settings(&mut harness);
    harness.run();
    harness.get_by_label("Generate Default Config").click();
    harness.run();

    assert!(!config_path.exists());
    assert!(
        app.status().contains("cancelled"),
        "status did not report cancellation: {}",
        app.status()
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

#[test]
fn source_chooser_persists_selected_path() {
    let _data = TestDataDir::new();
    let source_dir = tempfile::tempdir().unwrap();
    let source_file = source_dir.path().join("streams.yaml");
    fs::write(&source_file, "version: 1\nstreams: []\n").unwrap();
    let fixture = shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List)
        .with_chosen_source(Some(source_file.clone()));
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_settings(&mut harness);
    harness.get_by_label("Choose file").click();
    harness.run();

    assert_eq!(app.source_path(), Some(source_file));
}

#[test]
fn source_chooser_cancel_leaves_path_empty() {
    let _data = TestDataDir::new();
    let fixture = shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List)
        .with_chosen_source(None);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_settings(&mut harness);
    harness.get_by_label("Choose file").click();
    harness.run();

    assert_eq!(app.source_path(), None);
    assert!(app.status().contains("No source file was chosen"));
}

#[test]
fn typed_source_path_commits_on_enter() {
    let _data = TestDataDir::new();
    let source_dir = tempfile::tempdir().unwrap();
    let source_file = source_dir.path().join("streams.yml");
    fs::write(&source_file, "version: 1\nstreams: []\n").unwrap();
    let fixture = shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_settings(&mut harness);
    set_source_text(&mut harness, "Source file:", source_file.to_str().unwrap());

    assert_eq!(app.source_path(), Some(source_file));
}

#[test]
fn source_helper_text_mentions_enter() {
    let fixture = shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List);
    let (mut harness, _app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_settings(&mut harness);

    assert!(
        harness
            .query_by_label_contains("press Enter to commit")
            .is_some()
    );
}

#[test]
fn all_nfl_nickname_aliases_resolve() {
    let aliases = [
        ("ARI", "Cardinals"),
        ("ATL", "Falcons"),
        ("BAL", "Ravens"),
        ("BUF", "Bills"),
        ("CAR", "Panthers"),
        ("CHI", "Bears"),
        ("CIN", "Bengals"),
        ("CLE", "Browns"),
        ("DAL", "Cowboys"),
        ("DEN", "Broncos"),
        ("DET", "Lions"),
        ("GB", "Packers"),
        ("HOU", "Texans"),
        ("IND", "Colts"),
        ("JAX", "Jaguars"),
        ("KC", "Chiefs"),
        ("LV", "Raiders"),
        ("LAC", "Chargers"),
        ("LAR", "Rams"),
        ("MIA", "Dolphins"),
        ("MIN", "Vikings"),
        ("NE", "Patriots"),
        ("NO", "Saints"),
        ("NYG", "Giants"),
        ("NYJ", "Jets"),
        ("PHI", "Eagles"),
        ("PIT", "Steelers"),
        ("SF", "49ers"),
        ("SEA", "Seahawks"),
        ("TB", "Buccaneers"),
        ("TEN", "Titans"),
        ("WAS", "Commanders"),
    ];
    assert_eq!(aliases.len(), 32);
    for (abbreviation, nickname) in aliases {
        assert_eq!(
            stream_hub_shell::team_nickname(abbreviation),
            Some(nickname),
            "missing alias for {abbreviation}"
        );
    }
    assert_eq!(stream_hub_shell::team_nickname("XYZ"), None);
    assert_eq!(
        stream_hub_shell::team_identity_text("XYZ", &stream_hub_shell::empty_assets()),
        "XYZ"
    );
}

#[test]
fn alias_is_appended_when_team_name_has_no_nickname() {
    let assets = named_assets(&[("KC", "Kansas City")]);
    let aliased = stream_hub_shell::assets_with_aliases(&assets);

    assert_eq!(aliased.get("KC").unwrap().team_name, "Kansas City Chiefs");
    assert_eq!(assets.get("KC").unwrap().team_name, "Kansas City");
}

#[test]
fn matchup_identity_uses_full_team_names() {
    let assets = named_assets(&[("KC", "Kansas City Chiefs"), ("BAL", "Baltimore Ravens")]);
    assert_eq!(
        stream_hub_shell::matchup_identity_text("KC", "BAL", &assets),
        "Away: Kansas City Chiefs  @  Home: Baltimore Ravens"
    );
}

#[test]
fn auto_warm_boundaries_use_central_time() {
    let cdt_before = Utc.with_ymd_and_hms(2026, 10, 25, 15, 45, 0).unwrap();
    let cdt_after = Utc.with_ymd_and_hms(2026, 10, 25, 16, 5, 0).unwrap();
    let cst_before = Utc.with_ymd_and_hms(2026, 11, 8, 16, 45, 0).unwrap();
    let cst_after = Utc.with_ymd_and_hms(2026, 11, 8, 17, 5, 0).unwrap();
    let weekday = Utc.with_ymd_and_hms(2026, 11, 24, 16, 45, 0).unwrap();

    assert!(stream_hub_shell::auto_warm_required(cdt_before, cdt_after));
    assert!(stream_hub_shell::auto_warm_required(cst_before, cst_after));
    assert!(!stream_hub_shell::auto_warm_required(
        weekday,
        weekday + ChronoDuration::hours(1)
    ));
}

#[test]
fn crossing_eleven_starts_bounded_warm() {
    let before = Utc.with_ymd_and_hms(2026, 10, 25, 15, 25, 0).unwrap();
    let after = Utc.with_ymd_and_hms(2026, 10, 25, 16, 5, 0).unwrap();
    let fixture = shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List)
        .with_clock(before);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();
    assert!(app.warm_requests().is_empty());

    app.set_now(after);
    harness.run();
    harness.run();
    for _ in 0..20 {
        if !app.warm_requests().is_empty() {
            break;
        }
        harness.run();
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(!app.warm_requests().is_empty());
    assert_eq!(
        app.last_warm_notice().as_deref(),
        Some("Automatic warm window started")
    );
}

#[test]
fn manual_warm_button_starts_pass() {
    let now = Utc.with_ymd_and_hms(2026, 11, 24, 16, 0, 0).unwrap();
    let fixture =
        shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List).with_clock(now);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_settings(&mut harness);
    harness.get_by_label("Warm now").click();
    harness.run();
    for _ in 0..20 {
        if app.warm_requests().len() == 1 {
            break;
        }
        harness.run();
        std::thread::sleep(Duration::from_millis(10));
    }

    assert_eq!(app.warm_requests().len(), 1);
    assert_eq!(
        app.last_warm_notice().as_deref(),
        Some("Manual warm requested")
    );
}

#[test]
fn outside_warm_window_does_not_auto_warm() {
    let now = Utc.with_ymd_and_hms(2026, 11, 24, 16, 0, 0).unwrap();
    let fixture =
        shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List).with_clock(now);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();
    harness.run();

    assert!(app.warm_requests().is_empty());
}

#[test]
fn failed_launch_marks_candidate_and_uses_fallback() {
    let _data = TestDataDir::new();
    let game = sunday_game("fallback-game", "BAL", "KC");
    let first = probe_candidate(&game.game_id, 0, "primary feed");
    let second = probe_candidate(&game.game_id, 1, "backup feed");
    let first_player = first.player.clone().unwrap();
    let second_player = second.player.clone().unwrap();
    let mut fixture = shell_app::test_support::Fixture::new(vec![game], config::ViewMode::List);
    fixture.candidates = vec![first, second];
    let fixture = fixture.with_launch_failure(&first_player, "player refused");
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    harness.get_by_label("Watch").click();
    harness.run();

    let attempts = app.launcher_attempts();
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0].player.as_deref(), Some(first_player.as_str()));
    assert_eq!(attempts[1].player.as_deref(), Some(second_player.as_str()));
    assert_eq!(
        app.candidate_health("candidate-0"),
        Some(CandidateHealth::Failed)
    );
    assert!(app.status().contains(&second_player));
}

#[test]
fn three_failed_launches_report_diagnostics() {
    let _data = TestDataDir::new();
    let game = sunday_game("three-fail-game", "BAL", "KC");
    let candidates: Vec<Candidate> = (0..3)
        .map(|order| probe_candidate(&game.game_id, order, "probe feed"))
        .collect();
    let mut fixture = shell_app::test_support::Fixture::new(vec![game], config::ViewMode::List);
    for candidate in &candidates {
        fixture =
            fixture.with_launch_failure(candidate.player.as_deref().unwrap(), "probe refused");
    }
    fixture.candidates = candidates;
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    harness.get_by_label("Watch").click();
    harness.run();

    assert_eq!(app.launcher_attempts().len(), 3);
    assert!(app.status().contains("Three launch attempts failed"));
    assert!(
        app.warnings()
            .iter()
            .any(|w| w.contains("launch fallback failed"))
    );
}

#[test]
fn choose_stream_radio_launches_selected_candidate() {
    let _data = TestDataDir::new();
    let game = sunday_game("choose-stream-game", "BAL", "KC");
    let candidates = vec![
        probe_candidate(&game.game_id, 0, "primary feed"),
        probe_candidate(&game.game_id, 1, "backup feed"),
    ];
    let selected_player = candidates[1].player.clone().unwrap();
    let mut fixture =
        shell_app::test_support::Fixture::new(vec![game.clone()], config::ViewMode::Detail);
    fixture.candidates = candidates;
    fixture.selected_game_id = game.game_id;
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1400.0));
    harness.run();

    harness.get_by_label("Choose stream").click();
    harness.run();
    harness.get_by_label("Choose Feed 1").click();
    harness.run();
    harness.get_by_label("Launch chosen").click();
    harness.run();

    let attempts = app.launcher_attempts();
    assert_eq!(attempts.len(), 1);
    assert_eq!(
        attempts[0].player.as_deref(),
        Some(selected_player.as_str())
    );
}

#[test]
fn board_tile_shows_full_matchup_and_warm_state() {
    let now = Utc.with_ymd_and_hms(2026, 10, 25, 15, 30, 0).unwrap();
    let game = sunday_game("board-game", "BAL", "KC");
    let candidates = vec![probe_candidate(&game.game_id, 0, "board feed")];
    let assets = named_assets(&[("KC", "Kansas City Chiefs"), ("BAL", "Baltimore Ravens")]);
    let event =
        stream_hub_shell::board_events(std::slice::from_ref(&game), &candidates, &assets, now)
            .into_iter()
            .next()
            .unwrap();
    let mut fixture =
        shell_app::test_support::Fixture::new(vec![game], config::ViewMode::Board).with_clock(now);
    fixture.assets = assets;
    fixture.warm_records = vec![fixture_warm_record(&event.event_key, now, WarmState::Fresh)];
    let (mut harness, _app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();

    let expected_label = format!(
        "Away: Kansas City Chiefs  @  Home: Baltimore Ravens — {} — 0 candidate(s) — warm: fresh",
        event.kickoff_at.with_timezone(&Local).format("%a %H:%M")
    );
    assert!(
        harness
            .query_all_by_label(expected_label.as_str())
            .next()
            .is_some()
    );
    assert!(harness.query_by_label_contains("warm: fresh").is_some());
}

#[test]
fn board_failed_tile_shows_diagnostics_hint() {
    let now = Utc.with_ymd_and_hms(2026, 10, 25, 15, 30, 0).unwrap();
    let game = sunday_game("board-failed-game", "BAL", "KC");
    let event_key = resolver::event_key_for_game(&game);
    let mut fixture =
        shell_app::test_support::Fixture::new(vec![game], config::ViewMode::Board).with_clock(now);
    fixture.warm_records = vec![fixture_warm_record(&event_key, now, WarmState::Failed)];
    let (mut harness, _app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();

    assert!(
        harness
            .query_by_label("Warm failed — open Diagnostics")
            .is_some()
    );
}

#[test]
fn board_watch_launches_game_candidate() {
    let _data = TestDataDir::new();
    let now = Utc.with_ymd_and_hms(2026, 10, 25, 15, 30, 0).unwrap();
    let game = sunday_game("board-launch-game", "BAL", "KC");
    let candidates = vec![probe_candidate(&game.game_id, 0, "board feed")];
    let player = candidates[0].player.clone().unwrap();
    let assets = named_assets(&[("KC", "Kansas City Chiefs"), ("BAL", "Baltimore Ravens")]);
    let event =
        stream_hub_shell::board_events(std::slice::from_ref(&game), &candidates, &assets, now)
            .into_iter()
            .next()
            .unwrap();
    let mut fixture =
        shell_app::test_support::Fixture::new(vec![game], config::ViewMode::Board).with_clock(now);
    fixture.assets = assets;
    fixture.candidates = candidates;
    fixture.warm_records = vec![fixture_warm_record(&event.event_key, now, WarmState::Fresh)];
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();

    harness
        .get_by_label(&format!("Watch {}", event.label))
        .click();
    harness.run();

    let attempts = app.launcher_attempts();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].player.as_deref(), Some(player.as_str()));
}

#[test]
fn board_watch_launches_redzone_candidate() {
    let _data = TestDataDir::new();
    let now = Utc.with_ymd_and_hms(2026, 10, 25, 15, 30, 0).unwrap();
    let game = sunday_game("redzone-game", "BAL", "KC");
    let mut candidate = probe_candidate(REDZONE_GAME_ID, 0, "redzone feed");
    candidate.channel = Some(ChannelKind::RedZone);
    candidate.label = "NFL RedZone".into();
    let player = candidate.player.clone().unwrap();
    let event_key = resolver::redzone_event_key(&game);
    let mut fixture =
        shell_app::test_support::Fixture::new(vec![game], config::ViewMode::Board).with_clock(now);
    fixture.candidates = vec![candidate];
    fixture.redzone_available = true;
    fixture.warm_records = vec![fixture_warm_record(&event_key, now, WarmState::Fresh)];
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();

    harness
        .get_all_by_label("Watch NFL RedZone")
        .next()
        .unwrap()
        .click();
    harness.run();

    let attempts = app.launcher_attempts();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].player.as_deref(), Some(player.as_str()));
}

#[test]
fn multiple_board_tiles_keep_independent_window_state() {
    let _data = TestDataDir::new();
    let now = Utc.with_ymd_and_hms(2026, 10, 25, 15, 30, 0).unwrap();
    let games = vec![
        sunday_game("board-multi-1", "BAL", "KC"),
        sunday_game("board-multi-2", "DAL", "NYG"),
    ];
    let mut candidates = Vec::new();
    let mut warm_records = Vec::new();
    for (index, game) in games.iter().enumerate() {
        let mut candidate = probe_candidate(&game.game_id, index, "board feed");
        candidate.id = format!("board-candidate-{index}");
        candidate.player = Some(format!("board-probe-{index}"));
        candidates.push(candidate);
        warm_records.push(fixture_warm_record(
            &resolver::event_key_for_game(game),
            now,
            WarmState::Fresh,
        ));
    }
    let mut fixture = shell_app::test_support::Fixture::new(games.clone(), config::ViewMode::Board)
        .with_clock(now);
    fixture.assets = named_assets(&[
        ("KC", "Kansas City Chiefs"),
        ("BAL", "Baltimore Ravens"),
        ("DAL", "Dallas Cowboys"),
        ("NYG", "New York Giants"),
    ]);
    fixture.candidates = candidates;
    fixture.warm_records = warm_records;
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1400.0));
    harness.run();

    for label in [
        "Watch Away: Kansas City Chiefs  @  Home: Baltimore Ravens",
        "Watch Away: New York Giants  @  Home: Dallas Cowboys",
    ] {
        harness.get_by_label(label).click();
        harness.run();
    }

    assert_eq!(app.active_stream_ids().len(), 2);
    assert_eq!(app.launcher_attempts().len(), 2);
    assert_eq!(app.layout_records().len(), 2);
}

#[test]
fn grid_launch_uses_discovered_candidate() {
    let _data = TestDataDir::new();
    let game = sunday_game("discovered-grid-game", "BAL", "KC");
    let discovered = discovered_candidate(&game, 0, "https://example.invalid/grid-feed");
    let url = discovered.url.clone();
    let mut candidate =
        stream_hub_shell::discovered_to_candidates(&[discovered], std::slice::from_ref(&game))
            .into_iter()
            .next()
            .unwrap();
    candidate.player = Some("discovered-player".into());
    let mut fixture = shell_app::test_support::Fixture::new(vec![game], config::ViewMode::Grid);
    fixture.candidates = vec![candidate];
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();

    harness.get_by_label("Watch").click();
    harness.run();

    let attempts = app.launcher_attempts();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].url, url);
    assert_eq!(attempts[0].player.as_deref(), Some("discovered-player"));
}

#[test]
fn discovered_streams_keep_independent_display_assignment() {
    let _data = TestDataDir::new();
    let games = vec![
        sunday_game("discovered-display-1", "BAL", "KC"),
        sunday_game("discovered-display-2", "DAL", "NYG"),
    ];
    let mut candidates = Vec::new();
    for (index, game) in games.iter().enumerate() {
        let discovered = discovered_candidate(
            game,
            index,
            &format!("https://example.invalid/feed-{index}"),
        );
        let mut candidate =
            stream_hub_shell::discovered_to_candidates(&[discovered], std::slice::from_ref(game))
                .into_iter()
                .next()
                .unwrap();
        candidate.id = format!("discovered-display-{index}");
        candidate.player = Some(format!("discovered-player-{index}"));
        candidates.push(candidate);
    }
    let mut fixture = shell_app::test_support::Fixture::new(games, config::ViewMode::Grid);
    fixture.candidates = candidates;
    fixture.displays = Some(vec![
        test_display("display-1", "Display 1", true),
        test_display("display-2", "Display 2", false),
    ]);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1000.0));
    harness.run();
    harness.get_all_by_label("Watch").next().unwrap().click();
    harness.run();
    harness.get_all_by_label("Watch").nth(1).unwrap().click();
    harness.run();

    app.assign_display("discovered-display-0", "display-2");
    harness.run();

    let records = app.layout_records();
    assert_eq!(records.len(), 2);
    assert!(
        records
            .iter()
            .any(|record| record.display_id == "display-1")
    );
    assert!(
        records
            .iter()
            .any(|record| record.display_id == "display-2")
    );
}

#[test]
fn discovered_layout_bounds_persist_across_restart() {
    let _data = TestDataDir::new();
    let now = Utc.with_ymd_and_hms(2026, 10, 25, 15, 30, 0).unwrap();
    let game = sunday_game("discovered-persist-game", "BAL", "KC");
    let discovered = discovered_candidate(&game, 0, "https://example.invalid/persist-feed");
    let stream_id = discovered.id.clone();
    let mut candidate =
        stream_hub_shell::discovered_to_candidates(&[discovered], std::slice::from_ref(&game))
            .into_iter()
            .next()
            .unwrap();
    candidate.player = Some("discovered-player".into());
    let assets = named_assets(&[("KC", "Kansas City Chiefs"), ("BAL", "Baltimore Ravens")]);
    let event = stream_hub_shell::board_events(std::slice::from_ref(&game), &[], &assets, now)
        .into_iter()
        .next()
        .unwrap();
    let mut fixture =
        shell_app::test_support::Fixture::new(vec![game], config::ViewMode::Board).with_clock(now);
    fixture.assets = assets;
    fixture.candidates = vec![candidate];
    fixture.warm_records = vec![fixture_warm_record(&event.event_key, now, WarmState::Fresh)];
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();

    harness
        .get_by_label(format!("Watch {}", event.label).as_str())
        .click();
    harness.run();

    for _ in 0..50 {
        let persisted = stream_hub_core::layout::load_state().is_ok_and(|saved| {
            saved
                .records
                .iter()
                .any(|record| record.stream_id == stream_id)
        });
        if persisted {
            break;
        }
        harness.run();
        std::thread::sleep(Duration::from_millis(10));
    }
    let saved = stream_hub_core::layout::load_state().unwrap();
    let saved_record = saved
        .records
        .iter()
        .find(|record| record.stream_id == stream_id)
        .unwrap_or_else(|| {
            let path = stream_hub_core::layout::state_path();
            panic!(
                "layout record for {stream_id} was not persisted; status={:?}; path={:?}; exists={}; contents={:?}; live={:?}",
                app.status(),
                path,
                path.exists(),
                fs::read_to_string(&path).ok(),
                app.layout_records(),
            )
        });
    let live_record = app
        .layout_records()
        .into_iter()
        .find(|record| record.stream_id == stream_id)
        .unwrap();
    assert_eq!(saved_record.display_id, live_record.display_id);
    assert_eq!(saved_record.placement, live_record.placement);
}

#[test]
fn solve_check_opens_seed_url_and_reports_manual_flow() {
    let fixture = shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_session_panel(&mut harness);
    harness.get_by_label("Solve check").click();
    harness.run();

    let entry = AggregatorRegistry::seed().enabled().next().unwrap().clone();
    assert_eq!(app.opened_urls(), vec![entry.url]);
    assert!(app.status().contains("no automated solving"));
}

#[test]
fn i_solved_it_reveals_cookie_paste() {
    let fixture = shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_session_panel(&mut harness);
    harness.get_by_label("I solved it").click();
    harness.run();

    assert!(harness.query_by_label("Cookie header:").is_some());
    assert!(app.status().contains("paste the session cookie"));
    assert!(app.status().contains("No automated solving"));
}

#[test]
fn invalid_cookie_is_rejected_without_warming() {
    let _data = TestDataDir::new();
    let fixture = shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_session_panel(&mut harness);
    harness.get_by_label("I solved it").click();
    harness.run();
    fill_text(&mut harness, "Cookie header:", "not-a-cookie");
    harness.get_by_label("Save session").click();
    harness.run();

    assert!(app.status().contains("result=rejected"));
    assert!(app.warm_requests().is_empty());
}

#[test]
fn session_import_invalidates_warm_cache_and_retries() {
    let _data = TestDataDir::new();
    let now = Utc.with_ymd_and_hms(2026, 10, 25, 15, 30, 0).unwrap();
    let cache_record = fixture_warm_record("stale-event", now, WarmState::Fresh);
    warm_cache::write(
        &config::cache_dir(),
        vec![cache_record.clone()],
        now,
        &Default::default(),
    )
    .unwrap();
    let cache_path = warm_cache::cache_path(&config::cache_dir(), now);
    assert!(cache_path.exists());

    let mut fixture =
        shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List).with_clock(now);
    fixture
        .services
        .warm_runner
        .set_error(Some("retry paused".into()));
    fixture.warm_records = vec![cache_record];
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_session_panel(&mut harness);
    harness.get_by_label("I solved it").click();
    harness.run();
    fill_text(&mut harness, "Cookie header:", "cf_clearance=redacted123");
    harness.get_by_label("Save session").click();
    harness.run();

    assert!(!cache_path.exists());
    assert_eq!(app.warm_record_count(), 0);
    assert_eq!(app.warm_requests().len(), 1);
    assert_eq!(
        app.warm_requests()[0]
            .session_headers
            .get("nflbite-home")
            .map(String::as_str),
        Some("cf_clearance=redacted123")
    );
    assert_eq!(app.session_cookie_input(), "");
}

#[test]
fn session_import_can_unblock_discovered_stream() {
    let _data = TestDataDir::new();
    let game = sunday_game("session-unblock-game", "BAL", "KC");
    let discovered = discovered_candidate(&game, 0, "https://example.invalid/session-feed");
    let url = discovered.url.clone();
    let fixture = shell_app::test_support::Fixture::new(vec![game], config::ViewMode::List)
        .with_warm_outcome(warm_outcome(vec![discovered]));
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_session_panel(&mut harness);
    harness.get_by_label("I solved it").click();
    harness.run();
    fill_text(&mut harness, "Cookie header:", "cf_clearance=redacted123");
    harness.get_by_label("Save session").click();
    harness.run();

    for _ in 0..20 {
        harness.run();
        if app.candidate_ids().iter().any(|id| id == "discovered-0") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.candidate_ids().iter().any(|id| id == "discovered-0"));

    harness.get_by_label("Watch").click();
    harness.run();

    let attempts = app.launcher_attempts();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].url, url);
}

#[test]
fn session_cookie_value_is_never_rendered() {
    let _data = TestDataDir::new();
    let cookie = "cf_clearance=secretcookie123";
    let fixture = shell_app::test_support::Fixture::new(Vec::new(), config::ViewMode::List);
    let (mut harness, app) = harness_for_app(fixture, egui::vec2(1200.0, 1200.0));
    harness.run();
    open_session_panel(&mut harness);
    harness.get_by_label("I solved it").click();
    harness.run();
    fill_text(&mut harness, "Cookie header:", cookie);
    harness.get_by_label("Save session").click();
    harness.run();

    let rendered = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::epaint::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        rendered
            .iter()
            .all(|text| !text.contains("secretcookie123"))
    );
    assert_eq!(app.session_cookie_input(), "");
}
