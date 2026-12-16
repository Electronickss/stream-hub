use std::collections::{BTreeMap, HashMap};
use std::env;
use std::ffi::c_void;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use std::ptr::NonNull;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Duration as ChronoDuration, Local, Utc};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use tokio::runtime::Runtime;

use stream_hub_core::adaptive_selection::SelectionPolicy;
use stream_hub_core::aggregator::{self, AggregatorRegistry};
use stream_hub_core::config::{self, Config, LeagueFilter, ViewMode};
use stream_hub_core::device_capability::DeviceCapability;
use stream_hub_core::diagnostics;
use stream_hub_core::discovery::{self, ReqwestDiscoveryHttpClient};
use stream_hub_core::layout::{
    self, Display, LayoutMode, LayoutRecord, LayoutState, Placement, PlacementStatus, Rect,
    WindowBackendKind,
};
use stream_hub_core::mpv_ipc;
use stream_hub_core::network_capability::NetworkCapability;
use stream_hub_core::playback::{self, LaunchRequest, LaunchedPlayer, PlayerManager};
use stream_hub_core::reports;
use stream_hub_core::resolver::{self, DiscoveredCandidate, DiscoveryLimits, EventKind};
use stream_hub_core::schedule::{
    self, CacheState, Game, ReqwestScheduleHttpClient, ScheduleSnapshot,
};
use stream_hub_core::session::{self, SessionKey, SessionStore};
use stream_hub_core::site_profile::{self, SiteProfile};
use stream_hub_core::source::{
    self, Candidate, CandidateHealth, CandidateOrigin, ChannelKind, REDZONE_GAME_ID,
};
use stream_hub_core::stream_telemetry::{StreamTelemetry, TelemetrySample};
use stream_hub_core::team_assets::{self, TeamAssets};
use stream_hub_core::warm_cache::{
    self, CacheLimits, ClickAction, WARM_WAIT_SECONDS, WarmRecord, WarmState,
};

pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

#[derive(Clone)]
pub struct FnClock<F>(pub F);

impl<F> Clock for FnClock<F>
where
    F: Fn() -> DateTime<Utc> + Send + Sync,
{
    fn now(&self) -> DateTime<Utc> {
        (self.0)()
    }
}

pub trait SourceFileChooser: Send + Sync {
    fn choose(&self) -> Option<PathBuf>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NoopSourceFileChooser;

impl SourceFileChooser for NoopSourceFileChooser {
    fn choose(&self) -> Option<PathBuf> {
        None
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NativeSourceFileChooser;

impl SourceFileChooser for NativeSourceFileChooser {
    fn choose(&self) -> Option<PathBuf> {
        #[cfg(target_os = "macos")]
        let output = ProcessCommand::new("osascript")
            .arg("-e")
            .arg("POSIX path of (choose file with prompt \"Choose YAML source\")")
            .output()
            .ok()?;
        #[cfg(target_os = "windows")]
        let output = ProcessCommand::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Filter = 'YAML|*.yaml;*.yml'; if ($d.ShowDialog() -eq 'OK') { Write-Output $d.FileName }",
            ])
            .output()
            .ok()?;
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let output = ProcessCommand::new("zenity")
            .args(["--file-selection", "--title=Choose YAML source"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let chosen = String::from_utf8(output.stdout).ok()?;
        let chosen = chosen.trim();
        (!chosen.is_empty()).then(|| PathBuf::from(chosen))
    }
}

pub trait DefaultConfigSaver: Send + Sync {
    fn save_path(&self, suggested: &Path) -> Option<PathBuf>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NoopDefaultConfigSaver;

impl DefaultConfigSaver for NoopDefaultConfigSaver {
    fn save_path(&self, _suggested: &Path) -> Option<PathBuf> {
        None
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NativeDefaultConfigSaver;

#[cfg(target_os = "macos")]
fn apple_script_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(target_os = "windows")]
fn powershell_escape(value: &str) -> String {
    value.replace('\'', "''")
}

impl DefaultConfigSaver for NativeDefaultConfigSaver {
    fn save_path(&self, suggested: &Path) -> Option<PathBuf> {
        let file_name = suggested
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "config.yaml".to_owned());
        let directory = suggested
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default();

        #[cfg(target_os = "macos")]
        let output = {
            let script = format!(
                "POSIX path of (choose file name with prompt \"Save default config\" default name \"{}\" default location (POSIX file \"{}\"))",
                apple_script_escape(&file_name),
                apple_script_escape(&directory),
            );
            ProcessCommand::new("osascript")
                .arg("-e")
                .arg(script)
                .output()
                .ok()?
        };
        #[cfg(target_os = "windows")]
        let output = {
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.SaveFileDialog; $d.Filter = 'YAML|*.yaml;*.yml'; $d.FileName = '{}'; $d.InitialDirectory = '{}'; if ($d.ShowDialog() -eq 'OK') {{ Write-Output $d.FileName }}",
                powershell_escape(&file_name),
                powershell_escape(&directory),
            );
            ProcessCommand::new("powershell")
                .args(["-NoProfile", "-Command", script.as_str()])
                .output()
                .ok()?
        };
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let output = {
            let full_path = if directory.is_empty() {
                file_name.clone()
            } else {
                format!("{directory}/{file_name}")
            };
            ProcessCommand::new("zenity")
                .arg("--file-selection")
                .arg("--save")
                .arg("--confirm-overwrite")
                .arg("--title=Save default config")
                .arg(format!("--filename={full_path}"))
                .output()
                .ok()?
        };

        if !output.status.success() {
            return None;
        }
        let chosen = String::from_utf8(output.stdout).ok()?;
        let chosen = chosen.trim();
        (!chosen.is_empty()).then(|| PathBuf::from(chosen))
    }
}

pub trait UrlOpener: Send + Sync {
    fn open(&self, url: &str) -> Result<(), String>;
}

#[derive(Debug, Clone)]
pub struct BrowserUrlOpener {
    command: config::PlayerCommand,
}

impl BrowserUrlOpener {
    pub fn new(config: &config::PlayerConfig) -> Self {
        let command = config
            .commands
            .get("browser")
            .cloned()
            .unwrap_or_else(|| config::PlayerConfig::default().commands["browser"].clone());
        Self { command }
    }
}

impl UrlOpener for BrowserUrlOpener {
    fn open(&self, url: &str) -> Result<(), String> {
        if !source::is_allowed_url(url) {
            return Err("only https stream and aggregator URLs can be opened".into());
        }
        let mut command = playback::build_command("browser", &self.command, url, "");
        command
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("could not open the default browser: {error}"))
    }
}

pub trait PlayerLauncher: Send + Sync {
    fn launch(&self, request: LaunchRequest) -> Result<LaunchedPlayer, String>;
    fn stop(&self, stream_id: &str) -> Result<(), String>;
    fn finished(&self) -> Vec<String> {
        Vec::new()
    }
}

pub struct CorePlayerLauncher {
    manager: PlayerManager,
}

impl CorePlayerLauncher {
    pub fn new(config: &config::PlayerConfig) -> Self {
        Self {
            manager: PlayerManager::new(config.clone()),
        }
    }
}

impl PlayerLauncher for CorePlayerLauncher {
    fn launch(&self, request: LaunchRequest) -> Result<LaunchedPlayer, String> {
        self.manager
            .launch(request)
            .map_err(|error| error.to_string())
    }

    fn stop(&self, stream_id: &str) -> Result<(), String> {
        self.manager
            .stop(stream_id)
            .map_err(|error| error.to_string())
    }

    fn finished(&self) -> Vec<String> {
        self.manager.finished()
    }
}

pub fn validate_source_input(input: &str) -> Result<Option<PathBuf>, String> {
    let Some(path) = config::source_path_from_input(input).map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    if !path.exists() {
        return Err(format!("source file does not exist: {}", path.display()));
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase());
    if !matches!(extension.as_deref(), Some("yaml") | Some("yml")) {
        return Err("source file must use .yaml or .yml".into());
    }
    Ok(Some(path))
}

pub fn team_nickname(abbreviation: &str) -> Option<&'static str> {
    let name = team_assets::normalize_abbreviation(abbreviation);
    Some(match name.as_str() {
        "ARI" => "Cardinals",
        "ATL" => "Falcons",
        "BAL" => "Ravens",
        "BUF" => "Bills",
        "CAR" => "Panthers",
        "CHI" => "Bears",
        "CIN" => "Bengals",
        "CLE" => "Browns",
        "DAL" => "Cowboys",
        "DEN" => "Broncos",
        "DET" => "Lions",
        "GB" => "Packers",
        "HOU" => "Texans",
        "IND" => "Colts",
        "JAX" => "Jaguars",
        "KC" => "Chiefs",
        "LV" => "Raiders",
        "LAC" => "Chargers",
        "LAR" => "Rams",
        "MIA" => "Dolphins",
        "MIN" => "Vikings",
        "NE" => "Patriots",
        "NO" => "Saints",
        "NYG" => "Giants",
        "NYJ" => "Jets",
        "PHI" => "Eagles",
        "PIT" => "Steelers",
        "SF" => "49ers",
        "SEA" => "Seahawks",
        "TB" => "Buccaneers",
        "TEN" => "Titans",
        "WAS" => "Commanders",
        _ => return None,
    })
}

pub fn team_identity_text(abbreviation: &str, assets: &TeamAssets) -> String {
    let normalized = team_assets::normalize_abbreviation(abbreviation);
    assets
        .get(&normalized)
        .and_then(|asset| (!asset.team_name.trim().is_empty()).then(|| asset.team_name.clone()))
        .unwrap_or(normalized)
}

pub fn matchup_identity_text(away: &str, home: &str, assets: &TeamAssets) -> String {
    format!(
        "Away: {}  @  Home: {}",
        team_identity_text(away, assets),
        team_identity_text(home, assets)
    )
}

fn logo_lookup_key(abbreviation: &str, assets: &TeamAssets) -> String {
    let normalized = team_assets::normalize_abbreviation(abbreviation);
    if assets.get(&normalized).is_some() {
        return normalized;
    }
    let compact: String = normalized
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if !compact.is_empty() && assets.get(&compact).is_some() {
        return compact;
    }
    let alias = match compact.as_str() {
        "WSU" => "WASHST",
        "WASH" => "WASH",
        "UW" => "WASH",
        "NCCU" | "NCCENTRAL" => "NCCU",
        "UCONN" => "CONN",
        "MASS" => "UMASS",
        "OLE" | "OLEMISS" => "MISS",
        "MIAMIOH" => "M-OH",
        "MIAMI" => "MIA",
        "PITT" => "PITT",
        "NCST" | "NCSU" => "NCST",
        "TAMU" => "TA&M",
        "HOU" => "HOU",
        _ => compact.as_str(),
    };
    if !alias.is_empty() && assets.get(alias).is_some() {
        return alias.to_owned();
    }
    if let Some((key, _)) = assets.teams.iter().find(|(key, asset)| {
        let key_compact: String = key.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        if key_compact == compact {
            return true;
        }
        let name_compact: String = team_assets::normalize_abbreviation(&asset.team_name)
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        !compact.is_empty() && name_compact == compact
    }) {
        return key.clone();
    }
    normalized
}

pub fn assets_with_aliases(assets: &TeamAssets) -> TeamAssets {
    let mut aliased = assets.clone();
    for (abbreviation, team) in aliased.teams.iter_mut() {
        if let Some(nickname) = team_nickname(abbreviation) {
            let lower = team.team_name.to_ascii_lowercase();
            if !lower.contains(&nickname.to_ascii_lowercase()) {
                team.team_name = format!("{} {}", team.team_name, nickname);
            }
        }
    }
    aliased
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardEvent {
    pub event_id: String,
    pub event_key: String,
    pub league: String,
    pub kind: EventKind,
    pub kickoff_at: DateTime<Utc>,
    pub label: String,
    pub candidate_count: usize,
}

pub fn board_events(
    games: &[Game],
    candidates: &[Candidate],
    assets: &TeamAssets,
    now: DateTime<Utc>,
) -> Vec<BoardEvent> {
    let mut events = Vec::new();
    for game in games {
        let event_key = resolver::event_key_for_game(game);
        let candidate_count = candidates
            .iter()
            .filter(|candidate| candidate.game_id == game.game_id && candidate.eligible())
            .count();
        events.push(BoardEvent {
            event_id: game.game_id.clone(),
            event_key,
            league: game.league.clone(),
            kind: EventKind::Game,
            kickoff_at: game.kickoff_utc,
            label: matchup_identity_text(&game.away_team, &game.home_team, assets),
            candidate_count,
        });
    }
    if resolver::redzone_window_active(games, now)
        || source::best_for_channel(candidates, ChannelKind::RedZone).is_some()
    {
        let event = games
            .iter()
            .find(|game| game.league.eq_ignore_ascii_case("nfl"))
            .cloned()
            .unwrap_or_else(|| {
                games
                    .first()
                    .cloned()
                    .unwrap_or_else(|| stream_hub_core::schedule::Game {
                        league: "NFL".into(),
                        season: now.year() as u16,
                        game_type: "REG".into(),
                        week: 0,
                        gameday: now.with_timezone(&Local).date_naive(),
                        kickoff_utc: now,
                        home_team: "NFL".into(),
                        away_team: "NFL".into(),
                        game_id: REDZONE_GAME_ID.into(),
                    })
            });
        let candidate_count = candidates
            .iter()
            .filter(|candidate| {
                candidate.channel == Some(ChannelKind::RedZone) && candidate.eligible()
            })
            .count();
        events.push(BoardEvent {
            event_id: REDZONE_GAME_ID.into(),
            event_key: resolver::redzone_event_key(&event),
            league: event.league.clone(),
            kind: EventKind::Redzone,
            kickoff_at: event.kickoff_utc,
            label: "NFL RedZone".into(),
            candidate_count,
        });
    }
    events
}

pub fn warm_state_for(records: &[WarmRecord], event_key: &str, now: DateTime<Utc>) -> WarmState {
    records
        .iter()
        .find(|record| record.event_key == event_key)
        .map(|record| record.state_at(now))
        .unwrap_or(WarmState::Missing)
}

impl App {
    #[allow(dead_code)]
    pub fn last_warm_notice(&self) -> Option<&str> {
        self.last_warm_notice.as_deref()
    }
}

pub fn board_tile_label(event: &BoardEvent, state: WarmState) -> String {
    format!(
        "{} — {} — {} candidate(s) — warm: {}",
        event.label,
        event.kickoff_at.with_timezone(&Local).format("%a %H:%M"),
        event.candidate_count,
        state.as_str()
    )
}

pub fn auto_warm_required(previous: DateTime<Utc>, current: DateTime<Utc>) -> bool {
    warm_cache::crosses_eleven(previous, current)
}

fn game_id_for_event_key(games: &[Game], event_key: &str) -> Option<String> {
    games
        .iter()
        .find(|game| resolver::event_key_for_game(game) == event_key)
        .map(|game| game.game_id.clone())
}

pub fn session_header_for(
    store: &SessionStore,
    registry: &AggregatorRegistry,
    aggregator_id: Option<&str>,
    now: DateTime<Utc>,
) -> Option<String> {
    session_headers_for(store, registry, aggregator_id, now)
        .into_values()
        .next()
}

pub fn session_headers_for(
    store: &SessionStore,
    registry: &AggregatorRegistry,
    aggregator_id: Option<&str>,
    now: DateTime<Utc>,
) -> BTreeMap<String, String> {
    let entries: Vec<_> = match aggregator_id {
        Some(id) => registry.by_id(id).into_iter().collect(),
        None => registry.enabled().collect(),
    };
    entries
        .into_iter()
        .filter_map(|entry| {
            let key = SessionKey::from_url(&entry.id, &entry.url).ok()?;
            let header = store.header(&key, now).ok().flatten()?;
            Some((entry.id.clone(), header))
        })
        .collect()
}

pub fn discovered_to_candidates(
    discovered: &[DiscoveredCandidate],
    games: &[Game],
) -> Vec<Candidate> {
    discovered
        .iter()
        .map(|candidate| {
            let mut legacy = candidate.clone().into_legacy();
            let game_id = if candidate.event_kind == EventKind::Redzone {
                REDZONE_GAME_ID.to_owned()
            } else {
                game_id_for_event_key(games, &candidate.event_key)
                    .unwrap_or_else(|| candidate.event_key.clone())
            };
            legacy.game_id = game_id;
            legacy.priority = 1_000_000_i32
                .saturating_sub(candidate.aggregator_rank as i32 * 1_000)
                .saturating_sub(candidate.order as i32);
            legacy
        })
        .collect()
}

pub fn run() -> Result<(), String> {
    run_with_args(&env::args().collect::<Vec<_>>())
}

pub fn run_with_args(args: &[String]) -> Result<(), String> {
    if args.iter().any(|arg| arg == "--smoke-test") {
        return smoke_test();
    }
    eframe::run_native(
        "stream-hub",
        eframe::NativeOptions::default(),
        Box::new(move |cc| {
            let native_display = native_display_from_creation_context(cc);
            Ok(Box::new(App::new(Vec::new(), native_display)?))
        }),
    )
    .map_err(|error| error.to_string())
}

pub fn apply_source_path_input(config: &mut Config, input: &str) -> Result<String, String> {
    let path = validate_source_input(input)?;
    let mut updated = config.clone();
    updated.source.path = path;
    config::save(&updated).map_err(|error| error.to_string())?;
    *config = updated;
    match &config.source.path {
        Some(path) => Ok(format!("Source file saved: {}", path.display())),
        None => Ok("Source file cleared; no source file is configured".to_owned()),
    }
}

pub fn apply_lookahead_input(config: &mut Config, input: &str) -> Result<String, String> {
    let days = input
        .trim()
        .parse::<u8>()
        .map_err(|_| "lookahead must be a whole number from 1 to 30 days".to_owned())?;
    if !(1..=30).contains(&days) {
        return Err("lookahead must be a whole number from 1 to 30 days".to_owned());
    }
    let mut updated = config.clone();
    updated.schedule.lookahead_days = days;
    config::save(&updated).map_err(|error| error.to_string())?;
    *config = updated;
    Ok(format!("Lookahead saved: {days} days"))
}

pub fn apply_league_filter(config: &mut Config, filter: LeagueFilter) -> Result<String, String> {
    let mut updated = config.clone();
    updated.schedule.league_filter = filter;
    config::save(&updated).map_err(|error| error.to_string())?;
    *config = updated;
    Ok(format!("League filter saved: {}", filter.as_str()))
}

pub fn apply_view_mode_input(config: &mut Config, mode: ViewMode) -> Result<String, String> {
    let mut updated = config.clone();
    updated.view.mode = mode;
    config::save(&updated).map_err(|error| error.to_string())?;
    *config = updated;
    Ok(format!("Default view saved: {}", mode.as_str()))
}

pub fn apply_asset_toggle(config: &mut Config, enabled: bool) -> Result<String, String> {
    let mut updated = config.clone();
    updated.assets.enabled = enabled;
    config::save(&updated).map_err(|error| error.to_string())?;
    *config = updated;
    Ok(format!(
        "Team assets {}",
        if enabled { "enabled" } else { "disabled" }
    ))
}

pub fn status_text(
    visible: usize,
    total: usize,
    candidates: usize,
    days: u8,
    schedule_stale: bool,
) -> String {
    format!(
        "Loaded {visible} games in the next {days} days ({total} total) and {candidates} candidates{}",
        if schedule_stale {
            " (schedule is stale)"
        } else {
            ""
        }
    )
}

pub fn games_for_lookahead(
    games: &[schedule::Game],
    now: DateTime<Utc>,
    days: u8,
) -> Vec<schedule::Game> {
    schedule::games_in_lookahead(games, now, days)
}

pub fn game_summary_text(game: &schedule::Game) -> String {
    let kickoff = game
        .kickoff_utc
        .with_timezone(&Local)
        .format("%Y-%m-%d %H:%M")
        .to_string();
    format!(
        "{kickoff} {} at {} — week {} {}",
        game.away_team, game.home_team, game.week, game.game_type
    )
}

pub fn detail_view_lines(game: &schedule::Game, candidates: &[Candidate]) -> Vec<String> {
    let mut lines = vec![
        format!("Game: {}", game.game_id),
        game_summary_text(game),
        format!(
            "Season {} week {} ({})",
            game.season, game.week, game.game_type
        ),
        format!("Home: {}", game.home_team),
        format!("Away: {}", game.away_team),
    ];
    for candidate in candidates {
        let mut candidate_line = format!(
            "{}: {} ({:?})",
            candidate.label, candidate.reason, candidate.health
        );
        if let Some(over_under) = &candidate.over_under {
            candidate_line.push_str(&format!(" Over/Under: {}", over_under));
        }
        if let Some(total) = &candidate.total {
            candidate_line.push_str(&format!(" Total: {}", total));
        }
        lines.push(candidate_line);
    }
    lines
}

pub fn grid_group_labels(games: &[schedule::Game]) -> Vec<String> {
    let mut labels = Vec::new();
    for game in games {
        let label = game
            .kickoff_utc
            .with_timezone(&Local)
            .date_naive()
            .to_string();
        if !labels.contains(&label) {
            labels.push(label);
        }
    }
    labels
}

pub fn grid_card_label(game: &schedule::Game) -> String {
    format!(
        "{} — {} at {} (week {})",
        game.kickoff_utc.with_timezone(&Local).format("%H:%M"),
        game.away_team,
        game.home_team,
        game.week
    )
}

pub fn schedule_view_summary(games: &[schedule::Game], mode: ViewMode) -> String {
    format!("{} view: {} games", mode.as_str(), games.len())
}

pub fn detail_empty_message() -> &'static str {
    "Select a game from the list or grid to inspect it."
}

pub fn detail_without_candidates_message() -> &'static str {
    "No stream candidates are configured for this game; other games remain playable."
}

pub fn grid_card_width() -> f32 {
    180.0
}

pub fn team_label_text(abbreviation: &str) -> String {
    team_assets::normalize_abbreviation(abbreviation)
}

pub fn settings_option_labels() -> Vec<&'static str> {
    vec![
        "Settings",
        "Source file",
        "Lookahead days",
        "League filter",
        "Default view mode",
        "Team assets",
        "Warm now",
        "Session handoff",
    ]
}

pub fn interactive_control_labels() -> Vec<&'static str> {
    let mut labels = settings_option_labels();
    labels.extend([
        "Refresh schedule and sources",
        "Watch",
        "Watch NFL RedZone",
        "List",
        "Detail",
        "Grid",
        "Board",
        "Apply lookahead",
        "Refresh assets",
        "Inspect",
        "Launch",
        "Launch chosen",
        "Choose stream",
        "Choose file",
        "Clear",
        "Solve check",
        "I solved it",
        "Save session",
        "Delete session",
        "Stop",
    ]);
    labels
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GridAction {
    Inspect(String),
    Watch(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionPanelState {
    pub aggregator_ids: Vec<String>,
    pub selected_id: String,
    pub cookie_input: String,
    pub input_visible: bool,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsControlState {
    pub source_path_input: String,
    pub lookahead_input: String,
    pub league_filter: LeagueFilter,
    pub view_mode: ViewMode,
    pub assets_enabled: bool,
    pub choose_source: bool,
    pub chosen_source: Option<PathBuf>,
    pub clear_source: bool,
    pub apply_lookahead: bool,
    pub refresh_assets: bool,
    pub warm_now: bool,
    pub generate_default_config: bool,
    pub solve_check: bool,
    pub solved_clicked: bool,
    pub save_session: bool,
    pub delete_session: bool,
    pub pending_mode: Option<ViewMode>,
    pub pending_league: Option<LeagueFilter>,
    pub pending_assets: Option<bool>,
    pub session: SessionPanelState,
}

impl Default for SettingsControlState {
    fn default() -> Self {
        Self {
            source_path_input: String::new(),
            lookahead_input: "7".into(),
            league_filter: LeagueFilter::Both,
            view_mode: ViewMode::List,
            assets_enabled: true,
            choose_source: false,
            chosen_source: None,
            clear_source: false,
            apply_lookahead: false,
            refresh_assets: false,
            warm_now: false,
            generate_default_config: false,
            solve_check: false,
            solved_clicked: false,
            save_session: false,
            delete_session: false,
            pending_mode: None,
            pending_league: None,
            pending_assets: None,
            session: SessionPanelState::default(),
        }
    }
}

fn render_team_chip(
    ui: &mut egui::Ui,
    assets: &TeamAssets,
    texture_cache: &mut HashMap<String, egui::TextureHandle>,
    abbreviation: &str,
) {
    let key = logo_lookup_key(abbreviation, assets);
    let color = assets
        .get(&key)
        .and_then(|asset| asset.primary_color.clone());
    let logo = texture_for_asset(ui.ctx(), assets, &key, "logo", texture_cache);
    let wordmark = texture_for_asset(ui.ctx(), assets, &key, "wordmark", texture_cache);
    ui.horizontal(|ui| {
        if let Some(logo) = logo {
            ui.add(egui::Image::from_texture(&logo).max_size(egui::vec2(22.0, 22.0)));
        }
        if let Some(wordmark) = wordmark {
            ui.add(egui::Image::from_texture(&wordmark).max_size(egui::vec2(80.0, 22.0)));
        }
        let text = team_label_text(&abbreviation);
        if let Some(color) = color.and_then(|value| color32_from_hex(&value)) {
            ui.colored_label(color, text);
        } else {
            ui.label(text);
        }
    });
}

pub fn render_game_grid<F>(
    ui: &mut egui::Ui,
    games: &[schedule::Game],
    assets: &TeamAssets,
    texture_cache: &mut HashMap<String, egui::TextureHandle>,
    mut on_action: F,
) where
    F: FnMut(GridAction),
{
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .show(ui, |ui| {
            for day in grid_group_labels(games) {
                ui.heading(day.clone());
                ui.horizontal_wrapped(|ui| {
                    for game in games.iter().filter(|game| {
                        game.kickoff_utc
                            .with_timezone(&Local)
                            .date_naive()
                            .to_string()
                            == day
                    }) {
                        ui.group(|ui| {
                            ui.set_min_width(grid_card_width());
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.small("Away");
                                    render_team_chip(ui, assets, texture_cache, &game.away_team);
                                });
                                ui.horizontal(|ui| {
                                    ui.small("Home");
                                    render_team_chip(ui, assets, texture_cache, &game.home_team);
                                });
                                if ui.button(grid_card_label(game)).clicked() {
                                    on_action(GridAction::Watch(game.game_id.clone()));
                                }
                                if ui.button("Inspect").clicked() {
                                    on_action(GridAction::Inspect(game.game_id.clone()));
                                }
                                if ui.button("Watch").clicked() {
                                    on_action(GridAction::Watch(game.game_id.clone()));
                                }
                            });
                        });
                    }
                });
            }
        });
}

pub fn render_settings_controls(ui: &mut egui::Ui, state: &mut SettingsControlState) {
    render_settings_controls_with(ui, state, &NoopSourceFileChooser);
}

pub fn render_settings_controls_with(
    ui: &mut egui::Ui,
    state: &mut SettingsControlState,
    chooser: &dyn SourceFileChooser,
) {
    ui.collapsing("Settings", |ui| {
        ui.horizontal(|ui| {
            let source_label = ui.label("Source file:");
            let response = ui
                .text_edit_singleline(&mut state.source_path_input)
                .labelled_by(source_label.id);
            state.clear_source = ui.button("Clear").clicked();
            state.choose_source = ui.button("Choose file").clicked();
            if state.choose_source {
                state.chosen_source = chooser.choose();
                if let Some(path) = &state.chosen_source {
                    state.source_path_input = path.to_string_lossy().into_owned();
                }
            }
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                state.chosen_source = validate_source_input(&state.source_path_input)
                    .ok()
                    .flatten();
            }
        });
        ui.label("Use an absolute path or ~/path, then press Enter to commit. The file is read again on refresh.");
        ui.horizontal(|ui| {
            let lookahead_label = ui.label("Lookahead days:");
            ui.text_edit_singleline(&mut state.lookahead_input)
                .labelled_by(lookahead_label.id);
            state.apply_lookahead = ui.button("Apply lookahead").clicked();
        });
        ui.label("Accepted range: 1 to 30 days, using local dates.");
        ui.horizontal(|ui| {
            ui.label("League filter:");
            for (filter, label) in [
                (LeagueFilter::Nfl, "NFL"),
                (LeagueFilter::Cfb, "CFB"),
                (LeagueFilter::Both, "Both"),
            ] {
                if ui
                    .radio_value(&mut state.league_filter, filter, label)
                    .clicked()
                {
                    state.pending_league = Some(filter);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Default view mode:");
            for (mode, label) in [
                (ViewMode::List, "List"),
                (ViewMode::Detail, "Detail"),
                (ViewMode::Grid, "Grid"),
                (ViewMode::Board, "Board"),
            ] {
                if ui.radio_value(&mut state.view_mode, mode, label).clicked() {
                    state.pending_mode = Some(mode);
                }
            }
        });
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut state.assets_enabled, "Team assets")
                .clicked()
            {
                state.pending_assets = Some(state.assets_enabled);
            }
            state.refresh_assets = ui.button("Refresh assets").clicked();
            state.warm_now = ui.button("Warm now").clicked();

        state.generate_default_config = ui.button("Generate Default Config").clicked();
        });
        ui.collapsing("Session handoff", |ui| {
            let ids = state.session.aggregator_ids.clone();
            egui::ComboBox::from_label("Aggregator")
                .selected_text(if state.session.selected_id.is_empty() {
                    "none"
                } else {
                    &state.session.selected_id
                })
                .show_ui(ui, |ui| {
                    for id in &ids {
                        if ui
                            .selectable_label(state.session.selected_id == *id, id)
                            .clicked()
                        {
                            state.session.selected_id = id.clone();
                        }
                    }
                });
            state.solve_check = ui.button("Solve check").clicked();
            state.solved_clicked = ui.button("I solved it").clicked();
            if state.session.input_visible || state.solved_clicked {
                ui.horizontal(|ui| {
                    let cookie_label = ui.label("Cookie header:");
                    ui.text_edit_singleline(&mut state.session.cookie_input)
                        .labelled_by(cookie_label.id);
                });
                state.save_session = ui.button("Save session").clicked();
            }
            state.delete_session = ui.button("Delete session").clicked();
            if !state.session.status.is_empty() {
                ui.label(&state.session.status);
            }
        });
    });
}

pub fn stale_warning_text(assets: &TeamAssets) -> Option<String> {
    assets
        .is_stale()
        .then(|| "Team assets are stale; showing last good cache".to_owned())
}

pub fn asset_texture_key(abbreviation: &str, kind: &str) -> String {
    format!(
        "{}-{kind}",
        team_assets::normalize_abbreviation(abbreviation)
    )
}

pub fn color32_from_hex(value: &str) -> Option<egui::Color32> {
    let trimmed = value.trim().trim_start_matches('#');
    let expanded;
    let hex = if trimmed.len() == 3 {
        expanded = trimmed
            .bytes()
            .flat_map(|byte| [byte, byte])
            .collect::<Vec<u8>>();
        std::str::from_utf8(&expanded).ok()?
    } else {
        trimmed
    };
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let red = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let green = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(egui::Color32::from_rgb(red, green, blue))
}

pub const MAX_ASSET_SOURCE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_ASSET_TEXTURE_DIMENSION: u32 = 1024;

pub fn asset_bytes_within_limits(bytes: &[u8]) -> bool {
    if bytes.len() > MAX_ASSET_SOURCE_BYTES {
        return false;
    }
    let Ok(dimensions) = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(image::ImageError::IoError)
        .and_then(|reader| reader.into_dimensions())
    else {
        return false;
    };
    dimensions.0 <= MAX_ASSET_TEXTURE_DIMENSION && dimensions.1 <= MAX_ASSET_TEXTURE_DIMENSION
}

pub fn texture_for_asset(
    ctx: &egui::Context,
    assets: &TeamAssets,
    abbreviation: &str,
    kind: &str,
    cache: &mut HashMap<String, egui::TextureHandle>,
) -> Option<egui::TextureHandle> {
    let asset = assets.get(abbreviation)?;
    let path = match kind {
        "logo" => asset.logo.as_ref(),
        "wordmark" => asset.wordmark.as_ref(),
        _ => None,
    }?;
    let key = asset_texture_key(abbreviation, kind);
    if let Some(texture) = cache.get(&key) {
        return Some(texture.clone());
    }
    let bytes = std::fs::read(path).ok()?;
    if !asset_bytes_within_limits(&bytes) {
        return None;
    }
    let image = egui_extras::image::load_image_bytes(&bytes).ok()?;
    let texture = ctx.load_texture(
        format!("team-asset-{key}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    cache.insert(key, texture.clone());
    Some(texture)
}

pub fn empty_assets() -> TeamAssets {
    TeamAssets {
        teams: BTreeMap::new(),
        fetched_at: Utc::now(),
        cache_state: CacheState::Fresh,
        served_from_cache: false,
        warnings: Vec::new(),
    }
}

fn smoke_test() -> Result<(), String> {
    let (config, warnings) = config::load().map_err(|error| error.to_string())?;
    let state = layout::load_state().map_err(|error| error.to_string())?;
    state.validate().map_err(|error| error.to_string())?;
    println!(
        "smoke test ok: version {}, {} presets, {} layout records, {} warnings",
        config.version,
        config.source.enabled_presets.len(),
        state.records.len(),
        warnings.len()
    );
    Ok(())
}

#[derive(Debug, Clone)]
pub struct WarmRequest {
    pub registry: AggregatorRegistry,
    pub profiles: Vec<SiteProfile>,
    pub games: Vec<Game>,
    pub assets: TeamAssets,
    pub session_headers: BTreeMap<String, String>,
    pub limits: DiscoveryLimits,
    pub now: DateTime<Utc>,
    pub timeout: Duration,
    pub config_fingerprint: String,
    pub profile_fingerprint: String,
    pub cache_generation: u64,
}

#[derive(Debug, Clone)]
pub struct WarmOutcome {
    pub discovered: Vec<DiscoveredCandidate>,
    pub warnings: Vec<String>,
    pub pages_fetched: usize,
}

pub trait WarmDiscoveryRunner: Send + Sync {
    fn run(&self, request: &WarmRequest) -> Result<WarmOutcome, String>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NetworkWarmRunner;

impl WarmDiscoveryRunner for NetworkWarmRunner {
    fn run(&self, request: &WarmRequest) -> Result<WarmOutcome, String> {
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let runtime = Runtime::new().map_err(|error| error.to_string())?;
                    runtime.block_on(async {
                        let http = ReqwestDiscoveryHttpClient::new(request.timeout)
                            .map_err(|error| error.to_string())?;
                        let mut output = resolver::discover_with_session(
                            &request.registry,
                            &request.profiles,
                            &request.games,
                            &http,
                            &request.limits,
                            request.now,
                            &request.session_headers,
                            Some(&request.assets),
                        )
                        .await;
                        resolver::probe_health(
                            &mut output.candidates,
                            &http,
                            &request.limits,
                            &mut output.warnings,
                        )
                        .await;
                        Ok(WarmOutcome {
                            discovered: output.candidates,
                            warnings: output.warnings,
                            pages_fetched: output.pages_fetched,
                        })
                    })
                })
                .join()
                .unwrap_or_else(|_| Err("warm discovery thread panicked".into()))
        })
    }
}

fn warm_records_from_outcome(outcome: &WarmOutcome, request: &WarmRequest) -> Vec<WarmRecord> {
    let mut grouped: BTreeMap<String, Vec<DiscoveredCandidate>> = BTreeMap::new();
    let mut kinds: BTreeMap<String, EventKind> = BTreeMap::new();
    for candidate in &outcome.discovered {
        grouped
            .entry(candidate.event_key.clone())
            .or_default()
            .push(candidate.clone());
        kinds.insert(candidate.event_key.clone(), candidate.event_kind);
    }
    grouped
        .into_iter()
        .map(|(event_key, candidates)| {
            let event_kind = kinds.get(&event_key).copied().unwrap_or(EventKind::Game);
            let kickoff_at = if event_kind == EventKind::Redzone {
                None
            } else {
                request
                    .games
                    .iter()
                    .find(|game| resolver::event_key_for_game(game) == event_key)
                    .map(|game| game.kickoff_utc)
            };
            warm_cache::record_from_candidates(
                event_key,
                event_kind,
                candidates,
                outcome.pages_fetched,
                kickoff_at,
                request.now,
                &request.config_fingerprint,
                &request.profile_fingerprint,
            )
        })
        .collect()
}

fn write_warm_records(records: Vec<WarmRecord>, now: DateTime<Utc>) -> Result<(), String> {
    warm_cache::write(&config::cache_dir(), records, now, &CacheLimits::default())
        .map_err(|error| error.to_string())
}

fn monitor_name_guess(width: u32, height: u32, primary: bool) -> String {
    let aspect = width as f32 / height.max(1) as f32;
    let (kind, detail) =
        if primary && width >= 2500 && width <= 3200 && height >= 1500 && height <= 2100 {
            ("Built-in Retina display", None)
        } else if primary && width <= 2000 && height <= 1300 {
            ("Built-in display", None)
        } else if width >= 3400 {
            ("Ultrawide display", Some("ultrawide class"))
        } else if (width == 2560 && height == 1440) || (width == 3440 && height == 1440) {
            ("External display", Some("1440p class"))
        } else if width >= 2560 && height >= 1440 {
            ("External display", Some("QHD class"))
        } else if width >= 1920 && height >= 1080 {
            ("HD display", Some("1080p class"))
        } else if width >= 1280 {
            ("Laptop/compact display", None)
        } else {
            ("Display", None)
        };
    let orientation = if aspect < 0.95 {
        Some("portrait")
    } else if aspect > 2.1 && detail != Some("ultrawide class") {
        Some("ultrawide")
    } else {
        None
    };
    match (detail, orientation) {
        (Some(d), Some(o)) => format!("{kind} ({d}, {o})"),
        (Some(d), None) => format!("{kind} ({d})"),
        (None, Some(o)) => format!("{kind} ({o})"),
        (None, None) => kind.to_owned(),
    }
}

fn display_label(display: &Display, _index: usize) -> String {
    let raw = display.name.trim();
    let looks_generic = raw.is_empty()
        || raw.eq_ignore_ascii_case("unknown")
        || raw.to_ascii_lowercase().starts_with("display ");
    let base = if looks_generic {
        monitor_name_guess(display.width, display.height, display.primary)
    } else if display.primary && !raw.to_ascii_lowercase().contains("primary") {
        format!("{raw} (primary)")
    } else {
        raw.to_owned()
    };
    let primary = if display.primary && !base.to_ascii_lowercase().contains("primary") {
        " • primary"
    } else {
        ""
    };
    format!("{base} [{}x{}]{primary}", display.width, display.height)
}

fn displays_from_frame(frame: &eframe::Frame) -> Vec<Display> {
    let Some(window) = frame.winit_window() else {
        return Vec::new();
    };
    let primary = window.primary_monitor();
    window
        .available_monitors()
        .enumerate()
        .map(|(index, monitor)| {
            let size = monitor.size();
            let position = monitor.position();
            let primary_flag = primary.as_ref() == Some(&monitor);
            let fallback = monitor_name_guess(size.width, size.height, primary_flag);
            Display {
                id: format!("display-{index}"),
                name: monitor.name().unwrap_or(fallback),
                x: position.x,
                y: position.y,
                width: size.width,
                height: size.height,
                primary: primary_flag,
            }
        })
        .collect()
}

#[derive(Debug, Clone)]
enum NativeDisplay {
    Win32,
    AppKit,
    Xlib(NonNull<c_void>),
    X11Unavailable,
    Wayland,
    Unknown,
}

impl NativeDisplay {
    fn kind(&self) -> WindowBackendKind {
        match self {
            Self::Win32 => WindowBackendKind::Win32,
            Self::AppKit => WindowBackendKind::AppKit,
            Self::Xlib(_) | Self::X11Unavailable => WindowBackendKind::X11,
            Self::Wayland => WindowBackendKind::Wayland,
            Self::Unknown => WindowBackendKind::Unknown,
        }
    }

    fn can_place(&self) -> bool {
        matches!(self, Self::Win32 | Self::AppKit | Self::Xlib(_))
    }
}

pub fn window_backend_kind_from_raw(handle: &RawDisplayHandle) -> WindowBackendKind {
    match handle {
        RawDisplayHandle::Windows(_) => WindowBackendKind::Win32,
        RawDisplayHandle::AppKit(_) => WindowBackendKind::AppKit,
        RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_) => WindowBackendKind::X11,
        RawDisplayHandle::Wayland(_) => WindowBackendKind::Wayland,
        _ => WindowBackendKind::Unknown,
    }
}

fn native_display_from_raw(handle: &RawDisplayHandle) -> NativeDisplay {
    match handle {
        RawDisplayHandle::Windows(_) => NativeDisplay::Win32,
        RawDisplayHandle::AppKit(_) => NativeDisplay::AppKit,
        RawDisplayHandle::Xlib(xlib) => match xlib.display {
            Some(display) => NativeDisplay::Xlib(display),
            None => NativeDisplay::X11Unavailable,
        },
        RawDisplayHandle::Xcb(_) => NativeDisplay::X11Unavailable,
        RawDisplayHandle::Wayland(_) => NativeDisplay::Wayland,
        _ => NativeDisplay::Unknown,
    }
}

fn native_display_from_creation_context(cc: &eframe::CreationContext<'_>) -> NativeDisplay {
    match cc.display_handle() {
        Ok(handle) => native_display_from_raw(&handle.as_raw()),
        Err(_) => NativeDisplay::Unknown,
    }
}

pub fn centered_rect(display: &Display) -> Rect {
    let width = display.width.clamp(640, 1280);
    let height = display.height.clamp(360, 720);
    Rect {
        x: display.x + ((display.width.saturating_sub(width)) / 2) as i32,
        y: display.y + ((display.height.saturating_sub(height)) / 2) as i32,
        width,
        height,
    }
}

pub fn games_for_upcoming_window(
    games: &[schedule::Game],
    now: DateTime<Utc>,
) -> Vec<schedule::Game> {
    games_for_lookahead(games, now, 7)
}

pub fn redzone_control_available(
    games: &[schedule::Game],
    candidates: &[Candidate],
    now: DateTime<Utc>,
) -> bool {
    schedule::redzone_window_active(games, now)
        && source::best_for_channel(candidates, ChannelKind::RedZone).is_some()
}

pub fn appkit_frame(rect: Rect, primary: &Display) -> Rect {
    Rect {
        x: rect.x.saturating_sub(primary.x),
        y: primary
            .y
            .saturating_add(primary.height as i32)
            .saturating_sub(rect.y)
            .saturating_sub(rect.height as i32),
        width: rect.width,
        height: rect.height,
    }
}

fn place_native_window(
    native: &NativeDisplay,
    handle: u64,
    rect: Rect,
    displays: &[Display],
) -> Placement {
    let backend = native.kind();
    if !native.can_place() {
        return layout::manual_placement(
            backend,
            rect,
            manual_placement_reason(backend, "native window movement is unavailable"),
        );
    }
    let result = match native {
        NativeDisplay::Win32 => place_win32_window(handle, rect),
        NativeDisplay::AppKit => place_appkit_window(handle, rect, displays),
        NativeDisplay::Xlib(display) => place_xlib_window(*display, handle, rect),
        NativeDisplay::X11Unavailable | NativeDisplay::Wayland | NativeDisplay::Unknown => {
            Err("native window movement is unavailable".into())
        }
    };
    match result {
        Ok(()) => layout::native_placement(backend, rect, None),
        Err(error) => layout::manual_placement(
            backend,
            rect,
            manual_placement_reason(backend, format!("native placement failed: {error}")),
        ),
    }
}

fn manual_placement_reason(backend: WindowBackendKind, detail: impl AsRef<str>) -> String {
    match backend {
        WindowBackendKind::Wayland => format!(
            "{}; move the player window to the displayed monitor and bounds yourself",
            detail.as_ref()
        ),
        _ => format!(
            "{}; place the player window manually if it did not move",
            detail.as_ref()
        ),
    }
}

#[cfg(target_os = "windows")]
fn place_win32_window(handle: u64, rect: Rect) -> Result<(), String> {
    use std::ffi::c_void;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};

    unsafe {
        SetWindowPos(
            HWND(handle as *mut c_void),
            None,
            rect.x,
            rect.y,
            rect.width as i32,
            rect.height as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .map_err(|error| error.to_string())
    }
}

#[cfg(not(target_os = "windows"))]
fn place_win32_window(_handle: u64, _rect: Rect) -> Result<(), String> {
    Err("Win32 placement is only available on Windows".into())
}

#[cfg(target_os = "macos")]
fn place_appkit_window(handle: u64, rect: Rect, displays: &[Display]) -> Result<(), String> {
    use objc2::msg_send;
    use objc2_app_kit::NSWindow;
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};

    let primary = layout::primary_display(displays).ok_or("no primary display")?;
    let frame = appkit_frame(rect, primary);
    let ns_rect = CGRect::new(
        CGPoint::new(frame.x as f64, frame.y as f64),
        CGSize::new(frame.width as f64, frame.height as f64),
    );
    let window = handle as *mut NSWindow;
    unsafe {
        let _: () = msg_send![window, setFrame: ns_rect, display: true];
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn place_appkit_window(_handle: u64, _rect: Rect, _displays: &[Display]) -> Result<(), String> {
    Err("AppKit placement is only available on macOS".into())
}

#[cfg(target_os = "linux")]
fn place_xlib_window(display: NonNull<c_void>, handle: u64, rect: Rect) -> Result<(), String> {
    use std::ffi::{c_int, c_uint, c_ulong};

    use x11_dl::xlib::Xlib;

    let xlib = Xlib::open().map_err(|error| error.to_string())?;
    let display = display.as_ptr() as *mut x11_dl::xlib::Display;
    unsafe {
        if (xlib.XMoveWindow)(display, handle as c_ulong, rect.x as c_int, rect.y as c_int) == 0 {
            return Err("XMoveWindow failed".into());
        }
        if (xlib.XResizeWindow)(
            display,
            handle as c_ulong,
            rect.width as c_uint,
            rect.height as c_uint,
        ) == 0
        {
            return Err("XResizeWindow failed".into());
        }
        (xlib.XFlush)(display);
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn place_xlib_window(_display: NonNull<c_void>, _handle: u64, _rect: Rect) -> Result<(), String> {
    Err("Xlib placement is only available on Linux".into())
}

#[derive(Clone)]
struct ActiveWindow {
    game_id: String,
    reason: String,
    player: String,
    launched: LaunchedPlayer,
}

#[derive(Debug, Clone)]
struct PendingWarmClick {
    event: BoardEvent,
    seconds: u8,
    started: DateTime<Utc>,
}

struct App {
    runtime: Runtime,
    config: Config,
    games: Vec<schedule::Game>,
    candidates: Vec<Candidate>,
    redzone_available: bool,
    warnings: Vec<String>,
    status: String,
    displays: Vec<Display>,
    displays_initialized: bool,
    selected_display: String,
    layout_mode: LayoutMode,
    native_display: NativeDisplay,
    layout_state: LayoutState,
    launcher: Arc<dyn PlayerLauncher>,
    active: BTreeMap<String, ActiveWindow>,
    source_path_input: String,
    lookahead_input: String,
    view_mode: ViewMode,
    selected_game_id: String,
    assets: TeamAssets,
    texture_cache: HashMap<String, egui::TextureHandle>,
    config_warnings: Vec<String>,
    last_display_check: Instant,
    refresh_task: Option<JoinHandle<Result<LoadedData, String>>>,
    refresh_notice: Option<String>,
    clock: Arc<dyn Clock>,
    source_chooser: Arc<dyn SourceFileChooser>,
    config_saver: Arc<dyn DefaultConfigSaver>,
    url_opener: Arc<dyn UrlOpener>,
    warm_runner: Arc<dyn WarmDiscoveryRunner>,
    session_store: Arc<SessionStore>,
    registry: AggregatorRegistry,
    profiles: Vec<SiteProfile>,
    config_fingerprint: String,
    profile_fingerprint: String,
    warm_records: Vec<WarmRecord>,
    warm_task: Option<JoinHandle<Result<(WarmOutcome, WarmRequest), String>>>,
    warm_notice: Option<String>,
    last_warm_notice: Option<String>,
    pending_click: Option<PendingWarmClick>,
    last_warm_check: DateTime<Utc>,
    selected_aggregator_id: String,
    session_cookie_input: String,
    session_input_visible: bool,
    session_status: String,
    choose_stream_mode: bool,
    chosen_stream_id: Option<String>,
    device_capability: DeviceCapability,
    network_capability: NetworkCapability,
    stream_telemetry: StreamTelemetry,
    selection_policy: stream_hub_core::adaptive_selection::SelectionPolicy,
    last_telemetry_poll: Instant,
}

impl App {
    fn new(displays: Vec<Display>, native_display: NativeDisplay) -> Result<Self, String> {
        let runtime = Runtime::new().map_err(|error| error.to_string())?;
        let (config, warnings) = config::load().map_err(|error| error.to_string())?;
        let layout_state = layout::load_state().map_err(|error| error.to_string())?;
        let layout_state = layout::resolve_disconnects(&layout_state, &displays);
        let selected_display = layout::primary_display(&displays)
            .map(|display| display.id.clone())
            .unwrap_or_default();
        let source_path_input = config
            .source
            .path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let lookahead_input = config.schedule.lookahead_days.to_string();
        let view_mode = config.view.mode;
        let mut config_warnings = warnings;
        match aggregator::migrate_legacy_presets(
            &config::config_dir(),
            &config,
            &discovery::built_in_presets(),
        ) {
            Ok(warnings) => config_warnings.extend(warnings),
            Err(error) => config_warnings.push(format!("legacy preset migration failed: {error}")),
        }
        let registry = aggregator::AggregatorRegistry::load(&config::config_dir())
            .unwrap_or_else(|_| AggregatorRegistry::seed());
        let profiles = site_profile::built_in_profiles();
        let config_fingerprint = registry.fingerprint();
        let profile_fingerprint = site_profile::profiles_fingerprint(&profiles);
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let session_store = Arc::new(SessionStore::new(config::data_dir()));
        let session_status = session_store.status().message();
        let selected_aggregator_id = registry
            .enabled()
            .next()
            .or_else(|| registry.aggregators.first())
            .map(|entry| entry.id.clone())
            .unwrap_or_default();
        let now = clock.now();
        let mut warm_warnings = Vec::new();
        let warm_records = warm_cache::load(
            &config::cache_dir(),
            now,
            &config_fingerprint,
            &profile_fingerprint,
            &mut warm_warnings,
        );
        config_warnings.extend(warm_warnings);
        let launcher: Arc<dyn PlayerLauncher> = Arc::new(CorePlayerLauncher::new(&config.player));
        let url_opener: Arc<dyn UrlOpener> = Arc::new(BrowserUrlOpener::new(&config.player));
        let source_chooser: Arc<dyn SourceFileChooser> = Arc::new(NativeSourceFileChooser);
        let config_saver: Arc<dyn DefaultConfigSaver> = Arc::new(NativeDefaultConfigSaver);
        let warm_runner: Arc<dyn WarmDiscoveryRunner> = Arc::new(NetworkWarmRunner);
        let device_capability = DeviceCapability::new(&config.player);
        let selection_policy = SelectionPolicy::new(&config);
        let mut app = Self {
            runtime,
            launcher,
            config,
            games: Vec::new(),
            candidates: Vec::new(),
            redzone_available: false,
            warnings: Vec::new(),
            status: "Loading schedule and sources...".into(),
            displays,
            displays_initialized: false,
            selected_display,
            layout_mode: LayoutMode::PopOut,
            native_display,
            layout_state,
            active: BTreeMap::new(),
            source_path_input,
            lookahead_input,
            view_mode,
            selected_game_id: String::new(),
            assets: empty_assets(),
            texture_cache: HashMap::new(),
            config_warnings,
            last_display_check: Instant::now() - Duration::from_secs(2),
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
            warm_records,
            warm_task: None,
            warm_notice: None,
            last_warm_notice: None,
            pending_click: None,
            last_warm_check: now,
            selected_aggregator_id,
            session_cookie_input: String::new(),
            session_input_visible: false,
            session_status,
            choose_stream_mode: false,
            chosen_stream_id: None,
            device_capability,
            network_capability: NetworkCapability::new(),
            stream_telemetry: StreamTelemetry::default(),
            selection_policy,
            last_telemetry_poll: Instant::now(),
        };
        if warm_cache::warm_trigger(app.clock.now()) {
            app.start_warm_pass(None, Some("Warm window started"));
        }
        app.refresh();
        Ok(app)
    }

    fn refresh(&mut self) {
        self.start_refresh(None);
    }

    fn refresh_with_notice(&mut self, notice: impl Into<String>) {
        self.start_refresh(Some(notice.into()));
    }

    fn start_refresh(&mut self, notice: Option<String>) {
        self.texture_cache.clear();
        if self
            .refresh_task
            .as_ref()
            .is_some_and(|task| !task.is_finished())
        {
            self.status = "Refresh already in progress...".into();
            return;
        }
        if let Some(task) = self.refresh_task.take() {
            let _ = task.join();
        }
        let config = self.config.clone();
        let runner = Arc::clone(&self.warm_runner);
        let store = Arc::clone(&self.session_store);
        let clock = Arc::clone(&self.clock);
        self.refresh_task = Some(std::thread::spawn(move || {
            let runtime = match Runtime::new() {
                Ok(runtime) => runtime,
                Err(error) => return Err(error.to_string()),
            };
            runtime.block_on(load_data_with_services(
                &config,
                runner.as_ref(),
                store.as_ref(),
                clock.as_ref(),
                None,
            ))
        }));
        self.refresh_notice = notice;
        self.status = match &self.refresh_notice {
            Some(notice) => format!("{notice}; Refreshing schedule and sources..."),
            None => "Refreshing schedule and sources...".into(),
        };
    }

    fn poll_refresh(&mut self) {
        if !self
            .refresh_task
            .as_ref()
            .is_some_and(|task| task.is_finished())
        {
            return;
        }
        let task = self.refresh_task.take().expect("finished refresh task");
        let result = match task.join() {
            Ok(result) => result,
            Err(_) => Err("refresh thread panicked".into()),
        };
        self.apply_loaded(result);
    }

    fn check_auto_warm(&mut self, now: DateTime<Utc>) {
        if auto_warm_required(self.last_warm_check, now) && self.warm_task.is_none() {
            self.start_warm_pass(None, Some("Automatic warm window started"));
        }
        self.last_warm_check = now;
    }

    fn poll_warm(&mut self) {
        if !self
            .warm_task
            .as_ref()
            .is_some_and(|task| task.is_finished())
        {
            return;
        }
        let task = self.warm_task.take().expect("finished warm task");
        let result = match task.join() {
            Ok(result) => result,
            Err(_) => Err("warm thread panicked".into()),
        };
        let now = self.clock.now();
        let mut status = match result {
            Ok((outcome, request)) => {
                if request.cache_generation != warm_cache::generation() {
                    "Warm pass superseded by a session change".to_owned()
                } else {
                    let records = warm_records_from_outcome(&outcome, &request);
                    if let Err(error) = write_warm_records(records, now) {
                        self.warnings
                            .push(format!("warm cache could not be written: {error}"));
                    }
                    let mut warnings = Vec::new();
                    self.warm_records = warm_cache::load(
                        &config::cache_dir(),
                        now,
                        &self.config_fingerprint,
                        &self.profile_fingerprint,
                        &mut warnings,
                    );
                    self.warnings.extend(warnings);
                    self.warnings.extend(outcome.warnings.clone());
                    self.apply_warm_candidates(&outcome);
                    format!(
                        "Warmed {} candidate(s) from {} page(s)",
                        outcome.discovered.len(),
                        outcome.pages_fetched
                    )
                }
            }
            Err(error) => {
                self.warnings.push(format!("warm pass failed: {error}"));
                format!("Warm pass failed: {error}")
            }
        };
        if let Some(notice) = self.warm_notice.take() {
            status = format!("{notice}; {status}");
        }
        self.status = status;
    }

    fn apply_warm_candidates(&mut self, outcome: &WarmOutcome) {
        let mut candidates: Vec<Candidate> = self
            .candidates
            .iter()
            .filter(|candidate| !matches!(candidate.origin, CandidateOrigin::Discovered { .. }))
            .cloned()
            .collect();
        candidates.extend(discovered_to_candidates(&outcome.discovered, &self.games));
        let mut warnings = Vec::new();
        let mut matched = source::match_candidates(candidates, &self.games, &mut warnings);
        source::rank_candidates(&mut matched);
        self.warnings.extend(warnings);
        self.candidates = matched;
        self.redzone_available =
            redzone_control_available(&self.games, &self.candidates, self.clock.now());
    }

    fn start_warm_pass(&mut self, aggregator_id: Option<String>, notice: Option<&str>) {
        if self
            .warm_task
            .as_ref()
            .is_some_and(|task| !task.is_finished())
        {
            self.status = "Warm pass already in progress...".into();
            return;
        }
        if let Some(task) = self.warm_task.take() {
            let _ = task.join();
        }
        let now = self.clock.now();
        let limits = DiscoveryLimits {
            max_bytes: self.config.schedule.max_response_bytes,
            ..DiscoveryLimits::default()
        };
        let request = WarmRequest {
            registry: self.registry.clone(),
            profiles: self.profiles.clone(),
            games: self.games.clone(),
            assets: assets_with_aliases(&self.assets),
            session_headers: session_headers_for(
                &self.session_store,
                &self.registry,
                aggregator_id.as_deref(),
                now,
            ),
            limits,
            now,
            timeout: Duration::from_secs(self.config.schedule.timeout_seconds),
            config_fingerprint: self.config_fingerprint.clone(),
            profile_fingerprint: self.profile_fingerprint.clone(),
            cache_generation: warm_cache::generation(),
        };
        let runner = Arc::clone(&self.warm_runner);
        self.warm_task = Some(std::thread::spawn(move || {
            runner.run(&request).map(|outcome| (outcome, request))
        }));
        self.warm_notice = notice.map(str::to_owned);
        self.last_warm_notice = self.warm_notice.clone();
        self.status = "Warming candidates...".into();
    }

    fn warm_state(&self, event_key: &str) -> WarmState {
        if self
            .warm_task
            .as_ref()
            .is_some_and(|task| !task.is_finished())
        {
            return WarmState::Warming;
        }
        warm_state_for(&self.warm_records, event_key, self.clock.now())
    }

    fn board_click(&mut self, event: &BoardEvent) {
        let state = self.warm_state(&event.event_key);
        match warm_cache::click_action(state) {
            ClickAction::Launch => self.launch_event(event, "fresh warm cache"),
            ClickAction::LaunchAndRefresh => {
                self.launch_event(event, "stale warm cache");
                self.start_warm_pass(None, Some("Refreshing warm cache"));
            }
            ClickAction::WaitForWarm { seconds } => {
                self.pending_click = Some(PendingWarmClick {
                    event: event.clone(),
                    seconds,
                    started: self.clock.now(),
                });
                self.status = format!("Warming in progress; waiting up to {seconds}s");
            }
            ClickAction::StartWarmAndWait { seconds } => {
                self.start_warm_pass(None, Some("Starting bounded warm pass"));
                self.pending_click = Some(PendingWarmClick {
                    event: event.clone(),
                    seconds,
                    started: self.clock.now(),
                });
                self.status = format!("Warming {WARM_WAIT_SECONDS}s before launch");
            }
        }
    }

    fn launch_event(&mut self, event: &BoardEvent, source: &str) {
        if event.kind == EventKind::Redzone {
            self.watch_redzone();
        } else {
            self.watch_game(&event.event_id);
        }
        self.status.push_str(&format!(" ({source})"));
    }

    fn poll_pending_click(&mut self) {
        let Some(pending) = self.pending_click.clone() else {
            return;
        };
        let deadline = pending
            .started
            .checked_add_signed(ChronoDuration::seconds(pending.seconds as i64));
        if deadline.is_some_and(|deadline| self.clock.now() < deadline) {
            return;
        }
        let state = self.warm_state(&pending.event.event_key);
        if matches!(state, WarmState::Fresh | WarmState::Stale) {
            self.launch_event(&pending.event, "warm click completed");
        } else {
            self.status = "Warm pass did not produce a fresh stream; open Diagnostics".into();
            self.warnings.push(format!(
                "warm click for {} ended in {:?}; no fresh candidate was available",
                pending.event.event_key, state
            ));
        }
        self.pending_click = None;
    }

    fn apply_loaded(&mut self, result: Result<LoadedData, String>) {
        let notice = self.refresh_notice.take();
        let mut status = match result {
            Ok(loaded) => {
                let days = self.config.schedule.lookahead_days;
                let visible_games = games_for_lookahead(&loaded.games, self.clock.now(), days);
                let total_games = loaded.games.len();
                self.games = visible_games;
                self.candidates = loaded.candidates;
                self.redzone_available = loaded.redzone_available;
                self.assets = loaded.assets;
                if !self
                    .games
                    .iter()
                    .any(|game| game.game_id == self.selected_game_id)
                {
                    self.selected_game_id = self
                        .games
                        .first()
                        .map(|game| game.game_id.clone())
                        .unwrap_or_default();
                }
                let mut warnings = loaded.warnings;
                warnings.extend(self.assets.warnings.clone());
                if let Some(warning) = stale_warning_text(&self.assets) {
                    warnings.push(warning);
                }
                self.warnings = combine_warnings(&self.config_warnings, warnings);
                let stale = loaded.snapshot.is_stale();
                format!(
                    "{}; {}",
                    status_text(
                        self.games.len(),
                        total_games,
                        self.candidates.len(),
                        days,
                        stale
                    ),
                    self.assets.summary()
                )
            }
            Err(error) => {
                self.games.clear();
                self.candidates.clear();
                self.redzone_available = false;
                self.assets = empty_assets();
                self.selected_game_id.clear();
                self.warnings = self.config_warnings.clone();
                format!("Could not load schedule or sources: {error}")
            }
        };
        if let Some(notice) = notice {
            status = format!("{notice}; {status}");
        }
        self.status = status;
    }

    fn reload_config_warnings(&mut self) {
        self.config_warnings = match config::load() {
            Ok((_, warnings)) => warnings,
            Err(_) => Vec::new(),
        };
    }

    fn save_source_path(&mut self) {
        let input = self.source_path_input.clone();
        self.commit_source_path(&input);
    }

    fn commit_source_path(&mut self, input: &str) {
        let status = match apply_source_path_input(&mut self.config, input) {
            Ok(status) => status,
            Err(error) => {
                self.status = format!("Could not save source path: {error}");
                return;
            }
        };
        self.reload_config_warnings();
        self.refresh_with_notice(status);
    }

    fn choose_source_path(&mut self, path: PathBuf) {
        self.source_path_input = path.to_string_lossy().into_owned();
        self.commit_source_path(&self.source_path_input.clone());
    }

    fn session_key_for_selected(&self) -> Option<SessionKey> {
        let entry = self.registry.by_id(&self.selected_aggregator_id)?;
        SessionKey::from_url(&entry.id, &entry.url).ok()
    }

    fn solve_check(&mut self) {
        let Some(entry) = self.registry.by_id(&self.selected_aggregator_id).cloned() else {
            self.status = "Select an aggregator before starting a solve check".into();
            return;
        };
        match self.url_opener.open(&entry.url) {
            Ok(()) => {
                self.status = format!(
                    "Opened {} for a manual solve check; no automated solving is performed",
                    entry.id
                )
            }
            Err(error) => self.status = format!("Could not open {}: {error}", entry.id),
        }
    }

    fn i_solved_it(&mut self) {
        self.session_input_visible = true;
        self.status = format!(
            "Marked {} solved; paste the session cookie to save it. No automated solving is performed",
            self.selected_aggregator_id
        );
    }

    fn import_session(&mut self, cookie: &str) {
        let Some(key) = self.session_key_for_selected() else {
            self.status = "Select an aggregator before saving a session".into();
            return;
        };
        let bytes = cookie.len();
        match self.session_store.store(&key, cookie, self.clock.now()) {
            Ok(_) => {
                if let Err(error) = warm_cache::invalidate(&config::cache_dir()) {
                    self.warnings
                        .push(format!("warm cache invalidation failed: {error}"));
                }
                self.warm_records.clear();
                self.session_input_visible = false;
                self.session_cookie_input.clear();
                self.session_status = self.session_status_text();
                self.status = format!(
                    "{}; retrying a bounded warm pass",
                    session::diagnostic(&key, bytes, "stored")
                );
                self.start_warm_pass(
                    Some(key.aggregator_id.clone()),
                    Some("Manual session imported"),
                );
            }
            Err(error) => {
                self.status = format!("{}: {error}", session::diagnostic(&key, bytes, "rejected"));
            }
        }
    }

    fn delete_session(&mut self) {
        let Some(key) = self.session_key_for_selected() else {
            self.status = "Select an aggregator before deleting a session".into();
            return;
        };
        let bytes = self.session_cookie_input.len();
        match self.session_store.delete(&key) {
            Ok(()) => {
                self.session_status = self.session_status_text();
                self.status = session::diagnostic(&key, bytes, "deleted");
            }
            Err(error) => {
                self.status = format!(
                    "{}: {error}",
                    session::diagnostic(&key, bytes, "delete_failed")
                )
            }
        }
    }

    fn session_status_text(&self) -> String {
        let Some(key) = self.session_key_for_selected() else {
            return "no aggregator selected".into();
        };
        match self.session_store.metadata(&key) {
            Ok(Some(metadata)) if self.clock.now() >= metadata.expires_at => {
                "session expired; run Solve check again".into()
            }
            Ok(Some(metadata)) => format!(
                "session stored for {}; expires {}",
                metadata.host,
                metadata
                    .expires_at
                    .with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M")
            ),
            Ok(None) => "no session stored; run Solve check if discovery is blocked".into(),
            Err(error) => format!("session status unavailable: {error}"),
        }
    }

    fn save_lookahead(&mut self) {
        let input = self.lookahead_input.clone();
        let status = match apply_lookahead_input(&mut self.config, &input) {
            Ok(status) => status,
            Err(error) => {
                self.status = format!("Could not save lookahead: {error}");
                return;
            }
        };
        self.reload_config_warnings();
        self.refresh_with_notice(status);
    }

    fn save_league_filter(&mut self, filter: LeagueFilter) {
        let status = match apply_league_filter(&mut self.config, filter) {
            Ok(status) => status,
            Err(error) => {
                self.status = format!("Could not save league filter: {error}");
                return;
            }
        };
        self.reload_config_warnings();
        self.refresh_with_notice(status);
    }

    fn save_default_config(&mut self) {
        let suggested = config::config_path();
        let Some(path) = self.config_saver.save_path(&suggested) else {
            self.status = "Default config generation cancelled.".to_string();
            return;
        };
        match config::write_default_config_to(&path) {
            Ok(()) => {
                let message = format!("Default configuration written to {}", path.display());
                self.status = message.clone();
                if path == suggested {
                    self.reload_config_warnings();
                    self.refresh_with_notice(message);
                }
            }
            Err(error) => {
                self.status = format!("Could not write default config: {error}");
            }
        }
    }

    fn save_view_mode(&mut self, mode: ViewMode) {
        let status = match apply_view_mode_input(&mut self.config, mode) {
            Ok(status) => status,
            Err(error) => {
                self.status = format!("Could not save view mode: {error}");
                return;
            }
        };
        self.view_mode = mode;
        self.reload_config_warnings();
        self.status = format!("{status}; {}", self.status);
    }

    fn set_assets_enabled(&mut self, enabled: bool) {
        let status = match apply_asset_toggle(&mut self.config, enabled) {
            Ok(status) => status,
            Err(error) => {
                self.status = format!("Could not save team asset setting: {error}");
                return;
            }
        };
        self.reload_config_warnings();
        self.refresh_with_notice(status);
    }

    fn refresh_assets(&mut self) {
        self.refresh_with_notice("Team assets refreshed");
    }

    fn eligible_candidates_for(&self, game_id: &str) -> Vec<Candidate> {
        let mut candidates: Vec<Candidate> = self
            .candidates
            .iter()
            .filter(|candidate| candidate.game_id == game_id && candidate.eligible())
            .cloned()
            .collect();
        source::rank_candidates(&mut candidates);
        let mut scored = self.scored_candidates(&candidates);
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.into_iter().map(|(candidate, _)| candidate).collect()
    }

    fn scored_candidates(&self, candidates: &[Candidate]) -> Vec<(Candidate, f64)> {
        candidates
            .iter()
            .cloned()
            .map(|candidate| {
                let score = self.selection_policy.score_candidate(
                    &candidate,
                    &self.device_capability,
                    &self.network_capability,
                );
                (candidate, score)
            })
            .collect()
    }

    fn watch_game(&mut self, game_id: &str) {
        let candidates = self.eligible_candidates_for(game_id);
        if candidates.is_empty() {
            self.status = format!(
                "No healthy stream is available for {game_id}; other games remain playable"
            );
            return;
        }
        self.launch_with_fallback(candidates, game_id);
    }

    fn watch_redzone(&mut self) {
        if !self.redzone_available {
            self.status = "RedZone is not available outside the Sunday window or without a healthy channel feed".into();
            return;
        }
        let candidates: Vec<Candidate> = self
            .candidates
            .iter()
            .filter(|candidate| {
                candidate.channel == Some(ChannelKind::RedZone) && candidate.eligible()
            })
            .cloned()
            .collect();
        if candidates.is_empty() {
            self.status = "No healthy RedZone feed is available".into();
            return;
        }
        self.launch_with_fallback(candidates, "RedZone");
    }

    fn launch_with_fallback(&mut self, candidates: Vec<Candidate>, label: &str) {
        let mut errors = Vec::new();
        for candidate in candidates.into_iter().take(3) {
            match self.launch_candidate(candidate.clone(), label) {
                Ok(()) => return,
                Err(error) => errors.push(format!("{}: {error}", candidate.id)),
            }
        }
        if errors.len() >= 3 {
            self.status = format!(
                "Three launch attempts failed for {label}; open Diagnostics: {}",
                errors.join("; ")
            );
        } else {
            self.status = format!("No launchable stream for {label}: {}", errors.join("; "));
        }
        self.warnings.push(format!(
            "launch fallback failed for {label}: {}",
            errors.join("; ")
        ));
    }

    fn mark_candidate_failed(&mut self, candidate_id: &str, error: &str) {
        if let Some(candidate) = self
            .candidates
            .iter_mut()
            .find(|candidate| candidate.id == candidate_id)
        {
            candidate.health = CandidateHealth::Failed;
            candidate.human_pass = false;
            candidate
                .reason
                .push_str(&format!("; player rejected: {error}"));
        }
    }

    fn launch_candidate(&mut self, chosen: Candidate, label: &str) -> Result<(), String> {
        let display = self
            .displays
            .iter()
            .find(|display| display.id == self.selected_display)
            .cloned()
            .or_else(|| layout::primary_display(&self.displays).cloned());
        let Some(display) = display else {
            let error = "No display is available for playback".to_owned();
            self.status = error.clone();
            return Err(error);
        };
        if !resolver::is_safe_candidate_url(&chosen.url) {
            let error = "Refusing to launch an unsafe stream URL".to_owned();
            self.status = error.clone();
            return Err(error);
        }
        let requested = self.requested_rect(&display, self.active.len());
        let placed = layout::fit_to_display(requested, &display);
        let screen = self
            .displays
            .iter()
            .position(|candidate| candidate.id == display.id)
            .unwrap_or(0);
        let mut request = LaunchRequest::new(chosen.id.clone(), chosen.url.clone());
        request.player = chosen.player.clone();
        request.screen = Some(screen as i32);
        request.geometry = Some(playback::geometry_string(&placed));
        if let Some(entry) = self.registry.by_id(&chosen.source_id) {
            let profile = self
                .profiles
                .iter()
                .find(|profile| {
                    entry
                        .host()
                        .is_some_and(|host| host.eq_ignore_ascii_case(&profile.host))
                })
                .cloned()
                .unwrap_or_else(site_profile::SiteProfile::generic);
            let session_header = SessionKey::from_url(&entry.id, &entry.url)
                .ok()
                .and_then(|key| {
                    self.session_store
                        .header(&key, self.clock.now())
                        .ok()
                        .flatten()
                });
            if resolver::is_allowed_fetch_url(&chosen.url, entry, &profile)
                && let Ok(headers) =
                    resolver::headers_for(entry, &profile, session_header.as_deref())
            {
                for header in headers {
                    if header.name == resolver::AllowedHeader::Cookie {
                        request.cookie_header = Some(header.value);
                    } else {
                        request
                            .headers
                            .push(format!("{}: {}", header.name.as_str(), header.value));
                    }
                }
            }
        }
        let launched = match self.launcher.launch(request) {
            Ok(launched) => launched,
            Err(error) => {
                self.status = format!("Could not start playback: {error}");
                self.mark_candidate_failed(&chosen.id, &error);
                return Err(error);
            }
        };
        let placement = if self.layout_mode == LayoutMode::Grid {
            None
        } else {
            Some(self.place_launched(&launched, placed))
        };
        let capacity_note = if self.device_capability.check_concurrency_warning().is_some() {
            " (capacity warning)"
        } else {
            ""
        };
        self.status = format!(
            "Watching {} via {} ({}) — {}{}",
            label, chosen.id, launched.player, chosen.reason, capacity_note
        );
        self.active.insert(
            chosen.id.clone(),
            ActiveWindow {
                game_id: chosen.game_id.clone(),
                reason: chosen.reason.clone(),
                player: launched.player.clone(),
                launched,
            },
        );
        self.device_capability.set_active_streams(self.active.len());
        if self.layout_mode == LayoutMode::Grid {
            self.arrange_grid(&display.id);
        } else if let Some(placement) = placement {
            self.upsert_layout_record(
                &chosen.id,
                &display.id,
                LayoutMode::PopOut,
                None,
                Some(placement.clone()),
            );
            let _ = layout::save_state(&self.layout_state);
            self.push_placement_status(&placement);
        }
        Ok(())
    }

    fn requested_rect(&self, display: &Display, active_count: usize) -> Rect {
        if self.layout_mode == LayoutMode::Grid {
            let tiles = layout::grid_bounds(display.bounds(), active_count + 1);
            return tiles
                .get(active_count)
                .copied()
                .unwrap_or_else(|| layout::fit_to_display(centered_rect(display), display));
        }
        layout::fit_to_display(centered_rect(display), display)
    }

    fn place_launched(&self, launched: &LaunchedPlayer, requested: Rect) -> Placement {
        if launched.player != "mpv" {
            return layout::manual_placement(
                self.native_display.kind(),
                requested,
                manual_placement_reason(
                    self.native_display.kind(),
                    "automatic placement requires mpv IPC",
                ),
            );
        }
        if !self.native_display.can_place() {
            return layout::manual_placement(
                self.native_display.kind(),
                requested,
                manual_placement_reason(
                    self.native_display.kind(),
                    "native window movement is unavailable",
                ),
            );
        }
        let handle = self.runtime.block_on(mpv_ipc::query_window_id_with_timeout(
            &launched.endpoint,
            Duration::from_millis(700),
        ));
        match handle {
            Ok(handle) => {
                place_native_window(&self.native_display, handle, requested, &self.displays)
            }
            Err(error) => layout::manual_placement(
                self.native_display.kind(),
                requested,
                manual_placement_reason(
                    self.native_display.kind(),
                    format!("could not query the player window: {error}"),
                ),
            ),
        }
    }

    fn arrange_grid(&mut self, display_id: &str) {
        let Some(display) = self
            .displays
            .iter()
            .find(|display| display.id == display_id)
            .cloned()
        else {
            return;
        };
        let stream_ids: Vec<String> = self.active.keys().cloned().collect();
        let tiles = layout::grid_bounds(display.bounds(), stream_ids.len());
        let mut manual = false;
        for (index, stream_id) in stream_ids.iter().enumerate() {
            let Some(launched) = self
                .active
                .get(stream_id)
                .map(|window| window.launched.clone())
            else {
                continue;
            };
            let placement = self.place_launched(&launched, tiles[index]);
            manual |= placement.status == PlacementStatus::Manual;
            self.upsert_layout_record(
                stream_id,
                &display.id,
                LayoutMode::Grid,
                Some(index),
                Some(placement),
            );
        }
        let _ = layout::save_state(&self.layout_state);
        self.status = format!(
            "Arranged {} external player windows on {}{}",
            stream_ids.len(),
            display.name,
            if manual {
                "; some windows require manual placement"
            } else {
                ""
            }
        );
    }

    fn push_placement_status(&mut self, placement: &Placement) {
        if placement.status == PlacementStatus::Manual {
            self.status.push_str("; ");
            self.status.push_str(
                placement
                    .reason
                    .as_deref()
                    .unwrap_or("manual placement may be required"),
            );
        }
    }

    fn stop_stream(&mut self, stream_id: &str) {
        if let Err(error) = self.launcher.stop(stream_id) {
            self.status = format!("Could not stop {stream_id}: {error}");
            return;
        }
        self.clear_active_stream(stream_id);
        self.status = format!("Stopped {stream_id}");
    }

    fn clear_active_stream(&mut self, stream_id: &str) {
        self.active.remove(stream_id);
        self.layout_state
            .records
            .retain(|record| record.stream_id != stream_id);
        let _ = layout::save_state(&self.layout_state);
        self.device_capability.set_active_streams(self.active.len());
        self.stream_telemetry.handle_disconnect(stream_id);
    }

    fn reap_finished_players(&mut self) {
        let finished = self.launcher.finished();
        if finished.is_empty() {
            return;
        }
        for stream_id in &finished {
            self.clear_active_stream(stream_id);
        }
        if finished.len() == 1 {
            self.status = format!("Stream ended: {}", finished[0]);
        } else {
            self.status = format!("{} streams ended", finished.len());
        }
    }

    fn poll_stream_telemetry(&mut self) {
        if self.last_telemetry_poll.elapsed() < Duration::from_secs(10) {
            return;
        }
        self.last_telemetry_poll = Instant::now();
        self.network_capability.update_age();
        let active: Vec<(String, String, String)> = self
            .active
            .iter()
            .map(|(id, window)| {
                (
                    id.clone(),
                    window.player.clone(),
                    window.launched.endpoint.clone(),
                )
            })
            .collect();
        for (stream_id, player, endpoint) in active {
            if player != "mpv" {
                continue;
            }
            match self.runtime.block_on(mpv_ipc::query_telemetry_with_timeout(
                &endpoint,
                Duration::from_millis(150),
            )) {
                Ok(snapshot) => {
                    let cache_state = if snapshot.buffering || snapshot.paused {
                        CacheState::Stale
                    } else {
                        CacheState::Fresh
                    };
                    self.stream_telemetry.record_sample(
                        &stream_id,
                        TelemetrySample {
                            timestamp: Instant::now(),
                            bitrate_kbps: snapshot.bitrate_kbps,
                            resolution: (snapshot.width, snapshot.height),
                            frame_rate: snapshot.frame_rate,
                            dropped_frames: snapshot.dropped_frames,
                            cache_state,
                        },
                    );
                }
                Err(_) => {
                    self.stream_telemetry.handle_disconnect(&stream_id);
                }
            }
        }
    }

    fn upsert_layout_record(
        &mut self,
        stream_id: &str,
        display_id: &str,
        mode: LayoutMode,
        tile: Option<usize>,
        placement: Option<Placement>,
    ) {
        if let Some(record) = self
            .layout_state
            .records
            .iter_mut()
            .find(|record| record.stream_id == stream_id)
        {
            record.display_id = display_id.into();
            record.mode = mode;
            record.tile = tile;
            record.placement = placement;
            return;
        }
        self.layout_state.records.push(LayoutRecord {
            stream_id: stream_id.into(),
            mode,
            display_id: display_id.into(),
            tile,
            placement,
        });
    }

    fn assign_display(&mut self, stream_id: &str, display_id: &str) {
        let Some(display) = self
            .displays
            .iter()
            .find(|display| display.id == display_id)
            .cloned()
        else {
            return;
        };
        if self.layout_mode == LayoutMode::Grid {
            self.arrange_grid(&display.id);
            return;
        }
        let Some(launched) = self
            .active
            .get(stream_id)
            .map(|window| window.launched.clone())
        else {
            self.upsert_layout_record(stream_id, &display.id, LayoutMode::PopOut, None, None);
            let _ = layout::save_state(&self.layout_state);
            self.status = format!("Assigned {stream_id} to {display_id}");
            return;
        };
        let requested = layout::fit_to_display(centered_rect(&display), &display);
        let placement = self.place_launched(&launched, requested);
        self.upsert_layout_record(
            stream_id,
            &display.id,
            LayoutMode::PopOut,
            None,
            Some(placement.clone()),
        );
        let _ = layout::save_state(&self.layout_state);
        self.status = format!("Assigned {stream_id} to {}", display.name);
        self.push_placement_status(&placement);
    }

    fn check_display_topology(&mut self, frame: &eframe::Frame) {
        if self.last_display_check.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_display_check = Instant::now();
        let displays = displays_from_frame(frame);
        if displays.is_empty() || (self.displays_initialized && displays == self.displays) {
            return;
        }
        let topology_changed = self.displays_initialized;
        self.displays_initialized = true;
        self.layout_state = layout::resolve_disconnects(&self.layout_state, &displays);
        if !displays
            .iter()
            .any(|display| display.id == self.selected_display)
        {
            self.selected_display = layout::primary_display(&displays)
                .map(|display| display.id.clone())
                .unwrap_or_default();
        }
        self.displays = displays;
        if topology_changed {
            let _ = layout::save_state(&self.layout_state);
            self.status = "Display topology changed; stored layouts were reconciled".into();
        }
    }
}

impl App {
    fn team_chip(&mut self, ui: &mut egui::Ui, abbreviation: &str) {
        render_team_chip(ui, &self.assets, &mut self.texture_cache, abbreviation);
    }

    fn ui_game_list(&mut self, ui: &mut egui::Ui) {
        let games = self.games.clone();
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("Away");
                    ui.strong("Home");
                    ui.label("Matchup");
                });
                ui.separator();
                for game in games {
                    ui.horizontal(|ui| {
                        ui.label("Away");
                        self.team_chip(ui, &game.away_team);
                        ui.separator();
                        ui.label("Home");
                        self.team_chip(ui, &game.home_team);
                        if ui.button(game_summary_text(&game)).clicked() {
                            self.watch_game(&game.game_id);
                        }
                        if ui.button("Inspect").clicked() {
                            self.selected_game_id = game.game_id.clone();
                            self.save_view_mode(ViewMode::Detail);
                        }
                        if ui.button("Watch").clicked() {
                            self.watch_game(&game.game_id);
                        }
                    });
                }
            });
    }

    fn ui_game_detail(&mut self, ui: &mut egui::Ui) {
        if ui.button("Back to Games").clicked() {
            self.selected_game_id.clear();
            self.save_view_mode(ViewMode::List);
            return;
        }
        let Some(game) = self
            .games
            .iter()
            .find(|game| game.game_id == self.selected_game_id)
            .cloned()
        else {
            ui.label(detail_empty_message());
            return;
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.small("Away");
                self.team_chip(ui, &game.away_team);
            });
            ui.vertical(|ui| {
                ui.small("Home");
                self.team_chip(ui, &game.home_team);
            });
        });
        let assets = self.assets.clone();
        ui.label(matchup_identity_text(
            &game.away_team,
            &game.home_team,
            &assets,
        ));
        let candidates: Vec<Candidate> = self
            .candidates
            .iter()
            .filter(|candidate| candidate.game_id == game.game_id)
            .cloned()
            .collect();
        for line in detail_view_lines(&game, &candidates) {
            ui.label(line);
        }
        if candidates.is_empty() {
            ui.label(detail_without_candidates_message());
            return;
        }
        let mut choose_stream = self.choose_stream_mode;
        ui.checkbox(&mut choose_stream, "Choose stream");
        self.choose_stream_mode = choose_stream;
        let scored = self.scored_candidates(&candidates);
        for (candidate, score) in &scored {
            let label = candidate.label.clone();
            let reason = candidate.reason.clone();
            let id = candidate.id.clone();
            ui.horizontal(|ui| {
                ui.label(format!("{label}: {reason}"));
                ui.small(format!("score {:.1}", score));
                if ui.button("Launch").clicked() {
                    let _ = self.launch_candidate(candidate.clone(), &id);
                }
            });
            if self.choose_stream_mode {
                let chosen = self.chosen_stream_id.as_deref() == Some(id.as_str());
                if ui.radio(chosen, format!("Choose {label}")).clicked() {
                    self.chosen_stream_id = Some(id.clone());
                }
            }
        }
        if self.choose_stream_mode && ui.button("Launch chosen").clicked() {
            if let Some(id) = self.chosen_stream_id.clone()
                && let Some(candidate) = candidates.iter().find(|candidate| candidate.id == id)
            {
                let _ = self.launch_candidate(candidate.clone(), &id);
            } else {
                self.status = "Choose a stream before launching".into();
            }
        }
    }

    fn ui_game_grid(&mut self, ui: &mut egui::Ui) {
        let games = self.games.clone();
        let assets = self.assets.clone();
        let mut texture_cache = std::mem::take(&mut self.texture_cache);
        render_game_grid(
            ui,
            &games,
            &assets,
            &mut texture_cache,
            |action| match action {
                GridAction::Inspect(game_id) => {
                    self.selected_game_id = game_id;
                    self.save_view_mode(ViewMode::Detail);
                }
                GridAction::Watch(game_id) => self.watch_game(&game_id),
            },
        );
        self.texture_cache = texture_cache;
    }

    fn ui_game_board(&mut self, ui: &mut egui::Ui) {
        let assets = self.assets.clone();
        let events = board_events(&self.games, &self.candidates, &assets, self.clock.now());
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .show(ui, |ui| {
                for event in events {
                    let state = self.warm_state(&event.event_key);
                    ui.group(|ui| {
                        ui.label(board_tile_label(&event, state));
                        if state == WarmState::Failed {
                            ui.colored_label(egui::Color32::RED, "Warm failed — open Diagnostics");
                        }
                        if ui.button(format!("Watch {}", event.label)).clicked() {
                            self.board_click(&event);
                        }
                        if event.kind == EventKind::Game
                            && let Some(game) = self
                                .games
                                .iter()
                                .find(|game| game.game_id == event.event_id)
                                .cloned()
                        {
                            let mut texture_cache = std::mem::take(&mut self.texture_cache);
                            ui.horizontal(|ui| {
                                ui.label("Away");
                                render_team_chip(ui, &assets, &mut texture_cache, &game.away_team);
                                ui.label("Home");
                                render_team_chip(ui, &assets, &mut texture_cache, &game.home_team);
                            });
                            self.texture_cache = texture_cache;
                        }
                    });
                }
            });
    }

    fn ui_settings(&mut self, ui: &mut egui::Ui) {
        let session_status = self.session_status_text();
        let mut controls = SettingsControlState {
            source_path_input: self.source_path_input.clone(),
            lookahead_input: self.lookahead_input.clone(),
            league_filter: self.config.schedule.league_filter,
            view_mode: self.view_mode,
            assets_enabled: self.config.assets.enabled,
            session: SessionPanelState {
                aggregator_ids: self
                    .registry
                    .aggregators
                    .iter()
                    .map(|entry| entry.id.clone())
                    .collect(),
                selected_id: self.selected_aggregator_id.clone(),
                cookie_input: self.session_cookie_input.clone(),
                input_visible: self.session_input_visible,
                status: session_status.clone(),
            },
            ..SettingsControlState::default()
        };
        let chooser = Arc::clone(&self.source_chooser);
        render_settings_controls_with(ui, &mut controls, chooser.as_ref());
        self.source_path_input = controls.source_path_input;
        self.lookahead_input = controls.lookahead_input;
        self.view_mode = controls.view_mode;
        self.session_status = session_status;
        self.selected_aggregator_id = controls.session.selected_id;
        self.session_cookie_input = controls.session.cookie_input;
        self.session_input_visible = controls.session.input_visible;
        if controls.clear_source {
            self.source_path_input.clear();
        }
        if let Some(path) = controls.chosen_source {
            self.choose_source_path(path);
        } else if controls.choose_source || controls.clear_source {
            if controls.choose_source && self.source_path_input.is_empty() {
                self.status = "No source file was chosen".into();
            } else {
                self.save_source_path();
            }
        }
        if controls.apply_lookahead {
            self.save_lookahead();
        }
        if let Some(filter) = controls.pending_league {
            self.save_league_filter(filter);
        }
        if let Some(mode) = controls.pending_mode {
            self.save_view_mode(mode);
        }
        if let Some(enabled) = controls.pending_assets {
            self.set_assets_enabled(enabled);
        }
        if controls.refresh_assets {
            self.refresh_assets();
        }
        if controls.warm_now {
            self.start_warm_pass(None, Some("Manual warm requested"));
        }
        if controls.generate_default_config {
            self.save_default_config();
        }

        if controls.solve_check {
            self.solve_check();
        }
        if controls.solved_clicked {
            self.i_solved_it();
        }
        if controls.save_session {
            let cookie = self.session_cookie_input.clone();
            self.import_session(&cookie);
        }
        if controls.delete_session {
            self.delete_session();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let now = self.clock.now();
        self.poll_refresh();
        self.poll_warm();
        self.check_auto_warm(now);
        self.poll_pending_click();
        self.reap_finished_players();
        self.poll_stream_telemetry();
        self.check_display_topology(frame);
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Games");
            ui.label(&self.status);
            if let Some(warning) = stale_warning_text(&self.assets) {
                ui.label(warning);
            }
            ui.label(schedule_view_summary(&self.games, self.view_mode));
            if ui.button("Refresh schedule and sources").clicked() {
                self.refresh();
            }
            ui.horizontal(|ui| {
                ui.label("Layout");
                ui.radio_value(&mut self.layout_mode, LayoutMode::PopOut, "Pop-out");
                ui.radio_value(&mut self.layout_mode, LayoutMode::Grid, "External grid");
            });
            ui.label(format!(
                "Window backend: {:?}",
                self.native_display.kind()
            ));
            let target_display_ids: Vec<String> =
                self.displays.iter().map(|display| display.id.clone()).collect();
            egui::ComboBox::from_label("Display for new streams")
                .selected_text(
                    self.displays
                        .iter()
                        .enumerate()
                        .find(|(_, display)| display.id == self.selected_display)
                        .map(|(index, display)| display_label(display, index))
                        .unwrap_or_else(|| "No display detected".to_owned()),
                )
                .show_ui(ui, |ui| {
                    for (index, id) in target_display_ids.iter().enumerate() {
                        let name = self
                            .displays
                            .iter()
                            .find(|display| &display.id == id)
                            .map(|display| display_label(display, index))
                            .unwrap_or_else(|| id.clone());
                        if ui
                            .selectable_label(self.selected_display == *id, name.clone())
                            .clicked()
                        {
                            self.selected_display = id.clone();
                        }
                    }
                });
            if self.native_display.kind() == WindowBackendKind::Wayland {
                ui.label(
                    "Wayland does not allow reliable window moving; place player windows manually when prompted.",
                );
            }
            let manual_count = self
                .layout_state
                .records
                .iter()
                .filter(|record| {
                    record
                        .placement
                        .as_ref()
                        .is_some_and(|placement| placement.status == PlacementStatus::Manual)
                })
                .count();
            if manual_count > 0 {
                ui.label(format!(
                    "{manual_count} player window(s) require manual placement; intended bounds are saved in the layout state."
                ));
            }
            ui.separator();
            self.ui_settings(ui);
            ui.separator();
            if self.redzone_available && ui.button("Watch NFL RedZone").clicked() {
                self.watch_redzone();
            }
            if self.games.is_empty() {
                ui.label("No games in the current schedule window.");
            } else {
                match self.view_mode {
                    ViewMode::List => self.ui_game_list(ui),
                    ViewMode::Detail => self.ui_game_detail(ui),
                    ViewMode::Grid => self.ui_game_grid(ui),
                    ViewMode::Board => self.ui_game_board(ui),
                }
            }
            ui.separator();
            ui.heading("Active windows");
            if self.active.is_empty() {
                ui.label("No streams are playing.");
            }
            let display_ids: Vec<String> = self
                .displays
                .iter()
                .map(|display| display.id.clone())
                .collect();
            let active_ids: Vec<String> = self.active.keys().cloned().collect();
            for stream_id in active_ids {
                let Some(window) = self.active.get(&stream_id) else {
                    continue;
                };
                let game_id = window.game_id.clone();
                let reason = window.reason.clone();
                let player = window.player.clone();
                let endpoint = window.launched.endpoint.clone();
                let assigned = self
                    .layout_state
                    .records
                    .iter()
                    .find(|record| record.stream_id == stream_id)
                    .map(|record| record.display_id.clone())
                    .unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label(format!("{game_id}: {stream_id} via {player}"));
                    if ui.button("Stop").clicked() {
                        self.stop_stream(&stream_id);
                    }
                });
                ui.label(format!("Why this stream: {reason}"));
                ui.label(format!("Player endpoint: {endpoint}"));
                let placement = self
                    .layout_state
                    .records
                    .iter()
                    .find(|record| record.stream_id == stream_id)
                    .and_then(|record| record.placement.clone());
                if let Some(placement) = placement {
                    ui.label(format!(
                        "Placement: {:?} on {:?}{}",
                        placement.status,
                        placement.backend,
                        placement
                            .reason
                            .map(|reason| format!(" — {reason}"))
                            .unwrap_or_default()
                    ));
                }
                egui::ComboBox::from_label(format!("Display for {game_id}"))
                    .selected_text(
                        self.displays
                            .iter()
                            .enumerate()
                            .find(|(_, display)| display.id == assigned)
                            .map(|(index, display)| display_label(display, index))
                            .unwrap_or_else(|| "No display detected".to_owned()),
                    )
                    .show_ui(ui, |ui| {
                        for (index, id) in display_ids.iter().enumerate() {
                            let name = self
                                .displays
                                .iter()
                                .find(|display| &display.id == id)
                                .map(|display| display_label(display, index))
                                .unwrap_or_else(|| id.clone());
                            if ui
                                .selectable_label(assigned == *id, name.clone())
                                .clicked()
                            {
                                self.assign_display(&stream_id, id);
                            }
                        }
                    });
            }
            ui.separator();
            ui.collapsing("Diagnostics", |ui| {
                for warning in &self.warnings {
                    ui.label(warning);
                }
                if self.warnings.is_empty() {
                    ui.label("No diagnostics.");
                }
                ui.label(format!("Log file: {}", diagnostics::log_path().display()));
            });
        });
    }
}

fn combine_warnings(config_warnings: &[String], loaded_warnings: Vec<String>) -> Vec<String> {
    let mut warnings = config_warnings.to_vec();
    warnings.extend(loaded_warnings);
    warnings
}

pub struct LoadedData {
    pub games: Vec<schedule::Game>,
    pub candidates: Vec<Candidate>,
    pub redzone_available: bool,
    pub warnings: Vec<String>,
    pub snapshot: ScheduleSnapshot,
    pub assets: TeamAssets,
}

fn discovery_warnings(
    enabled_aggregators: usize,
    scheduled_games: bool,
    pages_fetched: usize,
    discovered: usize,
) -> Vec<String> {
    let mut warnings = Vec::new();
    if enabled_aggregators == 0 {
        warnings
            .push("no aggregators are enabled; enable one in Settings to discover streams".into());
    } else if scheduled_games && pages_fetched == 0 {
        warnings.push(format!(
            "discovery fetched no pages from {enabled_aggregators} enabled aggregator(s); check your network and session cookie"
        ));
    } else if scheduled_games && discovered == 0 {
        warnings.push(format!(
            "discovery fetched {pages_fetched} page(s) but found no stream candidates for the scheduled games"
        ));
    }
    warnings
}

pub async fn load_data_with_services(
    config: &Config,
    runner: &dyn WarmDiscoveryRunner,
    store: &SessionStore,
    clock: &dyn Clock,
    session_aggregator: Option<&str>,
) -> Result<LoadedData, String> {
    let now = clock.now();
    let season = now.year() as u16;
    let timeout = std::time::Duration::from_secs(config.schedule.timeout_seconds);
    let league = schedule::fetch_league_schedule_lazy(
        config.schedule.league_filter,
        season,
        || {
            let http = ReqwestScheduleHttpClient::new(timeout)?;
            Ok(schedule::NflScheduleProvider::with_defaults(
                http,
                config::cache_dir(),
                config.schedule.clone(),
            ))
        },
        || {
            let http = ReqwestScheduleHttpClient::new(timeout)?;
            Ok(schedule::CfbScheduleProvider::with_defaults(
                http,
                config::cache_dir(),
                config.schedule.clone(),
            ))
        },
    )
    .await
    .map_err(|error| error.to_string())?;
    let snapshot = league.snapshot;
    let mut warnings = league.warnings;
    if let Err(error) = stream_hub_core::research_targets::load_or_seed(&config::config_dir()) {
        warnings.push(format!(
            "research target config could not be seeded: {error}"
        ));
    }
    let assets = if config.assets.enabled {
        let timeout = std::time::Duration::from_secs(config.schedule.timeout_seconds);
        let mut merged = empty_assets();
        let mut any_success = false;
        let leagues = match config.schedule.league_filter {
            stream_hub_core::config::LeagueFilter::Nfl => vec!["nfl"],
            stream_hub_core::config::LeagueFilter::Cfb => vec!["cfb"],
            stream_hub_core::config::LeagueFilter::Both => vec!["nfl", "cfb"],
        };
        for league in leagues {
            let http = team_assets::ReqwestTeamAssetsHttpClient::new(timeout)
                .map_err(|error| error.to_string())?;
            let provider = match league {
                "cfb" => team_assets::CsvTeamAssetsProvider::cfb_defaults(
                    http,
                    config::cache_dir(),
                    config.schedule.clone(),
                ),
                _ => team_assets::CsvTeamAssetsProvider::nfl_defaults(
                    http,
                    config::cache_dir(),
                    config.schedule.clone(),
                ),
            };
            match provider.fetch().await {
                Ok(fetched) => {
                    any_success = true;
                    merged.fetched_at = if merged.teams.is_empty() {
                        fetched.fetched_at
                    } else {
                        merged.fetched_at.min(fetched.fetched_at)
                    };
                    merged.served_from_cache |= fetched.served_from_cache;
                    merged.cache_state = match (merged.cache_state, fetched.cache_state) {
                        (CacheState::Stale, _) | (_, CacheState::Stale) => CacheState::Stale,
                        (CacheState::Fresh, _) | (_, CacheState::Fresh) => CacheState::Fresh,
                        _ => CacheState::Uncached,
                    };
                    merged.warnings.extend(fetched.warnings);
                    for (key, value) in fetched.teams {
                        merged.teams.entry(key).or_insert(value);
                    }
                }
                Err(error) => merged
                    .warnings
                    .push(format!("{league} team assets unavailable: {error}")),
            }
        }
        if !any_success && merged.teams.is_empty() {
            merged
                .warnings
                .push("team abbreviations will be shown without images".to_owned());
        }
        merged
    } else {
        let mut disabled = empty_assets();
        disabled
            .warnings
            .push("team assets are disabled in Settings".to_owned());
        disabled
    };
    let registry = AggregatorRegistry::load(&config::config_dir())
        .unwrap_or_else(|_| AggregatorRegistry::seed());
    let enabled_aggregators = registry.enabled().count();
    let profiles = site_profile::built_in_profiles();
    let config_fingerprint = registry.fingerprint();
    let profile_fingerprint = site_profile::profiles_fingerprint(&profiles);
    let request = WarmRequest {
        registry: registry.clone(),
        profiles,
        games: snapshot.games.clone(),
        assets: assets_with_aliases(&assets),
        session_headers: session_headers_for(store, &registry, session_aggregator, now),
        limits: DiscoveryLimits {
            max_bytes: config.schedule.max_response_bytes,
            ..DiscoveryLimits::default()
        },
        now,
        timeout: Duration::from_secs(config.schedule.timeout_seconds),
        config_fingerprint: config_fingerprint.clone(),
        profile_fingerprint: profile_fingerprint.clone(),
        cache_generation: warm_cache::generation(),
    };
    let outcome = runner.run(&request)?;
    warnings.extend(outcome.warnings.clone());
    if request.cache_generation != warm_cache::generation() {
        warnings.push("warm pass superseded by a session change".to_owned());
    } else {
        let records = warm_records_from_outcome(&outcome, &request);
        if let Err(error) = write_warm_records(records, now) {
            warnings.push(format!("warm cache could not be written: {error}"));
        }
    }
    warnings.extend(discovery_warnings(
        enabled_aggregators,
        !snapshot.games.is_empty(),
        outcome.pages_fetched,
        outcome.discovered.len(),
    ));
    let mut candidates = discovered_to_candidates(&outcome.discovered, &snapshot.games);
    if let Some(path) = &config.source.path {
        if path.exists() {
            let load =
                source::load_file(path, &config.source).map_err(|error| error.to_string())?;
            warnings.extend(load.warnings);
            candidates.extend(load.candidates);
        } else {
            warnings.push(format!(
                "no source file at {path:?}; create one with the presets command"
            ));
        }
    } else {
        warnings.push("no source file configured; create one to add candidates".into());
    }
    let reports = reports::load().map_err(|error| error.to_string())?;
    reports::apply_to_candidates(&reports, &mut candidates);
    let mut matched = source::match_candidates(candidates, &snapshot.games, &mut warnings);
    source::rank_candidates(&mut matched);
    let redzone_available = redzone_control_available(&snapshot.games, &matched, now);
    Ok(LoadedData {
        games: snapshot.games.clone(),
        candidates: matched,
        redzone_available,
        warnings,
        snapshot,
        assets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_from_headless_frame_are_empty() {
        assert!(displays_from_frame(&eframe::Frame::_new_kittest()).is_empty());
    }

    #[test]
    fn monitor_name_guess_labels_common_sizes() {
        assert_eq!(
            monitor_name_guess(3024, 1964, true),
            "Built-in Retina display"
        );
        assert_eq!(
            monitor_name_guess(1920, 1080, false),
            "HD display (1080p class)"
        );
    }

    #[test]
    fn display_label_includes_primary_and_geometry() {
        let display = Display {
            id: "d1".into(),
            name: String::new(),
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
            primary: false,
        };
        assert!(display_label(&display, 0).contains("2560x1440"));
        assert!(display_label(&display, 0).contains("External"));
    }

    #[test]
    fn network_warm_runner_runs_from_inside_an_existing_runtime() {
        let mut registry = AggregatorRegistry::default();
        registry.aggregators.clear();
        let request = WarmRequest {
            registry,
            profiles: Vec::new(),
            games: Vec::new(),
            assets: TeamAssets {
                teams: BTreeMap::new(),
                fetched_at: Utc::now(),
                cache_state: CacheState::Fresh,
                served_from_cache: false,
                warnings: Vec::new(),
            },
            session_headers: BTreeMap::new(),
            limits: DiscoveryLimits::default(),
            now: Utc::now(),
            timeout: Duration::from_secs(1),
            config_fingerprint: "config".into(),
            profile_fingerprint: "profiles".into(),
            cache_generation: warm_cache::generation(),
        };
        let runtime = Runtime::new().expect("runtime");
        let outcome = runtime
            .block_on(async { NetworkWarmRunner.run(&request) })
            .expect("warm run");
        assert!(outcome.discovered.is_empty());
        assert_eq!(outcome.pages_fetched, 0);
    }

    #[test]
    fn refresh_replaces_source_warnings_without_dropping_config_warnings() {
        let config_warnings = vec!["config.yaml: ignoring unknown configuration key".into()];
        let first = combine_warnings(
            &config_warnings,
            vec!["no source file at \"old.yaml\"".into()],
        );
        let second = combine_warnings(
            &config_warnings,
            vec!["no source file at \"new.yaml\"".into()],
        );

        assert!(first.iter().any(|w| w.contains("old.yaml")));
        assert_eq!(second.len(), 2);
        assert!(second.iter().any(|w| w.contains("config.yaml")));
        assert!(second.iter().any(|w| w.contains("new.yaml")));
        assert!(!second.iter().any(|w| w.contains("old.yaml")));
    }

    #[test]
    fn discovery_warnings_flags_no_enabled_aggregators() {
        let warnings = discovery_warnings(0, true, 0, 0);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("no aggregators are enabled"));
    }

    #[test]
    fn discovery_warnings_flags_zero_pages_with_enabled_aggregators() {
        let warnings = discovery_warnings(2, true, 0, 0);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("fetched no pages"));
        assert!(warnings[0].contains("2 enabled aggregator"));
    }

    #[test]
    fn discovery_warnings_flags_pages_without_candidates() {
        let warnings = discovery_warnings(2, true, 3, 0);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("fetched 3 page(s)"));
        assert!(warnings[0].contains("found no stream candidates"));
    }

    #[test]
    fn discovery_warnings_is_quiet_when_candidates_found() {
        assert!(discovery_warnings(2, true, 3, 4).is_empty());
    }

    #[test]
    fn discovery_warnings_is_quiet_without_scheduled_games() {
        assert!(discovery_warnings(2, false, 0, 0).is_empty());
    }
}
