use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use crate::config::SourceConfig;
use crate::schedule::{FallbackGameKey, Game};

pub const SOURCE_VERSION: u32 = 1;
pub const STREAM_URL_SENTINEL: &str = "REPLACE_WITH_STREAM_URL";
pub const REDZONE_GAME_ID: &str = "NFL_REDZONE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelKind {
    RedZone,
}

impl ChannelKind {
    pub fn game_id(self) -> &'static str {
        match self {
            Self::RedZone => REDZONE_GAME_ID,
        }
    }
}

#[derive(Debug, Error)]
pub enum SourceError {
    #[error("unsupported source version {found}; expected {expected}")]
    UnsupportedVersion { found: u32, expected: u32 },
    #[error("source file {path:?} is {actual} bytes; limit is {limit}")]
    TooLarge {
        path: PathBuf,
        actual: u64,
        limit: u64,
    },
    #[error("YAML aliases are disabled in {path:?}")]
    AliasesDisabled { path: PathBuf },
    #[error("failed to read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse {path} at entry {index}: {source}")]
    Parse {
        path: PathBuf,
        index: usize,
        #[source]
        source: serde_yaml::Error,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDefaults {
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub player: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamEntry {
    pub id: String,
    #[serde(default = "default_league")]
    pub league: String,
    #[serde(default)]
    pub channel: Option<ChannelKind>,
    #[serde(default)]
    pub game_id: Option<String>,
    #[serde(default)]
    pub season: Option<u16>,
    #[serde(default)]
    pub game_type: Option<String>,
    #[serde(default)]
    pub week: Option<u16>,
    #[serde(default)]
    pub gameday: Option<NaiveDate>,
    #[serde(default)]
    pub home: Option<String>,
    #[serde(default)]
    pub away: Option<String>,
    pub url: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub player: Option<String>,
    #[serde(default)]
    pub over_under: Option<String>,
    #[serde(default)]
    pub total: Option<String>,
}

fn default_league() -> String {
    "nfl".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFile {
    pub version: u32,
    #[serde(default)]
    pub defaults: SourceDefaults,
    #[serde(default)]
    pub streams: Vec<StreamEntry>,
}

#[derive(Debug, Deserialize)]
struct RawSourceFile {
    version: u32,
    #[serde(default)]
    defaults: SourceDefaults,
    #[serde(default)]
    streams: Vec<serde_yaml::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum CandidateOrigin {
    Manual,
    Discovered { preset: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CandidateHealth {
    #[default]
    Unknown,
    Ok,
    Failed,
}

#[allow(non_upper_case_globals)]
impl CandidateHealth {
    pub const Healthy: Self = Self::Ok;
    pub const Unhealthy: Self = Self::Failed;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub id: String,
    pub game_id: String,
    pub channel: Option<ChannelKind>,
    pub fallback_key: Option<FallbackGameKey>,
    pub url: String,
    pub label: String,
    pub source_id: String,
    pub order: usize,
    pub priority: i32,
    pub player: Option<String>,
    pub origin: CandidateOrigin,
    pub health: CandidateHealth,
    pub human_pass: bool,
    pub discovered_at: Option<DateTime<Utc>>,
    pub reason: String,
    pub playable: bool,
    pub over_under: Option<String>,
    pub total: Option<String>,
}

impl Candidate {
    pub fn score(&self) -> i64 {
        i64::from(self.priority)
            + if self.human_pass { 100 } else { 0 }
            + match self.health {
                CandidateHealth::Ok => 50,
                CandidateHealth::Unknown => 0,
                CandidateHealth::Failed => -1_000,
            }
    }

    pub fn eligible(&self) -> bool {
        self.playable && self.health == CandidateHealth::Ok
    }
}

#[derive(Debug, Clone, Default)]
pub struct SourceLoad {
    pub candidates: Vec<Candidate>,
    pub warnings: Vec<String>,
}

pub fn is_allowed_url(url: &str) -> bool {
    if url == STREAM_URL_SENTINEL {
        return true;
    }
    match Url::parse(url) {
        Ok(parsed) => matches!(parsed.scheme(), "http" | "https") && parsed.has_host(),
        Err(_) => false,
    }
}

pub fn is_playable_url(url: &str) -> bool {
    url != STREAM_URL_SENTINEL && is_allowed_url(url)
}

pub fn is_redzone_label(label: &str) -> bool {
    let tokens: Vec<String> = label
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_ascii_uppercase())
        .collect();
    tokens.contains(&"REDZONE".into())
        || tokens
            .windows(2)
            .any(|pair| pair[0] == "RED" && pair[1] == "ZONE")
}

fn has_yaml_alias(text: &str) -> bool {
    let mut in_single = false;
    let mut in_double = false;
    let mut in_comment = false;
    let mut previous = ' ';
    for ch in text.chars() {
        if ch == '\n' {
            in_comment = false;
            previous = ch;
            continue;
        }
        if in_comment {
            previous = ch;
            continue;
        }
        if !in_double && ch == '\'' {
            in_single = !in_single;
        } else if !in_single && ch == '"' {
            in_double = !in_double;
        } else if !in_single && !in_double && ch == '#' && previous.is_whitespace() {
            in_comment = true;
        } else if !in_single
            && !in_double
            && matches!(ch, '&' | '*')
            && (previous.is_whitespace() || matches!(previous, '-' | ':' | '[' | '{' | ','))
        {
            return true;
        }
        previous = ch;
    }
    false
}

pub fn load_file(path: &Path, limits: &SourceConfig) -> Result<SourceLoad, SourceError> {
    let metadata = fs::metadata(path).map_err(|source| SourceError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    if metadata.len() > limits.max_bytes {
        return Err(SourceError::TooLarge {
            path: path.to_path_buf(),
            actual: metadata.len(),
            limit: limits.max_bytes,
        });
    }
    if metadata.len() > limits.max_entries as u64 * 64 {
        return Err(SourceError::TooLarge {
            path: path.to_path_buf(),
            actual: metadata.len(),
            limit: limits.max_entries as u64 * 64,
        });
    }
    let body = fs::read_to_string(path).map_err(|source| SourceError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    if has_yaml_alias(&body) {
        return Err(SourceError::AliasesDisabled {
            path: path.to_path_buf(),
        });
    }
    parse_source(&body, path, limits)
}

pub fn parse_str(
    body: &str,
    path: &Path,
    limits: &SourceConfig,
) -> Result<SourceLoad, SourceError> {
    if has_yaml_alias(body) {
        return Err(SourceError::AliasesDisabled {
            path: path.to_path_buf(),
        });
    }
    parse_source(body, path, limits)
}

fn parse_source(body: &str, path: &Path, limits: &SourceConfig) -> Result<SourceLoad, SourceError> {
    let file: RawSourceFile = serde_yaml::from_str(body).map_err(|source| SourceError::Parse {
        path: path.to_path_buf(),
        index: 0,
        source,
    })?;
    if file.version != SOURCE_VERSION {
        return Err(SourceError::UnsupportedVersion {
            found: file.version,
            expected: SOURCE_VERSION,
        });
    }
    if file.streams.len() > limits.max_entries {
        return Err(SourceError::TooLarge {
            path: path.to_path_buf(),
            actual: file.streams.len() as u64,
            limit: limits.max_entries as u64,
        });
    }
    let mut load = SourceLoad::default();
    for (index, raw_entry) in file.streams.iter().enumerate() {
        let entry: StreamEntry = match serde_yaml::from_value(raw_entry.clone()) {
            Ok(entry) => entry,
            Err(source) => {
                load.warnings
                    .push(format!("{path:?} entry {index}: {source}"));
                continue;
            }
        };
        match validate_entry(&entry, &file.defaults, limits) {
            Ok(()) => {
                let playable = is_playable_url(&entry.url);
                let health = if playable {
                    CandidateHealth::Ok
                } else {
                    CandidateHealth::Failed
                };
                load.candidates.push(Candidate {
                    id: entry.id.clone(),
                    game_id: entry
                        .channel
                        .map(|channel| channel.game_id().to_owned())
                        .unwrap_or_else(|| entry.game_id.clone().unwrap_or_default())
                        .to_owned(),
                    channel: entry.channel,
                    fallback_key: fallback_key_for_entry(&entry),
                    url: entry.url.clone(),
                    label: entry.label.clone().unwrap_or_else(|| entry.id.clone()),
                    source_id: entry.id.clone(),
                    order: index,
                    priority: if entry.priority == 0 {
                        file.defaults.priority
                    } else {
                        entry.priority
                    },
                    player: entry
                        .player
                        .clone()
                        .or_else(|| file.defaults.player.clone()),
                    over_under: entry.over_under.clone(),
                    total: entry.total.clone(),
                    origin: CandidateOrigin::Manual,
                    health,
                    human_pass: false,
                    discovered_at: None,
                    reason: "manual source entry".into(),
                    playable,
                });
            }
            Err(detail) => {
                load.warnings
                    .push(format!("{path:?} entry {index} ({:?}): {detail}", entry.id));
            }
        }
    }
    Ok(load)
}

fn validate_entry(
    entry: &StreamEntry,
    defaults: &SourceDefaults,
    limits: &SourceConfig,
) -> Result<(), String> {
    if entry.id.trim().is_empty() {
        return Err("missing id".into());
    }
    if entry.channel.is_none() && entry.game_id.is_none() && fallback_key_for_entry(entry).is_none()
    {
        return Err("missing channel, game_id, or fallback fields".into());
    }
    if entry.url.trim().is_empty() {
        return Err("missing url".into());
    }
    if !is_allowed_url(&entry.url) {
        return Err(format!("URL scheme is not allowed: {:?}", entry.url));
    }
    let player = entry.player.as_ref().or(defaults.player.as_ref());
    if let Some(player) = player
        && !matches!(player.as_str(), "mpv" | "vlc" | "browser")
    {
        return Err(format!("player {player:?} is not allowlisted"));
    }
    if entry.priority.unsigned_abs() > limits.max_entries as u32 {
        return Err("priority is out of range".into());
    }
    Ok(())
}

fn fallback_key_for_entry(entry: &StreamEntry) -> Option<FallbackGameKey> {
    let season = entry.season?;
    let game_type = entry.game_type.clone().unwrap_or_else(|| "REG".into());
    let week = entry.week?;
    let gameday = entry.gameday?;
    let home = entry.home.clone()?;
    let away = entry.away.clone()?;
    Some(FallbackGameKey {
        league: entry.league.clone(),
        season,
        game_type,
        week,
        gameday,
        home,
        away,
    })
}

pub fn match_candidates(
    candidates: Vec<Candidate>,
    games: &[Game],
    warnings: &mut Vec<String>,
) -> Vec<Candidate> {
    let games_by_id: HashMap<&str, &Game> = games
        .iter()
        .map(|game| (game.game_id.as_str(), game))
        .collect();
    let games_by_fallback: HashMap<FallbackGameKey, &Game> = games
        .iter()
        .map(|game| (game.fallback_key(), game))
        .collect();
    let mut matched = Vec::new();
    for mut candidate in candidates {
        if let Some(channel) = candidate.channel {
            candidate.game_id = channel.game_id().to_owned();
            candidate.reason = format!("matched {channel:?} channel");
            matched.push(candidate);
            continue;
        }
        let game = if candidate.game_id.is_empty() {
            candidate
                .fallback_key
                .as_ref()
                .and_then(|key| games_by_fallback.get(key).copied())
        } else {
            games_by_id
                .get(candidate.game_id.as_str())
                .copied()
                .or_else(|| {
                    candidate
                        .fallback_key
                        .as_ref()
                        .and_then(|key| games_by_fallback.get(key).copied())
                })
        };
        match game {
            Some(game) => {
                if candidate.game_id.is_empty() {
                    candidate.game_id = game.game_id.clone();
                }
                candidate.reason = if games_by_id.contains_key(candidate.game_id.as_str()) {
                    format!("matched stable game id {}", candidate.game_id)
                } else {
                    "matched season/game type/week/date/teams".into()
                };
                matched.push(candidate);
            }
            None => warnings.push(format!(
                "candidate {} could not be matched to a scheduled game",
                candidate.id
            )),
        }
    }
    matched
}

pub fn rank_candidates(candidates: &mut [Candidate]) {
    candidates.sort_by(|left, right| {
        right
            .score()
            .cmp(&left.score())
            .then_with(|| left.order.cmp(&right.order))
    });
}

pub fn best_for_game<'a>(candidates: &'a [Candidate], game_id: &str) -> Option<&'a Candidate> {
    let mut game_candidates: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| candidate.game_id == game_id && candidate.eligible())
        .collect();
    game_candidates.sort_by(|left, right| {
        right
            .score()
            .cmp(&left.score())
            .then_with(|| left.order.cmp(&right.order))
    });
    game_candidates.into_iter().next()
}

pub fn best_for_channel(candidates: &[Candidate], channel: ChannelKind) -> Option<&Candidate> {
    best_for_game(candidates, channel.game_id())
}

pub fn starter_source_yaml(game_id: &str, preset: &str) -> String {
    format!(
        "version: 1\ndefaults:\n  priority: 0\nstreams:\n  - id: {preset}-example\n    league: nfl\n    game_id: {game_id:?}\n    url: {STREAM_URL_SENTINEL}\n    label: Example from {preset}\n    priority: 0\n"
    )
}

pub fn contains_real_stream_url(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("http://")
        || (lower.contains("https://")
            && !lower.contains("example.invalid")
            && !lower.contains("localhost"))
}
