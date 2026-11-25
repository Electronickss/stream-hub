use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const RESEARCH_TARGETS_VERSION: u32 = 2;
pub const RESEARCH_TARGETS_RELATIVE_PATH: &str = "config/v2/research-targets.yaml";

#[derive(Debug, Error)]
pub enum ResearchTargetsError {
    #[error("research target config at {path:?} could not be read: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("research target config at {path:?} is invalid YAML: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_yaml::Error,
    },
    #[error("research target config at {path:?} has unsupported version {version}")]
    UnsupportedVersion { path: PathBuf, version: u32 },
    #[error("research target config at {path:?} contains invalid URL {url:?}")]
    InvalidUrl { path: PathBuf, url: String },
    #[error("research target config at {path:?} could not be written: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchTarget {
    pub url: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchTargets {
    pub version: u32,
    pub targets: Vec<ResearchTarget>,
}

impl ResearchTargets {
    pub fn seed() -> Self {
        Self {
            version: RESEARCH_TARGETS_VERSION,
            targets: vec![
                ResearchTarget {
                    url: "https://www.nflbite.is".to_owned(),
                    note: "supported static HTML landing page".to_owned(),
                },
                ResearchTarget {
                    url: "https://www.nflbite.is/nfl-redzone-live-stream/".to_owned(),
                    note: "supported static HTML redzone page".to_owned(),
                },
                ResearchTarget {
                    url: "https://v2.sportsurge.net/live-sports/".to_owned(),
                    note: "blocked by Cloudflare challenge".to_owned(),
                },
                ResearchTarget {
                    url: "https://v2.streameast.ga/".to_owned(),
                    note: "blocked by SSO redirect loop".to_owned(),
                },
                ResearchTarget {
                    url: "https://tvsportslive.fr/".to_owned(),
                    note: "blocked by Cloudflare challenge".to_owned(),
                },
            ],
        }
    }

    pub fn validate(&self, path: &Path) -> Result<(), ResearchTargetsError> {
        if self.version != RESEARCH_TARGETS_VERSION {
            return Err(ResearchTargetsError::UnsupportedVersion {
                path: path.to_path_buf(),
                version: self.version,
            });
        }
        for target in &self.targets {
            let parsed = url::Url::parse(&target.url).ok();
            if !parsed.is_some_and(|url| {
                matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
            }) {
                return Err(ResearchTargetsError::InvalidUrl {
                    path: path.to_path_buf(),
                    url: target.url.clone(),
                });
            }
        }
        Ok(())
    }
}

pub fn research_targets_path(root: &Path) -> PathBuf {
    root.join(RESEARCH_TARGETS_RELATIVE_PATH)
}

pub fn load_or_seed(root: &Path) -> Result<ResearchTargets, ResearchTargetsError> {
    let path = research_targets_path(root);
    if !path.exists() {
        let seeded = ResearchTargets::seed();
        save(root, &seeded)?;
        return Ok(seeded);
    }
    let body = fs::read(&path).map_err(|source| ResearchTargetsError::Read {
        path: path.clone(),
        source,
    })?;
    let targets: ResearchTargets =
        serde_yaml::from_slice(&body).map_err(|source| ResearchTargetsError::Parse {
            path: path.clone(),
            source,
        })?;
    targets.validate(&path)?;
    Ok(targets)
}

pub fn save(root: &Path, targets: &ResearchTargets) -> Result<(), ResearchTargetsError> {
    let path = research_targets_path(root);
    targets.validate(&path)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| ResearchTargetsError::Write {
            path: path.clone(),
            source,
        })?;
    }
    let body = serde_yaml::to_string(targets).map_err(|source| ResearchTargetsError::Parse {
        path: path.clone(),
        source,
    })?;
    fs::write(&path, body).map_err(|source| ResearchTargetsError::Write { path, source })
}
