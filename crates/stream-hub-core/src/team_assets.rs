use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use crate::config::ScheduleConfig;
use crate::diagnostics;
use crate::schedule::CacheState;

const NFL_TEAMS_URL: &str =
    "https://github.com/nflverse/nflverse-data/releases/download/teams/teams_colors_logos.csv";
const CFB_TEAMS_URL: &str = "https://raw.githubusercontent.com/sportsdataverse/cfbfastR-data/main/teams/teams_colors_logos.csv";
pub const CACHE_VERSION: u32 = 5;
pub const MAX_TEAM_ASSET_ROWS: usize = 128;
pub const MAX_CFB_TEAM_ASSET_ROWS: usize = 4096;
const MAX_IMAGE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CONCURRENT_IMAGE_DOWNLOADS: usize = 8;
const ALLOWED_ASSET_HOSTS: [&str; 6] = [
    "a.espncdn.com",
    "upload.wikimedia.org",
    "raw.githubusercontent.com",
    "github.com",
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
];

fn origin_matches(url: &Url, allowed: &[String]) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    allowed.iter().any(|origin| {
        let (scheme, allowed_host) = origin.split_once("://").unwrap_or(("", origin));
        scheme.eq_ignore_ascii_case(url.scheme()) && allowed_host.eq_ignore_ascii_case(host)
    })
}

struct ImageJob<'a> {
    row_index: usize,
    kind_index: usize,
    abbreviation: String,
    team_name: String,
    primary_color: Option<String>,
    secondary_color: Option<String>,
    kind: &'static str,
    url: Option<&'a str>,
}

#[derive(Debug, Error)]
pub enum TeamAssetsError {
    #[error("missing required team CSV column {column:?}")]
    MissingColumn { column: String },
    #[error("invalid field {field:?} in team row {row}: {detail}")]
    InvalidField {
        field: String,
        row: usize,
        detail: String,
    },
    #[error("team asset response exceeded {limit} bytes")]
    ResponseTooLarge { limit: u64 },
    #[error("team asset HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("team asset HTTP status {status}")]
    Status { status: u16 },
    #[error("team asset IO failed at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("team asset cache JSON failed at {path:?}: {source}")]
    CacheJson {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("invalid team asset URL: {0}")]
    InvalidUrl(String),
    #[error("team asset cache is unavailable after a conditional response")]
    CacheUnavailable,
    #[error("unsupported team asset cache version {found}; expected {expected}")]
    CacheVersion { found: u32, expected: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamAssetRow {
    pub abbreviation: String,
    pub team_name: String,
    pub primary_color: Option<String>,
    pub secondary_color: Option<String>,
    pub logo_url: Option<String>,
    pub wordmark_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamAsset {
    pub abbreviation: String,
    pub team_name: String,
    pub primary_color: Option<String>,
    pub secondary_color: Option<String>,
    pub logo: Option<PathBuf>,
    pub wordmark: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamAssets {
    pub teams: BTreeMap<String, TeamAsset>,
    pub fetched_at: DateTime<Utc>,
    pub cache_state: CacheState,
    pub served_from_cache: bool,
    pub warnings: Vec<String>,
}

impl TeamAssets {
    pub fn get(&self, abbreviation: &str) -> Option<&TeamAsset> {
        self.teams.get(&normalize_abbreviation(abbreviation))
    }

    pub fn is_stale(&self) -> bool {
        self.cache_state == CacheState::Stale
    }

    pub fn age(&self) -> Duration {
        Utc::now()
            .signed_duration_since(self.fetched_at)
            .to_std()
            .unwrap_or(Duration::ZERO)
    }

    pub fn summary(&self) -> String {
        let source = if self.served_from_cache {
            "cached"
        } else {
            "downloaded"
        };
        format!(
            "Team assets: {} teams, {source}, {:?}",
            self.teams.len(),
            self.cache_state
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamAssetHttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

pub trait TeamAssetsHttpClient: Send + Sync {
    fn get(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
        max_bytes: u64,
    ) -> impl Future<Output = Result<TeamAssetHttpResponse, TeamAssetsError>> + Send;
}

#[derive(Debug, Clone)]
pub struct ReqwestTeamAssetsHttpClient {
    client: reqwest::Client,
}

impl ReqwestTeamAssetsHttpClient {
    pub fn new(timeout: Duration) -> Result<Self, TeamAssetsError> {
        Self::with_allowed_origins(
            timeout,
            &ALLOWED_ASSET_HOSTS.map(|host| format!("https://{host}")),
        )
    }

    pub fn with_allowed_origins(
        timeout: Duration,
        origins: &[String],
    ) -> Result<Self, TeamAssetsError> {
        let redirect_origins = Arc::new(origins.to_vec());
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(timeout)
            .redirect(Policy::custom(move |attempt| {
                if origin_matches(attempt.url(), &redirect_origins) {
                    attempt.follow()
                } else {
                    let host = attempt.url().host_str().unwrap_or("<unknown>");
                    diagnostics::warn(
                        "team-assets",
                        format!("blocked redirect to disallowed host {host}"),
                    );
                    attempt.stop()
                }
            }))
            .build()?;
        Ok(Self { client })
    }
}

impl TeamAssetsHttpClient for ReqwestTeamAssetsHttpClient {
    async fn get(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
        max_bytes: u64,
    ) -> Result<TeamAssetHttpResponse, TeamAssetsError> {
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
            return Ok(TeamAssetHttpResponse {
                status,
                body: Vec::new(),
                etag,
                last_modified,
            });
        }
        if !(200..300).contains(&status) {
            return Err(TeamAssetsError::Status { status });
        }
        let mut body = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            if body.len() as u64 + chunk.len() as u64 > max_bytes {
                return Err(TeamAssetsError::ResponseTooLarge { limit: max_bytes });
            }
            body.extend_from_slice(&chunk);
        }
        Ok(TeamAssetHttpResponse {
            status,
            body,
            etag,
            last_modified,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    #[serde(default)]
    version: u32,
    fetched_at: DateTime<Utc>,
    etag: Option<String>,
    last_modified: Option<String>,
    teams: BTreeMap<String, TeamAsset>,
}

#[derive(Debug, Clone)]
pub struct CsvTeamAssetsProvider<C> {
    dataset_name: String,
    dataset_url: String,
    http: C,
    cache_root: PathBuf,
    settings: ScheduleConfig,
    max_rows: usize,
    lenient_columns: bool,
}

pub type NflTeamAssetsProvider<C> = CsvTeamAssetsProvider<C>;

impl<C> CsvTeamAssetsProvider<C>
where
    C: TeamAssetsHttpClient,
{
    pub fn new(
        dataset_url: impl Into<String>,
        http: C,
        cache_root: PathBuf,
        settings: ScheduleConfig,
    ) -> Self {
        Self::new_named("nfl", dataset_url, http, cache_root, settings)
    }

    pub fn new_named(
        dataset_name: impl Into<String>,
        dataset_url: impl Into<String>,
        http: C,
        cache_root: PathBuf,
        settings: ScheduleConfig,
    ) -> Self {
        let dataset_name = dataset_name.into();
        let (max_rows, lenient_columns) = if dataset_name.eq_ignore_ascii_case("cfb") {
            (MAX_CFB_TEAM_ASSET_ROWS, true)
        } else {
            (MAX_TEAM_ASSET_ROWS, false)
        };
        Self {
            dataset_name,
            dataset_url: dataset_url.into(),
            http,
            cache_root,
            settings,
            max_rows,
            lenient_columns,
        }
    }

    pub fn with_defaults(http: C, cache_root: PathBuf, settings: ScheduleConfig) -> Self {
        Self::nfl_defaults(http, cache_root, settings)
    }

    pub fn nfl_defaults(http: C, cache_root: PathBuf, settings: ScheduleConfig) -> Self {
        Self::new_named("nfl", NFL_TEAMS_URL, http, cache_root, settings)
    }

    pub fn cfb_defaults(http: C, cache_root: PathBuf, settings: ScheduleConfig) -> Self {
        Self::new_named("cfb", CFB_TEAMS_URL, http, cache_root, settings)
    }

    fn cache_dir(&self) -> PathBuf {
        if self.dataset_name == "nfl" {
            self.cache_root.join("team-assets")
        } else {
            self.cache_root.join("team-assets").join(&self.dataset_name)
        }
    }

    fn dataset_cache_path(&self) -> PathBuf {
        self.cache_dir().join("teams.json")
    }

    fn image_dir(&self) -> PathBuf {
        self.cache_dir().join("images")
    }

    fn read_cache(&self) -> Result<CacheEntry, TeamAssetsError> {
        let path = self.dataset_cache_path();
        let body = fs_read(&path)?;
        let entry: CacheEntry =
            serde_json::from_slice(&body).map_err(|source| TeamAssetsError::CacheJson {
                path: path.clone(),
                source,
            })?;
        if entry.version != CACHE_VERSION {
            return Err(TeamAssetsError::CacheVersion {
                found: entry.version,
                expected: CACHE_VERSION,
            });
        }
        Ok(entry)
    }

    fn write_cache(&self, entry: &CacheEntry) -> Result<(), TeamAssetsError> {
        let path = self.dataset_cache_path();
        fs_create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
        let body =
            serde_json::to_vec_pretty(entry).map_err(|source| TeamAssetsError::CacheJson {
                path: path.clone(),
                source,
            })?;
        fs_write(&path, &body)
    }

    pub async fn fetch(&self) -> Result<TeamAssets, TeamAssetsError> {
        let mut warnings = Vec::new();
        let cached = match self.read_cache() {
            Ok(entry) => Some(entry),
            Err(TeamAssetsError::CacheVersion { found, expected }) => {
                warnings.push(format!(
                    "ignoring team asset cache version {found}; expected {expected}; refetching"
                ));
                None
            }
            Err(_) => None,
        };
        let response = self
            .http
            .get(
                &self.dataset_url,
                cached.as_ref().and_then(|entry| entry.etag.as_deref()),
                cached
                    .as_ref()
                    .and_then(|entry| entry.last_modified.as_deref()),
                self.settings.max_response_bytes,
            )
            .await;
        match response {
            Ok(response) if response.status == 304 => {
                diagnostics::info("team-assets", "304 Not Modified, reusing cached dataset");
                let mut entry = cached.ok_or(TeamAssetsError::CacheUnavailable)?;
                if let Some(etag) = response.etag {
                    entry.etag = Some(etag);
                }
                if let Some(last_modified) = response.last_modified {
                    entry.last_modified = Some(last_modified);
                }
                let _ = self.write_cache(&entry);
                Ok(self.snapshot(entry, true, warnings))
            }
            Ok(response) => {
                let (rows, parse_warnings) = parse_team_assets_with_options(
                    &response.body,
                    self.max_rows,
                    self.lenient_columns,
                )?;
                warnings.extend(parse_warnings);
                let previous = cached.as_ref().map(|entry| &entry.teams);
                let teams = self.cache_images(&rows, previous, &mut warnings).await;
                let entry = CacheEntry {
                    version: CACHE_VERSION,
                    fetched_at: Utc::now(),
                    etag: response.etag,
                    last_modified: response.last_modified,
                    teams,
                };
                if let Err(error) = self.write_cache(&entry) {
                    diagnostics::warn("team-assets", format!("could not write cache: {error}"));
                    warnings.push(format!("could not write team asset cache: {error}"));
                }
                diagnostics::info(
                    "team-assets",
                    format!(
                        "parsed {} row(s), serving {} team(s) ({} byte dataset)",
                        rows.len(),
                        entry.teams.len(),
                        response.body.len()
                    ),
                );
                Ok(self.snapshot(entry, false, warnings))
            }
            Err(error) => {
                diagnostics::warn("team-assets", format!("dataset fetch failed: {error}"));
                warnings.push(format!("team assets unavailable: {error}"));
                if let Some(entry) = cached {
                    warnings.push("using last good team asset cache".to_owned());
                    Ok(self.snapshot(entry, true, warnings))
                } else {
                    warnings.push("team abbreviations will be shown without images".to_owned());
                    Ok(TeamAssets {
                        teams: BTreeMap::new(),
                        fetched_at: Utc::now(),
                        cache_state: CacheState::Uncached,
                        served_from_cache: false,
                        warnings,
                    })
                }
            }
        }
    }

    fn snapshot(
        &self,
        entry: CacheEntry,
        served_from_cache: bool,
        mut warnings: Vec<String>,
    ) -> TeamAssets {
        let age = Utc::now()
            .signed_duration_since(entry.fetched_at)
            .to_std()
            .unwrap_or(Duration::ZERO);
        let stale =
            age > Duration::from_secs(self.settings.max_staleness_hours.saturating_mul(3600));
        if stale {
            warnings.push("team assets are stale; showing last good cache".to_owned());
        }
        TeamAssets {
            teams: entry.teams,
            fetched_at: entry.fetched_at,
            cache_state: if stale {
                CacheState::Stale
            } else {
                CacheState::Fresh
            },
            served_from_cache,
            warnings,
        }
    }

    async fn cache_images(
        &self,
        rows: &[TeamAssetRow],
        previous: Option<&BTreeMap<String, TeamAsset>>,
        warnings: &mut Vec<String>,
    ) -> BTreeMap<String, TeamAsset> {
        fs_create_dir_all(&self.image_dir())
            .unwrap_or_else(|error| warnings.push(error.to_string()));
        let mut unique_jobs: BTreeMap<(String, &'static str), ImageJob<'_>> = BTreeMap::new();
        let mut alias_rows: Vec<(String, String, Option<String>)> = Vec::new();
        let prefer = |row: &TeamAssetRow, current: &ImageJob<'_>| {
            fn preferred_school(abbr: &str) -> Option<&'static str> {
                match abbr {
                    "ALA" => Some("alabama"),
                    "APP" => Some("appalachian state"),
                    "ARK" => Some("arkansas"),
                    "CAL" => Some("california"),
                    "CON" | "UCONN" => Some("connecticut"),
                    "COR" => Some("cornell"),
                    "DEL" => Some("delaware"),
                    "DSU" => Some("delaware state"),
                    "FAU" => Some("florida atlantic"),
                    "FOR" => Some("fordham"),
                    "MASS" | "UMASS" => Some("umass"),
                    "MSU" => Some("michigan state"),
                    "OSU" => Some("ohio state"),
                    "SC" => Some("south carolina"),
                    "TENN" => Some("tennessee"),
                    "WIS" => Some("wisconsin"),
                    "M-OH" => Some("miami"),
                    "TROY" => Some("troy"),
                    _ => None,
                }
            }
            fn score(row_has_logo: bool, name: &str, abbr: &str) -> (u8, u8, u8, usize) {
                let has_real_name = (name != abbr) as u8;
                let preferred = preferred_school(abbr)
                    .is_some_and(|want| name.to_ascii_lowercase().contains(want))
                    as u8;
                let no_paren = (!name.contains('(')) as u8;
                (
                    preferred,
                    row_has_logo as u8,
                    has_real_name,
                    (no_paren as usize) * 10 + usize::from(name.len() < 28),
                )
            }
            let row_score = score(row.logo_url.is_some(), &row.team_name, &row.abbreviation);
            let cur_score = score(
                current.url.is_some(),
                &current.team_name,
                &current.abbreviation,
            );
            row_score > cur_score
        };
        for (row_index, row) in rows.iter().enumerate() {
            if self.lenient_columns {
                let alias_key = normalize_key(&row.team_name);
                let abbr_key = normalize_key(&row.abbreviation);
                if !alias_key.is_empty() && alias_key != abbr_key {
                    alias_rows.push((alias_key, row.abbreviation.clone(), row.logo_url.clone()));
                }
            }
            for (kind_index, kind, url) in [
                (0usize, "logo", row.logo_url.as_deref()),
                (1usize, "wordmark", row.wordmark_url.as_deref()),
            ] {
                let key = (row.abbreviation.clone(), kind);
                let replace = unique_jobs.get(&key).is_some_and(|job| prefer(row, job));
                if !unique_jobs.contains_key(&key) || replace {
                    unique_jobs.insert(
                        key,
                        ImageJob {
                            row_index,
                            kind_index,
                            abbreviation: row.abbreviation.clone(),
                            team_name: row.team_name.clone(),
                            primary_color: row.primary_color.clone(),
                            secondary_color: row.secondary_color.clone(),
                            kind,
                            url,
                        },
                    );
                }
            }
        }
        let jobs: Vec<_> = unique_jobs.into_values().collect();
        let mut results: Vec<_> = futures_util::stream::iter(jobs)
            .map(|job| async move {
                let (path, image_warnings) =
                    self.cache_image(&job.abbreviation, job.kind, job.url).await;
                (
                    job.row_index,
                    job.kind_index,
                    job.abbreviation,
                    job.team_name,
                    job.primary_color,
                    job.secondary_color,
                    job.kind,
                    path,
                    image_warnings,
                )
            })
            .buffer_unordered(MAX_CONCURRENT_IMAGE_DOWNLOADS)
            .collect()
            .await;
        results.sort_by_key(|result| (result.0, result.1));
        let mut teams = BTreeMap::new();
        for (
            _row_index,
            _kind_index,
            abbreviation,
            team_name,
            primary_color,
            secondary_color,
            kind,
            path,
            image_warnings,
        ) in results
        {
            warnings.extend(image_warnings);
            let mut path = path;
            if path.is_none() {
                let last_good = previous
                    .and_then(|teams| teams.get(&abbreviation))
                    .and_then(|team| {
                        if kind == "logo" {
                            team.logo.as_ref()
                        } else {
                            team.wordmark.as_ref()
                        }
                    })
                    .cloned();
                if let Some(last_good) = last_good {
                    warnings.push(format!(
                        "keeping previously cached {abbreviation} {kind} after refresh failure"
                    ));
                    path = Some(last_good);
                }
            }
            let team = teams
                .entry(abbreviation.clone())
                .or_insert_with(|| TeamAsset {
                    abbreviation,
                    team_name,
                    primary_color,
                    secondary_color,
                    logo: None,
                    wordmark: None,
                });
            if kind == "logo" {
                team.logo = path;
            } else {
                team.wordmark = path;
            }
        }
        if self.lenient_columns {
            // Allow schedule names/aliases to resolve to loaded CFB assets.
            let mut alias_rows_sorted = alias_rows;
            alias_rows_sorted.sort();
            alias_rows_sorted.dedup();
            for (alias, abbr, _logo_url) in alias_rows_sorted {
                if teams.contains_key(&alias) {
                    continue;
                }
                if let Some(asset) = teams.get(&abbr) {
                    let mut alias_asset = asset.clone();
                    alias_asset.abbreviation = alias.clone();
                    teams.insert(alias, alias_asset);
                }
            }
        }
        teams
    }

    async fn cache_image(
        &self,
        abbreviation: &str,
        kind: &str,
        url: Option<&str>,
    ) -> (Option<PathBuf>, Vec<String>) {
        let Some(url) = url else {
            return (None, Vec::new());
        };
        if !is_allowed_asset_host(url) {
            diagnostics::warn(
                "team-assets",
                format!("ignoring disallowed image host for {abbreviation} {kind}"),
            );
            return (
                None,
                vec![format!(
                    "ignoring disallowed team asset host for {abbreviation} {kind}"
                )],
            );
        }
        let response = match self.http.get(url, None, None, MAX_IMAGE_BYTES).await {
            Ok(response) => response,
            Err(error) => {
                diagnostics::warn(
                    "team-assets",
                    format!("could not fetch {abbreviation} {kind}: {error}"),
                );
                return (
                    None,
                    vec![format!("could not cache {abbreviation} {kind}: {error}")],
                );
            }
        };
        if response.status != 200 || response.body.is_empty() {
            return (
                None,
                vec![format!("{abbreviation} {kind} was empty or unavailable")],
            );
        }
        let path = self.image_dir().join(asset_filename(abbreviation, kind));
        if let Err(error) = fs_write(&path, &response.body) {
            return (
                None,
                vec![format!("could not write {abbreviation} {kind}: {error}")],
            );
        }
        (Some(path), Vec::new())
    }
}

pub fn default_team_assets_url() -> &'static str {
    NFL_TEAMS_URL
}

pub fn is_allowed_asset_host(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    parsed.host_str().is_some_and(|host| {
        let host = host.to_ascii_lowercase();
        ALLOWED_ASSET_HOSTS.contains(&host.as_str()) || host.ends_with(".espncdn.com")
    })
}

pub fn normalize_abbreviation(abbreviation: &str) -> String {
    abbreviation.trim().to_ascii_uppercase()
}

fn normalize_color(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_start_matches('#');
    if trimmed.len() != 6 && trimmed.len() != 3 {
        return None;
    }
    if !trimmed.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{trimmed}"))
}

fn normalize_key(value: &str) -> String {
    normalize_abbreviation(value)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

fn asset_filename(abbreviation: &str, kind: &str) -> String {
    let safe: String = normalize_abbreviation(abbreviation)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{safe}-{kind}.png")
}

pub fn parse_team_assets(
    bytes: &[u8],
) -> Result<(Vec<TeamAssetRow>, Vec<String>), TeamAssetsError> {
    parse_team_assets_with_options(bytes, MAX_TEAM_ASSET_ROWS, false)
}

pub fn parse_team_assets_with_options(
    bytes: &[u8],
    max_rows: usize,
    lenient_columns: bool,
) -> Result<(Vec<TeamAssetRow>, Vec<String>), TeamAssetsError> {
    let mut reader = csv::Reader::from_reader(bytes);
    let headers = reader.headers().map_err(|source| TeamAssetsError::Io {
        path: PathBuf::from("team-assets.csv"),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, source.to_string()),
    })?;
    let headers = headers.clone();
    if lenient_columns {
        let has_abbr = ["team_abbr", "abbreviation", "school_abbrev", "abbr"]
            .iter()
            .any(|c| headers.iter().any(|h| h == *c));
        let has_name = ["team_name", "school", "name"]
            .iter()
            .any(|c| headers.iter().any(|h| h == *c));
        if !has_abbr || !has_name {
            return Err(TeamAssetsError::MissingColumn {
                column: if !has_abbr {
                    "team_abbr/abbreviation".to_owned()
                } else {
                    "team_name/school".to_owned()
                },
            });
        }
    } else {
        let required = ["team_abbr", "team_name", "team_color", "team_color2"];
        for column in required {
            if !headers.iter().any(|header| header == column) {
                return Err(TeamAssetsError::MissingColumn {
                    column: column.to_owned(),
                });
            }
        }
    }
    let mut rows = Vec::new();
    let mut warnings = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let row_number = index + 2;
        if rows.len() >= max_rows {
            warnings.push(format!(
                "ignoring team row {row_number} and later: at most {max_rows} teams are used; trim the CSV"
            ));
            break;
        }
        let record = match record {
            Ok(record) => record,
            Err(error) => {
                warnings.push(format!("skipping team row {row_number}: {error}"));
                continue;
            }
        };
        let column = |name: &str| headers.iter().position(|header| header == name);
        let col_any = |names: &[&str]| names.iter().find_map(|name| column(name));
        let abbreviation = normalize_abbreviation(
            col_any(&["team_abbr", "abbreviation", "school_abbrev", "abbr"])
                .and_then(|index| record.get(index))
                .unwrap_or_default()
                .trim(),
        );
        if abbreviation.is_empty() {
            warnings.push(format!(
                "skipping team row {row_number}: empty abbreviation"
            ));
            continue;
        }
        let team_name = col_any(&["team_name", "school", "name"])
            .and_then(|index| record.get(index))
            .unwrap_or_default()
            .trim()
            .to_owned();
        if team_name.is_empty() {
            warnings.push(format!(
                "team {abbreviation} has no name; using the abbreviation"
            ));
        }
        let primary_raw = col_any(&["team_color", "color", "primary_color"])
            .and_then(|index| record.get(index))
            .unwrap_or_default();
        let primary_color = normalize_color(primary_raw);
        if primary_color.is_none() && !primary_raw.trim().is_empty() {
            warnings.push(format!("team {abbreviation} has no valid primary color"));
        }
        let secondary_color = normalize_color(
            col_any(&["team_color2", "alt_color", "secondary_color"])
                .and_then(|index| record.get(index))
                .unwrap_or_default(),
        );
        let logo_candidates = [
            col_any(&["team_logo_espn", "logo", "logos[0]"]).and_then(|index| record.get(index)),
            col_any(&["team_logo_wikipedia", "logo_url"]).and_then(|index| record.get(index)),
        ];
        let logo_url = first_allowed_url(logo_candidates);
        if logo_url.is_none()
            && logo_candidates
                .iter()
                .any(|url| url.is_some_and(|url| !url.trim().is_empty()))
        {
            warnings.push(format!("team {abbreviation} logo host is not allowed"));
        }
        let wordmark_candidate = col_any(&["team_wordmark", "wordmark"])
            .and_then(|index| record.get(index))
            .map(str::trim)
            .filter(|url| !url.is_empty());
        let wordmark_url = wordmark_candidate
            .filter(|url| is_allowed_asset_host(url))
            .map(str::to_owned);
        if wordmark_url.is_none() && wordmark_candidate.is_some() {
            warnings.push(format!("team {abbreviation} wordmark host is not allowed"));
        }
        let resolved_name = if team_name.is_empty() {
            abbreviation.clone()
        } else {
            team_name
        };
        rows.push(TeamAssetRow {
            abbreviation,
            team_name: resolved_name,
            primary_color,
            secondary_color,
            logo_url,
            wordmark_url,
        });
    }
    Ok((rows, warnings))
}

fn normalize_asset_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if let Ok(parsed) = Url::parse(trimmed) {
        if parsed.scheme() == "http"
            && parsed
                .host_str()
                .is_some_and(|host| host.eq_ignore_ascii_case("a.espncdn.com"))
        {
            let mut upgraded = parsed;
            upgraded.set_scheme("https").ok()?;
            upgraded.to_string()
        } else {
            trimmed.to_owned()
        }
    } else {
        return None;
    };
    is_allowed_asset_host(&candidate).then_some(candidate)
}

fn first_allowed_url<'a>(candidates: impl IntoIterator<Item = Option<&'a str>>) -> Option<String> {
    candidates
        .into_iter()
        .flatten()
        .find_map(normalize_asset_url)
}

fn fs_read(path: &Path) -> Result<Vec<u8>, TeamAssetsError> {
    std::fs::read(path).map_err(|source| TeamAssetsError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn fs_write(path: &Path, body: &[u8]) -> Result<(), TeamAssetsError> {
    std::fs::write(path, body).map_err(|source| TeamAssetsError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn fs_create_dir_all(path: &Path) -> Result<(), TeamAssetsError> {
    std::fs::create_dir_all(path).map_err(|source| TeamAssetsError::Io {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_team_assets_accepts_cfb_style_columns() {
        let csv = b"school,abbreviation,color,alt_color,logo\nIowa State,ISU,822433,F1BE48,https://a.espncdn.com/i/teamlogos/ncaa/500/66.png\n";
        let (rows, warnings) =
            parse_team_assets_with_options(csv, MAX_CFB_TEAM_ASSET_ROWS, true).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].abbreviation, "ISU");
        assert_eq!(rows[0].team_name, "Iowa State");
        assert_eq!(rows[0].primary_color.as_deref(), Some("#822433"));
        assert_eq!(
            rows[0].logo_url.as_deref(),
            Some("https://a.espncdn.com/i/teamlogos/ncaa/500/66.png")
        );
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn normalize_asset_url_upgrades_espncdn_http_to_https() {
        assert_eq!(
            normalize_asset_url("http://a.espncdn.com/i/teamlogos/ncaa/500/66.png").as_deref(),
            Some("https://a.espncdn.com/i/teamlogos/ncaa/500/66.png")
        );
        assert!(!is_allowed_asset_host(
            "http://a.espncdn.com/i/teamlogos/ncaa/500/66.png"
        ));
        assert!(is_allowed_asset_host(
            "https://a.espncdn.com/i/teamlogos/ncaa/500/66.png"
        ));
    }
}
