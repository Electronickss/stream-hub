use url::Url;

use crate::aggregator::UnsupportedReason;

pub const SITE_PROFILE_VERSION: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HeaderBehavior {
    None,
    Referrer,
    ReferrerAndUserAgent,
    Origin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RedirectPolicy {
    pub max_redirects: u8,
    pub first_party_only: bool,
    pub stop_on_challenge: bool,
}

impl Default for RedirectPolicy {
    fn default() -> Self {
        Self {
            max_redirects: 3,
            first_party_only: true,
            stop_on_challenge: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiteVerdict {
    Supported,
    Unsupported { reason: UnsupportedReason },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SiteProfile {
    pub version: u32,
    pub host: String,
    pub display_name: String,
    pub verdict: SiteVerdict,
    pub canonical_url_patterns: Vec<String>,
    pub landing_path_patterns: Vec<String>,
    pub matchup_path_patterns: Vec<String>,
    pub redzone_path_patterns: Vec<String>,
    pub stream_path_patterns: Vec<String>,
    pub selectors: Vec<String>,
    pub label_patterns: Vec<String>,
    pub challenge_markers: Vec<String>,
    pub accepted_mime_types: Vec<String>,
    pub header_behavior: HeaderBehavior,
    pub redirect_policy: RedirectPolicy,
    pub one_follow: bool,
    pub max_discoveries: usize,
}

impl SiteProfile {
    pub fn generic() -> Self {
        Self {
            version: SITE_PROFILE_VERSION,
            host: "*".into(),
            display_name: "Generic static HTML".into(),
            verdict: SiteVerdict::Supported,
            canonical_url_patterns: Vec::new(),
            landing_path_patterns: Vec::new(),
            matchup_path_patterns: Vec::new(),
            redzone_path_patterns: Vec::new(),
            stream_path_patterns: vec![
                "watch".into(),
                "stream".into(),
                "live".into(),
                "embed".into(),
                "player".into(),
            ],
            selectors: vec!["a[href]".into()],
            label_patterns: vec![
                "watch".into(),
                "stream".into(),
                "live".into(),
                "game".into(),
                "match".into(),
                "embed".into(),
                "player".into(),
                "full".into(),
                "hd".into(),
                "link".into(),
                "server".into(),
            ],
            challenge_markers: default_challenge_markers(),
            accepted_mime_types: default_mime_types(),
            header_behavior: HeaderBehavior::Referrer,
            redirect_policy: RedirectPolicy::default(),
            one_follow: true,
            max_discoveries: 12,
        }
    }

    pub fn is_supported(&self) -> bool {
        matches!(self.verdict, SiteVerdict::Supported)
    }

    pub fn unsupported_reason(&self) -> Option<UnsupportedReason> {
        match self.verdict {
            SiteVerdict::Supported => None,
            SiteVerdict::Unsupported { reason } => Some(reason),
        }
    }

    pub fn matches_path(&self, path: &str, field: ProfilePathField) -> bool {
        let patterns = match field {
            ProfilePathField::Landing => &self.landing_path_patterns,
            ProfilePathField::Matchup => &self.matchup_path_patterns,
            ProfilePathField::Redzone => &self.redzone_path_patterns,
            ProfilePathField::Stream => &self.stream_path_patterns,
        };
        let lower = path.to_ascii_lowercase();
        patterns
            .iter()
            .any(|pattern| lower.contains(&pattern.to_ascii_lowercase()))
    }

    pub fn accepts_mime(&self, mime: &str) -> bool {
        let base = mime.split(';').next().unwrap_or_default().trim();
        self.accepted_mime_types.iter().any(|accepted| {
            if let Some(prefix) = accepted.strip_suffix("/*") {
                base.to_ascii_lowercase()
                    .starts_with(&prefix.to_ascii_lowercase())
            } else {
                base.eq_ignore_ascii_case(accepted)
            }
        })
    }

    pub fn fingerprint(&self) -> String {
        crate::aggregator::fingerprint(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfilePathField {
    Landing,
    Matchup,
    Redzone,
    Stream,
}

pub fn built_in_profiles() -> Vec<SiteProfile> {
    vec![
        nflbite_profile(),
        unsupported_profile(
            "v2.sportsurge.net",
            "Sportsurge",
            UnsupportedReason::CloudflareChallenge,
        ),
        unsupported_profile(
            "v2.streameast.ga",
            "StreamEast",
            UnsupportedReason::SsoRedirectLoop,
        ),
        unsupported_profile(
            "tvsportslive.fr",
            "TVSportsLive",
            UnsupportedReason::CloudflareChallenge,
        ),
    ]
}

pub fn find_profile(url: &str) -> Option<SiteProfile> {
    let host = canonical_host(url)?;
    built_in_profiles()
        .into_iter()
        .find(|profile| profile.host.eq_ignore_ascii_case(&host))
}

pub fn profile_for(url: &str) -> SiteProfile {
    find_profile(url).unwrap_or_else(SiteProfile::generic)
}

pub fn profiles_fingerprint(profiles: &[SiteProfile]) -> String {
    crate::aggregator::fingerprint(profiles)
}

pub fn canonical_host(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    parsed
        .host_str()
        .map(|host| host.trim_end_matches('.').to_ascii_lowercase())
}

pub fn default_mime_types() -> Vec<String> {
    vec![
        "text/html".into(),
        "application/xhtml+xml".into(),
        "application/vnd.apple.mpegurl".into(),
        "application/x-mpegURL".into(),
        "application/dash+xml".into(),
        "video/*".into(),
    ]
}

fn default_challenge_markers() -> Vec<String> {
    vec![
        "cf-challenge".into(),
        "cloudflare".into(),
        "just a moment".into(),
        "verify you are human".into(),
        "captcha".into(),
    ]
}

fn nflbite_profile() -> SiteProfile {
    SiteProfile {
        version: SITE_PROFILE_VERSION,
        host: "www.nflbite.is".into(),
        display_name: "NFLBite".into(),
        verdict: SiteVerdict::Supported,
        canonical_url_patterns: vec![
            "www.nflbite.is".into(),
            "nflbite.is".into(),
            "links.nflbite.run".into(),
            "nflbite.run".into(),
        ],
        landing_path_patterns: vec![
            "/".into(),
            "/nfl-streams".into(),
            "/nflstreams".into(),
            "/nflstreams/".into(),
        ],
        matchup_path_patterns: vec![
            "/nfl-".into(),
            "/live-".into(),
            "/nfl-streams".into(),
            "/nflstreams".into(),
        ],
        redzone_path_patterns: vec!["/nfl-redzone-live-stream/".into(), "redzone".into()],
        stream_path_patterns: vec![
            "watch".into(),
            "stream".into(),
            "live".into(),
            "embed".into(),
            "player".into(),
        ],
        selectors: vec![
            "a[href]".into(),
            ".entry-content a[href]".into(),
            ".stream-link a[href]".into(),
        ],
        label_patterns: vec![
            "watch".into(),
            "stream".into(),
            "live".into(),
            "redzone".into(),
            "full game".into(),
            "hd".into(),
            "link".into(),
            "server".into(),
        ],
        challenge_markers: default_challenge_markers(),
        accepted_mime_types: default_mime_types(),
        header_behavior: HeaderBehavior::ReferrerAndUserAgent,
        redirect_policy: RedirectPolicy::default(),
        one_follow: true,
        max_discoveries: 12,
    }
}

fn unsupported_profile(host: &str, name: &str, reason: UnsupportedReason) -> SiteProfile {
    SiteProfile {
        host: host.to_owned(),
        display_name: name.to_owned(),
        verdict: SiteVerdict::Unsupported { reason },
        ..SiteProfile::generic()
    }
}
