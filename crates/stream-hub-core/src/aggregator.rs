use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::Config;
use crate::discovery::SourcePreset;

pub const AGGREGATOR_SCHEMA_VERSION: u32 = 2;
pub const AGGREGATOR_DIRECTORY: &str = "config/v2";

#[derive(Debug, Error)]
pub enum AggregatorError {
    #[error("unsupported aggregator registry version {found}; expected {expected}")]
    UnsupportedVersion { found: u32, expected: u32 },
    #[error("aggregator registry IO failed at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("aggregator registry YAML failed at {path:?}: {source}")]
    Yaml {
        path: PathBuf,
        #[source]
        source: serde_yaml::Error,
    },
    #[error("aggregator registry JSON failed at {path:?}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AggregatorKind {
    Games,
    Redzone,
    Auto,
}

impl AggregatorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Games => "games",
            Self::Redzone => "redzone",
            Self::Auto => "auto",
        }
    }

    pub fn allows_games(self) -> bool {
        matches!(self, Self::Games | Self::Auto)
    }

    pub fn allows_redzone(self) -> bool {
        matches!(self, Self::Redzone | Self::Auto)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsupportedReason {
    CloudflareChallenge,
    SsoRedirectLoop,
}

impl UnsupportedReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CloudflareChallenge => "cloudflare challenge requires a manual check",
            Self::SsoRedirectLoop => "cross-domain SSO redirect loop requires a manual check",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AggregatorEntry {
    pub id: String,
    pub url: String,
    pub rank: u32,
    pub enabled: bool,
    pub kind: AggregatorKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<UnsupportedReason>,
}

impl AggregatorEntry {
    pub fn host(&self) -> Option<String> {
        let parsed = url::Url::parse(&self.url).ok()?;
        parsed.host_str().map(|host| host.to_ascii_lowercase())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AggregatorRegistry {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub aggregators: Vec<AggregatorEntry>,
}

fn default_version() -> u32 {
    AGGREGATOR_SCHEMA_VERSION
}

impl Default for AggregatorRegistry {
    fn default() -> Self {
        Self {
            version: AGGREGATOR_SCHEMA_VERSION,
            aggregators: seed_entries(),
        }
    }
}

impl AggregatorRegistry {
    pub fn seed() -> Self {
        Self::default()
    }

    pub fn load(root: &Path) -> Result<Self, AggregatorError> {
        let path = registry_path(root);
        if !path.exists() {
            let registry = Self::seed();
            registry.save(root)?;
            return Ok(registry);
        }
        let body = fs::read_to_string(&path).map_err(|source| AggregatorError::Io {
            path: path.clone(),
            source,
        })?;
        let registry: Self =
            serde_yaml::from_str(&body).map_err(|source| AggregatorError::Yaml {
                path: path.clone(),
                source,
            })?;
        registry.validate()?;
        Ok(registry)
    }

    pub fn save(&self, root: &Path) -> Result<(), AggregatorError> {
        self.validate()?;
        let path = registry_path(root);
        if let Some(parent) = path.parent()
            && fs::create_dir_all(parent).is_err()
        {
            return Err(AggregatorError::Io {
                path,
                source: std::io::Error::other("aggregator config directory could not be created"),
            });
        }
        let body = serde_yaml::to_string(self).map_err(|source| AggregatorError::Yaml {
            path: path.clone(),
            source,
        })?;
        fs::write(&path, body).map_err(|source| AggregatorError::Io { path, source })
    }

    pub fn validate(&self) -> Result<(), AggregatorError> {
        if self.version != AGGREGATOR_SCHEMA_VERSION {
            return Err(AggregatorError::UnsupportedVersion {
                found: self.version,
                expected: AGGREGATOR_SCHEMA_VERSION,
            });
        }
        Ok(())
    }

    pub fn enabled(&self) -> impl Iterator<Item = &AggregatorEntry> {
        self.aggregators.iter().filter(|entry| entry.enabled)
    }

    pub fn by_id(&self, id: &str) -> Option<&AggregatorEntry> {
        self.aggregators.iter().find(|entry| entry.id == id)
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyPreset {
    pub id: String,
    pub name: String,
    pub landing_url: String,
    pub enabled: bool,
    pub warning: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyPresetFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub presets: Vec<LegacyPreset>,
}

pub fn registry_path(root: &Path) -> PathBuf {
    root.join(AGGREGATOR_DIRECTORY).join("aggregators.yaml")
}

pub fn legacy_presets_path(root: &Path) -> PathBuf {
    root.join(AGGREGATOR_DIRECTORY).join("legacy-presets.json")
}

pub fn migrate_legacy_presets(
    root: &Path,
    config: &Config,
    presets: &[SourcePreset],
) -> Result<Vec<String>, AggregatorError> {
    let path = legacy_presets_path(root);
    let mut existing = if path.exists() {
        let body = fs::read_to_string(&path).map_err(|source| AggregatorError::Io {
            path: path.clone(),
            source,
        })?;
        serde_json::from_str::<LegacyPresetFile>(&body).map_err(|source| AggregatorError::Json {
            path: path.clone(),
            source,
        })?
    } else {
        LegacyPresetFile {
            version: AGGREGATOR_SCHEMA_VERSION,
            presets: Vec::new(),
        }
    };
    let mut warnings = Vec::new();
    for id in &config.source.enabled_presets {
        if existing.presets.iter().any(|preset| preset.id == *id) {
            continue;
        }
        let Some(preset) = presets.iter().find(|preset| preset.id == *id) else {
            warnings.push(format!("legacy preset {id:?} is unknown and was skipped"));
            continue;
        };
        existing.presets.push(LegacyPreset {
            id: preset.id.clone(),
            name: preset.name.clone(),
            landing_url: preset.landing_url.clone(),
            enabled: false,
            warning: "legacy presets are deprecated and disabled; configure aggregators instead"
                .to_owned(),
        });
        warnings.push(format!(
            "legacy preset {:?} migrated as disabled; it is not an enabled aggregator",
            preset.id
        ));
    }
    existing.version = AGGREGATOR_SCHEMA_VERSION;
    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return Err(AggregatorError::Io {
            path,
            source: std::io::Error::other("legacy preset directory could not be created"),
        });
    }
    fs::write(&path, serde_json::to_vec_pretty(&existing).unwrap()).map_err(|source| {
        AggregatorError::Io {
            path: path.clone(),
            source,
        }
    })?;
    Ok(warnings)
}

pub fn fingerprint<T: Serialize + ?Sized>(value: &T) -> String {
    let body = serde_yaml::to_string(value).unwrap_or_default();
    let mut hasher = DefaultHasher::new();
    body.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn seed_entries() -> Vec<AggregatorEntry> {
    vec![
        AggregatorEntry {
            id: "nflbite-home".into(),
            url: "https://www.nflbite.is/".into(),
            rank: 1,
            enabled: true,
            kind: AggregatorKind::Games,
            unsupported_reason: None,
        },
        AggregatorEntry {
            id: "nflbite-redzone".into(),
            url: "https://www.nflbite.is/nfl-redzone-live-stream/".into(),
            rank: 2,
            enabled: true,
            kind: AggregatorKind::Redzone,
            unsupported_reason: None,
        },
        AggregatorEntry {
            id: "sportsurge-live".into(),
            url: "https://v2.sportsurge.net/live-sports/".into(),
            rank: 3,
            enabled: false,
            kind: AggregatorKind::Games,
            unsupported_reason: Some(UnsupportedReason::CloudflareChallenge),
        },
        AggregatorEntry {
            id: "streameast-live".into(),
            url: "https://v2.streameast.ga/".into(),
            rank: 4,
            enabled: false,
            kind: AggregatorKind::Games,
            unsupported_reason: Some(UnsupportedReason::SsoRedirectLoop),
        },
        AggregatorEntry {
            id: "tvsportslive-live".into(),
            url: "https://tvsportslive.fr/".into(),
            rank: 5,
            enabled: false,
            kind: AggregatorKind::Games,
            unsupported_reason: Some(UnsupportedReason::CloudflareChallenge),
        },
    ]
}
