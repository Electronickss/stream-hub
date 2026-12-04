use std::collections::BTreeMap;
use std::future::Future;
use std::net::IpAddr;
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, LOCATION};
use reqwest::redirect::Policy;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use crate::schedule::{self, Game};
use crate::site_profile::default_mime_types;
use crate::source::{
    Candidate, CandidateHealth, CandidateOrigin, ChannelKind, is_allowed_url, is_playable_url,
    is_redzone_label,
};

pub const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
pub const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_REDIRECTS: u32 = 3;
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(3);
pub const HEALTH_RANGE_BYTES: u64 = 1024;
pub const CHALLENGE_MARKERS: [&str; 5] = [
    "cf-challenge",
    "cloudflare",
    "just a moment",
    "verify you are human",
    "captcha",
];

pub fn normalize_host(host: &str) -> String {
    host.trim()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

pub fn hosts_match(left: &str, right: &str) -> bool {
    left == right
        || left.strip_prefix("www.") == Some(right)
        || right.strip_prefix("www.") == Some(left)
}

pub fn is_public_http_url(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    match parsed.host_str() {
        Some(host) => match normalize_host(host).parse::<IpAddr>() {
            Ok(ip) => is_public_ip(ip),
            Err(_) => true,
        },
        None => false,
    }
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let octets = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (octets[0] == 100 && (octets[1] & 0xc0) == 64)
                || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
                || (octets[0] == 192 && octets[1] == 0 && octets[2] == 2)
                || (octets[0] == 198 && (octets[1] == 18 || octets[1] == 19))
                || (octets[0] == 198 && octets[1] == 51 && octets[2] == 100)
                || (octets[0] == 203 && octets[1] == 0 && octets[2] == 113)
                || octets[0] >= 240)
        }
        IpAddr::V6(ip) => {
            let segments = ip.segments();
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (segments[0] & 0xfe00) == 0xfc00
                || (segments[0] & 0xffc0) == 0xfe80
                || (segments[0] == 0x2001 && segments[1] == 0x0db8))
        }
    }
}

#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[error("aggregator URL is invalid: {0}")]
    InvalidUrl(String),
    #[error("aggregator response exceeded {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("aggregator HTTP status {status}")]
    Status { status: u16 },
    #[error("aggregator request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("aggregator request failed: {0}")]
    Fetch(String),
}

impl From<FetchError> for DiscoveryError {
    fn from(error: FetchError) -> Self {
        match error {
            FetchError::TooLarge { limit } => Self::TooLarge { limit },
            FetchError::Status { status } => Self::Status { status },
            FetchError::InvalidUrl(value) => Self::InvalidUrl(value),
            other => Self::Fetch(other.to_string()),
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FetchError {
    #[error("request timed out")]
    Timeout,
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    #[error("URL scheme is not allowed: {0}")]
    DisallowedScheme(String),
    #[error("response exceeded {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("HTTP status {status}")]
    Status { status: u16 },
    #[error("redirect limit exceeded")]
    TooManyRedirects,
    #[error("header name is not allowlisted: {0}")]
    DisallowedHeader(String),
    #[error("header value is not valid: {0}")]
    InvalidHeaderValue(String),
    #[error("transport does not support this request")]
    Unsupported,
    #[error("request failed: {0}")]
    Http(String),
}

impl From<DiscoveryError> for FetchError {
    fn from(error: DiscoveryError) -> Self {
        match error {
            DiscoveryError::InvalidUrl(value) => Self::InvalidUrl(value),
            DiscoveryError::TooLarge { limit } => Self::TooLarge { limit },
            DiscoveryError::Status { status } => Self::Status { status },
            DiscoveryError::Http(error) if error.is_timeout() => Self::Timeout,
            DiscoveryError::Http(error) => Self::Http(error.to_string()),
            DiscoveryError::Fetch(value) => Self::Http(value),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryHttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub content_type: Option<String>,
    pub headers: BTreeMap<String, String>,
}

impl From<DiscoveryHttpResponse> for FetchResponse {
    fn from(response: DiscoveryHttpResponse) -> Self {
        Self {
            status: response.status,
            body: response.body,
            content_type: response.content_type,
            headers: BTreeMap::new(),
        }
    }
}

impl FetchResponse {
    pub fn has_challenge(&self) -> bool {
        let body = String::from_utf8_lossy(&self.body).to_ascii_lowercase();
        CHALLENGE_MARKERS
            .iter()
            .any(|marker| body.contains(&marker.to_ascii_lowercase()))
    }

    pub fn mime_type(&self) -> Option<&str> {
        self.content_type
            .as_deref()
            .map(|value| value.split(';').next().unwrap_or_default().trim())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchHeaderName {
    Referer,
    UserAgent,
    Origin,
    Cookie,
    Range,
}

impl FetchHeaderName {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Referer => "Referer",
            Self::UserAgent => "User-Agent",
            Self::Origin => "Origin",
            Self::Cookie => "Cookie",
            Self::Range => "Range",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchHeader {
    pub name: FetchHeaderName,
    pub value: String,
}

impl FetchHeader {
    pub fn new(name: FetchHeaderName, value: impl Into<String>) -> Result<Self, FetchError> {
        let value = value.into();
        let safe = match name {
            FetchHeaderName::Cookie => is_safe_cookie_header_value(&value),
            _ => is_safe_header_value(&value),
        };
        if !safe {
            return Err(FetchError::InvalidHeaderValue(name.as_str().to_owned()));
        }
        Ok(Self { name, value })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchRequest {
    pub url: String,
    pub max_bytes: u64,
    pub headers: Vec<FetchHeader>,
}

impl FetchRequest {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            max_bytes: MAX_RESPONSE_BYTES,
            headers: Vec::new(),
        }
    }

    pub fn with_max_bytes(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    pub fn with_header(mut self, header: FetchHeader) -> Self {
        self.headers.push(header);
        self
    }

    pub fn with_headers(mut self, headers: impl IntoIterator<Item = FetchHeader>) -> Self {
        self.headers.extend(headers);
        self
    }

    pub fn range(url: impl Into<String>) -> Result<Self, FetchError> {
        Ok(Self::new(url)
            .with_max_bytes(HEALTH_RANGE_BYTES)
            .with_header(FetchHeader::new(
                FetchHeaderName::Range,
                format!("bytes=0-{}", HEALTH_RANGE_BYTES - 1),
            )?))
    }

    pub fn header(&self, name: FetchHeaderName) -> Option<&str> {
        self.headers
            .iter()
            .find(|header| header.name == name)
            .map(|header| header.value.as_str())
    }
}

pub trait DiscoveryHttpClient: Send + Sync {
    fn get(
        &self,
        url: &str,
        max_bytes: u64,
    ) -> impl Future<Output = Result<DiscoveryHttpResponse, DiscoveryError>> + Send;

    fn get_with(
        &self,
        request: &FetchRequest,
    ) -> impl Future<Output = Result<FetchResponse, FetchError>> + Send {
        let url = request.url.clone();
        let max_bytes = request.max_bytes;
        async move {
            self.get(&url, max_bytes)
                .await
                .map(FetchResponse::from)
                .map_err(FetchError::from)
        }
    }

    fn head(
        &self,
        _request: &FetchRequest,
    ) -> impl Future<Output = Result<FetchResponse, FetchError>> + Send {
        async { Err(FetchError::Unsupported) }
    }
}

#[derive(Debug, Clone)]
pub struct ReqwestDiscoveryHttpClient {
    client: reqwest::Client,
}

impl ReqwestDiscoveryHttpClient {
    pub fn new(timeout: Duration) -> Result<Self, DiscoveryError> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(timeout)
            .redirect(Policy::none())
            .build()?;
        Ok(Self { client })
    }

    async fn send_following_first_party_redirects(
        &self,
        request: &FetchRequest,
        method: Method,
    ) -> Result<reqwest::Response, FetchError> {
        let initial = parse_fetch_url(&request.url)?;
        let original_host = normalize_host(initial.host_str().unwrap_or_default());
        let headers = header_map(request)?;
        let mut url = initial;
        for _ in 0..=MAX_REDIRECTS {
            let response = self
                .client
                .request(method.clone(), url.clone())
                .headers(headers.clone())
                .send()
                .await
                .map_err(map_reqwest_error)?;
            if !response.status().is_redirection() {
                return Ok(response);
            }
            let Some(location) = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
            else {
                return Ok(response);
            };
            let next = url
                .join(location)
                .map_err(|_| FetchError::InvalidUrl(location.to_owned()))?;
            parse_fetch_url(next.as_str())?;
            if !hosts_match(
                &original_host,
                &normalize_host(next.host_str().unwrap_or_default()),
            ) {
                return Err(FetchError::InvalidUrl(location.to_owned()));
            }
            url = next;
        }
        Err(FetchError::TooManyRedirects)
    }
}

impl DiscoveryHttpClient for ReqwestDiscoveryHttpClient {
    async fn get(
        &self,
        url: &str,
        max_bytes: u64,
    ) -> Result<DiscoveryHttpResponse, DiscoveryError> {
        let response = self
            .get_with(&FetchRequest::new(url).with_max_bytes(max_bytes))
            .await?;
        Ok(DiscoveryHttpResponse {
            status: response.status,
            body: response.body,
            content_type: response.content_type,
        })
    }

    async fn get_with(&self, request: &FetchRequest) -> Result<FetchResponse, FetchError> {
        let response = self
            .send_following_first_party_redirects(request, Method::GET)
            .await?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if !(200..300).contains(&status) {
            return Err(FetchError::Status { status });
        }
        let body = read_bounded(response, request.max_bytes).await?;
        Ok(FetchResponse {
            status,
            body,
            content_type,
            headers: BTreeMap::new(),
        })
    }

    async fn head(&self, request: &FetchRequest) -> Result<FetchResponse, FetchError> {
        let response = self
            .send_following_first_party_redirects(request, Method::HEAD)
            .await?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Ok(FetchResponse {
            status,
            body: Vec::new(),
            content_type,
            headers: BTreeMap::new(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcePreset {
    pub id: String,
    pub name: String,
    pub landing_url: String,
    pub priority: i32,
}

impl SourcePreset {
    pub fn sportsurge() -> Self {
        Self {
            id: "sportsurge".into(),
            name: "Sportsurge".into(),
            landing_url: "https://v2.sportsurge.net/live-sports/".into(),
            priority: 20,
        }
    }

    pub fn nflbite() -> Self {
        Self {
            id: "nflbite".into(),
            name: "NFLBite".into(),
            landing_url: "https://www.nflbite.is/".into(),
            priority: 10,
        }
    }
}

pub fn built_in_presets() -> Vec<SourcePreset> {
    vec![SourcePreset::sportsurge(), SourcePreset::nflbite()]
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveryResult {
    pub candidates: Vec<Candidate>,
    pub warnings: Vec<String>,
}

pub async fn discover<C>(
    presets: &[SourcePreset],
    games: &[Game],
    http: &C,
    max_bytes: u64,
) -> DiscoveryResult
where
    C: DiscoveryHttpClient,
{
    discover_at(presets, games, http, max_bytes, Utc::now()).await
}

pub async fn discover_at<C>(
    presets: &[SourcePreset],
    games: &[Game],
    http: &C,
    max_bytes: u64,
    now: DateTime<Utc>,
) -> DiscoveryResult
where
    C: DiscoveryHttpClient,
{
    let mut result = DiscoveryResult::default();
    let link_selector = match Selector::parse("a[href]") {
        Ok(selector) => selector,
        Err(_) => return result,
    };
    let redzone_active = schedule::redzone_window_active(games, now);
    for preset in presets {
        let response = match http.get(&preset.landing_url, max_bytes).await {
            Ok(response) => response,
            Err(error) => {
                result.warnings.push(format!(
                    "preset {} could not be fetched: {error}",
                    preset.id
                ));
                continue;
            }
        };
        if !(200..300).contains(&response.status) {
            result.warnings.push(format!(
                "preset {} returned HTTP {}",
                preset.id, response.status
            ));
            continue;
        }
        let document = Html::parse_document(&String::from_utf8_lossy(&response.body));
        let base = Url::parse(&preset.landing_url).ok();
        let mut index = 0usize;
        for link in document.select(&link_selector) {
            let Some(href) = link.value().attr("href") else {
                continue;
            };
            let resolved = base
                .as_ref()
                .and_then(|base| base.join(href).ok())
                .or_else(|| Url::parse(href).ok());
            let Some(url) = resolved else {
                result.warnings.push(format!(
                    "preset {} skipped invalid link {href:?}",
                    preset.id
                ));
                continue;
            };
            if !is_allowed_url(url.as_str()) {
                result.warnings.push(format!(
                    "preset {} skipped disallowed scheme {}",
                    preset.id,
                    url.scheme()
                ));
                continue;
            }
            let text = link.text().collect::<String>().trim().to_owned();
            let title = link.value().attr("title").unwrap_or_default();
            let label = format!("{text} {title}").trim().to_owned();
            let mut fallback_key = None;
            let (game_id, channel, reason) = if redzone_active && is_redzone_label(&label) {
                (
                    ChannelKind::RedZone.game_id().to_owned(),
                    Some(ChannelKind::RedZone),
                    format!("discovered RedZone from {} preset", preset.name),
                )
            } else if let Some(game) = associate_game(&label, games) {
                fallback_key = Some(game.fallback_key());
                (
                    game.game_id.clone(),
                    None,
                    format!("discovered from {} preset", preset.name),
                )
            } else {
                continue;
            };
            index += 1;
            let id = format!("{}-{:03}", preset.id, index);
            result.candidates.push(Candidate {
                id: id.clone(),
                game_id,
                channel,
                fallback_key,
                url: url.to_string(),
                label: if label.is_empty() {
                    format!("{} stream {}", preset.name, index)
                } else {
                    label
                },
                source_id: id,
                order: index,
                priority: preset.priority,
                player: None,
                origin: CandidateOrigin::Discovered {
                    preset: preset.id.clone(),
                },
                health: CandidateHealth::Unknown,
                human_pass: false,
                discovered_at: Some(Utc::now()),
                reason,
                playable: is_playable_url(url.as_str()),
                over_under: None,
                total: None,
            });
        }
    }
    result
}

pub async fn health_check<C>(
    candidates: &mut [Candidate],
    http: &C,
    max_bytes: u64,
    warnings: &mut Vec<String>,
) where
    C: DiscoveryHttpClient,
{
    for candidate in candidates.iter_mut() {
        if !candidate.playable {
            candidate.health = CandidateHealth::Failed;
            candidate
                .reason
                .push_str("; placeholder URL is not playable");
            continue;
        }
        if !is_allowed_url(&candidate.url) {
            candidate.health = CandidateHealth::Failed;
            candidate.reason.push_str("; disallowed URL scheme");
            warnings.push(format!(
                "candidate {} has a disallowed URL scheme",
                candidate.id
            ));
            continue;
        }
        let request = FetchRequest::new(candidate.url.clone()).with_max_bytes(max_bytes);
        let head = http.head(&request).await;
        let outcome = match head {
            Ok(response) if is_healthy_response(&response) => HealthOutcome::Ok(response.status),
            Ok(response)
                if matches!(response.status, 403 | 405 | 501) || response.has_challenge() =>
            {
                probe_range(http, &candidate.url, max_bytes).await
            }
            Err(FetchError::Timeout) | Err(FetchError::Unsupported) => {
                probe_range(http, &candidate.url, max_bytes).await
            }
            Ok(response) => HealthOutcome::Failed(format!("HTTP {}", response.status)),
            Err(error) => HealthOutcome::Failed(error.to_string()),
        };
        apply_health_outcome(candidate, warnings, outcome);
    }
}

pub fn accepted_mime(content_type: Option<&str>) -> bool {
    let Some(content_type) = content_type else {
        return false;
    };
    let base = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    default_mime_types().iter().any(|accepted| {
        if let Some(prefix) = accepted.strip_suffix("/*") {
            base.starts_with(&prefix.to_ascii_lowercase())
        } else {
            base == accepted.to_ascii_lowercase()
        }
    })
}

pub fn is_safe_header_value(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|ch| {
            !ch.is_control()
                && !matches!(
                    ch,
                    '$' | '`' | ';' | '|' | '&' | '(' | ')' | '<' | '>' | '\\' | '"' | '\''
                )
        })
}

pub fn is_safe_cookie_header_value(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_graphic() || ch == ' ' || ch == '\t')
}

fn text_tokens(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_ascii_uppercase())
        .collect()
}

fn associate_game<'a>(label: &str, games: &'a [Game]) -> Option<&'a Game> {
    let tokens = text_tokens(label);
    if tokens.is_empty() {
        return None;
    }
    games.iter().find(|game| {
        let home = game.home_team.to_ascii_uppercase();
        let away = game.away_team.to_ascii_uppercase();
        tokens.iter().any(|token| token == &home) && tokens.iter().any(|token| token == &away)
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HealthOutcome {
    Ok(u16),
    Failed(String),
}

pub(crate) fn is_healthy_response(response: &FetchResponse) -> bool {
    (200..300).contains(&response.status)
        && !response.has_challenge()
        && accepted_mime(response.mime_type())
}

async fn probe_range<C>(http: &C, url: &str, max_bytes: u64) -> HealthOutcome
where
    C: DiscoveryHttpClient,
{
    let request = match FetchRequest::range(url) {
        Ok(request) => request.with_max_bytes(max_bytes.min(HEALTH_RANGE_BYTES)),
        Err(error) => return HealthOutcome::Failed(error.to_string()),
    };
    match http.get_with(&request).await {
        Ok(response) if is_healthy_response(&response) => HealthOutcome::Ok(response.status),
        Ok(response) => HealthOutcome::Failed(format!("HTTP {}", response.status)),
        Err(error) => HealthOutcome::Failed(error.to_string()),
    }
}

fn apply_health_outcome(
    candidate: &mut Candidate,
    warnings: &mut Vec<String>,
    outcome: HealthOutcome,
) {
    match outcome {
        HealthOutcome::Ok(status) => {
            candidate.health = CandidateHealth::Ok;
            candidate
                .reason
                .push_str(&format!("; health check HTTP {status}"));
        }
        HealthOutcome::Failed(detail) => {
            candidate.health = CandidateHealth::Failed;
            candidate.reason.push_str("; health check failed");
            warnings.push(format!(
                "candidate {} health check failed: {detail}",
                candidate.id
            ));
        }
    }
}

fn parse_fetch_url(url: &str) -> Result<Url, FetchError> {
    let parsed = Url::parse(url).map_err(|_| FetchError::InvalidUrl(url.to_owned()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(FetchError::DisallowedScheme(parsed.scheme().to_owned()));
    }
    if !is_public_http_url(url) {
        return Err(FetchError::InvalidUrl(url.to_owned()));
    }
    Ok(parsed)
}

fn header_map(request: &FetchRequest) -> Result<HeaderMap, FetchError> {
    let mut headers = HeaderMap::new();
    for header in &request.headers {
        let name = HeaderName::from_bytes(header.name.as_str().as_bytes())
            .map_err(|_| FetchError::DisallowedHeader(header.name.as_str().to_owned()))?;
        let value = HeaderValue::from_str(&header.value)
            .map_err(|_| FetchError::InvalidHeaderValue(header.name.as_str().to_owned()))?;
        headers.insert(name, value);
    }
    Ok(headers)
}

async fn read_bounded(
    mut response: reqwest::Response,
    max_bytes: u64,
) -> Result<Vec<u8>, FetchError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(map_reqwest_error)? {
        if body.len() as u64 + chunk.len() as u64 > max_bytes {
            return Err(FetchError::TooLarge { limit: max_bytes });
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn map_reqwest_error(error: reqwest::Error) -> FetchError {
    if error.is_timeout() {
        FetchError::Timeout
    } else {
        FetchError::Http(error.to_string())
    }
}
