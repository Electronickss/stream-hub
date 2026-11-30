use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Datelike, NaiveTime, Utc};
use chrono_tz::America::Chicago;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::resolver::{
    CandidateKind, DiscoveredCandidate, EventKind, MAX_CANDIDATES, MAX_TOTAL_PAGES, RankReason,
};
use crate::source::CandidateHealth;

pub const WARM_CACHE_SCHEMA: u32 = 1;
pub const WARM_CACHE_DIRECTORY: &str = "cache/aggregator/v1";
pub const WARM_TIMEZONE: &str = "America/Chicago";
pub const MAX_CACHE_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_RETENTION_DAYS: i64 = 7;
pub const KICKOFF_FRESH_WINDOW: Duration = Duration::from_secs(30 * 60);
pub const NO_KICKOFF_FRESH_WINDOW: Duration = Duration::from_secs(90 * 60);
pub const WARM_WAIT_SECONDS: u8 = 8;

static WRITE_LOCK: Mutex<()> = Mutex::new(());
static CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);

fn write_guard() -> MutexGuard<'static, ()> {
    WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn generation() -> u64 {
    CACHE_GENERATION.load(AtomicOrdering::Acquire)
}

#[derive(Debug, Error)]
pub enum WarmCacheError {
    #[error("warm cache IO failed at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("warm cache JSON failed at {path:?}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WarmState {
    #[default]
    Missing,
    Warming,
    Fresh,
    Stale,
    Failed,
}

impl WarmState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Warming => "warming",
            Self::Fresh => "fresh",
            Self::Stale => "stale",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmCandidate {
    pub id: String,
    pub event_key: String,
    pub event_kind: EventKind,
    pub candidate_kind: CandidateKind,
    pub aggregator_id: String,
    pub aggregator_rank: u32,
    pub rank_reason: RankReason,
    pub url: String,
    pub label: String,
    pub order: usize,
    pub health: CandidateHealth,
    pub human_pass: bool,
}

impl From<DiscoveredCandidate> for WarmCandidate {
    fn from(candidate: DiscoveredCandidate) -> Self {
        Self {
            id: candidate.id,
            event_key: candidate.event_key,
            event_kind: candidate.event_kind,
            candidate_kind: candidate.kind,
            aggregator_id: candidate.aggregator_id,
            aggregator_rank: candidate.aggregator_rank,
            rank_reason: RankReason::Health,
            url: candidate.url,
            label: candidate.label,
            order: candidate.order,
            health: candidate.health,
            human_pass: candidate.human_pass,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmRecord {
    pub schema_version: u32,
    pub generated_at: DateTime<Utc>,
    pub window: String,
    pub timezone: String,
    pub event_key: String,
    pub event_kind: EventKind,
    pub kickoff_at: Option<DateTime<Utc>>,
    pub candidates: Vec<WarmCandidate>,
    pub pages_fetched: usize,
    pub warm_state: WarmState,
    pub expires_at: DateTime<Utc>,
    pub config_fingerprint: String,
    pub profile_fingerprint: String,
}

impl WarmRecord {
    pub fn state_at(&self, now: DateTime<Utc>) -> WarmState {
        if self.config_fingerprint.is_empty() || self.profile_fingerprint.is_empty() {
            return WarmState::Stale;
        }
        if now >= self.expires_at {
            WarmState::Stale
        } else {
            self.warm_state
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmCacheFile {
    pub schema_version: u32,
    pub timezone: String,
    pub generated_at: DateTime<Utc>,
    pub records: Vec<WarmRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheLimits {
    pub max_bytes: u64,
    pub retention_days: i64,
    pub max_candidates_per_day: usize,
    pub max_pages_per_pass: usize,
}

impl Default for CacheLimits {
    fn default() -> Self {
        Self {
            max_bytes: MAX_CACHE_BYTES,
            retention_days: MAX_RETENTION_DAYS,
            max_candidates_per_day: MAX_CANDIDATES,
            max_pages_per_pass: MAX_TOTAL_PAGES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickAction {
    Launch,
    LaunchAndRefresh,
    WaitForWarm { seconds: u8 },
    StartWarmAndWait { seconds: u8 },
}

pub fn click_action(state: WarmState) -> ClickAction {
    match state {
        WarmState::Fresh => ClickAction::Launch,
        WarmState::Stale => ClickAction::LaunchAndRefresh,
        WarmState::Warming => ClickAction::WaitForWarm {
            seconds: WARM_WAIT_SECONDS,
        },
        WarmState::Missing | WarmState::Failed => ClickAction::StartWarmAndWait {
            seconds: WARM_WAIT_SECONDS,
        },
    }
}

pub fn cache_path(root: &Path, now: DateTime<Utc>) -> PathBuf {
    let day = now.with_timezone(&Chicago).format("%Y-%m-%d").to_string();
    root.join(WARM_CACHE_DIRECTORY).join(format!("{day}.json"))
}

pub fn expiry_for(generated_at: DateTime<Utc>, kickoff_at: Option<DateTime<Utc>>) -> DateTime<Utc> {
    match kickoff_at {
        Some(kickoff) => kickoff + KICKOFF_FRESH_WINDOW,
        None => generated_at + NO_KICKOFF_FRESH_WINDOW,
    }
}

pub fn warm_trigger(now: DateTime<Utc>) -> bool {
    let central = now.with_timezone(&Chicago);
    central.weekday() == chrono::Weekday::Sun
        && central.time() >= NaiveTime::from_hms_opt(10, 30, 0).unwrap()
        && central.time() <= NaiveTime::from_hms_opt(13, 0, 0).unwrap()
}

pub fn crosses_eleven(previous: DateTime<Utc>, current: DateTime<Utc>) -> bool {
    let before = previous.with_timezone(&Chicago);
    let after = current.with_timezone(&Chicago);
    before.date_naive() == after.date_naive()
        && after.weekday() == chrono::Weekday::Sun
        && before.time() < NaiveTime::from_hms_opt(11, 0, 0).unwrap()
        && after.time() >= NaiveTime::from_hms_opt(11, 0, 0).unwrap()
}

#[allow(clippy::too_many_arguments)]
pub fn record_from_candidates(
    event_key: String,
    event_kind: EventKind,
    candidates: Vec<DiscoveredCandidate>,
    pages_fetched: usize,
    kickoff_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    config_fingerprint: &str,
    profile_fingerprint: &str,
) -> WarmRecord {
    let expires_at = expiry_for(now, kickoff_at);
    let mut warm_candidates: Vec<WarmCandidate> = candidates.into_iter().map(Into::into).collect();
    assign_rank_reasons(&mut warm_candidates);
    WarmRecord {
        schema_version: WARM_CACHE_SCHEMA,
        generated_at: now,
        window: format!("{}..{}", WARM_CACHE_DIRECTORY, now.format("%Y-%m-%d")),
        timezone: WARM_TIMEZONE.to_owned(),
        event_key,
        event_kind,
        kickoff_at,
        candidates: warm_candidates,
        pages_fetched,
        warm_state: WarmState::Fresh,
        expires_at,
        config_fingerprint: config_fingerprint.to_owned(),
        profile_fingerprint: profile_fingerprint.to_owned(),
    }
}

pub fn write(
    root: &Path,
    records: Vec<WarmRecord>,
    now: DateTime<Utc>,
    limits: &CacheLimits,
) -> Result<(), WarmCacheError> {
    let _guard = write_guard();
    let path = cache_path(root, now);
    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return Err(WarmCacheError::Io {
            path,
            source: std::io::Error::other("warm cache directory could not be created"),
        });
    }
    let mut all = read_all(root, now, limits);
    all.extend(records);
    let (kept, _) = apply_caps(dedupe_latest(all), now, limits);
    let file = WarmCacheFile {
        schema_version: WARM_CACHE_SCHEMA,
        timezone: WARM_TIMEZONE.to_owned(),
        generated_at: now,
        records: kept
            .into_iter()
            .filter(|record| {
                cache_path(root, record.generated_at) == path || record.generated_at <= now
            })
            .collect(),
    };
    let bytes = serde_json::to_vec_pretty(&file).map_err(|source| WarmCacheError::Json {
        path: path.clone(),
        source,
    })?;
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes).map_err(|source| WarmCacheError::Io {
        path: temporary.clone(),
        source,
    })?;
    if let Err(source) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        return Err(WarmCacheError::Io { path, source });
    }
    remove_other_day_files(root, &path)
}

pub fn load(
    root: &Path,
    now: DateTime<Utc>,
    config_fingerprint: &str,
    profile_fingerprint: &str,
    warnings: &mut Vec<String>,
) -> Vec<WarmRecord> {
    let _guard = write_guard();
    let path = cache_path(root, now);
    let body = match fs::read(&path) {
        Ok(body) => body,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            warnings.push(format!(
                "warm cache at {} could not be read: {error}",
                path.display()
            ));
            return Vec::new();
        }
    };
    let Ok(file) = serde_json::from_slice::<WarmCacheFile>(&body) else {
        warnings.push(format!(
            "corrupt warm cache at {} was ignored",
            path.display()
        ));
        return Vec::new();
    };
    if file.schema_version != WARM_CACHE_SCHEMA {
        warnings.push(format!(
            "unsupported warm cache version {} at {} was ignored",
            file.schema_version,
            path.display()
        ));
        return Vec::new();
    }
    dedupe_latest(file.records)
        .into_iter()
        .map(|mut record| {
            let mut state = record.state_at(now);
            if record.config_fingerprint != config_fingerprint
                || record.profile_fingerprint != profile_fingerprint
            {
                state = WarmState::Stale;
            }
            record.warm_state = state;
            record
        })
        .collect()
}

pub fn invalidate(root: &Path) -> Result<(), WarmCacheError> {
    let _guard = write_guard();
    CACHE_GENERATION.fetch_add(1, AtomicOrdering::AcqRel);
    let directory = root.join(WARM_CACHE_DIRECTORY);
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(source) => {
            return Err(WarmCacheError::Io {
                path: directory,
                source,
            });
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
            && fs::remove_file(&path).is_err()
        {
            return Err(WarmCacheError::Io {
                path,
                source: std::io::Error::other("warm cache file could not be removed"),
            });
        }
    }
    Ok(())
}

pub fn apply_caps(
    records: Vec<WarmRecord>,
    now: DateTime<Utc>,
    limits: &CacheLimits,
) -> (Vec<WarmRecord>, Vec<String>) {
    let cutoff = now - Duration::from_secs(limits.retention_days as u64 * 24 * 60 * 60);
    let mut kept: Vec<WarmRecord> = records
        .into_iter()
        .filter(|record| {
            record.generated_at >= cutoff
                && record.pages_fetched <= limits.max_pages_per_pass
                && record.schema_version == WARM_CACHE_SCHEMA
        })
        .collect();
    let mut warnings = Vec::new();
    let mut by_day: std::collections::BTreeMap<String, Vec<&mut WarmRecord>> =
        std::collections::BTreeMap::new();
    for record in &mut kept {
        let day = cache_path(Path::new(""), record.generated_at)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        by_day.entry(day).or_default().push(record);
    }
    for (day, day_records) in by_day {
        let total: usize = day_records
            .iter()
            .map(|record| record.candidates.len())
            .sum();
        if total <= limits.max_candidates_per_day {
            continue;
        }
        let mut ordered: Vec<(u8, &mut WarmRecord)> = day_records
            .into_iter()
            .map(|record| (drop_priority(record, now), record))
            .collect();
        ordered.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.generated_at.cmp(&right.1.generated_at))
        });
        let mut remaining = total;
        for (_, record) in ordered {
            if remaining <= limits.max_candidates_per_day {
                break;
            }
            if drop_priority(record, now) == 5 {
                continue;
            }
            let removed = record.candidates.len();
            if removed == 0 {
                continue;
            }
            record.candidates.clear();
            remaining = remaining.saturating_sub(removed);
        }
        warnings.push(format!(
            "warm cache for {day} was trimmed to {} candidates",
            limits.max_candidates_per_day
        ));
    }
    let mut total_bytes = serialized_size(&kept);
    while total_bytes > limits.max_bytes {
        let Some(index) = kept
            .iter()
            .enumerate()
            .min_by(|(_, left), (_, right)| {
                drop_priority(left, now)
                    .cmp(&drop_priority(right, now))
                    .then_with(|| left.generated_at.cmp(&right.generated_at))
            })
            .map(|(index, _)| index)
        else {
            break;
        };
        let removed = serialized_size(&kept[index..=index]);
        kept.remove(index);
        total_bytes = total_bytes.saturating_sub(removed);
        warnings.push("warm cache record was dropped to fit the 5MB cap".to_owned());
    }
    (kept, warnings)
}

fn dedupe_latest(records: Vec<WarmRecord>) -> Vec<WarmRecord> {
    let mut latest: BTreeMap<String, WarmRecord> = BTreeMap::new();
    for record in records {
        let kickoff = record
            .kickoff_at
            .map(|value| value.timestamp_millis().to_string())
            .unwrap_or_default();
        let key = format!("{}|{}", record.event_key, kickoff);
        let replace = latest
            .get(&key)
            .is_none_or(|existing| record.generated_at >= existing.generated_at);
        if replace {
            latest.insert(key, record);
        }
    }
    latest.into_values().collect()
}

fn remove_other_day_files(root: &Path, keep: &Path) -> Result<(), WarmCacheError> {
    let directory = root.join(WARM_CACHE_DIRECTORY);
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(source) => {
            return Err(WarmCacheError::Io {
                path: directory,
                source,
            });
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep || path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        fs::remove_file(&path).map_err(|source| WarmCacheError::Io { path, source })?;
    }
    Ok(())
}

fn read_all(root: &Path, now: DateTime<Utc>, limits: &CacheLimits) -> Vec<WarmRecord> {
    let directory = root.join(WARM_CACHE_DIRECTORY);
    let Ok(entries) = fs::read_dir(&directory) else {
        return Vec::new();
    };
    let cutoff = now - Duration::from_secs(limits.retention_days as u64 * 24 * 60 * 60);
    let mut records = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|extension| extension != "json")
        {
            continue;
        }
        let Ok(body) = fs::read(&path) else {
            continue;
        };
        let Ok(file) = serde_json::from_slice::<WarmCacheFile>(&body) else {
            continue;
        };
        records.extend(
            file.records
                .into_iter()
                .filter(|record| record.generated_at >= cutoff),
        );
    }
    records
}

fn assign_rank_reasons(candidates: &mut [WarmCandidate]) {
    for index in 0..candidates.len() {
        let reason = if index == 0 {
            RankReason::Health
        } else if candidates[index].aggregator_rank != candidates[index - 1].aggregator_rank {
            RankReason::AggregatorRank
        } else if candidates[index].order != candidates[index - 1].order {
            RankReason::DomOrder
        } else {
            RankReason::CanonicalUrl
        };
        candidates[index].rank_reason = reason;
    }
}

fn drop_priority(record: &WarmRecord, now: DateTime<Utc>) -> u8 {
    match record.warm_state {
        WarmState::Failed => 0,
        WarmState::Stale => 1,
        WarmState::Missing | WarmState::Warming => 2,
        WarmState::Fresh => {
            let central = record.generated_at.with_timezone(&Chicago);
            if central.date_naive() != now.with_timezone(&Chicago).date_naive() {
                3
            } else if central.time() >= NaiveTime::from_hms_opt(13, 0, 0).unwrap() {
                4
            } else {
                5
            }
        }
    }
}

fn serialized_size(records: &[WarmRecord]) -> u64 {
    let file = WarmCacheFile {
        schema_version: WARM_CACHE_SCHEMA,
        timezone: WARM_TIMEZONE.to_owned(),
        generated_at: Utc::now(),
        records: records.to_vec(),
    };
    serde_json::to_vec(&file).map_or(u64::MAX, |bytes| bytes.len() as u64)
}

pub fn state_ordering(left: WarmState, right: WarmState) -> Ordering {
    left.as_str().cmp(right.as_str())
}
