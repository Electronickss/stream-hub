use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use chrono_tz::America::Chicago;
use chrono_tz::US::Pacific;
use flate2::Compression;
use flate2::write::GzEncoder;
use stream_hub_core::aggregator::{
    self, AggregatorError, AggregatorKind, AggregatorRegistry, UnsupportedReason,
};
use stream_hub_core::config::{
    self, Config, ConfigError, LeagueFilter, PlayerCommand, PlayerConfig, ScheduleConfig,
    SourceConfig, ViewMode,
};
use stream_hub_core::discovery::{
    self, DiscoveryHttpClient, DiscoveryHttpResponse, FetchError, FetchHeader, FetchHeaderName,
    FetchRequest, FetchResponse,
};
use stream_hub_core::layout::{
    self, Display, LayoutMode, LayoutRecord, LayoutState, PlacementStatus, Rect, WindowBackendKind,
};
use stream_hub_core::playback::{self, LaunchRequest, PlayerManager};
use stream_hub_core::reports::{self, PresetTestReport, TestResult};
use stream_hub_core::research_targets;
use stream_hub_core::resolver::{
    self, AllowedHeader, CandidateKind, ContractError, DiscoveredCandidate, DiscoveryLimits,
    EventKind, LaunchContract, LaunchHeader, RankReason,
};
use stream_hub_core::schedule::{
    self, CacheState, CfbScheduleProvider, NflScheduleProvider, ReqwestScheduleHttpClient,
    ScheduleError, ScheduleHttpClient, ScheduleHttpResponse, ScheduleProvider,
};
use stream_hub_core::session::{self, SessionError, SessionKey, SessionStore};
use stream_hub_core::site_profile::{self, SiteVerdict};
use stream_hub_core::source::{self, CandidateHealth, STREAM_URL_SENTINEL};
use stream_hub_core::team_assets::{
    self, ReqwestTeamAssetsHttpClient, TeamAsset, TeamAssetHttpResponse, TeamAssets,
    TeamAssetsError, TeamAssetsHttpClient,
};
use stream_hub_core::warm_cache::{self, CacheLimits, ClickAction, WarmRecord, WarmState};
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
        lookahead_days: 7,
        league_filter: LeagueFilter::Both,
        max_staleness_hours: 48,
        timeout_seconds: 5,
        max_response_bytes: 16 * 1024 * 1024,
    }
}

fn gzip_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn http_response_bytes(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

async fn spawn_byte_server(
    connections: usize,
    responder: impl Fn(String) -> Vec<u8> + Send + Sync + 'static,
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
            socket.write_all(&response).await.unwrap();
            let _ = socket.shutdown().await;
        }
    });
    (format!("http://{address}/cfb-schedule.csv.gz"), handle)
}

#[derive(Clone)]
struct FakeScheduleClient {
    responses: Arc<Mutex<VecDeque<Result<ScheduleHttpResponse, ScheduleError>>>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl FakeScheduleClient {
    fn new(responses: Vec<Result<ScheduleHttpResponse, ScheduleError>>) -> Self {
        Self {
            responses: Arc::new(Mutex::new(responses.into())),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl ScheduleHttpClient for FakeScheduleClient {
    async fn get(
        &self,
        url: &str,
        _etag: Option<&str>,
        _last_modified: Option<&str>,
        _max_bytes: u64,
    ) -> Result<ScheduleHttpResponse, ScheduleError> {
        self.calls.lock().unwrap().push(url.to_owned());
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(ScheduleError::Unavailable))
    }
}

fn schedule_body(body: &str) -> Result<ScheduleHttpResponse, ScheduleError> {
    Ok(ScheduleHttpResponse {
        status: 200,
        body: body.as_bytes().to_vec(),
        etag: None,
        last_modified: None,
    })
}

const NFL_CSV: &str = "game_id,season,game_type,week,gameday,gametime,home_team,away_team\n2026_01_KC_BAL,2026,REG,1,2026-09-10,20:20,KC,BAL\n";
const CFB_CSV: &str = "game_id,season,week,season_type,start_date,home_team,home_abbreviation,away_team,away_abbreviation\n401,2026,1,regular,2026-09-05T16:00:00.000Z,Alabama,ALA,East Carolina,ECU\n";

type AssetCall = (String, Option<String>, Option<String>);

#[derive(Clone)]
struct FakeTeamAssetsClient {
    responses: Arc<Mutex<VecDeque<Result<TeamAssetHttpResponse, String>>>>,
    calls: Arc<Mutex<Vec<AssetCall>>>,
}

impl FakeTeamAssetsClient {
    fn new(responses: Vec<Result<TeamAssetHttpResponse, String>>) -> Self {
        Self {
            responses: Arc::new(Mutex::new(responses.into())),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn calls_with_validators(&self) -> Vec<AssetCall> {
        self.calls.lock().unwrap().clone()
    }
}

impl TeamAssetsHttpClient for FakeTeamAssetsClient {
    async fn get(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
        _max_bytes: u64,
    ) -> Result<TeamAssetHttpResponse, TeamAssetsError> {
        self.calls.lock().unwrap().push((
            url.to_owned(),
            etag.map(str::to_owned),
            last_modified.map(str::to_owned),
        ));
        match self.responses.lock().unwrap().pop_front() {
            Some(Ok(response)) => Ok(response),
            Some(Err(error)) => Err(TeamAssetsError::InvalidUrl(error)),
            None => Err(TeamAssetsError::Status { status: 503 }),
        }
    }
}

#[derive(Clone)]
struct ConcurrencyTeamAssetsClient {
    csv: Arc<Vec<u8>>,
    active: Arc<AtomicUsize>,
    maximum: Arc<AtomicUsize>,
}

impl ConcurrencyTeamAssetsClient {
    fn new(csv: Vec<u8>) -> Self {
        Self {
            csv: Arc::new(csv),
            active: Arc::new(AtomicUsize::new(0)),
            maximum: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn maximum(&self) -> usize {
        self.maximum.load(Ordering::SeqCst)
    }
}

impl TeamAssetsHttpClient for ConcurrencyTeamAssetsClient {
    async fn get(
        &self,
        url: &str,
        _etag: Option<&str>,
        _last_modified: Option<&str>,
        _max_bytes: u64,
    ) -> Result<TeamAssetHttpResponse, TeamAssetsError> {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.maximum.fetch_max(active, Ordering::SeqCst);
        tokio::time::sleep(StdDuration::from_millis(20)).await;
        self.active.fetch_sub(1, Ordering::SeqCst);
        if url.ends_with("teams.csv") {
            Ok(asset_response(&self.csv, None))
        } else {
            Ok(asset_response(b"image", None))
        }
    }
}

fn asset_response(body: &[u8], etag: Option<&str>) -> TeamAssetHttpResponse {
    TeamAssetHttpResponse {
        status: 200,
        body: body.to_vec(),
        etag: etag.map(str::to_owned),
        last_modified: None,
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
fn cfb_fixture_maps_release_columns() {
    let games = schedule::parse_cfbfastr_schedule_for_season(CFB_CSV.as_bytes(), 2026).unwrap();
    assert_eq!(games.len(), 1);
    let game = &games[0];
    assert_eq!(game.league, "cfb");
    assert_eq!(game.game_type, "REG");
    assert_eq!(game.week, 1);
    assert_eq!(game.home_team, "ALA");
    assert_eq!(game.away_team, "ECU");
    assert_eq!(
        game.kickoff_utc,
        Utc.with_ymd_and_hms(2026, 9, 5, 16, 0, 0).unwrap()
    );
    assert_eq!(game.gameday, NaiveDate::from_ymd_opt(2026, 9, 5).unwrap());
}

#[test]
fn cfb_parser_uses_team_name_when_abbreviation_missing() {
    let csv = "game_id,season,week,season_type,start_date,home_team,home_abbreviation,away_team,away_abbreviation\n401,2026,1,regular,2026-09-05T16:00:00.000Z,Alabama,,East Carolina,NA\n";
    let games = schedule::parse_cfbfastr_schedule_for_season(csv.as_bytes(), 2026).unwrap();
    assert_eq!(games[0].home_team, "Alabama");
    assert_eq!(games[0].away_team, "East Carolina");
}

#[test]
fn cfb_parser_skips_other_seasons_and_missing_kickoff() {
    let csv = "game_id,season,week,season_type,start_date,home_team,home_abbreviation,away_team,away_abbreviation\n1,2025,1,regular,2025-08-30T16:00:00.000Z,Old,OLD,Game,GAM\n2,2026,1,regular,,TBD,TBD,TBD,TBD\n3,2026,1,regular,2026-09-05T16:00:00.000Z,Alabama,ALA,East Carolina,ECU\n";
    let games = schedule::parse_cfbfastr_schedule_for_season(csv.as_bytes(), 2026).unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].game_id, "3");
}

#[tokio::test]
async fn cfb_fetch_reads_gzip_and_caches() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let compressed = gzip_bytes(CFB_CSV.as_bytes());
    let (url, server) = spawn_byte_server(2, move |request| {
        if request.to_lowercase().contains("if-none-match: \"cfb1\"") {
            http_response_bytes("304 Not Modified", "", b"")
        } else {
            http_response_bytes("200 OK", "ETag: \"cfb1\"\r\n", &compressed)
        }
    })
    .await;
    let http = ReqwestScheduleHttpClient::new(std::time::Duration::from_secs(5)).unwrap();
    let provider = CfbScheduleProvider::new(url, http, config::cache_dir(), schedule_settings());
    let first = provider.fetch_season(2026).await.unwrap();
    assert_eq!(first.games.len(), 1);
    assert_eq!(first.games[0].league, "cfb");
    assert!(!first.served_from_cache);
    assert!(schedule::cfb_cache_path_for_season(&config::cache_dir(), 2026).exists());
    let second = provider.fetch_season(2026).await.unwrap();
    assert_eq!(second.games.len(), 1);
    assert!(second.served_from_cache);
    server.await.unwrap();
    clear_data_root();
}

#[tokio::test]
async fn cfb_oversized_decompression_is_bounded() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let compressed = gzip_bytes(&vec![b'x'; 4096]);
    let (url, server) =
        spawn_byte_server(1, move |_| http_response_bytes("200 OK", "", &compressed)).await;
    let http = ReqwestScheduleHttpClient::new(std::time::Duration::from_secs(5)).unwrap();
    let settings = ScheduleConfig {
        max_response_bytes: 128,
        ..schedule_settings()
    };
    let provider = CfbScheduleProvider::new(url, http, config::cache_dir(), settings);
    let error = provider.fetch_season(2026).await.unwrap_err();
    assert!(matches!(error, ScheduleError::ResponseTooLarge { .. }));
    server.await.unwrap();
    clear_data_root();
}

#[test]
fn default_cfb_schedule_url_uses_sportsdataverse_release() {
    let url = schedule::default_cfb_schedule_url();
    assert!(url.contains("sportsdataverse-data"));
    assert!(url.contains("cfb_schedules_{season}.csv.gz"));
}

#[test]
fn league_filter_defaults_to_both() {
    assert_eq!(ScheduleConfig::default().league_filter, LeagueFilter::Both);
    assert_eq!(LeagueFilter::parse("NFL"), Some(LeagueFilter::Nfl));
    assert_eq!(LeagueFilter::parse("cfb"), Some(LeagueFilter::Cfb));
    assert_eq!(LeagueFilter::parse("both"), Some(LeagueFilter::Both));
    assert_eq!(LeagueFilter::parse("nope"), None);
    assert!(LeagueFilter::Both.includes("cfb"));
    assert!(!LeagueFilter::Cfb.includes("nfl"));
}

#[tokio::test]
async fn uppercase_league_filter_is_normalized() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let path = config::config_path();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "version: 1\nschedule:\n  league_filter: CFB\n").unwrap();
    let (loaded, warnings) = config::load().unwrap();
    assert_eq!(loaded.schedule.league_filter, LeagueFilter::Cfb);
    assert!(
        !warnings
            .iter()
            .any(|warning| warning.contains("invalid schedule.league_filter")),
        "{warnings:?}"
    );
    clear_data_root();
}

#[tokio::test]
async fn corrupt_league_filter_falls_back_to_both() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let path = config::config_path();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "version: 1\nschedule:\n  league_filter: nonsense\n").unwrap();
    let (loaded, warnings) = config::load().unwrap();
    assert_eq!(loaded.schedule.league_filter, LeagueFilter::Both);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("invalid schedule.league_filter"))
    );
    clear_data_root();
}

fn snapshot_with(
    games: Vec<schedule::Game>,
    cache_state: CacheState,
    fetched_at: DateTime<Utc>,
) -> schedule::ScheduleSnapshot {
    schedule::ScheduleSnapshot {
        games,
        fetched_at,
        cache_state,
        served_from_cache: cache_state != CacheState::Fresh,
    }
}

#[test]
fn merge_snapshots_sorts_and_marks_stale() {
    let early = schedule::Game {
        league: "cfb".into(),
        season: 2026,
        game_type: "REG".into(),
        week: 1,
        gameday: NaiveDate::from_ymd_opt(2026, 9, 5).unwrap(),
        kickoff_utc: Utc.with_ymd_and_hms(2026, 9, 5, 16, 0, 0).unwrap(),
        home_team: "ALA".into(),
        away_team: "ECU".into(),
        game_id: "cfb-1".into(),
    };
    let late = schedule::Game {
        kickoff_utc: Utc.with_ymd_and_hms(2026, 9, 11, 0, 20, 0).unwrap(),
        gameday: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        game_id: "nfl-1".into(),
        league: "nfl".into(),
        ..early.clone()
    };
    let older = Utc.with_ymd_and_hms(2026, 9, 1, 0, 0, 0).unwrap();
    let newer = Utc.with_ymd_and_hms(2026, 9, 2, 0, 0, 0).unwrap();
    let merged = schedule::merge_snapshots(
        snapshot_with(vec![late], CacheState::Stale, older),
        snapshot_with(vec![early], CacheState::Fresh, newer),
    );
    assert_eq!(merged.games[0].game_id, "cfb-1");
    assert_eq!(merged.games[1].game_id, "nfl-1");
    assert_eq!(merged.cache_state, CacheState::Stale);
    assert_eq!(merged.fetched_at, older);
    assert!(merged.served_from_cache);
}

#[tokio::test]
async fn league_filter_selects_providers() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());

    let nfl_client = FakeScheduleClient::new(vec![schedule_body(NFL_CSV)]);
    let cfb_client = FakeScheduleClient::new(vec![schedule_body(CFB_CSV)]);
    let nfl = NflScheduleProvider::new(
        "https://nfl.test/schedule.csv",
        nfl_client.clone(),
        config::cache_dir(),
        schedule_settings(),
    );
    let cfb = CfbScheduleProvider::new(
        "https://cfb.test/{season}.csv.gz",
        cfb_client.clone(),
        config::cache_dir(),
        schedule_settings(),
    );
    let nfl_only = schedule::fetch_league_schedule(LeagueFilter::Nfl, 2026, &nfl, &cfb)
        .await
        .unwrap();
    assert_eq!(nfl_only.snapshot.games.len(), 1);
    assert_eq!(nfl_only.snapshot.games[0].league, "nfl");
    assert!(cfb_client.calls().is_empty());

    let nfl_client = FakeScheduleClient::new(vec![schedule_body(NFL_CSV)]);
    let cfb_client = FakeScheduleClient::new(vec![schedule_body(CFB_CSV)]);
    let nfl = NflScheduleProvider::new(
        "https://nfl.test/schedule.csv",
        nfl_client.clone(),
        config::cache_dir(),
        schedule_settings(),
    );
    let cfb = CfbScheduleProvider::new(
        "https://cfb.test/{season}.csv.gz",
        cfb_client.clone(),
        config::cache_dir(),
        schedule_settings(),
    );
    let cfb_only = schedule::fetch_league_schedule(LeagueFilter::Cfb, 2026, &nfl, &cfb)
        .await
        .unwrap();
    assert_eq!(cfb_only.snapshot.games.len(), 1);
    assert_eq!(cfb_only.snapshot.games[0].league, "cfb");
    assert!(nfl_client.calls().is_empty());

    let nfl_client = FakeScheduleClient::new(vec![schedule_body(NFL_CSV)]);
    let cfb_client = FakeScheduleClient::new(vec![schedule_body(CFB_CSV)]);
    let nfl = NflScheduleProvider::new(
        "https://nfl.test/schedule.csv",
        nfl_client.clone(),
        config::cache_dir(),
        schedule_settings(),
    );
    let cfb = CfbScheduleProvider::new(
        "https://cfb.test/{season}.csv.gz",
        cfb_client.clone(),
        config::cache_dir(),
        schedule_settings(),
    );
    let both = schedule::fetch_league_schedule(LeagueFilter::Both, 2026, &nfl, &cfb)
        .await
        .unwrap();
    assert_eq!(both.snapshot.games.len(), 2);
    assert_eq!(both.snapshot.games[0].league, "cfb");
    assert_eq!(both.snapshot.games[1].league, "nfl");
    clear_data_root();
}

#[tokio::test]
async fn lazy_league_selection_skips_unused_provider_builder() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let nfl_client = FakeScheduleClient::new(vec![schedule_body(NFL_CSV)]);
    let result = schedule::fetch_league_schedule_lazy(
        LeagueFilter::Nfl,
        2026,
        || {
            Ok(NflScheduleProvider::new(
                "https://nfl.test/schedule.csv",
                nfl_client.clone(),
                config::cache_dir(),
                schedule_settings(),
            ))
        },
        || -> Result<CfbScheduleProvider<FakeScheduleClient>, ScheduleError> {
            Err(ScheduleError::Unavailable)
        },
    )
    .await
    .unwrap();
    assert_eq!(result.snapshot.games.len(), 1);
    assert_eq!(result.snapshot.games[0].league, "nfl");
    assert!(result.warnings.is_empty());
    clear_data_root();
}

#[tokio::test]
async fn partial_availability_returns_surviving_league_with_warning() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let nfl_client = FakeScheduleClient::new(vec![schedule_body(NFL_CSV)]);
    let cfb_client = FakeScheduleClient::new(vec![Err(ScheduleError::Status { status: 503 })]);
    let nfl = NflScheduleProvider::new(
        "https://nfl.test/schedule.csv",
        nfl_client,
        config::cache_dir(),
        schedule_settings(),
    );
    let cfb = CfbScheduleProvider::new(
        "https://cfb.test/{season}.csv.gz",
        cfb_client,
        config::cache_dir(),
        schedule_settings(),
    );
    let result = schedule::fetch_league_schedule(LeagueFilter::Both, 2026, &nfl, &cfb)
        .await
        .unwrap();
    assert_eq!(result.snapshot.games.len(), 1);
    assert_eq!(result.snapshot.games[0].league, "nfl");
    assert!(
        result
            .warnings
            .iter()
            .any(|warning| warning.contains("college football schedule unavailable"))
    );
    clear_data_root();
}

#[tokio::test]
async fn partial_cfb_availability_returns_nfl_with_warning() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let nfl_client = FakeScheduleClient::new(vec![Err(ScheduleError::Status { status: 503 })]);
    let cfb_client = FakeScheduleClient::new(vec![schedule_body(CFB_CSV)]);
    let nfl = NflScheduleProvider::new(
        "https://nfl.test/schedule.csv",
        nfl_client,
        config::cache_dir(),
        schedule_settings(),
    );
    let cfb = CfbScheduleProvider::new(
        "https://cfb.test/{season}.csv.gz",
        cfb_client,
        config::cache_dir(),
        schedule_settings(),
    );
    let result = schedule::fetch_league_schedule(LeagueFilter::Both, 2026, &nfl, &cfb)
        .await
        .unwrap();
    assert_eq!(result.snapshot.games.len(), 1);
    assert_eq!(result.snapshot.games[0].league, "cfb");
    assert!(
        result
            .warnings
            .iter()
            .any(|warning| warning.contains("NFL schedule unavailable"))
    );
    clear_data_root();
}

#[tokio::test]
async fn both_leagues_failing_is_typed_error() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let nfl_client = FakeScheduleClient::new(vec![Err(ScheduleError::Status { status: 503 })]);
    let cfb_client = FakeScheduleClient::new(vec![Err(ScheduleError::Status { status: 502 })]);
    let nfl = NflScheduleProvider::new(
        "https://nfl.test/schedule.csv",
        nfl_client,
        config::cache_dir(),
        schedule_settings(),
    );
    let cfb = CfbScheduleProvider::new(
        "https://cfb.test/{season}.csv.gz",
        cfb_client,
        config::cache_dir(),
        schedule_settings(),
    );
    let error = schedule::fetch_league_schedule(LeagueFilter::Both, 2026, &nfl, &cfb)
        .await
        .unwrap_err();
    assert!(matches!(error, ScheduleError::AllLeaguesUnavailable { .. }));
    clear_data_root();
}

// Value: protects=CFB season URL substitutes {season} before fetch; fails_when=season_url stops replacing the template; why_new=default_cfb test only checks the template exists; seam=none; no_claim=real release HTTP (fake client)
#[tokio::test]
async fn cfb_provider_substitutes_requested_season_in_url() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let cfb_client = FakeScheduleClient::new(vec![schedule_body(CFB_CSV)]);
    let cfb = CfbScheduleProvider::new(
        "https://cfb.test/cfb_schedules_{season}.csv.gz",
        cfb_client.clone(),
        config::cache_dir(),
        schedule_settings(),
    );
    cfb.fetch_season(2026).await.unwrap();
    assert_eq!(
        cfb_client.calls(),
        vec!["https://cfb.test/cfb_schedules_2026.csv.gz".to_string()]
    );
    clear_data_root();
}

// Value: protects=merge_snapshots marks both-fresh Fresh and both-uncached Uncached with served_from_cache union; fails_when=cache_state precedence collapses or OR inverts; why_new=merge test covers only the Stale branch; seam=none; no_claim=none beyond protects
#[test]
fn merge_snapshots_marks_fresh_and_uncached() {
    let game = schedule::Game {
        league: "nfl".into(),
        season: 2026,
        game_type: "REG".into(),
        week: 1,
        gameday: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        kickoff_utc: Utc.with_ymd_and_hms(2026, 9, 10, 0, 20, 0).unwrap(),
        home_team: "KC".into(),
        away_team: "BAL".into(),
        game_id: "nfl-fresh".into(),
    };
    let older = Utc.with_ymd_and_hms(2026, 9, 1, 0, 0, 0).unwrap();
    let newer = Utc.with_ymd_and_hms(2026, 9, 2, 0, 0, 0).unwrap();
    let fresh = schedule::merge_snapshots(
        schedule::ScheduleSnapshot {
            games: vec![game],
            fetched_at: older,
            cache_state: CacheState::Fresh,
            served_from_cache: false,
        },
        schedule::ScheduleSnapshot {
            games: Vec::new(),
            fetched_at: newer,
            cache_state: CacheState::Fresh,
            served_from_cache: false,
        },
    );
    assert_eq!(fresh.cache_state, CacheState::Fresh);
    assert!(!fresh.served_from_cache);
    assert_eq!(fresh.fetched_at, older);

    let uncached = schedule::merge_snapshots(
        schedule::ScheduleSnapshot {
            games: Vec::new(),
            fetched_at: older,
            cache_state: CacheState::Uncached,
            served_from_cache: false,
        },
        schedule::ScheduleSnapshot {
            games: Vec::new(),
            fetched_at: newer,
            cache_state: CacheState::Uncached,
            served_from_cache: false,
        },
    );
    assert_eq!(uncached.cache_state, CacheState::Uncached);
    assert!(!uncached.served_from_cache);
}

// Value: protects=cfb_game_type maps postseason/playoff to POST and unknown types uppercased; fails_when=season_type match loses POST arms or downcases; why_new=fixture test only covers regular; seam=none; no_claim=upstream label set (fixture only)
#[test]
fn cfb_game_type_maps_postseason_and_unknown() {
    let csv = "game_id,season,week,season_type,start_date,home_team,home_abbreviation,away_team,away_abbreviation\n1,2026,1,postseason,2026-01-01T17:00:00.000Z,Alabama,ALA,Georgia,UGA\n2,2026,1,playoff,2026-01-08T17:00:00.000Z,Ohio State,OSU,Texas,TEX\n3,2026,1,bowl,2026-12-20T17:00:00.000Z,LSU,LSU,Clemson,CLE\n";
    let games = schedule::parse_cfbfastr_schedule_for_season(csv.as_bytes(), 2026).unwrap();
    assert_eq!(games.len(), 3);
    assert_eq!(games[0].game_type, "POST");
    assert_eq!(games[1].game_type, "POST");
    assert_eq!(games[2].game_type, "BOWL");
}

// Value: protects=CFB provider serves stale cache when the source errors; fails_when=cache fallback or age-based Stale classification breaks; why_new=CFB provider is new and stale test covers NFL only; seam=none; no_claim=live release outage (local 503 server)
#[tokio::test]
async fn cfb_stale_cache_is_served_when_source_fails() {
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let cached_games =
        schedule::parse_cfbfastr_schedule_for_season(CFB_CSV.as_bytes(), 2026).unwrap();
    let cache_path = schedule::cfb_cache_path_for_season(&config::cache_dir(), 2026);
    fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
    let old = Utc::now() - chrono::Duration::hours(72);
    let entry = serde_json::json!({
        "fetched_at": old,
        "etag": null,
        "last_modified": null,
        "games": cached_games,
    });
    fs::write(&cache_path, serde_json::to_string(&entry).unwrap()).unwrap();
    let (url, server) =
        spawn_server(1, |_| http_response("503 Service Unavailable", "", "down")).await;
    let http = ReqwestScheduleHttpClient::new(std::time::Duration::from_secs(5)).unwrap();
    let provider = CfbScheduleProvider::new(url, http, config::cache_dir(), schedule_settings());
    let snapshot = provider.fetch_season(2026).await.unwrap();
    assert_eq!(snapshot.games.len(), 1);
    assert_eq!(snapshot.games[0].league, "cfb");
    assert_eq!(snapshot.cache_state, CacheState::Stale);
    assert!(snapshot.is_stale());
    server.await.unwrap();
    clear_data_root();
}

// Value: protects=CFB parser returns MissingColumn when a required header is absent; fails_when=schema guard removed or wrong column named; why_new=no test covers CFB header validation; seam=none; no_claim=current sportsdataverse schema (fixture only)
#[test]
fn cfb_parser_reports_missing_required_column() {
    let csv =
        "game_id,season,week,season_type,home_team,away_team\n1,2026,1,regular,Alabama,Georgia\n";
    let error = schedule::parse_cfbfastr_schedule_for_season(csv.as_bytes(), 2026).unwrap_err();
    match error {
        ScheduleError::MissingColumn { column } => assert_eq!(column, "start_date"),
        other => panic!("unexpected error: {other:?}"),
    }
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
        over_under: None,
        total: None,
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

#[cfg(unix)]
#[tokio::test]
async fn browser_handoff_does_not_finish_when_launcher_exits() {
    use std::os::unix::fs::PermissionsExt;
    let _guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let bin = temp.path().join("open");
    let marker = temp.path().join("browser-opened");
    fs::write(&bin, "#!/bin/sh\n: > \"$STREAM_HUB_TEST_MARKER\"\nexit 0\n").unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    let original_path = std::env::var("PATH").unwrap_or_default();
    unsafe {
        std::env::set_var("PATH", temp.path());
        std::env::set_var("STREAM_HUB_TEST_MARKER", &marker);
    }
    let mut commands = BTreeMap::new();
    commands.insert("browser".into(), PlayerCommand::new("open", ["{url}"]));
    let config = PlayerConfig {
        preferred: Some("browser".into()),
        commands,
    };
    let manager = PlayerManager::new(config);
    let launched = manager
        .launch(LaunchRequest::new(
            "game-one",
            "https://example.invalid/watch",
        ))
        .unwrap();
    for _ in 0..500 {
        if marker.exists() {
            break;
        }
        std::thread::sleep(StdDuration::from_millis(10));
    }
    std::thread::sleep(StdDuration::from_millis(100));
    let finished = manager.finished();
    let running = manager.running();
    let stopped = manager.stop("game-one");
    drop(manager);
    unsafe {
        std::env::set_var("PATH", original_path);
        std::env::remove_var("STREAM_HUB_TEST_MARKER");
    }
    clear_data_root();
    assert!(marker.exists());
    assert_eq!(launched.player, "browser");
    assert!(
        finished.is_empty(),
        "browser launcher exit must not end the stream"
    );
    assert_eq!(running, vec!["game-one".to_string()]);
    stopped.unwrap();
    assert!(!std::path::Path::new(&launched.endpoint).exists());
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
        over_under: None,
        total: None,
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

#[test]
fn config_defaults_include_view_and_assets() {
    let config = config::Config::default();
    assert_eq!(config.schedule.lookahead_days, 7);
    assert_eq!(config.view.mode, ViewMode::List);
    assert!(config.assets.enabled);
}

#[test]
fn existing_v1_config_still_loads() {
    let _guard = ENV_LOCK.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    fs::create_dir_all(config::config_dir()).unwrap();
    fs::write(
        config::config_path(),
        "version: 1\nplayer:\n  commands: {}\nsource:\n  path: null\nschedule:\n  max_staleness_hours: 48\n  timeout_seconds: 15\n  max_response_bytes: 16777216\nfeedback: null\n",
    )
    .unwrap();
    let (config, warnings) = config::load().unwrap();
    assert_eq!(config.version, 1);
    assert_eq!(config.schedule.lookahead_days, 7);
    assert_eq!(config.view.mode, ViewMode::List);
    assert!(config.assets.enabled);
    assert!(warnings.is_empty());
    clear_data_root();
}

#[test]
fn invalid_view_mode_falls_back_to_list() {
    let _guard = ENV_LOCK.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    fs::create_dir_all(config::config_dir()).unwrap();
    fs::write(config::config_path(), "version: 1\nview:\n  mode: bogus\n").unwrap();
    let (config, warnings) = config::load().unwrap();
    assert_eq!(config.view.mode, ViewMode::List);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("invalid view.mode"))
    );
    clear_data_root();
}

#[test]
fn invalid_lookahead_falls_back_to_default() {
    let _guard = ENV_LOCK.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    fs::create_dir_all(config::config_dir()).unwrap();
    fs::write(
        config::config_path(),
        "version: 1\nschedule:\n  lookahead_days: 99\n",
    )
    .unwrap();
    let (config, warnings) = config::load().unwrap();
    assert_eq!(config.schedule.lookahead_days, 7);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("invalid schedule.lookahead_days"))
    );
    clear_data_root();
}

fn lookahead_game(id: &str, day: NaiveDate) -> schedule::Game {
    schedule::Game {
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
    }
}

fn lookahead_ids(games: &[schedule::Game], now: chrono::DateTime<Utc>, days: u8) -> Vec<String> {
    schedule::games_in_lookahead(games, now, days)
        .into_iter()
        .map(|game| game.game_id)
        .collect()
}

#[test]
fn default_lookahead_is_seven_days() {
    let now = Utc::now();
    let today = now.with_timezone(&Local).date_naive();
    let games = vec![
        lookahead_game("past", today - chrono::Duration::days(1)),
        lookahead_game("today", today),
        lookahead_game("soon", today + chrono::Duration::days(5)),
        lookahead_game("later", today + chrono::Duration::days(8)),
    ];
    assert_eq!(
        lookahead_ids(&games, now, 7),
        vec!["today".to_owned(), "soon".to_owned()]
    );
}

#[test]
fn shorter_and_longer_lookahead_boundaries() {
    let now = Utc::now();
    let today = now.with_timezone(&Local).date_naive();
    let games = vec![
        lookahead_game("today", today),
        lookahead_game("day3", today + chrono::Duration::days(3)),
        lookahead_game("day8", today + chrono::Duration::days(8)),
        lookahead_game("day30", today + chrono::Duration::days(30)),
        lookahead_game("day31", today + chrono::Duration::days(31)),
    ];
    assert_eq!(lookahead_ids(&games, now, 1), vec!["today".to_owned()]);
    let long = lookahead_ids(&games, now, 30);
    assert!(long.contains(&"day30".to_owned()));
    assert!(!long.contains(&"day31".to_owned()));
}

#[test]
fn lookahead_uses_local_date_boundaries() {
    let today = Local::now().date_naive();
    let now = Local
        .from_local_datetime(&today.and_hms_opt(0, 15, 0).unwrap())
        .single()
        .unwrap()
        .with_timezone(&Utc);
    let early = schedule::Game {
        kickoff_utc: Local
            .from_local_datetime(&today.and_hms_opt(0, 30, 0).unwrap())
            .single()
            .unwrap()
            .with_timezone(&Utc),
        ..lookahead_game("early", today)
    };
    let late_yesterday = schedule::Game {
        kickoff_utc: Local
            .from_local_datetime(
                &(today - chrono::Duration::days(1))
                    .and_hms_opt(23, 30, 0)
                    .unwrap(),
            )
            .single()
            .unwrap()
            .with_timezone(&Utc),
        ..lookahead_game("late-yesterday", today - chrono::Duration::days(1))
    };
    assert_eq!(
        lookahead_ids(&[late_yesterday, early], now, 1),
        vec!["early".to_owned()]
    );
}

#[test]
fn team_asset_fixture_maps_nflverse_columns() {
    let (rows, warnings) =
        team_assets::parse_team_assets(&fs::read(fixture("team-assets.csv")).unwrap()).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].abbreviation, "KC");
    assert_eq!(rows[0].team_name, "Kansas City Chiefs");
    assert_eq!(rows[0].primary_color.as_deref(), Some("#e31837"));
    assert_eq!(rows[0].secondary_color.as_deref(), Some("#ffb612"));
    assert!(team_assets::is_allowed_asset_host(
        rows[0].logo_url.as_deref().unwrap()
    ));
    assert!(rows[0].wordmark_url.is_some());
}

#[test]
fn default_team_assets_url_points_to_pinned_nflverse_release() {
    let url = team_assets::default_team_assets_url();
    assert_eq!(
        url,
        "https://github.com/nflverse/nflverse-data/releases/download/teams/teams_colors_logos.csv"
    );
    assert!(url.starts_with("https://"));
    assert!(team_assets::is_allowed_asset_host(url));
}

#[test]
fn non_allowlisted_asset_host_is_ignored() {
    let (rows, warnings) =
        team_assets::parse_team_assets(&fs::read(fixture("team-assets-malformed.csv")).unwrap())
            .unwrap();
    let kc = rows.iter().find(|row| row.abbreviation == "KC").unwrap();
    assert!(kc.logo_url.is_none());
    assert!(kc.wordmark_url.is_none());
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("host is not allowed"))
    );
}

#[test]
fn malformed_asset_row_keeps_valid_teams() {
    let (rows, warnings) =
        team_assets::parse_team_assets(&fs::read(fixture("team-assets-malformed.csv")).unwrap())
            .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].abbreviation, "KC");
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("empty abbreviation"))
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("no valid primary color"))
    );
}

#[test]
fn non_image_asset_value_is_ignored() {
    let (rows, warnings) =
        team_assets::parse_team_assets(&fs::read(fixture("team-assets-no-image.csv")).unwrap())
            .unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].logo_url.is_none());
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("logo host is not allowed"))
    );
}

#[test]
fn asset_urls_never_become_playable_stream_candidates() {
    let (rows, _) =
        team_assets::parse_team_assets(&fs::read(fixture("team-assets.csv")).unwrap()).unwrap();
    let asset_urls: Vec<&str> = rows
        .iter()
        .flat_map(|row| [row.logo_url.as_deref(), row.wordmark_url.as_deref()])
        .flatten()
        .collect();
    assert_eq!(asset_urls.len(), 2);
    assert!(
        asset_urls
            .iter()
            .all(|url| team_assets::is_allowed_asset_host(url))
    );

    let load = source::load_file(&fixture("source-valid.yaml"), &SourceConfig::default()).unwrap();
    let candidate_urls: Vec<&str> = load
        .candidates
        .iter()
        .map(|candidate| candidate.url.as_str())
        .collect();
    assert!(asset_urls.iter().all(|url| !candidate_urls.contains(url)));
    assert!(load.candidates.iter().all(|candidate| !candidate.playable));
    assert!(
        load.candidates
            .iter()
            .all(|candidate| candidate.url == STREAM_URL_SENTINEL)
    );
    assert!(!source::contains_real_stream_url(
        &fs::read_to_string(fixture("source-valid.yaml")).unwrap()
    ));

    let mut warnings = Vec::new();
    let matched = source::match_candidates(load.candidates, &sample_games(), &mut warnings);
    assert!(warnings.is_empty());
    assert!(source::best_for_game(&matched, "2024_01_KC_BAL").is_none());

    let sentinel_assets = b"team_abbr,team_name,team_color,team_color2,team_logo_espn,team_wordmark\nKC,Chiefs,#e31837,#ffb612,REPLACE_WITH_STREAM_URL,REPLACE_WITH_STREAM_URL\n";
    let (sentinel_rows, sentinel_warnings) =
        team_assets::parse_team_assets(sentinel_assets).unwrap();
    assert_eq!(sentinel_rows[0].logo_url, None);
    assert_eq!(sentinel_rows[0].wordmark_url, None);
    assert!(
        sentinel_warnings
            .iter()
            .any(|warning| warning.contains("logo host is not allowed"))
    );
    assert!(
        sentinel_warnings
            .iter()
            .any(|warning| warning.contains("wordmark host is not allowed"))
    );
    assert!(!source::is_playable_url(STREAM_URL_SENTINEL));
}

#[test]
fn unknown_team_uses_neutral_fallback() {
    let assets = team_assets::TeamAssets {
        teams: BTreeMap::new(),
        fetched_at: Utc::now(),
        cache_state: CacheState::Fresh,
        served_from_cache: false,
        warnings: Vec::new(),
    };
    assert!(assets.get("XXX").is_none());
    assert!(assets.summary().contains("0 teams"));
}

#[tokio::test]
async fn asset_response_over_byte_limit_is_bounded() {
    let (url, handle) = spawn_server(1, |_| http_response("200", "", &"x".repeat(1024))).await;
    let client = ReqwestTeamAssetsHttpClient::new(StdDuration::from_secs(5)).unwrap();
    let error = client.get(&url, None, None, 32).await.unwrap_err();
    handle.await.unwrap();
    assert!(matches!(
        error,
        TeamAssetsError::ResponseTooLarge { limit: 32 }
    ));
}

#[tokio::test]
async fn team_asset_cache_written_to_app_dir() {
    let temp = tempfile::tempdir().unwrap();
    let csv = fs::read(fixture("team-assets.csv")).unwrap();
    let client = FakeTeamAssetsClient::new(vec![
        Ok(asset_response(&csv, Some("v1"))),
        Ok(asset_response(b"logo", None)),
        Ok(asset_response(b"wordmark", None)),
    ]);
    let provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client,
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let assets = provider.fetch().await.unwrap();
    assert_eq!(assets.teams.len(), 1);
    let team = assets.get("KC").unwrap();
    assert!(team.logo.as_ref().is_some_and(|path| path.exists()));
    assert!(team.wordmark.as_ref().is_some_and(|path| path.exists()));
    assert!(temp.path().join("team-assets/teams.json").exists());
    assert!(!assets.served_from_cache);
}

#[tokio::test]
async fn assets_join_by_abbreviation_not_name() {
    let temp = tempfile::tempdir().unwrap();
    let csv = fs::read(fixture("team-assets.csv")).unwrap();
    let client = FakeTeamAssetsClient::new(vec![
        Ok(asset_response(&csv, None)),
        Ok(asset_response(b"logo", None)),
        Ok(asset_response(b"wordmark", None)),
    ]);
    let provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client,
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let assets = provider.fetch().await.unwrap();
    assert!(assets.get("KC").is_some());
    assert!(assets.get("kc").is_some());
    assert!(assets.get("Kansas City Chiefs").is_none());
}

#[tokio::test]
async fn conditional_asset_get_reuses_cache() {
    let temp = tempfile::tempdir().unwrap();
    let csv = fs::read(fixture("team-assets.csv")).unwrap();
    let last_modified = "Wed, 21 Oct 2015 07:28:00 GMT";
    let client = FakeTeamAssetsClient::new(vec![
        Ok(TeamAssetHttpResponse {
            status: 200,
            body: csv,
            etag: Some("v1".to_owned()),
            last_modified: Some(last_modified.to_owned()),
        }),
        Ok(asset_response(b"logo", None)),
        Ok(asset_response(b"wordmark", None)),
        Ok(TeamAssetHttpResponse {
            status: 304,
            body: Vec::new(),
            etag: Some("v1".to_owned()),
            last_modified: Some(last_modified.to_owned()),
        }),
    ]);
    let provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client.clone(),
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let first = provider.fetch().await.unwrap();
    let second = provider.fetch().await.unwrap();
    assert_eq!(first.teams, second.teams);
    assert!(second.served_from_cache);
    let calls = client.calls_with_validators();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[3].0, "https://team-assets.invalid/teams.csv");
    assert_eq!(calls[0].1, None);
    assert_eq!(calls[0].2, None);
    assert_eq!(calls[3].1.as_deref(), Some("v1"));
    assert_eq!(calls[3].2.as_deref(), Some(last_modified));
}

#[tokio::test]
async fn conditional_asset_request_sends_validator_headers() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let requests = seen.clone();
    let last_modified = "Wed, 21 Oct 2015 07:28:00 GMT";
    let headers = format!("ETag: \"v1\"\r\nLast-Modified: {last_modified}\r\n");
    let (url, handle) = spawn_server(2, move |request| {
        requests.lock().unwrap().push(request.clone());
        if request.to_lowercase().contains("if-none-match: \"v1\"") {
            http_response("304 Not Modified", "", "")
        } else {
            http_response("200 OK", &headers, "team assets")
        }
    })
    .await;
    let client = ReqwestTeamAssetsHttpClient::new(StdDuration::from_secs(5)).unwrap();
    let first = client.get(&url, None, None, 1024).await.unwrap();
    let second = client
        .get(
            &url,
            first.etag.as_deref(),
            first.last_modified.as_deref(),
            1024,
        )
        .await
        .unwrap();
    handle.await.unwrap();
    assert_eq!(first.status, 200);
    assert_eq!(second.status, 304);
    assert_eq!(first.etag.as_deref(), Some("\"v1\""));
    assert_eq!(first.last_modified.as_deref(), Some(last_modified));
    let requests = seen.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let first_request = requests[0].to_lowercase();
    assert!(!first_request.contains("if-none-match:"));
    assert!(!first_request.contains("if-modified-since:"));
    let second_request = requests[1].to_lowercase();
    assert!(second_request.contains("if-none-match: \"v1\""));
    assert!(second_request.contains(&format!(
        "if-modified-since: {}",
        last_modified.to_lowercase()
    )));
}

#[tokio::test]
async fn stale_asset_cache_is_served_with_age() {
    let temp = tempfile::tempdir().unwrap();
    let cache_dir = temp.path().join("team-assets");
    fs::create_dir_all(&cache_dir).unwrap();
    let old = (Utc::now() - chrono::Duration::days(10)).to_rfc3339();
    let cache = serde_json::json!({
        "version": team_assets::CACHE_VERSION,
        "fetched_at": old,
        "etag": null,
        "last_modified": null,
        "teams": {
            "KC": {
                "abbreviation": "KC",
                "team_name": "Kansas City Chiefs",
                "primary_color": "#e31837",
                "secondary_color": "#ffb612",
                "logo": null,
                "wordmark": null
            }
        }
    });
    fs::write(cache_dir.join("teams.json"), cache.to_string()).unwrap();
    let client = FakeTeamAssetsClient::new(vec![Err("offline".to_owned())]);
    let provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client,
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let assets = provider.fetch().await.unwrap();
    assert!(assets.is_stale());
    assert!(assets.served_from_cache);
    assert!(assets.get("KC").is_some());
    assert!(
        assets
            .warnings
            .iter()
            .any(|warning| warning.contains("stale"))
    );
}

#[tokio::test]
async fn no_asset_cache_and_no_network_returns_text_fallback() {
    let temp = tempfile::tempdir().unwrap();
    let client = FakeTeamAssetsClient::new(vec![Err("offline".to_owned())]);
    let provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client,
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let assets = provider.fetch().await.unwrap();
    assert!(assets.teams.is_empty());
    assert_eq!(assets.cache_state, CacheState::Uncached);
    assert!(
        assets
            .warnings
            .iter()
            .any(|warning| warning.contains("abbreviations"))
    );
}

#[tokio::test]
async fn team_asset_images_download_concurrently_with_bounded_limit() {
    let temp = tempfile::tempdir().unwrap();
    let mut csv = String::from(
        "team_abbr,team_name,team_color,team_color2,team_logo_espn,team_logo_wikipedia,team_wordmark\n",
    );
    for index in 0..16 {
        csv.push_str(&format!(
            "T{index:02},Team {index},#112233,#445566,https://a.espncdn.com/{index}.png,,https://a.espncdn.com/{index}-wordmark.png\n"
        ));
    }
    let client = ConcurrencyTeamAssetsClient::new(csv.into_bytes());
    let provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client.clone(),
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let assets = provider.fetch().await.unwrap();
    assert_eq!(assets.teams.len(), 16);
    assert!(client.maximum() > 2, "downloads were not concurrent");
    assert!(client.maximum() <= 8, "download concurrency was unbounded");
}

#[test]
fn invalid_asset_config_sections_warn_and_use_defaults() {
    let _guard = ENV_LOCK.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    fs::create_dir_all(config::config_dir()).unwrap();
    fs::write(
        config::config_path(),
        "version: 1\nassets:\n  enabled: nonsense\nview: broken\n",
    )
    .unwrap();
    let (config, warnings) = config::load().unwrap();
    assert!(config.assets.enabled);
    assert_eq!(config.view.mode, ViewMode::List);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("invalid assets.enabled"))
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("replacing invalid \"view\" section"))
    );
    clear_data_root();
}

#[test]
fn validate_rejects_out_of_range_lookahead() {
    let mut config = config::Config::default();
    for days in [0, 31, 255] {
        config.schedule.lookahead_days = days;
        match config.validate() {
            Err(ConfigError::InvalidLookahead(found)) => assert_eq!(found, days),
            other => panic!("unexpected result: {other:?}"),
        }
    }
    config.schedule.lookahead_days = 30;
    assert!(config.validate().is_ok());
}

#[test]
fn team_asset_parse_reports_missing_column_and_empty_name() {
    let error = team_assets::parse_team_assets(b"team_abbr,team_name\nKC,Chiefs\n").unwrap_err();
    assert!(matches!(error, TeamAssetsError::MissingColumn { column } if column == "team_color"));
    let csv = b"team_abbr,team_name,team_color,team_color2,team_logo_espn\n,Broken,#abc,#ffffff,\nKC,,#abc,#000000,https://a.espncdn.com/k.png\n";
    let (rows, warnings) = team_assets::parse_team_assets(csv).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].abbreviation, "KC");
    assert_eq!(rows[0].primary_color.as_deref(), Some("#abc"));
    assert_eq!(rows[0].team_name, "KC");
    assert!(warnings.iter().any(|w| w.contains("empty abbreviation")));
    assert!(warnings.iter().any(|w| w.contains("has no name")));
}

#[tokio::test]
async fn conditional_asset_response_without_cache_is_error() {
    let temp = tempfile::tempdir().unwrap();
    let client = FakeTeamAssetsClient::new(vec![Ok(TeamAssetHttpResponse {
        status: 304,
        body: Vec::new(),
        etag: None,
        last_modified: None,
    })]);
    let provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client,
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let error = provider.fetch().await.unwrap_err();
    assert!(matches!(error, TeamAssetsError::CacheUnavailable));
}

#[tokio::test]
async fn asset_image_failures_become_warnings() {
    let csv = fs::read(fixture("team-assets.csv")).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let client = FakeTeamAssetsClient::new(vec![
        Ok(asset_response(&csv, None)),
        Ok(TeamAssetHttpResponse {
            status: 500,
            body: b"bad".to_vec(),
            etag: None,
            last_modified: None,
        }),
        Ok(asset_response(b"", None)),
    ]);
    let provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client,
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let assets = provider.fetch().await.unwrap();
    let team = assets.get("KC").unwrap();
    assert!(team.logo.is_none());
    assert!(team.wordmark.is_none());
    assert!(
        assets
            .warnings
            .iter()
            .any(|w| w.contains("was empty or unavailable"))
    );

    let temp2 = tempfile::tempdir().unwrap();
    let client2 = FakeTeamAssetsClient::new(vec![
        Ok(asset_response(&csv, None)),
        Err("offline".to_owned()),
        Err("offline".to_owned()),
    ]);
    let provider2 = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client2,
        temp2.path().to_path_buf(),
        schedule_settings(),
    );
    let assets2 = provider2.fetch().await.unwrap();
    assert!(
        assets2
            .warnings
            .iter()
            .any(|w| w.contains("could not cache"))
    );
}

#[tokio::test]
async fn asset_http_status_error_is_typed() {
    let (url, handle) =
        spawn_server(1, |_| http_response("503 Service Unavailable", "", "down")).await;
    let client = ReqwestTeamAssetsHttpClient::new(StdDuration::from_secs(5)).unwrap();
    let error = client.get(&url, None, None, 1024).await.unwrap_err();
    handle.await.unwrap();
    assert!(matches!(error, TeamAssetsError::Status { status: 503 }));
}

#[tokio::test]
async fn team_asset_redirect_cannot_escape_allowed_origin() {
    let (url, handle) = spawn_server(1, |_| {
        http_response("302 Found", "Location: http://localhost/secret\r\n", "")
    })
    .await;
    let origin = url
        .strip_prefix("http://")
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    let client = ReqwestTeamAssetsHttpClient::with_allowed_origins(
        StdDuration::from_secs(5),
        &[format!("http://{origin}")],
    )
    .unwrap();
    let error = client.get(&url, None, None, 1024).await.unwrap_err();
    handle.await.unwrap();
    assert!(
        matches!(error, TeamAssetsError::Status { status: 302 }),
        "redirect to a disallowed host must be stopped, got {error:?}"
    );
}

#[test]
fn github_release_asset_redirect_hosts_are_allowed() {
    for host in [
        "release-assets.githubusercontent.com",
        "objects.githubusercontent.com",
    ] {
        let url = format!("https://{host}/github-production-release-asset/asset");
        assert!(
            team_assets::is_allowed_asset_host(&url),
            "{host} must be allowlisted so github.com release assets can follow their redirect"
        );
    }
}

#[tokio::test]
async fn team_asset_redirect_to_allowed_origin_is_followed() {
    let (target_url, target_handle) = spawn_server(1, |_| http_response("200 OK", "", "png")).await;
    let location = target_url.replacen("127.0.0.1", "localhost", 1);
    let redirect_location = location.clone();
    let (url, handle) = spawn_server(1, move |_| {
        http_response(
            "302 Found",
            &format!("Location: {redirect_location}\r\n"),
            "",
        )
    })
    .await;
    let origin = |url: &str| {
        url.split_once("://")
            .unwrap()
            .1
            .split('/')
            .next()
            .unwrap()
            .split(':')
            .next()
            .unwrap()
            .to_owned()
    };
    let client = ReqwestTeamAssetsHttpClient::with_allowed_origins(
        StdDuration::from_secs(5),
        &[
            format!("http://{}", origin(&url)),
            format!("http://{}", origin(&location)),
        ],
    )
    .unwrap();
    let response = client.get(&url, None, None, 1024).await.unwrap();
    handle.await.unwrap();
    assert_eq!(
        response.status, 200,
        "an allowlisted redirect target must be followed, got status {}",
        response.status
    );
    assert_eq!(response.body, b"png");
    target_handle.await.unwrap();
}

#[tokio::test]
async fn versioned_team_asset_cache_rejects_missing_and_mismatched_schema() {
    let temp = tempfile::tempdir().unwrap();
    let csv = fs::read(fixture("team-assets.csv")).unwrap();
    let cache_dir = temp.path().join("team-assets");
    fs::create_dir_all(&cache_dir).unwrap();
    let cache_path = cache_dir.join("teams.json");
    let unversioned = serde_json::json!({
        "fetched_at": Utc::now().to_rfc3339(),
        "etag": "\"old\"",
        "last_modified": null,
        "teams": {
            "KC": {
                "abbreviation": "KC",
                "team_name": "Kansas City Chiefs",
                "primary_color": "#e31837",
                "secondary_color": "#ffb612",
                "logo": null,
                "wordmark": null
            }
        }
    });
    fs::write(&cache_path, unversioned.to_string()).unwrap();

    let client = FakeTeamAssetsClient::new(vec![
        Ok(asset_response(&csv, None)),
        Ok(asset_response(b"logo", None)),
        Ok(asset_response(b"wordmark", None)),
    ]);
    let provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client.clone(),
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let assets = provider.fetch().await.unwrap();
    assert!(assets.get("KC").is_some());
    let calls = client.calls_with_validators();
    assert_eq!(calls.len(), 3);
    assert!(
        calls[0].1.is_none(),
        "an unversioned cache must not supply conditional validators"
    );
    let written: serde_json::Value =
        serde_json::from_slice(&fs::read(&cache_path).unwrap()).unwrap();
    assert!(
        written
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .is_some_and(|version| version > 0),
        "a fetched cache must persist a positive schema version"
    );

    let mut mismatched = written.clone();
    mismatched["version"] = serde_json::json!(u64::MAX);
    fs::write(&cache_path, mismatched.to_string()).unwrap();
    let retry_client = FakeTeamAssetsClient::new(vec![
        Ok(asset_response(&csv, None)),
        Ok(asset_response(b"logo", None)),
        Ok(asset_response(b"wordmark", None)),
    ]);
    let retry_provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        retry_client.clone(),
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    retry_provider.fetch().await.unwrap();
    let retry_calls = retry_client.calls_with_validators();
    assert_eq!(retry_calls.len(), 3);
    assert!(
        retry_calls[0].1.is_none(),
        "a cache with a mismatched version must be refetched"
    );
}

#[tokio::test]
async fn duplicate_team_asset_rows_download_each_url_once() {
    let temp = tempfile::tempdir().unwrap();
    let logo_url = "https://a.espncdn.com/i/team/KC.png";
    let wordmark_url = "https://a.espncdn.com/i/team/KC-wordmark.png";
    let csv = format!(
        "team_abbr,team_name,team_color,team_color2,team_logo_espn,team_wordmark\nKC,Kansas City Chiefs,#e31837,#ffb612,{logo_url},{wordmark_url}\nKC,Kansas City Chiefs,#e31837,#ffb612,{logo_url},{wordmark_url}\n"
    );
    let client = FakeTeamAssetsClient::new(vec![
        Ok(asset_response(csv.as_bytes(), None)),
        Ok(asset_response(b"logo", None)),
        Ok(asset_response(b"wordmark", None)),
    ]);
    let provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        client.clone(),
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let assets = provider.fetch().await.unwrap();

    let calls = client.calls_with_validators();
    assert_eq!(
        calls.len(),
        3,
        "duplicate rows must not duplicate image jobs"
    );
    assert_eq!(
        calls.iter().filter(|call| call.0 == logo_url).count(),
        1,
        "each distinct logo URL must be downloaded once"
    );
    assert_eq!(
        calls.iter().filter(|call| call.0 == wordmark_url).count(),
        1,
        "each distinct wordmark URL must be downloaded once"
    );
    let team = assets.get("KC").unwrap();
    assert!(team.logo.as_ref().is_some_and(|path| path.exists()));
    assert!(team.wordmark.as_ref().is_some_and(|path| path.exists()));
}

#[tokio::test]
async fn failed_image_refresh_preserves_previous_good_paths() {
    let temp = tempfile::tempdir().unwrap();
    let csv = fs::read(fixture("team-assets.csv")).unwrap();
    let first_client = FakeTeamAssetsClient::new(vec![
        Ok(asset_response(&csv, None)),
        Ok(asset_response(b"logo", None)),
        Ok(asset_response(b"wordmark", None)),
    ]);
    let first_provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        first_client,
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let first = first_provider.fetch().await.unwrap();
    let logo_path = first.get("KC").unwrap().logo.clone().unwrap();
    assert!(logo_path.exists());

    let failing_client = FakeTeamAssetsClient::new(vec![
        Ok(asset_response(&csv, None)),
        Err("offline".to_owned()),
        Err("offline".to_owned()),
    ]);
    let failing_provider = team_assets::NflTeamAssetsProvider::new(
        "https://team-assets.invalid/teams.csv",
        failing_client,
        temp.path().to_path_buf(),
        schedule_settings(),
    );
    let refreshed = failing_provider.fetch().await.unwrap();
    assert_eq!(
        refreshed.get("KC").unwrap().logo.as_ref(),
        Some(&logo_path),
        "a failed image refresh must keep the last good cached path"
    );
    assert!(
        refreshed
            .warnings
            .iter()
            .any(|warning| warning.contains("could not cache KC logo"))
    );
}

#[test]
fn invalid_schedule_numeric_values_fall_back_to_defaults() {
    let _guard = ENV_LOCK.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    fs::create_dir_all(config::config_dir()).unwrap();
    fs::write(
        config::config_path(),
        "version: 1\nschedule:\n  timeout_seconds: 0\n  max_response_bytes: 0\n  max_staleness_hours: 0\n",
    )
    .unwrap();
    let (config, warnings) = config::load().unwrap();
    assert_eq!(config.schedule.timeout_seconds, 15);
    assert_eq!(config.schedule.max_response_bytes, 16 * 1024 * 1024);
    assert_eq!(config.schedule.max_staleness_hours, 48);
    for field in [
        "timeout_seconds",
        "max_response_bytes",
        "max_staleness_hours",
    ] {
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains(&format!("invalid schedule.{field}"))),
            "missing diagnostic for {field}: {warnings:?}"
        );
    }

    fs::write(
        config::config_path(),
        "version: 1\nschedule:\n  timeout_seconds: 18446744073709551615\n  max_response_bytes: 18446744073709551615\n  max_staleness_hours: 18446744073709551615\n",
    )
    .unwrap();
    let (huge, huge_warnings) = config::load().unwrap();
    assert_eq!(huge.schedule.timeout_seconds, 15);
    assert_eq!(huge.schedule.max_response_bytes, 16 * 1024 * 1024);
    assert_eq!(huge.schedule.max_staleness_hours, 48);
    assert_eq!(huge_warnings.len(), 3, "every field needs a diagnostic");
    clear_data_root();
}

#[test]
fn team_asset_rows_are_bounded() {
    let mut csv =
        String::from("team_abbr,team_name,team_color,team_color2,team_logo_espn,team_wordmark\n");
    for index in 0..130 {
        csv.push_str(&format!(
            "T{index:03},Team {index},#112233,#445566,https://a.espncdn.com/{index}.png,\n"
        ));
    }
    let (rows, warnings) = team_assets::parse_team_assets(csv.as_bytes()).unwrap();
    assert_eq!(rows.len(), 128, "the team row cap must be enforced");
    assert!(
        warnings.iter().any(|warning| {
            warning.contains("128") && warning.contains("ignoring team row 130")
        }),
        "rows past the cap need an actionable warning: {warnings:?}"
    );
}

fn fetch_response(status: u16, body: &str, mime: &str) -> FetchResponse {
    let mut headers = BTreeMap::new();
    headers.insert("content-type".to_owned(), mime.to_owned());
    FetchResponse {
        status,
        body: body.as_bytes().to_vec(),
        content_type: Some(mime.to_owned()),
        headers,
    }
}

fn sample_assets(now: DateTime<Utc>) -> TeamAssets {
    let mut teams = BTreeMap::new();
    teams.insert(
        "SF".to_owned(),
        TeamAsset {
            abbreviation: "SF".to_owned(),
            team_name: "San Francisco 49ers".to_owned(),
            primary_color: None,
            secondary_color: None,
            logo: None,
            wordmark: None,
        },
    );
    teams.insert(
        "NYG".to_owned(),
        TeamAsset {
            abbreviation: "NYG".to_owned(),
            team_name: "New York Giants".to_owned(),
            primary_color: None,
            secondary_color: None,
            logo: None,
            wordmark: None,
        },
    );
    TeamAssets {
        teams,
        fetched_at: now,
        cache_state: CacheState::Fresh,
        served_from_cache: false,
        warnings: Vec::new(),
    }
}

fn sample_discovered(
    id: &str,
    event_key: &str,
    url: &str,
    kind: CandidateKind,
    health: CandidateHealth,
    rank: u32,
    order: usize,
) -> DiscoveredCandidate {
    DiscoveredCandidate {
        id: id.to_owned(),
        event_key: event_key.to_owned(),
        event_kind: EventKind::Game,
        aggregator_id: "nflbite-home".to_owned(),
        aggregator_rank: rank,
        url: url.to_owned(),
        label: id.to_owned(),
        kind,
        order,
        health,
        human_pass: false,
        headers: Vec::new(),
        reason: format!("discovered from test {id}"),
        discovered_at: None,
    }
}

type ScriptResponses = Arc<Mutex<BTreeMap<String, VecDeque<Result<FetchResponse, String>>>>>;

#[derive(Clone, Default)]
struct ScriptClient {
    responses: ScriptResponses,
    get_calls: Arc<Mutex<Vec<FetchRequest>>>,
    head_calls: Arc<Mutex<Vec<FetchRequest>>>,
}

impl ScriptClient {
    fn push(&self, key: &str, value: Result<FetchResponse, String>) {
        self.responses
            .lock()
            .unwrap()
            .entry(key.to_owned())
            .or_default()
            .push_back(value);
    }

    fn get(&self, url: &str, status: u16, body: &str, mime: &str) {
        self.push(
            &format!("GET {url}"),
            Ok(fetch_response(status, body, mime)),
        );
    }

    fn head(&self, url: &str, status: u16, body: &str, mime: &str) {
        self.push(
            &format!("HEAD {url}"),
            Ok(fetch_response(status, body, mime)),
        );
    }

    fn fail(&self, key: &str, error: &str) {
        self.push(key, Err(error.to_owned()));
    }

    fn calls(&self) -> Vec<FetchRequest> {
        self.get_calls.lock().unwrap().clone()
    }

    fn heads(&self) -> Vec<FetchRequest> {
        self.head_calls.lock().unwrap().clone()
    }

    fn pop(&self, key: &str) -> Result<FetchResponse, FetchError> {
        let response = self
            .responses
            .lock()
            .unwrap()
            .get_mut(key)
            .and_then(VecDeque::pop_front);
        match response {
            Some(Ok(value)) => Ok(value),
            Some(Err(error)) => Err(script_error(&error)),
            None => Ok(fetch_response(200, "", "text/html")),
        }
    }
}

fn script_error(error: &str) -> FetchError {
    match error {
        "timeout" => FetchError::Timeout,
        "redirect" => FetchError::TooManyRedirects,
        "unsupported" => FetchError::Unsupported,
        value if value.starts_with("status:") => FetchError::Status {
            status: value.trim_start_matches("status:").parse().unwrap_or(500),
        },
        value => FetchError::Http(value.to_owned()),
    }
}

fn request_key(method: &str, request: &FetchRequest) -> String {
    if method == "GET" && request.header(FetchHeaderName::Range).is_some() {
        format!("RANGE {}", request.url)
    } else {
        format!("{method} {}", request.url)
    }
}

impl DiscoveryHttpClient for ScriptClient {
    async fn get(
        &self,
        url: &str,
        max_bytes: u64,
    ) -> Result<DiscoveryHttpResponse, discovery::DiscoveryError> {
        let request = FetchRequest::new(url).with_max_bytes(max_bytes);
        let response = self.get_with(&request).await?;
        Ok(DiscoveryHttpResponse {
            status: response.status,
            body: response.body,
            content_type: response.content_type,
        })
    }

    async fn get_with(&self, request: &FetchRequest) -> Result<FetchResponse, FetchError> {
        self.get_calls.lock().unwrap().push(request.clone());
        self.pop(&request_key("GET", request))
    }

    async fn head(&self, request: &FetchRequest) -> Result<FetchResponse, FetchError> {
        self.head_calls.lock().unwrap().push(request.clone());
        self.pop(&request_key("HEAD", request))
    }
}

#[test]
fn aggregator_registry_seed_matches_research_gate() {
    let registry = AggregatorRegistry::seed();
    assert_eq!(registry.version, aggregator::AGGREGATOR_SCHEMA_VERSION);
    assert_eq!(registry.aggregators.len(), 5);
    assert_eq!(registry.enabled().count(), 2);
    let home = registry.by_id("nflbite-home").unwrap();
    assert_eq!(home.rank, 1);
    assert_eq!(home.kind, AggregatorKind::Games);
    assert!(home.enabled);
    let redzone = registry.by_id("nflbite-redzone").unwrap();
    assert_eq!(redzone.rank, 2);
    assert_eq!(redzone.kind, AggregatorKind::Redzone);
    for id in ["sportsurge-live", "streameast-live", "tvsportslive-live"] {
        let entry = registry.by_id(id).unwrap();
        assert!(!entry.enabled);
        assert!(entry.unsupported_reason.is_some());
    }
    assert_eq!(
        registry
            .by_id("sportsurge-live")
            .unwrap()
            .unsupported_reason,
        Some(UnsupportedReason::CloudflareChallenge)
    );
    assert_eq!(
        registry
            .by_id("streameast-live")
            .unwrap()
            .unsupported_reason,
        Some(UnsupportedReason::SsoRedirectLoop)
    );
    assert!(registry.fingerprint().len() == 16);
    let body = serde_yaml::to_string(&registry).unwrap();
    assert!(!body.contains(".m3u8"));
    assert!(!body.contains(".mpd"));
    assert!(body.contains("https://www.nflbite.is/"));
}

#[test]
fn aggregator_registry_load_creates_config_and_rejects_unknown_version() {
    let temp = tempfile::tempdir().unwrap();
    let registry = AggregatorRegistry::load(temp.path()).unwrap();
    assert!(aggregator::registry_path(temp.path()).exists());
    assert_eq!(registry.aggregators.len(), 5);
    fs::write(
        aggregator::registry_path(temp.path()),
        "version: 1\naggregators: []\n",
    )
    .unwrap();
    let error = AggregatorRegistry::load(temp.path()).unwrap_err();
    assert!(matches!(
        error,
        AggregatorError::UnsupportedVersion {
            found: 1,
            expected: 2
        }
    ));
}

#[test]
fn legacy_presets_migrate_disabled_and_preserve_source_path() {
    let _guard = ENV_LOCK.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    set_data_root(temp.path());
    let source_path = temp.path().join("legacy-source.yaml");
    let mut config = Config::default();
    config.source.path = Some(source_path.clone());
    config.source.enabled_presets = vec!["sportsurge".into(), "nflbite".into()];
    config::save(&config).unwrap();
    let loaded = config::load().unwrap().0;
    let warnings =
        aggregator::migrate_legacy_presets(temp.path(), &loaded, &discovery::built_in_presets())
            .unwrap();
    assert_eq!(warnings.len(), 2);
    let body = fs::read_to_string(aggregator::legacy_presets_path(temp.path())).unwrap();
    assert!(body.contains("legacy presets are deprecated and disabled"));
    let file: aggregator::LegacyPresetFile = serde_json::from_str(&body).unwrap();
    assert_eq!(file.presets.len(), 2);
    assert!(file.presets.iter().all(|preset| !preset.enabled));
    assert_eq!(config::load().unwrap().0.source.path, Some(source_path));
    clear_data_root();
}

#[test]
fn config_change_invalidates_warm_cache() {
    let temp = tempfile::tempdir().unwrap();
    let now = Chicago
        .with_ymd_and_hms(2024, 9, 8, 12, 0, 0)
        .unwrap()
        .with_timezone(&Utc);
    let candidate = sample_discovered(
        "kc-bal",
        "nfl:2024:REG:1:kc-bal",
        "https://example.invalid/live.m3u8",
        CandidateKind::Manifest,
        CandidateHealth::Ok,
        1,
        0,
    );
    let record = warm_cache::record_from_candidates(
        "nfl:2024:REG:1:kc-bal".to_owned(),
        EventKind::Game,
        vec![candidate],
        3,
        Some(now),
        now,
        "config-a",
        "profile-a",
    );
    warm_cache::write(temp.path(), vec![record], now, &CacheLimits::default()).unwrap();
    let path = warm_cache::cache_path(temp.path(), now);
    assert!(path.exists());
    let mut warnings = Vec::new();
    let fresh = warm_cache::load(temp.path(), now, "config-a", "profile-a", &mut warnings);
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].warm_state, WarmState::Fresh);
    assert!(warnings.is_empty());
    let stale = warm_cache::load(temp.path(), now, "config-b", "profile-a", &mut warnings);
    assert_eq!(stale[0].warm_state, WarmState::Stale);
    let generation = warm_cache::generation();
    warm_cache::invalidate(temp.path()).unwrap();
    assert!(!path.exists());
    assert_eq!(warm_cache::generation(), generation + 1);
    assert!(!path.with_extension("tmp").exists());
    let mut profiles = site_profile::built_in_profiles();
    let before = site_profile::profiles_fingerprint(&profiles);
    profiles[0].max_discoveries += 1;
    assert_ne!(site_profile::profiles_fingerprint(&profiles), before);
}

#[test]
fn cookie_header_validation_and_scoped_keys() {
    let valid = session::parse_cookie_header("sid=abc123; theme=dark").unwrap();
    assert_eq!(valid, "sid=abc123; theme=dark");
    let fetch = FetchHeader::new(FetchHeaderName::Cookie, &valid).unwrap();
    assert_eq!(fetch.value, "sid=abc123; theme=dark");
    assert!(matches!(
        FetchHeader::new(FetchHeaderName::Cookie, "sid=abc\r\nX: bad"),
        Err(FetchError::InvalidHeaderValue(_))
    ));
    assert!(matches!(
        FetchHeader::new(
            FetchHeaderName::Referer,
            "https://example.invalid/?a=1; b=2"
        ),
        Err(FetchError::InvalidHeaderValue(_))
    ));
    let oversized = format!("sid={}", "a".repeat(9 * 1024));
    assert!(matches!(
        session::parse_cookie_header(&oversized),
        Err(SessionError::CookieTooLarge { .. })
    ));
    for malformed in ["", "abc", "sid=a b", "sid=$(rm)"] {
        assert!(matches!(
            session::parse_cookie_header(malformed),
            Err(SessionError::MalformedCookie)
        ));
    }
    let home = SessionKey::from_url("nflbite-home", "https://WWW.NFLBITE.IS./watch/").unwrap();
    let redzone =
        SessionKey::from_url("nflbite-redzone", "https://www.nflbite.is/redzone/").unwrap();
    assert_eq!(home.host, "www.nflbite.is");
    assert_ne!(home.account(), redzone.account());
    assert!(matches!(
        SessionKey::from_url("nflbite", "ftp://example.invalid/"),
        Err(SessionError::InvalidHost(_))
    ));
}

#[test]
fn research_targets_seed_is_written_and_validated() {
    let temp = tempfile::tempdir().unwrap();
    let seeded = research_targets::load_or_seed(temp.path()).unwrap();
    let path = research_targets::research_targets_path(temp.path());
    assert_eq!(path, temp.path().join("config/v2/research-targets.yaml"));
    assert!(path.exists());
    assert_eq!(seeded.targets.len(), 5);
    assert_eq!(research_targets::load_or_seed(temp.path()).unwrap(), seeded);
    let mut invalid = seeded.clone();
    invalid.version = 1;
    assert!(matches!(
        research_targets::save(temp.path(), &invalid),
        Err(research_targets::ResearchTargetsError::UnsupportedVersion { .. })
    ));
}

#[test]
fn session_store_round_trip_delete_and_expiry_is_non_secret() {
    let temp = tempfile::tempdir().unwrap();
    let store = SessionStore::memory(temp.path());
    assert!(store.status().available);
    let key = SessionKey::from_url("nflbite-home", "https://www.nflbite.is/").unwrap();
    let now = Utc::now();
    let metadata = store.store(&key, "sid=abc123", now).unwrap();
    assert_eq!(metadata.schema_version, session::SESSION_SCHEMA);
    assert_eq!(metadata.expires_at, now + session::SESSION_TTL);
    assert_eq!(
        store.header(&key, now).unwrap().as_deref(),
        Some("sid=abc123")
    );
    let path = store.metadata_path(&key);
    assert!(path.to_string_lossy().ends_with("nflbite-home.json"));
    let body = fs::read_to_string(&path).unwrap();
    assert!(!body.contains("sid=abc123"));
    assert!(
        store
            .header(&key, now + session::SESSION_TTL)
            .unwrap()
            .is_none()
    );
    assert!(!path.exists());
    store.store(&key, "sid=abc123", now).unwrap();
    store.delete(&key).unwrap();
    assert!(store.header(&key, now).unwrap().is_none());
    assert!(session::diagnostic(&key, 9, "stored").contains("host=www.nflbite.is"));
}

#[test]
fn keyring_unavailable_status_is_actionable() {
    let status = session::SessionStatus::unavailable("no keyring backend");
    assert!(!status.available);
    assert!(status.message().contains("unavailable on this platform"));
    assert!(status.message().contains("no keyring backend"));
}

#[test]
fn site_profiles_are_data_only_and_researched() {
    let profiles = site_profile::built_in_profiles();
    assert_eq!(profiles.len(), 4);
    let supported = site_profile::find_profile("https://www.nflbite.is/").unwrap();
    assert_eq!(supported.verdict, SiteVerdict::Supported);
    assert!(supported.one_follow);
    assert!(supported.accepts_mime("application/vnd.apple.mpegurl; charset=utf-8"));
    assert!(supported.accepts_mime("video/mp4"));
    assert!(!supported.accepts_mime("application/pdf"));
    assert!(supported.matches_path("/watch/kc-bal", site_profile::ProfilePathField::Stream));
    for host in ["v2.sportsurge.net", "v2.streameast.ga", "tvsportslive.fr"] {
        let profile = site_profile::find_profile(&format!("https://{host}/")).unwrap();
        assert_eq!(
            profile.verdict,
            SiteVerdict::Unsupported {
                reason: profile.unsupported_reason().unwrap()
            }
        );
        assert!(!profile.is_supported());
    }
    let generic = site_profile::profile_for("https://unknown.example.invalid/");
    assert_eq!(generic.host, "*");
    assert!(generic.is_supported());
    assert_eq!(
        site_profile::canonical_host("https://WWW.NFLBITE.IS./"),
        Some("www.nflbite.is".into())
    );
    assert!(!source::contains_real_stream_url(
        &serde_json::to_string(&profiles).unwrap()
    ));
}

#[test]
fn canonicalization_strips_tracking_and_preserves_dom_order() {
    let url = resolver::canonicalize_url(
        "NFL-Chiefs/?a=1&utm_source=newsletter&fbclid=xyz&b=two#top",
        "https://WWW.NFLBITE.IS/base/",
    )
    .unwrap();
    assert_eq!(url, "https://www.nflbite.is/base/NFL-Chiefs/?a=1&b=two");
    assert_eq!(
        resolver::canonicalize_url("javascript:alert(1)", "https://www.nflbite.is/"),
        None
    );
    assert_eq!(resolver::normalize_label("KC  vs//BAL!"), "kc vs bal");
    assert!(source::is_allowed_url(
        "https://example.invalid/stream.m3u8"
    ));
    assert!(!source::is_allowed_url("ftp://example.invalid/stream.m3u8"));
}

#[test]
fn stage_one_extraction_maps_games_redzone_and_rejects_links() {
    let games = sample_games();
    let now = Chicago
        .with_ymd_and_hms(2024, 9, 8, 13, 30, 0)
        .unwrap()
        .with_timezone(&Utc);
    let assets = sample_assets(now);
    let registry = AggregatorRegistry::seed();
    let home = registry.by_id("nflbite-home").unwrap();
    let redzone = registry.by_id("nflbite-redzone").unwrap();
    let profile = site_profile::profile_for(&home.url);
    let html = fs::read_to_string(fixture("nflbite-stage-one.html")).unwrap();
    let links = resolver::extract_stage_one(
        &html,
        &home.url,
        home,
        &profile,
        &games,
        now,
        Some(&assets),
        40,
    );
    assert_eq!(links.len(), 2);
    assert_eq!(links[0].event_key, resolver::event_key_for_game(&games[0]));
    assert_eq!(links[0].event_kind, EventKind::Game);
    assert_eq!(links[1].event_key, resolver::event_key_for_game(&games[1]));
    assert_eq!(links[0].order, 0);
    assert_eq!(links[1].order, 1);
    assert!(links.iter().all(|link| !link.url.contains("utm_")));
    assert!(links.iter().all(|link| !link.url.contains("twitter")));
    assert!(links.iter().all(|link| !link.url.contains("login")));
    assert!(links.iter().all(|link| !link.url.contains("donate")));
    let redzone_links = resolver::extract_stage_one(
        &html,
        &redzone.url,
        redzone,
        &profile,
        &games,
        now,
        Some(&assets),
        40,
    );
    assert_eq!(redzone_links.len(), 1);
    assert_eq!(
        redzone_links[0].event_key,
        resolver::redzone_event_key(&games[0])
    );
    assert_eq!(redzone_links[0].event_kind, EventKind::Redzone);
}

#[test]
fn stage_one_rejects_off_host_and_private_fetch_targets() {
    let games = sample_games();
    let now = Chicago
        .with_ymd_and_hms(2024, 9, 8, 13, 30, 0)
        .unwrap()
        .with_timezone(&Utc);
    let assets = sample_assets(now);
    let home = AggregatorRegistry::seed()
        .by_id("nflbite-home")
        .unwrap()
        .clone();
    let profile = site_profile::profile_for(&home.url);
    let html = r#"
        <a href="https://other.example.invalid/nfl-chiefs-browns/">KC vs BAL Watch</a>
        <a href="http://127.0.0.1/nfl-49ers-giants/">SF vs NYG Watch</a>
        <a href="/nfl-chiefs-browns/">KC vs BAL Watch</a>
    "#;
    let links = resolver::extract_stage_one(
        html,
        &home.url,
        &home,
        &profile,
        &games,
        now,
        Some(&assets),
        40,
    );
    assert_eq!(links.len(), 1);
    assert!(links[0].url.starts_with("https://www.nflbite.is/"));
}

#[test]
fn stage_one_accepts_nflbite_companion_host_links() {
    let games = sample_games();
    let now = Chicago
        .with_ymd_and_hms(2024, 9, 8, 13, 30, 0)
        .unwrap()
        .with_timezone(&Utc);
    let mut assets = sample_assets(now);
    assets.teams.insert(
        "KC".to_owned(),
        TeamAsset {
            abbreviation: "KC".to_owned(),
            team_name: "Kansas City Chiefs".to_owned(),
            primary_color: None,
            secondary_color: None,
            logo: None,
            wordmark: None,
        },
    );
    assets.teams.insert(
        "BAL".to_owned(),
        TeamAsset {
            abbreviation: "BAL".to_owned(),
            team_name: "Baltimore Ravens".to_owned(),
            primary_color: None,
            secondary_color: None,
            logo: None,
            wordmark: None,
        },
    );
    let home = AggregatorRegistry::seed()
        .by_id("nflbite-home")
        .unwrap()
        .clone();
    let profile = site_profile::profile_for(&home.url);
    let html = r#"
        <a href="https://links.nflbite.run/Kansas-City-Chiefs-vs-Baltimore-Ravens/70100"><span>LIVE NOW</span> Baltimore Ravens Kansas City Chiefs</a>
    "#;
    let links = resolver::extract_stage_one(
        html,
        &home.url,
        &home,
        &profile,
        &games,
        now,
        Some(&assets),
        40,
    );
    assert_eq!(links.len(), 1);
    assert_eq!(
        links[0].url,
        "https://links.nflbite.run/Kansas-City-Chiefs-vs-Baltimore-Ravens/70100"
    );
    assert_eq!(links[0].event_key, resolver::event_key_for_game(&games[0]));
}

#[test]
fn stage_two_rejects_private_stream_targets() {
    let home = AggregatorRegistry::seed()
        .by_id("nflbite-home")
        .unwrap()
        .clone();
    let profile = site_profile::profile_for(&home.url);
    let link = resolver::StageOneLink {
        url: home.url.clone(),
        label: "Chiefs vs Browns".to_owned(),
        order: 0,
        event_key: "event".to_owned(),
        event_kind: EventKind::Game,
        fallback_key: None,
    };
    let html = r#"
        <a href="http://127.0.0.1/stream.m3u8">Private Watch</a>
        <a href="https://cdn.example.invalid/stream.m3u8">Public Watch</a>
    "#;
    let candidates =
        resolver::extract_stage_two(html, &home.url, &link, &home, &profile, Utc::now(), 12);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].url, "https://cdn.example.invalid/stream.m3u8");
}

#[test]
fn candidate_headers_are_scoped_to_first_party_targets() {
    let home = AggregatorRegistry::seed()
        .by_id("nflbite-home")
        .unwrap()
        .clone();
    let profile = site_profile::profile_for(&home.url);
    let headers = vec![
        LaunchHeader::new(AllowedHeader::Cookie, "sid=abc123").unwrap(),
        LaunchHeader::new(AllowedHeader::UserAgent, "stream-hub").unwrap(),
    ];
    let first_party = resolver::headers_for_target(
        "https://www.nflbite.is/embed/player/",
        &home,
        &profile,
        &headers,
    );
    assert_eq!(first_party.len(), 2);
    let off_host = resolver::headers_for_target(
        "https://cdn.example.invalid/stream.m3u8",
        &home,
        &profile,
        &headers,
    );
    assert_eq!(off_host.len(), 1);
    assert_eq!(off_host[0].name, AllowedHeader::UserAgent);
    assert!(!discovery::is_public_http_url(
        "http://169.254.169.254/latest/meta-data/"
    ));
}

#[tokio::test]
async fn stage_two_extracts_manifests_pages_and_follows_one_embed() {
    let games = sample_games();
    let now = Chicago
        .with_ymd_and_hms(2024, 9, 8, 13, 30, 0)
        .unwrap()
        .with_timezone(&Utc);
    let assets = sample_assets(now);
    let registry = AggregatorRegistry::seed();
    let home = registry.by_id("nflbite-home").unwrap();
    let profile = site_profile::profile_for(&home.url);
    let stage_one_html = fs::read_to_string(fixture("nflbite-stage-one.html")).unwrap();
    let links = resolver::extract_stage_one(
        &stage_one_html,
        &home.url,
        home,
        &profile,
        &games,
        now,
        Some(&assets),
        40,
    );
    let page_html = fs::read_to_string(fixture("nflbite-stage-two.html")).unwrap();
    let mut candidates = resolver::extract_stage_two(
        &page_html,
        &links[0].url,
        &links[0],
        home,
        &profile,
        now,
        12,
    );
    assert_eq!(candidates.len(), 5);
    assert_eq!(
        candidates
            .iter()
            .filter(|candidate| candidate.kind == CandidateKind::Manifest)
            .count(),
        2
    );
    assert_eq!(
        candidates
            .iter()
            .filter(|candidate| candidate.kind == CandidateKind::Embed)
            .count(),
        1
    );
    assert_eq!(
        candidates
            .iter()
            .filter(|candidate| candidate.kind == CandidateKind::Page)
            .count(),
        2
    );
    let deduped = resolver::dedupe_candidates(candidates.clone());
    assert_eq!(deduped.len(), 4);
    let client = ScriptClient::default();
    let embed = candidates
        .iter()
        .find(|candidate| candidate.kind == CandidateKind::Embed)
        .unwrap();
    client.get(
        &embed.url,
        200,
        &fs::read_to_string(fixture("nflbite-embed.html")).unwrap(),
        "text/html",
    );
    let limits = DiscoveryLimits {
        retry_delay: StdDuration::ZERO,
        ..DiscoveryLimits::default()
    };
    resolver::follow_embeds(&client, &mut candidates, &[], home, &profile, &limits, now).await;
    let resolved = candidates
        .iter()
        .find(|candidate| candidate.reason.contains("one embed follow"))
        .unwrap();
    assert_eq!(resolved.kind, CandidateKind::Manifest);
    assert!(resolved.url.ends_with("kc-bal.m3u8"));
    assert_eq!(client.calls().len(), 1);
}

#[tokio::test]
async fn bounded_fetch_retries_timeouts_and_5xx_only() {
    let client = ScriptClient::default();
    let limits = DiscoveryLimits {
        retry_delay: StdDuration::ZERO,
        ..DiscoveryLimits::default()
    };
    let url = "https://example.invalid/retry";
    client.fail(&format!("GET {url}"), "timeout");
    client.get(url, 200, "ok", "text/html");
    let response = resolver::bounded_fetch(&client, &FetchRequest::new(url), &limits)
        .await
        .unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(client.calls().len(), 2);
    let url_5xx = "https://example.invalid/5xx";
    client.fail(&format!("GET {url_5xx}"), "status:503");
    client.get(url_5xx, 200, "ok", "text/html");
    resolver::bounded_fetch(&client, &FetchRequest::new(url_5xx), &limits)
        .await
        .unwrap();
    assert_eq!(client.calls().len(), 4);
    let url_4xx = "https://example.invalid/4xx";
    client.fail(&format!("GET {url_4xx}"), "status:404");
    let error = resolver::bounded_fetch(&client, &FetchRequest::new(url_4xx), &limits)
        .await
        .unwrap_err();
    assert_eq!(error, FetchError::Status { status: 404 });
    assert_eq!(client.calls().len(), 5);
    let url_redirect = "https://example.invalid/redirect";
    client.fail(&format!("GET {url_redirect}"), "redirect");
    let error = resolver::bounded_fetch(&client, &FetchRequest::new(url_redirect), &limits)
        .await
        .unwrap_err();
    assert_eq!(error, FetchError::TooManyRedirects);
    assert_eq!(client.calls().len(), 6);
}

#[tokio::test]
async fn health_probe_head_then_range_get_and_mime() {
    let client = ScriptClient::default();
    let limits = DiscoveryLimits::default();
    let url = "https://example.invalid/live/kc-bal.m3u8";
    client.head(url, 405, "", "text/html");
    client.push(
        &format!("RANGE {url}"),
        Ok(fetch_response(
            200,
            "#EXTM3U\n",
            "application/vnd.apple.mpegurl",
        )),
    );
    let mut candidate = sample_discovered(
        "manifest",
        "nfl:2024:REG:1:kc-bal",
        url,
        CandidateKind::Manifest,
        CandidateHealth::Unknown,
        1,
        0,
    );
    let mut warnings = Vec::new();
    resolver::probe_health(
        std::slice::from_mut(&mut candidate),
        &client,
        &limits,
        &mut warnings,
    )
    .await;
    assert_eq!(candidate.health, CandidateHealth::Ok);
    assert!(warnings.is_empty());
    assert_eq!(client.heads().len(), 1);
    assert_eq!(
        client
            .calls()
            .iter()
            .filter(|request| request.header(FetchHeaderName::Range).is_some())
            .count(),
        1
    );
    let challenge_url = "https://example.invalid/challenge";
    client.head(challenge_url, 200, "cf-challenge", "text/html");
    client.push(
        &format!("RANGE {challenge_url}"),
        Ok(fetch_response(200, "cf-challenge", "text/html")),
    );
    let mut blocked = sample_discovered(
        "blocked",
        "nfl:2024:REG:1:kc-bal",
        challenge_url,
        CandidateKind::Page,
        CandidateHealth::Unknown,
        1,
        0,
    );
    resolver::probe_health(
        std::slice::from_mut(&mut blocked),
        &client,
        &limits,
        &mut warnings,
    )
    .await;
    assert_eq!(blocked.health, CandidateHealth::Failed);
    assert!(warnings.iter().any(|warning| warning.contains("blocked")));
    assert!(resolver::accepted_content_type(Some("video/mp4")));
    assert!(!resolver::accepted_content_type(None));
}

#[tokio::test]
async fn health_probe_is_capped_at_forty_candidates() {
    let client = ScriptClient::default();
    let candidates: Vec<DiscoveredCandidate> = (0..45)
        .map(|index| {
            sample_discovered(
                &format!("candidate-{index}"),
                "nfl:2024:REG:1:kc-bal",
                &format!("https://example.invalid/live/{index}.m3u8"),
                CandidateKind::Manifest,
                CandidateHealth::Unknown,
                1,
                index,
            )
        })
        .collect();
    let mut candidates = candidates;
    let mut warnings = Vec::new();
    resolver::probe_health(
        &mut candidates,
        &client,
        &DiscoveryLimits::default(),
        &mut warnings,
    )
    .await;
    assert_eq!(
        candidates
            .iter()
            .filter(|candidate| candidate.health == CandidateHealth::Ok)
            .count(),
        40
    );
    assert_eq!(
        candidates
            .iter()
            .filter(|candidate| candidate.health == CandidateHealth::Unknown)
            .count(),
        5
    );
    assert_eq!(client.heads().len(), 40);
}

#[tokio::test]
async fn discovery_pass_is_bounded_and_ranked() {
    let games = sample_games();
    let now = Chicago
        .with_ymd_and_hms(2024, 9, 8, 13, 30, 0)
        .unwrap()
        .with_timezone(&Utc);
    let assets = sample_assets(now);
    let home = AggregatorRegistry::seed()
        .by_id("nflbite-home")
        .unwrap()
        .clone();
    let registry = AggregatorRegistry {
        aggregators: vec![home.clone()],
        ..AggregatorRegistry::default()
    };
    let client = ScriptClient::default();
    let stage_one_html = fs::read_to_string(fixture("nflbite-stage-one.html")).unwrap();
    let stage_two_html = fs::read_to_string(fixture("nflbite-stage-two.html")).unwrap();
    let embed_html = fs::read_to_string(fixture("nflbite-embed.html")).unwrap();
    client.get(&home.url, 200, &stage_one_html, "text/html");
    for url in [
        "https://www.nflbite.is/nfl-chiefs-browns/",
        "https://www.nflbite.is/nfl-49ers-giants",
    ] {
        client.get(url, 200, &stage_two_html, "text/html");
    }
    client.get(
        "https://www.nflbite.is/embed/player/?game=kc-bal",
        200,
        &embed_html,
        "text/html",
    );
    let limits = DiscoveryLimits {
        retry_delay: StdDuration::ZERO,
        ..DiscoveryLimits::default()
    };
    let output = resolver::discover_with_session(
        &registry,
        &site_profile::built_in_profiles(),
        &games,
        &client,
        &limits,
        now,
        &BTreeMap::new(),
        Some(&assets),
    )
    .await;
    assert!(output.warnings.is_empty(), "{:?}", output.warnings);
    assert_eq!(output.pages_fetched, 3);
    assert!(!output.candidates.is_empty());
    assert!(
        output
            .candidates
            .iter()
            .all(|candidate| source::is_allowed_url(&candidate.url))
    );
    assert!(output.candidates.windows(2).all(|pair| {
        resolver::rank_reason_between(&pair[0], &pair[1]) != RankReason::Health
            || pair[0].health == CandidateHealth::Ok
    }));
    let mut skipped_entry = AggregatorRegistry::seed()
        .by_id("sportsurge-live")
        .unwrap()
        .clone();
    skipped_entry.enabled = true;
    let skipped = AggregatorRegistry {
        version: 2,
        aggregators: vec![skipped_entry],
    };
    let skipped_output = resolver::discover_with_session(
        &skipped,
        &site_profile::built_in_profiles(),
        &games,
        &client,
        &limits,
        now,
        &BTreeMap::new(),
        Some(&assets),
    )
    .await;
    assert!(skipped_output.candidates.is_empty());
    assert!(
        skipped_output
            .warnings
            .iter()
            .any(|warning| warning.contains("manual check"))
    );
}

#[test]
fn launch_contract_headers_allowlist_no_shell_interpolation() {
    let mut candidate = sample_discovered(
        "manifest",
        "nfl:2024:REG:1:kc-bal",
        "https://example.invalid/live/kc-bal.m3u8",
        CandidateKind::Manifest,
        CandidateHealth::Ok,
        1,
        0,
    );
    candidate
        .headers
        .push(LaunchHeader::new(AllowedHeader::Referer, "https://www.nflbite.is/").unwrap());
    let contract = LaunchContract::from_candidate(&candidate, Some("sid=abc123")).unwrap();
    assert_eq!(
        contract.header_fields(),
        vec![
            "Referer: https://www.nflbite.is/".to_owned(),
            "Cookie: sid=abc123".to_owned()
        ]
    );
    let argument = contract.mpv_header_arg().unwrap();
    assert!(argument.contains("Referer: https://www.nflbite.is/"));
    assert!(!argument.contains("Cookie:"));
    assert!(!argument.contains("$("));
    let request = contract.launch_request();
    assert_eq!(request.headers, contract.public_header_fields());
    assert_eq!(request.cookie_header.as_deref(), Some("sid=abc123"));
    let command = PlayerCommand::new("mpv", ["{url}"]);
    let built = resolver::build_player_command("mpv", &command, "/tmp/socket", &contract);
    let args: Vec<String> = built
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args.len(), 3);
    assert_eq!(args[0], "https://example.invalid/live/kc-bal.m3u8");
    assert_eq!(args[1], "--input-ipc-server=/tmp/socket");
    assert!(args[2].starts_with("--http-header-fields="));
    assert!(matches!(
        LaunchHeader::new(AllowedHeader::Referer, "$(id)"),
        Err(ContractError::UnsafeHeaderValue(_))
    ));
    candidate.kind = CandidateKind::Page;
    assert!(matches!(
        LaunchContract::from_candidate(&candidate, None),
        Err(ContractError::NotLaunchReady(_))
    ));
}

#[test]
fn discovered_ranking_prefers_health_then_rank_then_dom_order() {
    let key = "nfl:2024:REG:1:kc-bal";
    let mut candidates = vec![
        sample_discovered(
            "ok-rank2",
            key,
            "https://example.invalid/a.m3u8",
            CandidateKind::Manifest,
            CandidateHealth::Ok,
            2,
            0,
        ),
        sample_discovered(
            "unknown-rank1",
            key,
            "https://example.invalid/b.m3u8",
            CandidateKind::Manifest,
            CandidateHealth::Unknown,
            1,
            0,
        ),
        sample_discovered(
            "failed-rank1",
            key,
            "https://example.invalid/c.m3u8",
            CandidateKind::Manifest,
            CandidateHealth::Failed,
            1,
            0,
        ),
        sample_discovered(
            "ok-rank1",
            key,
            "https://example.invalid/d.m3u8",
            CandidateKind::Manifest,
            CandidateHealth::Ok,
            1,
            1,
        ),
    ];
    candidates[1].human_pass = true;
    resolver::rank_discovered(&mut candidates);
    assert_eq!(
        candidates
            .iter()
            .map(|candidate| candidate.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ok-rank1", "ok-rank2", "unknown-rank1", "failed-rank1"]
    );
    assert_eq!(
        resolver::rank_reason_between(&candidates[0], &candidates[1]),
        RankReason::AggregatorRank
    );
    assert_eq!(
        resolver::rank_reason_between(&candidates[2], &candidates[3]),
        RankReason::Health
    );
}

fn warm_record(
    id: &str,
    state: WarmState,
    generated_at: DateTime<Utc>,
    candidate_count: usize,
) -> WarmRecord {
    let candidates = (0..candidate_count)
        .map(|index| {
            sample_discovered(
                &format!("{id}-{index}"),
                "nfl:2024:REG:1:kc-bal",
                &format!("https://example.invalid/{id}/{index}.m3u8"),
                CandidateKind::Manifest,
                CandidateHealth::Ok,
                1,
                index,
            )
        })
        .collect();
    let mut record = warm_cache::record_from_candidates(
        format!("nfl:2024:REG:1:{id}"),
        EventKind::Game,
        candidates,
        1,
        None,
        generated_at,
        "config",
        "profile",
    );
    record.warm_state = state;
    record.generated_at = generated_at;
    record
}

#[test]
fn warm_cache_expiry_rules_and_click_actions() {
    let generated = Utc::now();
    let kickoff = generated + StdDuration::from_secs(15 * 60);
    assert_eq!(
        warm_cache::expiry_for(generated, Some(kickoff)),
        kickoff + warm_cache::KICKOFF_FRESH_WINDOW
    );
    assert_eq!(
        warm_cache::expiry_for(generated, None),
        generated + warm_cache::NO_KICKOFF_FRESH_WINDOW
    );
    assert_eq!(
        warm_cache::click_action(WarmState::Fresh),
        ClickAction::Launch
    );
    assert_eq!(
        warm_cache::click_action(WarmState::Stale),
        ClickAction::LaunchAndRefresh
    );
    assert_eq!(
        warm_cache::click_action(WarmState::Warming),
        ClickAction::WaitForWarm {
            seconds: warm_cache::WARM_WAIT_SECONDS
        }
    );
    assert_eq!(
        warm_cache::click_action(WarmState::Missing),
        ClickAction::StartWarmAndWait {
            seconds: warm_cache::WARM_WAIT_SECONDS
        }
    );
    assert_eq!(warm_cache::WARM_TIMEZONE, "America/Chicago");
}

#[test]
fn warm_cache_caps_drop_failed_then_stale_then_old_fresh() {
    let now = Chicago
        .with_ymd_and_hms(2024, 9, 8, 13, 0, 0)
        .unwrap()
        .with_timezone(&Utc);
    let old = now - StdDuration::from_secs(2 * 24 * 60 * 60);
    let limits = CacheLimits {
        max_candidates_per_day: 3,
        ..CacheLimits::default()
    };
    let records = vec![
        warm_record("failed", WarmState::Failed, old, 2),
        warm_record("stale", WarmState::Stale, old, 2),
        warm_record("old-fresh", WarmState::Fresh, old, 2),
        warm_record("today", WarmState::Fresh, now, 1),
    ];
    let (kept, warnings) = warm_cache::apply_caps(records, now, &limits);
    let total: usize = kept.iter().map(|record| record.candidates.len()).sum();
    assert_eq!(total, 3);
    assert!(
        kept.iter()
            .any(|record| record.event_key.ends_with("old-fresh"))
    );
    assert!(
        kept.iter()
            .any(|record| record.event_key.ends_with("today"))
    );
    assert!(
        kept.iter()
            .filter(|record| record.event_key.ends_with("failed")
                || record.event_key.ends_with("stale"))
            .all(|record| record.candidates.is_empty())
    );
    assert!(warnings.iter().any(|warning| warning.contains("trimmed")));
}

#[test]
fn warm_cache_write_replaces_duplicates_and_removes_old_days() {
    let temp = tempfile::tempdir().unwrap();
    let now = Chicago
        .with_ymd_and_hms(2024, 9, 8, 12, 1, 0)
        .unwrap()
        .with_timezone(&Utc);
    let earlier = now - StdDuration::from_secs(60);
    let old_day = now - StdDuration::from_secs(24 * 60 * 60);
    let old_path = warm_cache::cache_path(temp.path(), old_day);
    warm_cache::write(
        temp.path(),
        vec![warm_record("replay", WarmState::Fresh, old_day, 1)],
        old_day,
        &CacheLimits::default(),
    )
    .unwrap();
    assert!(old_path.exists());
    warm_cache::write(
        temp.path(),
        vec![warm_record("replay", WarmState::Fresh, earlier, 2)],
        earlier,
        &CacheLimits::default(),
    )
    .unwrap();
    warm_cache::write(
        temp.path(),
        vec![warm_record("replay", WarmState::Fresh, now, 3)],
        now,
        &CacheLimits::default(),
    )
    .unwrap();
    assert!(!old_path.exists());
    let mut warnings = Vec::new();
    let loaded = warm_cache::load(temp.path(), now, "config", "profile", &mut warnings);
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].generated_at, now);
    assert_eq!(loaded[0].candidates.len(), 3);
}

#[test]
fn warm_cache_protects_today_fresh_before_northern_one() {
    let now = Chicago
        .with_ymd_and_hms(2024, 9, 8, 12, 0, 0)
        .unwrap()
        .with_timezone(&Utc);
    let earlier = now - StdDuration::from_secs(10 * 60);
    let limits = CacheLimits {
        max_candidates_per_day: 1,
        ..CacheLimits::default()
    };
    let records = vec![
        warm_record("first", WarmState::Fresh, earlier, 1),
        warm_record("second", WarmState::Fresh, now, 1),
    ];
    let (kept, _) = warm_cache::apply_caps(records, now, &limits);
    assert_eq!(
        kept.iter()
            .map(|record| record.candidates.len())
            .sum::<usize>(),
        2
    );
    let after_one = Chicago
        .with_ymd_and_hms(2024, 9, 8, 13, 30, 0)
        .unwrap()
        .with_timezone(&Utc);
    let records = vec![
        warm_record("first", WarmState::Fresh, earlier, 1),
        warm_record(
            "second",
            WarmState::Fresh,
            after_one - StdDuration::from_secs(60),
            1,
        ),
    ];
    let (kept, _) = warm_cache::apply_caps(records, after_one, &limits);
    assert_eq!(
        kept.iter()
            .map(|record| record.candidates.len())
            .sum::<usize>(),
        1
    );
}

#[test]
fn warm_cache_cleanup_and_corrupt_cache_are_diagnostic() {
    let temp = tempfile::tempdir().unwrap();
    let now = Chicago
        .with_ymd_and_hms(2024, 9, 8, 12, 0, 0)
        .unwrap()
        .with_timezone(&Utc);
    let limits = CacheLimits::default();
    let old = warm_record(
        "old",
        WarmState::Fresh,
        now - StdDuration::from_secs(8 * 24 * 60 * 60),
        1,
    );
    let (kept, _) = warm_cache::apply_caps(vec![old], now, &limits);
    assert!(kept.is_empty());
    let path = warm_cache::cache_path(temp.path(), now);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "not json").unwrap();
    let mut warnings = Vec::new();
    let records = warm_cache::load(temp.path(), now, "config", "profile", &mut warnings);
    assert!(records.is_empty());
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("corrupt warm cache"))
    );
}

#[test]
fn warm_triggers_and_click_actions_follow_windows() {
    for (hour, minute, expected) in [
        (10, 29, false),
        (10, 30, true),
        (11, 0, true),
        (13, 0, true),
        (13, 1, false),
    ] {
        let now = Chicago
            .with_ymd_and_hms(2024, 9, 8, hour, minute, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(warm_cache::warm_trigger(now), expected);
    }
    let before = Chicago
        .with_ymd_and_hms(2024, 9, 8, 10, 59, 0)
        .unwrap()
        .with_timezone(&Utc);
    let after = Chicago
        .with_ymd_and_hms(2024, 9, 8, 11, 0, 0)
        .unwrap()
        .with_timezone(&Utc);
    assert!(warm_cache::crosses_eleven(before, after));
    assert!(!warm_cache::crosses_eleven(after, before));
}

#[test]
fn fixtures_contain_no_real_playable_stream_urls() {
    for name in [
        "nflbite-stage-one.html",
        "nflbite-stage-two.html",
        "nflbite-embed.html",
    ] {
        let body = fs::read_to_string(fixture(name)).unwrap();
        assert!(
            !source::contains_real_stream_url(&body),
            "{name} contains a real stream URL"
        );
    }
}
