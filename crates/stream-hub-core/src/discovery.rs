use std::future::Future;
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::header::CONTENT_TYPE;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use crate::schedule::{self, Game};
use crate::source::{
    Candidate, CandidateHealth, CandidateOrigin, ChannelKind, is_allowed_url, is_playable_url,
    is_redzone_label,
};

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryHttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub content_type: Option<String>,
}

pub trait DiscoveryHttpClient: Send + Sync {
    fn get(
        &self,
        url: &str,
        max_bytes: u64,
    ) -> impl Future<Output = Result<DiscoveryHttpResponse, DiscoveryError>> + Send;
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
            .build()?;
        Ok(Self { client })
    }
}

impl DiscoveryHttpClient for ReqwestDiscoveryHttpClient {
    async fn get(
        &self,
        url: &str,
        max_bytes: u64,
    ) -> Result<DiscoveryHttpResponse, DiscoveryError> {
        let url = Url::parse(url).map_err(|_| DiscoveryError::InvalidUrl(url.into()))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(DiscoveryError::InvalidUrl(url.to_string()));
        }
        let mut response = self.client.get(url).send().await?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if !(200..300).contains(&status) {
            return Err(DiscoveryError::Status { status });
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if body.len() as u64 + chunk.len() as u64 > max_bytes {
                return Err(DiscoveryError::TooLarge { limit: max_bytes });
            }
            body.extend_from_slice(&chunk);
        }
        Ok(DiscoveryHttpResponse {
            status,
            body,
            content_type,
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
                discovered_at: Some(chrono::Utc::now()),
                reason,
                playable: is_playable_url(url.as_str()),
            });
        }
    }
    result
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
            candidate.health = CandidateHealth::Unhealthy;
            candidate
                .reason
                .push_str("; placeholder URL is not playable");
            continue;
        }
        if !is_allowed_url(&candidate.url) {
            candidate.health = CandidateHealth::Unhealthy;
            candidate.reason.push_str("; disallowed URL scheme");
            warnings.push(format!(
                "candidate {} has a disallowed URL scheme",
                candidate.id
            ));
            continue;
        }
        match http.get(&candidate.url, max_bytes).await {
            Ok(response) if (200..300).contains(&response.status) => {
                candidate.health = CandidateHealth::Healthy;
                candidate
                    .reason
                    .push_str(&format!("; health check HTTP {}", response.status));
            }
            Ok(response) => {
                candidate.health = CandidateHealth::Unhealthy;
                candidate
                    .reason
                    .push_str(&format!("; health check HTTP {}", response.status));
                warnings.push(format!(
                    "candidate {} health check returned {}",
                    candidate.id, response.status
                ));
            }
            Err(error) => {
                candidate.health = CandidateHealth::Unhealthy;
                candidate.reason.push_str("; health check failed");
                warnings.push(format!(
                    "candidate {} health check failed: {error}",
                    candidate.id
                ));
            }
        }
    }
}
