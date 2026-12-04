use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::process::Command;
use std::time::Duration;

use chrono::{DateTime, Datelike, NaiveTime, Utc, Weekday};
use chrono_tz::America::Chicago;
use futures_util::StreamExt;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::form_urlencoded;

use crate::aggregator::{AggregatorEntry, AggregatorRegistry};
use crate::config::PlayerCommand;
use crate::diagnostics;
use crate::discovery::{
    DiscoveryHttpClient, FetchError, FetchHeader, FetchHeaderName, FetchRequest, FetchResponse,
    HealthOutcome, MAX_RESPONSE_BYTES, accepted_mime, hosts_match, is_healthy_response,
    is_public_http_url, is_safe_cookie_header_value, is_safe_header_value, normalize_host,
};
use crate::playback::LaunchRequest;
use crate::schedule::{FallbackGameKey, Game};
use crate::site_profile::{HeaderBehavior, SiteProfile};
use crate::source::CandidateHealth;
use crate::team_assets::TeamAssets;

pub const MAX_STAGE_ONE_LINKS: usize = 40;
pub const MAX_STAGE_TWO_PER_AGGREGATOR: usize = 12;
pub const MAX_TOTAL_PAGES: usize = 60;
pub const MAX_CANDIDATES: usize = 200;
pub const MAX_HEALTH_PROBES: usize = 40;
pub const HEALTH_CONCURRENCY: usize = 4;
pub const MAX_EMBED_FOLLOWS: usize = 1;
pub const FETCH_MAX_ATTEMPTS: usize = 2;
pub const DEFAULT_RETRY_DELAY: Duration = Duration::from_millis(250);

const REJECTED_TERMS: [&str; 14] = [
    "login",
    "signin",
    "signup",
    "register",
    "donate",
    "advert",
    "ads",
    "sponsor",
    "promo",
    "twitter",
    "facebook",
    "instagram",
    "tiktok",
    "youtube",
];
const REJECTED_ANCESTORS: [&str; 6] = ["nav", "footer", "header", "aside", "form", "script"];
const REJECTED_ANCESTOR_CLASSES: [&str; 6] =
    ["ad", "ads", "sponsor", "promo", "social", "nav-footer"];
const WATCH_TERMS: [&str; 11] = [
    "watch", "stream", "live", "game", "match", "embed", "player", "full", "hd", "link", "server",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryLimits {
    pub stage_one_per_aggregator: usize,
    pub stage_two_per_aggregator: usize,
    pub total_pages: usize,
    pub total_candidates: usize,
    pub health_probes: usize,
    pub retry_delay: Duration,
    pub max_bytes: u64,
}

impl Default for DiscoveryLimits {
    fn default() -> Self {
        Self {
            stage_one_per_aggregator: MAX_STAGE_ONE_LINKS,
            stage_two_per_aggregator: MAX_STAGE_TWO_PER_AGGREGATOR,
            total_pages: MAX_TOTAL_PAGES,
            total_candidates: MAX_CANDIDATES,
            health_probes: MAX_HEALTH_PROBES,
            retry_delay: DEFAULT_RETRY_DELAY,
            max_bytes: MAX_RESPONSE_BYTES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    Game,
    Redzone,
}

impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Redzone => "redzone",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CandidateKind {
    Direct,
    Manifest,
    Embed,
    Page,
}

impl CandidateKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Manifest => "manifest",
            Self::Embed => "embed",
            Self::Page => "page",
        }
    }

    pub fn launchable(self) -> bool {
        !matches!(self, Self::Page)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RankReason {
    Health,
    AggregatorRank,
    DomOrder,
    CanonicalUrl,
    LegacyYaml,
}

impl RankReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Health => "health",
            Self::AggregatorRank => "aggregator_rank",
            Self::DomOrder => "dom_order",
            Self::CanonicalUrl => "canonical_url",
            Self::LegacyYaml => "legacy_yaml",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AllowedHeader {
    Referer,
    UserAgent,
    Origin,
    Cookie,
}

impl AllowedHeader {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Referer => "Referer",
            Self::UserAgent => "User-Agent",
            Self::Origin => "Origin",
            Self::Cookie => "Cookie",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "referer" => Some(Self::Referer),
            "user-agent" => Some(Self::UserAgent),
            "origin" => Some(Self::Origin),
            "cookie" => Some(Self::Cookie),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchHeader {
    pub name: AllowedHeader,
    pub value: String,
}

impl LaunchHeader {
    pub fn new(name: AllowedHeader, value: impl Into<String>) -> Result<Self, ContractError> {
        let value = value.into();
        let safe = if name == AllowedHeader::Cookie {
            is_safe_cookie_header_value(&value)
        } else {
            is_safe_header_value(&value)
        };
        if !safe {
            return Err(ContractError::UnsafeHeaderValue(name.as_str().to_owned()));
        }
        Ok(Self { name, value })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredCandidate {
    pub id: String,
    pub event_key: String,
    pub event_kind: EventKind,
    pub aggregator_id: String,
    pub aggregator_rank: u32,
    pub url: String,
    pub label: String,
    pub kind: CandidateKind,
    pub order: usize,
    pub health: CandidateHealth,
    pub human_pass: bool,
    pub headers: Vec<LaunchHeader>,
    pub reason: String,
    pub discovered_at: Option<DateTime<Utc>>,
}

impl DiscoveredCandidate {
    pub fn launch_ready(&self) -> bool {
        self.kind.launchable()
            && self.health != CandidateHealth::Failed
            && crate::source::is_playable_url(&self.url)
            && self
                .headers
                .iter()
                .all(|header| is_safe_header_value(&header.value))
    }

    pub fn into_legacy(self) -> crate::source::Candidate {
        let channel =
            (self.event_kind == EventKind::Redzone).then_some(crate::source::ChannelKind::RedZone);
        let mut reason = self.reason;
        if self.human_pass {
            reason.push_str("; session passed");
        }
        crate::source::Candidate {
            id: self.id.clone(),
            game_id: self.event_key,
            channel,
            fallback_key: None,
            url: self.url,
            label: self.label,
            source_id: self.id,
            order: self.order,
            priority: -(self.aggregator_rank as i32),
            player: None,
            origin: crate::source::CandidateOrigin::Discovered {
                preset: self.aggregator_id,
            },
            health: self.health,
            human_pass: self.human_pass,
            discovered_at: self.discovered_at,
            reason,
            playable: true,
            over_under: None,
            total: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageOneLink {
    pub url: String,
    pub label: String,
    pub order: usize,
    pub event_key: String,
    pub event_kind: EventKind,
    pub fallback_key: Option<FallbackGameKey>,
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveryPassOutput {
    pub candidates: Vec<DiscoveredCandidate>,
    pub unmatched: Vec<StageOneLink>,
    pub warnings: Vec<String>,
    pub pages_fetched: usize,
}

#[derive(Debug, Error)]
pub enum ContractError {
    #[error("candidate {0:?} is not launch-ready")]
    NotLaunchReady(String),
    #[error("candidate URL scheme is not allowed")]
    UrlNotAllowed,
    #[error("header value for {0} is not safe for a player handoff")]
    UnsafeHeaderValue(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchContract {
    pub candidate_id: String,
    pub url: String,
    pub kind: CandidateKind,
    pub headers: Vec<LaunchHeader>,
    pub player: Option<String>,
}

impl LaunchContract {
    pub fn from_candidate(
        candidate: &DiscoveredCandidate,
        session_header: Option<&str>,
    ) -> Result<Self, ContractError> {
        if !candidate.kind.launchable() {
            return Err(ContractError::NotLaunchReady(candidate.id.clone()));
        }
        if !crate::source::is_allowed_url(&candidate.url) {
            return Err(ContractError::UrlNotAllowed);
        }
        let mut headers = Vec::new();
        for header in &candidate.headers {
            if header.name == AllowedHeader::Cookie {
                if session_header.is_none() {
                    return Err(ContractError::UnsafeHeaderValue("Cookie".into()));
                }
                continue;
            }
            headers.push(header.clone());
        }
        if let Some(value) = session_header {
            headers.push(LaunchHeader::new(AllowedHeader::Cookie, value)?);
        }
        Ok(Self {
            candidate_id: candidate.id.clone(),
            url: candidate.url.clone(),
            kind: candidate.kind,
            headers,
            player: None,
        })
    }

    pub fn launch_request(&self) -> LaunchRequest {
        let mut request = LaunchRequest::new(self.candidate_id.clone(), self.url.clone());
        request.player = self.player.clone();
        request.headers = self.public_header_fields();
        request.cookie_header = self.cookie_header_value().map(str::to_owned);
        request
    }

    pub fn header_fields(&self) -> Vec<String> {
        self.headers
            .iter()
            .map(|header| format!("{}: {}", header.name.as_str(), header.value))
            .collect()
    }

    pub fn public_header_fields(&self) -> Vec<String> {
        self.headers
            .iter()
            .filter(|header| header.name != AllowedHeader::Cookie)
            .map(|header| format!("{}: {}", header.name.as_str(), header.value))
            .collect()
    }

    pub fn cookie_header_value(&self) -> Option<&str> {
        self.headers
            .iter()
            .find(|header| header.name == AllowedHeader::Cookie)
            .map(|header| header.value.as_str())
    }

    pub fn mpv_header_arg(&self) -> Option<String> {
        let fields = self.public_header_fields();
        (!fields.is_empty()).then(|| format!("--http-header-fields={}", fields.join(",")))
    }
}

pub fn build_player_command(
    player_id: &str,
    command: &PlayerCommand,
    endpoint: &str,
    contract: &LaunchContract,
) -> Command {
    let mut native = crate::playback::build_command(player_id, command, &contract.url, endpoint);
    if player_id == "mpv"
        && let Some(argument) = contract.mpv_header_arg()
    {
        native.arg(argument);
    }
    native
}

pub fn event_key_for_game(game: &Game) -> String {
    format!(
        "{}:{}:{}:{}",
        game.league, game.season, game.week, game.game_id
    )
}

pub fn redzone_event_key(game: &Game) -> String {
    format!("{}:{}:{}:redzone", game.league, game.season, game.week)
}

pub fn redzone_window_active(games: &[Game], now: DateTime<Utc>) -> bool {
    let central = now.with_timezone(&Chicago);
    if central.weekday() != Weekday::Sun {
        return false;
    }
    let Some(start) = NaiveTime::from_hms_opt(12, 0, 0).and_then(|time| {
        central
            .date_naive()
            .and_time(time)
            .and_local_timezone(Chicago)
            .single()
    }) else {
        return false;
    };
    let Some(end) = NaiveTime::from_hms_opt(20, 0, 0).and_then(|time| {
        central
            .date_naive()
            .and_time(time)
            .and_local_timezone(Chicago)
            .single()
    }) else {
        return false;
    };
    if central < start || central >= end {
        return false;
    }
    games.iter().any(|game| {
        game.league.eq_ignore_ascii_case("nfl")
            && game.game_type.eq_ignore_ascii_case("REG")
            && game.gameday == central.date_naive()
    })
}

pub fn canonicalize_url(href: &str, base: &str) -> Option<String> {
    let base = url::Url::parse(base).ok();
    let mut parsed = base
        .as_ref()
        .and_then(|base| base.join(href).ok())
        .or_else(|| url::Url::parse(href).ok())?;
    if !matches!(parsed.scheme(), "http" | "https") || !parsed.has_host() {
        return None;
    }
    if let Some(host) = parsed.host_str()
        && !host.contains(':')
    {
        let _ = parsed.set_host(Some(&host.to_ascii_lowercase()));
    }
    parsed.set_fragment(None);
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(key, _)| {
            let key = key.to_ascii_lowercase();
            !(key.starts_with("utm_")
                || matches!(key.as_str(), "fbclid" | "gclid" | "ref" | "source"))
        })
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if pairs.is_empty() {
        parsed.set_query(None);
    } else {
        let mut encoded = form_urlencoded::Serializer::new(String::new());
        for (key, value) in pairs {
            encoded.append_pair(&key, &value);
        }
        parsed.set_query(Some(&encoded.finish()));
    }
    Some(parsed.to_string())
}

pub fn is_safe_candidate_url(url: &str) -> bool {
    is_public_http_url(url)
}

pub fn is_allowed_fetch_url(url: &str, entry: &AggregatorEntry, profile: &SiteProfile) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    if !is_public_http_url(url) {
        return false;
    }
    let Some(host) = parsed.host_str().map(normalize_host) else {
        return false;
    };
    if !profile.redirect_policy.first_party_only {
        return true;
    }
    let mut first_party = Vec::new();
    if let Some(entry_host) = entry.host() {
        first_party.push(normalize_host(&entry_host));
    }
    if profile.host != "*" {
        first_party.push(normalize_host(&profile.host));
    }
    for pattern in &profile.canonical_url_patterns {
        if let Some(host) = url::Url::parse(&format!("https://{pattern}"))
            .ok()
            .and_then(|url| url.host_str().map(normalize_host))
        {
            first_party.push(host);
        }
    }
    first_party
        .iter()
        .any(|allowed| hosts_match(&host, allowed))
}

pub fn normalize_label(label: &str) -> String {
    label
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

pub fn match_event(
    label: &str,
    entry: &AggregatorEntry,
    games: &[Game],
    now: DateTime<Utc>,
    assets: Option<&TeamAssets>,
) -> Option<(String, EventKind, Option<FallbackGameKey>)> {
    let normalized = normalize_label(label);
    if entry.kind.allows_redzone()
        && crate::source::is_redzone_label(&normalized)
        && redzone_window_active(games, now)
    {
        let game = games.iter().find(|game| {
            game.league.eq_ignore_ascii_case("nfl") && game.game_type.eq_ignore_ascii_case("REG")
        })?;
        return Some((redzone_event_key(game), EventKind::Redzone, None));
    }
    if !entry.kind.allows_games() {
        return None;
    }
    let tokens: Vec<&str> = normalized
        .split(' ')
        .filter(|part| !part.is_empty())
        .collect();
    let mut matched = None;
    for game in games {
        let home = team_matches(&game.home_team, &tokens, assets);
        let away = team_matches(&game.away_team, &tokens, assets);
        if home && away && game.home_team != game.away_team {
            matched = Some(game);
            break;
        }
    }
    matched.map(|game| {
        (
            event_key_for_game(game),
            EventKind::Game,
            Some(game.fallback_key()),
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub fn extract_stage_one(
    html: &str,
    base: &str,
    entry: &AggregatorEntry,
    profile: &SiteProfile,
    games: &[Game],
    now: DateTime<Utc>,
    assets: Option<&TeamAssets>,
    limit: usize,
) -> Vec<StageOneLink> {
    let mut links = Vec::new();
    let Some(selector) = Selector::parse("a[href]").ok() else {
        return links;
    };
    let document = Html::parse_document(html);
    for anchor in document.select(&selector) {
        if links.len() >= limit {
            break;
        }
        let Some(href) = anchor.value().attr("href") else {
            continue;
        };
        if is_rejected_anchor(&anchor) {
            continue;
        }
        let text = anchor.text().collect::<String>();
        let title = anchor.value().attr("title").unwrap_or_default().to_owned();
        let label = format!("{text} {title}");
        if is_rejected_label(&label) {
            continue;
        }
        let Some(url) = canonicalize_url(href, base) else {
            continue;
        };
        if !is_allowed_fetch_url(&url, entry, profile) {
            continue;
        }
        let Some((event_key, event_kind, fallback_key)) =
            match_event(&label, entry, games, now, assets)
        else {
            continue;
        };
        links.push(StageOneLink {
            url,
            label: label.trim().to_owned(),
            order: links.len(),
            event_key,
            event_kind,
            fallback_key,
        });
    }
    links
}

pub fn extract_stage_two(
    html: &str,
    base: &str,
    link: &StageOneLink,
    entry: &AggregatorEntry,
    profile: &SiteProfile,
    now: DateTime<Utc>,
    limit: usize,
) -> Vec<DiscoveredCandidate> {
    let Some(selector) = profile
        .selectors
        .first()
        .and_then(|selector| Selector::parse(selector).ok())
    else {
        let selector = Selector::parse("a[href]").unwrap();
        return collect_stage_two(
            &Html::parse_document(html),
            &selector,
            base,
            link,
            entry,
            profile,
            now,
            limit,
        );
    };
    collect_stage_two(
        &Html::parse_document(html),
        &selector,
        base,
        link,
        entry,
        profile,
        now,
        limit,
    )
}

#[allow(clippy::too_many_arguments)]
fn collect_stage_two(
    document: &Html,
    selector: &Selector,
    base: &str,
    link: &StageOneLink,
    entry: &AggregatorEntry,
    profile: &SiteProfile,
    now: DateTime<Utc>,
    limit: usize,
) -> Vec<DiscoveredCandidate> {
    let mut candidates = Vec::new();
    for anchor in document.select(selector) {
        if candidates.len() >= limit {
            break;
        }
        let Some(href) = anchor.value().attr("href") else {
            continue;
        };
        if is_rejected_anchor(&anchor) {
            continue;
        }
        let text = anchor.text().collect::<String>();
        let title = anchor.value().attr("title").unwrap_or_default().to_owned();
        let label = format!("{text} {title}");
        if is_rejected_label(&label) {
            continue;
        }
        let Some(url) = canonicalize_url(href, base) else {
            continue;
        };
        if !is_watch_link(&url, &label, profile) {
            continue;
        }
        if !is_safe_candidate_url(&url) {
            continue;
        }
        let kind = classify_candidate(&url, profile);
        candidates.push(build_candidate(
            link,
            entry,
            url,
            label,
            kind,
            candidates.len(),
            now,
        ));
    }
    candidates
}

pub fn classify_candidate(url: &str, profile: &SiteProfile) -> CandidateKind {
    let lower = url.to_ascii_lowercase();
    let path = url::Url::parse(&lower)
        .map(|parsed| parsed.path().to_owned())
        .unwrap_or(lower);
    if path.ends_with(".m3u8") || path.contains(".m3u8?") {
        return CandidateKind::Manifest;
    }
    if path.ends_with(".mpd") || path.contains(".mpd?") {
        return CandidateKind::Manifest;
    }
    if [".mp4", ".webm", ".mov", ".m4v"]
        .iter()
        .any(|extension| path.ends_with(extension))
    {
        return CandidateKind::Direct;
    }
    if profile.matches_path(&path, crate::site_profile::ProfilePathField::Stream) {
        if ["embed", "player"].iter().any(|term| path.contains(term)) {
            return CandidateKind::Embed;
        }
        return CandidateKind::Page;
    }
    CandidateKind::Page
}

pub fn build_candidate(
    link: &StageOneLink,
    entry: &AggregatorEntry,
    url: String,
    label: String,
    kind: CandidateKind,
    order: usize,
    now: DateTime<Utc>,
) -> DiscoveredCandidate {
    DiscoveredCandidate {
        id: format!("{}-{:03}-{:03}", entry.id, link.order, order),
        event_key: link.event_key.clone(),
        event_kind: link.event_kind,
        aggregator_id: entry.id.clone(),
        aggregator_rank: entry.rank,
        url,
        label: label.trim().to_owned(),
        kind,
        order,
        health: CandidateHealth::Unknown,
        human_pass: false,
        headers: Vec::new(),
        reason: format!("discovered from {} via {}", entry.id, link.url),
        discovered_at: Some(now),
    }
}

pub fn headers_for(
    entry: &AggregatorEntry,
    profile: &SiteProfile,
    session_header: Option<&str>,
) -> Result<Vec<LaunchHeader>, ContractError> {
    let mut headers = Vec::new();
    if profile.header_behavior != HeaderBehavior::None {
        let referer = format!(
            "{}://{}/",
            url::Url::parse(&entry.url)
                .map(|url| url.scheme().to_owned())
                .unwrap_or_else(|_| "https".to_owned()),
            profile.host
        );
        headers.push(LaunchHeader::new(AllowedHeader::Referer, referer)?);
    }
    if matches!(
        profile.header_behavior,
        HeaderBehavior::ReferrerAndUserAgent
    ) {
        headers.push(LaunchHeader::new(AllowedHeader::UserAgent, "stream-hub")?);
    }
    if matches!(profile.header_behavior, HeaderBehavior::Origin) {
        let origin = url::Url::parse(&entry.url)
            .map(|url| format!("{}://{}", url.scheme(), profile.host))
            .unwrap_or_else(|_| format!("https://{}", profile.host));
        headers.push(LaunchHeader::new(AllowedHeader::Origin, origin)?);
    }
    if let Some(value) = session_header {
        headers.push(LaunchHeader::new(AllowedHeader::Cookie, value)?);
    }
    Ok(headers)
}

pub fn headers_for_target(
    target: &str,
    entry: &AggregatorEntry,
    profile: &SiteProfile,
    headers: &[LaunchHeader],
) -> Vec<LaunchHeader> {
    if is_allowed_fetch_url(target, entry, profile) {
        return headers.to_vec();
    }
    headers
        .iter()
        .filter(|header| header.name == AllowedHeader::UserAgent)
        .cloned()
        .collect()
}

pub fn dedupe_candidates(candidates: Vec<DiscoveredCandidate>) -> Vec<DiscoveredCandidate> {
    let mut seen = HashSet::new();
    let mut output = Vec::new();
    for candidate in candidates {
        let key = format!("{}|{}", candidate.url, normalize_label(&candidate.label));
        if seen.insert(key) {
            output.push(candidate);
        }
    }
    output
}

pub fn rank_discovered(candidates: &mut [DiscoveredCandidate]) {
    candidates.sort_by(discovered_order);
}

pub fn rank_reason_between(left: &DiscoveredCandidate, right: &DiscoveredCandidate) -> RankReason {
    if health_rank(left.health) != health_rank(right.health) {
        RankReason::Health
    } else if left.aggregator_rank != right.aggregator_rank {
        RankReason::AggregatorRank
    } else if left.order != right.order {
        RankReason::DomOrder
    } else {
        RankReason::CanonicalUrl
    }
}

pub async fn bounded_fetch<C>(
    http: &C,
    request: &FetchRequest,
    limits: &DiscoveryLimits,
) -> Result<FetchResponse, FetchError>
where
    C: DiscoveryHttpClient,
{
    let mut last_error = None;
    for attempt in 0..FETCH_MAX_ATTEMPTS {
        match http.get_with(request).await {
            Ok(response)
                if retryable_status(response.status) && attempt + 1 < FETCH_MAX_ATTEMPTS =>
            {
                last_error = Some(FetchError::Status {
                    status: response.status,
                });
            }
            Ok(response) => return Ok(response),
            Err(error) if retryable_error(&error) && attempt + 1 < FETCH_MAX_ATTEMPTS => {
                last_error = Some(error);
            }
            Err(error) => return Err(error),
        }
        if !limits.retry_delay.is_zero() {
            tokio::time::sleep(limits.retry_delay).await;
        }
    }
    Err(last_error.unwrap_or(FetchError::Unsupported))
}

#[allow(clippy::too_many_arguments)]
pub async fn discover_with_session<C>(
    registry: &AggregatorRegistry,
    profiles: &[SiteProfile],
    games: &[Game],
    http: &C,
    limits: &DiscoveryLimits,
    now: DateTime<Utc>,
    session_headers: &BTreeMap<String, String>,
    assets: Option<&TeamAssets>,
) -> DiscoveryPassOutput
where
    C: DiscoveryHttpClient,
{
    let mut output = DiscoveryPassOutput::default();
    for entry in registry.enabled() {
        if output.pages_fetched >= limits.total_pages
            || output.candidates.len() >= limits.total_candidates
        {
            break;
        }
        let Some(profile) = profiles
            .iter()
            .find(|profile| {
                entry
                    .host()
                    .is_some_and(|host| host.eq_ignore_ascii_case(&profile.host))
            })
            .cloned()
            .or_else(|| Some(crate::site_profile::SiteProfile::generic()))
        else {
            continue;
        };
        if !profile.is_supported() {
            let reason = profile
                .unsupported_reason()
                .map(|reason| reason.as_str().to_owned())
                .unwrap_or_else(|| "site is unsupported".to_owned());
            diagnostics::warn(
                "discovery",
                format!("aggregator {} skipped: {reason}", entry.id),
            );
            output
                .warnings
                .push(format!("aggregator {} skipped: {reason}", entry.id));
            continue;
        }
        if !is_allowed_fetch_url(&entry.url, entry, &profile) {
            diagnostics::warn(
                "discovery",
                format!(
                    "aggregator {} landing URL is not an allowed first-party fetch target",
                    entry.id
                ),
            );
            output.warnings.push(format!(
                "aggregator {} landing URL is not an allowed first-party fetch target",
                entry.id
            ));
            continue;
        }
        let pages_before = output.pages_fetched;
        let candidates_before = output.candidates.len();
        let session_header = session_headers.get(&entry.id).map(String::as_str);
        let launch_headers = match headers_for(entry, &profile, session_header) {
            Ok(headers) => headers,
            Err(error) => {
                diagnostics::warn(
                    "discovery",
                    format!("aggregator {} launch headers invalid: {error}", entry.id),
                );
                output.warnings.push(format!(
                    "aggregator {} launch headers invalid: {error}",
                    entry.id
                ));
                continue;
            }
        };
        let headers = fetch_headers(&launch_headers);
        let landing = FetchRequest::new(entry.url.clone())
            .with_max_bytes(limits.max_bytes)
            .with_headers(headers.clone());
        let response = match bounded_fetch(http, &landing, limits).await {
            Ok(response) => response,
            Err(error) => {
                diagnostics::warn(
                    "discovery",
                    format!("aggregator {} landing page failed: {error}", entry.id),
                );
                output.warnings.push(format!(
                    "aggregator {} landing page failed: {error}",
                    entry.id
                ));
                continue;
            }
        };
        output.pages_fetched += 1;
        let html = String::from_utf8_lossy(&response.body);
        let stage_one = extract_stage_one(
            &html,
            &entry.url,
            entry,
            &profile,
            games,
            now,
            assets,
            limits.stage_one_per_aggregator,
        );
        let stage_one_count = stage_one.len();
        diagnostics::info(
            "discovery",
            format!(
                "aggregator {} landing fetched ({} byte(s)), {} stage-one link(s)",
                entry.id,
                response.body.len(),
                stage_one_count
            ),
        );
        let mut stage_two_count = 0;
        for link in stage_one {
            if stage_two_count >= limits.stage_two_per_aggregator
                || output.pages_fetched >= limits.total_pages
                || output.candidates.len() >= limits.total_candidates
            {
                break;
            }
            let request = FetchRequest::new(link.url.clone())
                .with_max_bytes(limits.max_bytes)
                .with_headers(headers.clone());
            let page = match bounded_fetch(http, &request, limits).await {
                Ok(page) => page,
                Err(error) => {
                    diagnostics::warn(
                        "discovery",
                        format!("aggregator {} stage-two page failed: {error}", entry.id),
                    );
                    output.warnings.push(format!(
                        "aggregator {} stage-two page failed: {error}",
                        entry.id
                    ));
                    continue;
                }
            };
            output.pages_fetched += 1;
            stage_two_count += 1;
            let page_html = String::from_utf8_lossy(&page.body);
            let mut found = extract_stage_two(
                &page_html,
                &link.url,
                &link,
                entry,
                &profile,
                now,
                limits.stage_two_per_aggregator,
            );
            for candidate in &mut found {
                candidate.headers =
                    headers_for_target(&candidate.url, entry, &profile, &launch_headers);
            }
            if profile.one_follow && !found.is_empty() {
                follow_embeds(http, &mut found, &headers, entry, &profile, limits, now).await;
            }
            for candidate in &mut found {
                candidate.headers =
                    headers_for_target(&candidate.url, entry, &profile, &launch_headers);
            }
            for candidate in found {
                if output.candidates.len() >= limits.total_candidates {
                    break;
                }
                output.candidates.push(candidate);
            }
        }
        diagnostics::info(
            "discovery",
            format!(
                "aggregator {} done: {} page(s), {} new candidate(s)",
                entry.id,
                output.pages_fetched - pages_before,
                output.candidates.len() - candidates_before
            ),
        );
    }
    output.candidates = dedupe_candidates(output.candidates);
    rank_discovered(&mut output.candidates);
    output
}

pub async fn probe_health<C>(
    candidates: &mut [DiscoveredCandidate],
    http: &C,
    limits: &DiscoveryLimits,
    warnings: &mut Vec<String>,
) where
    C: DiscoveryHttpClient,
{
    let jobs: Vec<(usize, String, Vec<FetchHeader>, String)> = candidates
        .iter()
        .take(limits.health_probes)
        .enumerate()
        .map(|(index, candidate)| {
            (
                index,
                candidate.url.clone(),
                fetch_headers(&candidate.headers),
                candidate.id.clone(),
            )
        })
        .collect();
    let mut outcomes = futures_util::stream::iter(jobs.into_iter().map(
        |(index, url, headers, id)| async move {
            let result = probe_one(http, &url, &headers).await;
            (index, id, result)
        },
    ))
    .buffer_unordered(HEALTH_CONCURRENCY);
    while let Some((index, id, outcome)) = outcomes.next().await {
        let Some(candidate) = candidates.get_mut(index) else {
            continue;
        };
        match outcome {
            HealthOutcome::Ok(_) => {
                candidate.health = CandidateHealth::Ok;
                candidate.reason.push_str("; health ok");
            }
            HealthOutcome::Failed(detail) => {
                candidate.health = CandidateHealth::Failed;
                candidate.reason.push_str("; health failed");
                warnings.push(format!("candidate {id} health failed: {detail}"));
            }
        }
    }
}

async fn probe_one<C>(http: &C, url: &str, headers: &[FetchHeader]) -> HealthOutcome
where
    C: DiscoveryHttpClient,
{
    if !crate::source::is_allowed_url(url) {
        return HealthOutcome::Failed("disallowed scheme".into());
    }
    let head_request = FetchRequest::new(url)
        .with_headers(headers.to_vec())
        .with_max_bytes(crate::discovery::HEALTH_RANGE_BYTES);
    match http.head(&head_request).await {
        Ok(response) if is_healthy_response(&response) => HealthOutcome::Ok(response.status),
        Ok(response) if matches!(response.status, 403 | 405 | 501) || response.has_challenge() => {
            probe_range(http, url, headers).await
        }
        Ok(response) => HealthOutcome::Failed(format!("HTTP {}", response.status)),
        Err(FetchError::Timeout) | Err(FetchError::Unsupported) => {
            probe_range(http, url, headers).await
        }
        Err(error) => HealthOutcome::Failed(error.to_string()),
    }
}

async fn probe_range<C>(http: &C, url: &str, headers: &[FetchHeader]) -> HealthOutcome
where
    C: DiscoveryHttpClient,
{
    let request = match FetchRequest::range(url) {
        Ok(request) => request.with_headers(headers.to_vec()),
        Err(error) => return HealthOutcome::Failed(error.to_string()),
    };
    match http.get_with(&request).await {
        Ok(response) if is_healthy_response(&response) => HealthOutcome::Ok(response.status),
        Ok(response) => HealthOutcome::Failed(format!("HTTP {}", response.status)),
        Err(error) => HealthOutcome::Failed(error.to_string()),
    }
}

pub async fn follow_embeds<C>(
    http: &C,
    candidates: &mut [DiscoveredCandidate],
    headers: &[FetchHeader],
    entry: &AggregatorEntry,
    profile: &SiteProfile,
    limits: &DiscoveryLimits,
    now: DateTime<Utc>,
) where
    C: DiscoveryHttpClient,
{
    let mut follows = 0;
    for candidate in candidates.iter_mut() {
        if follows >= MAX_EMBED_FOLLOWS
            || candidate.kind != CandidateKind::Embed
            || !profile.one_follow
        {
            continue;
        }
        if !is_allowed_fetch_url(&candidate.url, entry, profile) {
            continue;
        }
        let request = FetchRequest::new(candidate.url.clone())
            .with_max_bytes(limits.max_bytes)
            .with_headers(headers.to_vec());
        let Ok(response) = bounded_fetch(http, &request, limits).await else {
            continue;
        };
        follows += 1;
        let html = String::from_utf8_lossy(&response.body);
        let Some(selector) = Selector::parse("a[href]").ok() else {
            continue;
        };
        let document = Html::parse_document(&html);
        let Some(anchor) = document.select(&selector).find_map(|anchor| {
            let href = anchor.value().attr("href")?;
            let url = canonicalize_url(href, &candidate.url)?;
            if !is_safe_candidate_url(&url) {
                return None;
            }
            let kind = classify_candidate(&url, profile);
            kind.launchable().then_some((url, kind))
        }) else {
            continue;
        };
        candidate.url = anchor.0;
        candidate.kind = anchor.1;
        candidate.discovered_at = Some(now);
        candidate.reason.push_str("; one embed follow resolved");
    }
}

fn fetch_headers(headers: &[LaunchHeader]) -> Vec<FetchHeader> {
    headers
        .iter()
        .filter_map(|header| {
            let name = match header.name {
                AllowedHeader::Referer => FetchHeaderName::Referer,
                AllowedHeader::UserAgent => FetchHeaderName::UserAgent,
                AllowedHeader::Origin => FetchHeaderName::Origin,
                AllowedHeader::Cookie => FetchHeaderName::Cookie,
            };
            FetchHeader::new(name, header.value.clone()).ok()
        })
        .collect()
}

fn team_matches(abbreviation: &str, tokens: &[&str], assets: Option<&TeamAssets>) -> bool {
    let upper = abbreviation.to_ascii_uppercase();
    if tokens
        .iter()
        .any(|token| token.to_ascii_uppercase() == upper)
    {
        return true;
    }
    let Some(assets) = assets else {
        return false;
    };
    let Some(team) = assets.get(abbreviation) else {
        return false;
    };
    let name = normalize_label(&team.team_name);
    let name_tokens: Vec<&str> = name.split(' ').filter(|part| !part.is_empty()).collect();
    !name_tokens.is_empty() && name_tokens.iter().all(|token| tokens.contains(token))
}

fn is_rejected_label(label: &str) -> bool {
    let normalized = normalize_label(label);
    REJECTED_TERMS
        .iter()
        .any(|term| normalized.split(' ').any(|token| token == *term))
}

fn is_rejected_anchor(anchor: &scraper::ElementRef<'_>) -> bool {
    anchor.ancestors().any(|ancestor| {
        let Some(element) = ancestor.value().as_element() else {
            return false;
        };
        if REJECTED_ANCESTORS.contains(&element.name()) {
            return true;
        }
        [element.attr("class"), element.attr("id")]
            .into_iter()
            .flatten()
            .any(|attribute| {
                normalize_label(attribute)
                    .split(' ')
                    .any(|token| REJECTED_ANCESTOR_CLASSES.contains(&token))
            })
    })
}

fn is_watch_link(url: &str, label: &str, profile: &SiteProfile) -> bool {
    let normalized = format!("{} {}", normalize_label(url), normalize_label(label));
    profile
        .label_patterns
        .iter()
        .map(String::as_str)
        .chain(WATCH_TERMS.iter().copied())
        .any(|term| {
            let term = normalize_label(term);
            normalized
                .split(' ')
                .any(|token| token == term || token.contains(&term))
        })
}

fn retryable_status(status: u16) -> bool {
    (500..600).contains(&status)
}

fn retryable_error(error: &FetchError) -> bool {
    match error {
        FetchError::Timeout => true,
        FetchError::Status { status } => retryable_status(*status),
        _ => false,
    }
}

fn health_rank(health: CandidateHealth) -> u8 {
    match health {
        CandidateHealth::Ok => 0,
        CandidateHealth::Unknown => 1,
        CandidateHealth::Failed => 2,
    }
}

fn discovered_order(left: &DiscoveredCandidate, right: &DiscoveredCandidate) -> Ordering {
    health_rank(left.health)
        .cmp(&health_rank(right.health))
        .then_with(|| {
            left.kind
                .launchable()
                .cmp(&right.kind.launchable())
                .reverse()
        })
        .then_with(|| left.aggregator_rank.cmp(&right.aggregator_rank))
        .then_with(|| left.order.cmp(&right.order))
        .then_with(|| left.url.cmp(&right.url))
}

pub fn accepted_content_type(content_type: Option<&str>) -> bool {
    accepted_mime(content_type)
}
