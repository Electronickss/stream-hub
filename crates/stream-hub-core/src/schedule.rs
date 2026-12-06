use std::future::Future;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveTime, Utc, Weekday};
use chrono_tz::America::New_York;
use chrono_tz::Tz;
use flate2::read::GzDecoder;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::diagnostics;

use crate::config::{LeagueFilter, ScheduleConfig};

const NFL_SCHEDULE_URL: &str =
    "https://github.com/nflverse/nflverse-data/releases/download/schedules/games.csv";
const CFB_SCHEDULE_URL: &str = "https://github.com/sportsdataverse/sportsdataverse-data/releases/download/cfb_schedules/cfb_schedules_{season}.csv.gz";

#[derive(Debug, Error)]
pub enum ScheduleError {
    #[error("missing required CSV column {column:?}")]
    MissingColumn { column: String },
    #[error("invalid field {field:?} in row {row}: {detail}")]
    InvalidField {
        field: String,
        row: usize,
        detail: String,
    },
    #[error("schedule response exceeded {limit} bytes")]
    ResponseTooLarge { limit: u64 },
    #[error("schedule HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("schedule HTTP status {status}")]
    Status { status: u16 },
    #[error("schedule IO failed at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("schedule cache JSON failed at {path:?}: {source}")]
    CacheJson {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("schedule unavailable: no network response and no usable cache")]
    Unavailable,
    #[error("schedule decompression failed: {0}")]
    Decompress(#[source] std::io::Error),
    #[error("no schedule could be loaded for either league: NFL: {nfl}; CFB: {cfb}")]
    AllLeaguesUnavailable { nfl: String, cfb: String },
    #[error("invalid schedule URL: {0}")]
    InvalidUrl(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub league: String,
    pub season: u16,
    pub game_type: String,
    pub week: u16,
    pub gameday: NaiveDate,
    pub kickoff_utc: DateTime<Utc>,
    pub home_team: String,
    pub away_team: String,
    pub game_id: String,
}

impl Game {
    pub fn kickoff_in(&self, tz: &Tz) -> DateTime<Tz> {
        self.kickoff_utc.with_timezone(tz)
    }

    pub fn fallback_key(&self) -> FallbackGameKey {
        FallbackGameKey {
            league: self.league.clone(),
            season: self.season,
            game_type: self.game_type.clone(),
            week: self.week,
            gameday: self.gameday,
            home: self.home_team.clone(),
            away: self.away_team.clone(),
        }
    }
}

pub fn games_in_lookahead(games: &[Game], now: DateTime<Utc>, days: u8) -> Vec<Game> {
    let days = i64::from(days.clamp(1, 30));
    let local_today = now.with_timezone(&Local).date_naive();
    let end = local_today + chrono::Duration::days(days);
    games
        .iter()
        .filter(|game| {
            let kickoff_day = game.kickoff_utc.with_timezone(&Local).date_naive();
            kickoff_day >= local_today && kickoff_day <= end
        })
        .cloned()
        .collect()
}

pub fn redzone_window_active(games: &[Game], now: DateTime<Utc>) -> bool {
    let eastern = now.with_timezone(&New_York);
    if eastern.weekday() != Weekday::Sun {
        return false;
    }
    let date = eastern.date_naive();
    let (Some(start_time), Some(end_time)) = (
        NaiveTime::from_hms_opt(13, 0, 0),
        NaiveTime::from_hms_opt(20, 0, 0),
    ) else {
        return false;
    };
    let (Some(start), Some(end)) = (
        date.and_time(start_time)
            .and_local_timezone(New_York)
            .single(),
        date.and_time(end_time)
            .and_local_timezone(New_York)
            .single(),
    ) else {
        return false;
    };
    if eastern < start || eastern >= end {
        return false;
    }
    games.iter().any(|game| {
        game.league.eq_ignore_ascii_case("nfl")
            && game.game_type.eq_ignore_ascii_case("REG")
            && game.gameday == date
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FallbackGameKey {
    pub league: String,
    pub season: u16,
    pub game_type: String,
    pub week: u16,
    pub gameday: NaiveDate,
    pub home: String,
    pub away: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheState {
    Fresh,
    Stale,
    Uncached,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleSnapshot {
    pub games: Vec<Game>,
    pub fetched_at: DateTime<Utc>,
    pub cache_state: CacheState,
    pub served_from_cache: bool,
}

impl ScheduleSnapshot {
    pub fn age(&self) -> Duration {
        Utc::now()
            .signed_duration_since(self.fetched_at)
            .to_std()
            .unwrap_or(Duration::ZERO)
    }

    pub fn is_stale(&self) -> bool {
        self.cache_state == CacheState::Stale
    }

    pub fn games_for_gameday(&self, day: NaiveDate) -> Vec<&Game> {
        self.games
            .iter()
            .filter(|game| game.gameday == day)
            .collect()
    }

    pub fn games_in_local_range(
        &self,
        tz: &Tz,
        start: NaiveDate,
        end_inclusive: NaiveDate,
    ) -> Vec<&Game> {
        let start_instant = local_midnight(tz, start);
        let end_instant = local_midnight(tz, end_inclusive.succ_opt().unwrap_or(end_inclusive));
        self.games
            .iter()
            .filter(|game| game.kickoff_utc >= start_instant && game.kickoff_utc < end_instant)
            .collect()
    }
}

fn local_midnight(tz: &Tz, date: NaiveDate) -> DateTime<Utc> {
    date.and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(*tz).single())
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|| date.and_hms_opt(0, 0, 0).unwrap().and_utc())
}

pub fn merge_snapshots(mut first: ScheduleSnapshot, second: ScheduleSnapshot) -> ScheduleSnapshot {
    first.fetched_at = first.fetched_at.min(second.fetched_at);
    first.cache_state = if first.cache_state == CacheState::Stale
        || second.cache_state == CacheState::Stale
    {
        CacheState::Stale
    } else if first.cache_state == CacheState::Fresh || second.cache_state == CacheState::Fresh {
        CacheState::Fresh
    } else {
        CacheState::Uncached
    };
    first.served_from_cache |= second.served_from_cache;
    first.games.extend(second.games);
    first.games.sort_by(|left, right| {
        left.kickoff_utc
            .cmp(&right.kickoff_utc)
            .then_with(|| left.game_id.cmp(&right.game_id))
    });
    first
}

fn cache_warnings(label: &str, snapshot: &ScheduleSnapshot) -> Vec<String> {
    if snapshot.cache_state == CacheState::Stale {
        vec![format!("{label} schedule is stale")]
    } else if snapshot.served_from_cache {
        vec![format!("{label} schedule served from cache")]
    } else {
        Vec::new()
    }
}

pub trait ScheduleProvider: Send + Sync {
    fn fetch_season(
        &self,
        season: u16,
    ) -> impl Future<Output = Result<ScheduleSnapshot, ScheduleError>> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleHttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

pub trait ScheduleHttpClient: Send + Sync {
    fn get(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
        max_bytes: u64,
    ) -> impl Future<Output = Result<ScheduleHttpResponse, ScheduleError>> + Send;
}

#[derive(Debug, Clone)]
pub struct ReqwestScheduleHttpClient {
    client: reqwest::Client,
}

impl ReqwestScheduleHttpClient {
    pub fn new(timeout: Duration) -> Result<Self, ScheduleError> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(timeout)
            .build()?;
        Ok(Self { client })
    }
}

impl ScheduleHttpClient for ReqwestScheduleHttpClient {
    async fn get(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
        max_bytes: u64,
    ) -> Result<ScheduleHttpResponse, ScheduleError> {
        let mut request = self.client.get(url);
        if let Some(etag) = etag {
            request = request.header(IF_NONE_MATCH, etag);
        }
        if let Some(last_modified) = last_modified {
            request = request.header(IF_MODIFIED_SINCE, last_modified);
        }
        let response = request.send().await?;
        let status = response.status().as_u16();
        let etag = response
            .headers()
            .get(ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let last_modified = response
            .headers()
            .get(LAST_MODIFIED)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if status == 304 {
            return Ok(ScheduleHttpResponse {
                status,
                body: Vec::new(),
                etag,
                last_modified,
            });
        }
        if !(200..300).contains(&status) {
            return Err(ScheduleError::Status { status });
        }
        let body = response.bytes().await?;
        if body.len() as u64 > max_bytes {
            return Err(ScheduleError::ResponseTooLarge { limit: max_bytes });
        }
        Ok(ScheduleHttpResponse {
            status,
            body: body.to_vec(),
            etag,
            last_modified,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    fetched_at: DateTime<Utc>,
    etag: Option<String>,
    last_modified: Option<String>,
    games: Vec<Game>,
}

#[derive(Debug, Clone)]
pub struct NflScheduleProvider<C> {
    base_url: String,
    http: C,
    cache_dir: PathBuf,
    settings: ScheduleConfig,
}

impl<C> NflScheduleProvider<C>
where
    C: ScheduleHttpClient,
{
    pub fn new(
        base_url: impl Into<String>,
        http: C,
        cache_dir: PathBuf,
        settings: ScheduleConfig,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            http,
            cache_dir,
            settings,
        }
    }

    pub fn with_defaults(http: C, cache_dir: PathBuf, settings: ScheduleConfig) -> Self {
        Self::new(NFL_SCHEDULE_URL, http, cache_dir, settings)
    }

    fn cache_path(&self, season: u16) -> PathBuf {
        self.cache_dir.join(format!("nfl-schedule-{season}.json"))
    }

    fn read_cache(&self, season: u16) -> Option<CacheEntry> {
        let path = self.cache_path(season);
        let body = std::fs::read_to_string(&path).ok()?;
        serde_json::from_str(&body).ok()
    }

    fn write_cache(&self, season: u16, entry: &CacheEntry) -> Result<(), ScheduleError> {
        let path = self.cache_path(season);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| ScheduleError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let body =
            serde_json::to_string_pretty(entry).map_err(|source| ScheduleError::CacheJson {
                path: path.clone(),
                source,
            })?;
        std::fs::write(&path, body).map_err(|source| ScheduleError::Io { path, source })
    }
}

impl<C> ScheduleProvider for NflScheduleProvider<C>
where
    C: ScheduleHttpClient,
{
    async fn fetch_season(&self, season: u16) -> Result<ScheduleSnapshot, ScheduleError> {
        let cached = self.read_cache(season);
        let request = self.http.get(
            &self.base_url,
            cached.as_ref().and_then(|entry| entry.etag.as_deref()),
            cached
                .as_ref()
                .and_then(|entry| entry.last_modified.as_deref()),
            self.settings.max_response_bytes,
        );
        let (response, request_error) = match request.await {
            Ok(response) => (Some(response), None),
            Err(error) => (None, Some(error)),
        };
        let response_status = response.as_ref().map(|response| response.status);
        let max_staleness =
            Duration::from_secs(self.settings.max_staleness_hours.saturating_mul(3600));
        match (response, cached) {
            (Some(response), _) if response.status == 304 => {
                diagnostics::info(
                    "schedule",
                    format!("season {season}: 304 Not Modified, reusing cached games"),
                );
                let mut entry = self.read_cache(season).ok_or(ScheduleError::Unavailable)?;
                entry.fetched_at = Utc::now();
                entry.etag = response.etag.or(entry.etag);
                entry.last_modified = response.last_modified.or(entry.last_modified);
                self.write_cache(season, &entry)?;
                Ok(ScheduleSnapshot {
                    games: entry.games,
                    fetched_at: entry.fetched_at,
                    cache_state: CacheState::Fresh,
                    served_from_cache: true,
                })
            }
            (Some(response), _) if response.status == 200 => {
                let games = parse_nflverse_schedule_for_season(&response.body, season)?;
                diagnostics::info(
                    "schedule",
                    format!(
                        "season {season}: fetched {} game(s) in {} byte(s)",
                        games.len(),
                        response.body.len()
                    ),
                );
                let entry = CacheEntry {
                    fetched_at: Utc::now(),
                    etag: response.etag,
                    last_modified: response.last_modified,
                    games,
                };
                self.write_cache(season, &entry)?;
                Ok(ScheduleSnapshot {
                    games: entry.games,
                    fetched_at: entry.fetched_at,
                    cache_state: CacheState::Fresh,
                    served_from_cache: false,
                })
            }
            (_, Some(entry)) => {
                if let Some(error) = &request_error {
                    diagnostics::warn(
                        "schedule",
                        format!("season {season}: request failed ({error}), using cached games"),
                    );
                }
                let age = Utc::now()
                    .signed_duration_since(entry.fetched_at)
                    .to_std()
                    .unwrap_or(Duration::ZERO);
                let state = if age > max_staleness {
                    CacheState::Stale
                } else {
                    CacheState::Fresh
                };
                Ok(ScheduleSnapshot {
                    games: entry.games,
                    fetched_at: entry.fetched_at,
                    cache_state: state,
                    served_from_cache: true,
                })
            }
            (Some(_), None) => {
                let status = response_status.unwrap_or_default();
                diagnostics::error(
                    "schedule",
                    format!("season {season}: HTTP status {status} with no cache"),
                );
                Err(ScheduleError::Status { status })
            }
            (None, None) => {
                let error = request_error.unwrap_or(ScheduleError::Unavailable);
                diagnostics::error("schedule", format!("season {season}: {error}"));
                Err(error)
            }
        }
    }
}

pub fn parse_nflverse_schedule(bytes: &[u8]) -> Result<Vec<Game>, ScheduleError> {
    parse_nflverse_schedule_filtered(bytes, None)
}

pub fn parse_nflverse_schedule_for_season(
    bytes: &[u8],
    season: u16,
) -> Result<Vec<Game>, ScheduleError> {
    parse_nflverse_schedule_filtered(bytes, Some(season))
}

fn parse_nflverse_schedule_filtered(
    bytes: &[u8],
    season_filter: Option<u16>,
) -> Result<Vec<Game>, ScheduleError> {
    let text = String::from_utf8_lossy(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader
        .headers()
        .map_err(|_| ScheduleError::MissingColumn {
            column: "headers".into(),
        })?
        .iter()
        .map(str::to_owned)
        .collect();
    for required in [
        "game_id",
        "season",
        "game_type",
        "week",
        "gameday",
        "gametime",
        "home_team",
        "away_team",
    ] {
        if !headers.iter().any(|header| header == required) {
            return Err(ScheduleError::MissingColumn {
                column: required.into(),
            });
        }
    }
    let mut games = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let row = index + 2;
        let record = record.map_err(|error| ScheduleError::InvalidField {
            field: "csv".into(),
            row,
            detail: error.to_string(),
        })?;
        let raw_value = |column: &str| -> Option<String> {
            let position = headers.iter().position(|header| header == column)?;
            record
                .get(position)
                .map(str::to_owned)
                .filter(|value| !value.is_empty())
        };
        let value = |column: &str| -> Result<String, ScheduleError> {
            raw_value(column).ok_or_else(|| ScheduleError::InvalidField {
                field: column.into(),
                row,
                detail: "empty value".into(),
            })
        };
        let season =
            value("season")?
                .parse::<u16>()
                .map_err(|error| ScheduleError::InvalidField {
                    field: "season".into(),
                    row,
                    detail: error.to_string(),
                })?;
        if season_filter.is_some_and(|requested| requested != season) {
            continue;
        }
        let time_text = match raw_value("gametime") {
            Some(time) => time,
            None if season_filter.is_some() => continue,
            None => {
                return Err(ScheduleError::InvalidField {
                    field: "gametime".into(),
                    row,
                    detail: "empty value".into(),
                });
            }
        };
        let gameday =
            NaiveDate::parse_from_str(&value("gameday")?, "%Y-%m-%d").map_err(|error| {
                ScheduleError::InvalidField {
                    field: "gameday".into(),
                    row,
                    detail: error.to_string(),
                }
            })?;
        let time = parse_game_time(&time_text).ok_or_else(|| ScheduleError::InvalidField {
            field: "gametime".into(),
            row,
            detail: format!("unrecognized time {time_text:?}"),
        })?;
        let kickoff_utc = gameday
            .and_time(time)
            .and_local_timezone(New_York)
            .single()
            .map(|dt| dt.with_timezone(&Utc))
            .ok_or_else(|| ScheduleError::InvalidField {
                field: "gametime".into(),
                row,
                detail: format!("ambiguous or nonexistent Eastern time {time_text:?} on {gameday}"),
            })?;
        let week = value("week")?
            .parse::<u16>()
            .map_err(|error| ScheduleError::InvalidField {
                field: "week".into(),
                row,
                detail: error.to_string(),
            })?;
        games.push(Game {
            game_id: value("game_id")?,
            league: "nfl".into(),
            season,
            game_type: value("game_type")?,
            week,
            gameday,
            kickoff_utc,
            home_team: value("home_team")?,
            away_team: value("away_team")?,
        });
    }
    Ok(games)
}

fn parse_game_time(text: &str) -> Option<NaiveTime> {
    for format in ["%H:%M:%S", "%H:%M", "%H:%M:%S%.f"] {
        if let Ok(time) = NaiveTime::parse_from_str(text, format) {
            return Some(time);
        }
    }
    None
}

fn decode_schedule_body(bytes: &[u8], max_bytes: u64) -> Result<Vec<u8>, ScheduleError> {
    let is_gzip = bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b;
    if !is_gzip {
        return Ok(bytes.to_vec());
    }
    let decoder = GzDecoder::new(bytes);
    let mut decoded = Vec::new();
    decoder
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut decoded)
        .map_err(ScheduleError::Decompress)?;
    if decoded.len() as u64 > max_bytes {
        return Err(ScheduleError::ResponseTooLarge { limit: max_bytes });
    }
    Ok(decoded)
}

fn cfb_game_type(season_type: &str) -> String {
    match season_type.trim().to_ascii_lowercase().as_str() {
        "regular" => "REG".into(),
        "postseason" | "playoff" => "POST".into(),
        other => other.to_ascii_uppercase(),
    }
}

fn cfb_team_identifier(abbreviation: Option<String>, team: String) -> String {
    match abbreviation {
        Some(value) if !value.is_empty() && !value.eq_ignore_ascii_case("NA") => value,
        _ => team,
    }
}

pub fn parse_cfbfastr_schedule(bytes: &[u8]) -> Result<Vec<Game>, ScheduleError> {
    parse_cfbfastr_schedule_filtered(bytes, None)
}

pub fn parse_cfbfastr_schedule_for_season(
    bytes: &[u8],
    season: u16,
) -> Result<Vec<Game>, ScheduleError> {
    parse_cfbfastr_schedule_filtered(bytes, Some(season))
}

fn parse_cfbfastr_schedule_filtered(
    bytes: &[u8],
    season_filter: Option<u16>,
) -> Result<Vec<Game>, ScheduleError> {
    let text = String::from_utf8_lossy(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader
        .headers()
        .map_err(|_| ScheduleError::MissingColumn {
            column: "headers".into(),
        })?
        .iter()
        .map(str::to_owned)
        .collect();
    for required in [
        "game_id",
        "season",
        "week",
        "season_type",
        "start_date",
        "home_team",
        "away_team",
    ] {
        if !headers.iter().any(|header| header == required) {
            return Err(ScheduleError::MissingColumn {
                column: required.into(),
            });
        }
    }
    let mut games = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let row = index + 2;
        let record = record.map_err(|error| ScheduleError::InvalidField {
            field: "csv".into(),
            row,
            detail: error.to_string(),
        })?;
        let raw_value = |column: &str| -> Option<String> {
            let position = headers.iter().position(|header| header == column)?;
            record
                .get(position)
                .map(str::to_owned)
                .filter(|value| !value.is_empty())
        };
        let value = |column: &str| -> Result<String, ScheduleError> {
            raw_value(column).ok_or_else(|| ScheduleError::InvalidField {
                field: column.into(),
                row,
                detail: "empty value".into(),
            })
        };
        let season =
            value("season")?
                .parse::<u16>()
                .map_err(|error| ScheduleError::InvalidField {
                    field: "season".into(),
                    row,
                    detail: error.to_string(),
                })?;
        if season_filter.is_some_and(|requested| requested != season) {
            continue;
        }
        let start_date = match raw_value("start_date") {
            Some(date) => date,
            None if season_filter.is_some() => continue,
            None => {
                return Err(ScheduleError::InvalidField {
                    field: "start_date".into(),
                    row,
                    detail: "empty value".into(),
                });
            }
        };
        let kickoff_utc = DateTime::parse_from_rfc3339(&start_date)
            .map(|date| date.with_timezone(&Utc))
            .map_err(|error| ScheduleError::InvalidField {
                field: "start_date".into(),
                row,
                detail: error.to_string(),
            })?;
        let gameday = kickoff_utc.with_timezone(&New_York).date_naive();
        let week = value("week")?
            .parse::<u16>()
            .map_err(|error| ScheduleError::InvalidField {
                field: "week".into(),
                row,
                detail: error.to_string(),
            })?;
        let home_team = cfb_team_identifier(raw_value("home_abbreviation"), value("home_team")?);
        let away_team = cfb_team_identifier(raw_value("away_abbreviation"), value("away_team")?);
        games.push(Game {
            game_id: value("game_id")?,
            league: "cfb".into(),
            season,
            game_type: cfb_game_type(&value("season_type")?),
            week,
            gameday,
            kickoff_utc,
            home_team,
            away_team,
        });
    }
    Ok(games)
}

#[derive(Debug, Clone)]
pub struct CfbScheduleProvider<C> {
    base_url: String,
    http: C,
    cache_dir: PathBuf,
    settings: ScheduleConfig,
}

impl<C> CfbScheduleProvider<C>
where
    C: ScheduleHttpClient,
{
    pub fn new(
        base_url: impl Into<String>,
        http: C,
        cache_dir: PathBuf,
        settings: ScheduleConfig,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            http,
            cache_dir,
            settings,
        }
    }

    pub fn with_defaults(http: C, cache_dir: PathBuf, settings: ScheduleConfig) -> Self {
        Self::new(CFB_SCHEDULE_URL, http, cache_dir, settings)
    }

    fn season_url(&self, season: u16) -> String {
        self.base_url.replace("{season}", &season.to_string())
    }

    fn cache_path(&self, season: u16) -> PathBuf {
        cfb_cache_path_for_season(&self.cache_dir, season)
    }

    fn read_cache(&self, season: u16) -> Option<CacheEntry> {
        let path = self.cache_path(season);
        let body = std::fs::read_to_string(&path).ok()?;
        serde_json::from_str(&body).ok()
    }

    fn write_cache(&self, season: u16, entry: &CacheEntry) -> Result<(), ScheduleError> {
        let path = self.cache_path(season);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| ScheduleError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let body =
            serde_json::to_string_pretty(entry).map_err(|source| ScheduleError::CacheJson {
                path: path.clone(),
                source,
            })?;
        std::fs::write(&path, body).map_err(|source| ScheduleError::Io { path, source })
    }
}

impl<C> ScheduleProvider for CfbScheduleProvider<C>
where
    C: ScheduleHttpClient,
{
    async fn fetch_season(&self, season: u16) -> Result<ScheduleSnapshot, ScheduleError> {
        let cached = self.read_cache(season);
        let url = self.season_url(season);
        let request = self.http.get(
            &url,
            cached.as_ref().and_then(|entry| entry.etag.as_deref()),
            cached
                .as_ref()
                .and_then(|entry| entry.last_modified.as_deref()),
            self.settings.max_response_bytes,
        );
        let (response, request_error) = match request.await {
            Ok(response) => (Some(response), None),
            Err(error) => (None, Some(error)),
        };
        let response_status = response.as_ref().map(|response| response.status);
        let max_staleness =
            Duration::from_secs(self.settings.max_staleness_hours.saturating_mul(3600));
        match (response, cached) {
            (Some(response), _) if response.status == 304 => {
                diagnostics::info(
                    "schedule",
                    format!("cfb season {season}: 304 Not Modified, reusing cached games"),
                );
                let mut entry = self.read_cache(season).ok_or(ScheduleError::Unavailable)?;
                entry.fetched_at = Utc::now();
                entry.etag = response.etag.or(entry.etag);
                entry.last_modified = response.last_modified.or(entry.last_modified);
                self.write_cache(season, &entry)?;
                Ok(ScheduleSnapshot {
                    games: entry.games,
                    fetched_at: entry.fetched_at,
                    cache_state: CacheState::Fresh,
                    served_from_cache: true,
                })
            }
            (Some(response), _) if response.status == 200 => {
                let decoded =
                    decode_schedule_body(&response.body, self.settings.max_response_bytes)?;
                let games = parse_cfbfastr_schedule_for_season(&decoded, season)?;
                diagnostics::info(
                    "schedule",
                    format!(
                        "cfb season {season}: fetched {} game(s) from {} compressed byte(s)",
                        games.len(),
                        response.body.len()
                    ),
                );
                let entry = CacheEntry {
                    fetched_at: Utc::now(),
                    etag: response.etag,
                    last_modified: response.last_modified,
                    games,
                };
                self.write_cache(season, &entry)?;
                Ok(ScheduleSnapshot {
                    games: entry.games,
                    fetched_at: entry.fetched_at,
                    cache_state: CacheState::Fresh,
                    served_from_cache: false,
                })
            }
            (_, Some(entry)) => {
                if let Some(error) = &request_error {
                    diagnostics::warn(
                        "schedule",
                        format!(
                            "cfb season {season}: request failed ({error}), using cached games"
                        ),
                    );
                }
                let age = Utc::now()
                    .signed_duration_since(entry.fetched_at)
                    .to_std()
                    .unwrap_or(Duration::ZERO);
                let state = if age > max_staleness {
                    CacheState::Stale
                } else {
                    CacheState::Fresh
                };
                Ok(ScheduleSnapshot {
                    games: entry.games,
                    fetched_at: entry.fetched_at,
                    cache_state: state,
                    served_from_cache: true,
                })
            }
            (Some(_), None) => {
                let status = response_status.unwrap_or_default();
                diagnostics::error(
                    "schedule",
                    format!("cfb season {season}: HTTP status {status} with no cache"),
                );
                Err(ScheduleError::Status { status })
            }
            (None, None) => {
                let error = request_error.unwrap_or(ScheduleError::Unavailable);
                diagnostics::error("schedule", format!("cfb season {season}: {error}"));
                Err(error)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeagueSchedule {
    pub snapshot: ScheduleSnapshot,
    pub warnings: Vec<String>,
}

pub async fn fetch_league_schedule<N, C>(
    filter: LeagueFilter,
    season: u16,
    nfl: &NflScheduleProvider<N>,
    cfb: &CfbScheduleProvider<C>,
) -> Result<LeagueSchedule, ScheduleError>
where
    N: ScheduleHttpClient,
    C: ScheduleHttpClient,
{
    match filter {
        LeagueFilter::Nfl => Ok(LeagueSchedule {
            snapshot: nfl.fetch_season(season).await?,
            warnings: Vec::new(),
        }),
        LeagueFilter::Cfb => Ok(LeagueSchedule {
            snapshot: cfb.fetch_season(season).await?,
            warnings: Vec::new(),
        }),
        LeagueFilter::Both => {
            let (nfl_result, cfb_result) =
                tokio::join!(nfl.fetch_season(season), cfb.fetch_season(season));
            match (nfl_result, cfb_result) {
                (Ok(nfl_snapshot), Ok(cfb_snapshot)) => {
                    let mut warnings = cache_warnings("NFL", &nfl_snapshot);
                    warnings.extend(cache_warnings("college football", &cfb_snapshot));
                    Ok(LeagueSchedule {
                        snapshot: merge_snapshots(nfl_snapshot, cfb_snapshot),
                        warnings,
                    })
                }
                (Ok(nfl_snapshot), Err(error)) => {
                    let mut warnings =
                        vec![format!("college football schedule unavailable: {error}")];
                    warnings.extend(cache_warnings("NFL", &nfl_snapshot));
                    Ok(LeagueSchedule {
                        snapshot: nfl_snapshot,
                        warnings,
                    })
                }
                (Err(error), Ok(cfb_snapshot)) => {
                    let mut warnings = vec![format!("NFL schedule unavailable: {error}")];
                    warnings.extend(cache_warnings("college football", &cfb_snapshot));
                    Ok(LeagueSchedule {
                        snapshot: cfb_snapshot,
                        warnings,
                    })
                }
                (Err(nfl_error), Err(cfb_error)) => Err(ScheduleError::AllLeaguesUnavailable {
                    nfl: nfl_error.to_string(),
                    cfb: cfb_error.to_string(),
                }),
            }
        }
    }
}

pub async fn fetch_league_schedule_lazy<NF, CF, N, C>(
    filter: LeagueFilter,
    season: u16,
    build_nfl: NF,
    build_cfb: CF,
) -> Result<LeagueSchedule, ScheduleError>
where
    NF: FnOnce() -> Result<NflScheduleProvider<N>, ScheduleError>,
    CF: FnOnce() -> Result<CfbScheduleProvider<C>, ScheduleError>,
    N: ScheduleHttpClient,
    C: ScheduleHttpClient,
{
    match filter {
        LeagueFilter::Nfl => {
            let nfl = build_nfl()?;
            Ok(LeagueSchedule {
                snapshot: nfl.fetch_season(season).await?,
                warnings: Vec::new(),
            })
        }
        LeagueFilter::Cfb => {
            let cfb = build_cfb()?;
            Ok(LeagueSchedule {
                snapshot: cfb.fetch_season(season).await?,
                warnings: Vec::new(),
            })
        }
        LeagueFilter::Both => match (build_nfl(), build_cfb()) {
            (Ok(nfl), Ok(cfb)) => {
                fetch_league_schedule(LeagueFilter::Both, season, &nfl, &cfb).await
            }
            (Ok(nfl), Err(cfb_error)) => match nfl.fetch_season(season).await {
                Ok(snapshot) => Ok(LeagueSchedule {
                    snapshot,
                    warnings: vec![format!(
                        "college football schedule unavailable: {cfb_error}"
                    )],
                }),
                Err(nfl_error) => Err(ScheduleError::AllLeaguesUnavailable {
                    nfl: nfl_error.to_string(),
                    cfb: cfb_error.to_string(),
                }),
            },
            (Err(nfl_error), Ok(cfb)) => match cfb.fetch_season(season).await {
                Ok(snapshot) => Ok(LeagueSchedule {
                    snapshot,
                    warnings: vec![format!("NFL schedule unavailable: {nfl_error}")],
                }),
                Err(cfb_error) => Err(ScheduleError::AllLeaguesUnavailable {
                    nfl: nfl_error.to_string(),
                    cfb: cfb_error.to_string(),
                }),
            },
            (Err(nfl_error), Err(cfb_error)) => Err(ScheduleError::AllLeaguesUnavailable {
                nfl: nfl_error.to_string(),
                cfb: cfb_error.to_string(),
            }),
        },
    }
}

pub fn default_schedule_url() -> &'static str {
    NFL_SCHEDULE_URL
}

pub fn default_cfb_schedule_url() -> &'static str {
    CFB_SCHEDULE_URL
}

pub fn is_safe_schedule_url(url: &str) -> bool {
    url.starts_with("https://")
}

pub fn cache_path_for_season(dir: &Path, season: u16) -> PathBuf {
    dir.join(format!("nfl-schedule-{season}.json"))
}

pub fn cfb_cache_path_for_season(dir: &Path, season: u16) -> PathBuf {
    dir.join(format!("cfb-schedule-{season}.json"))
}
