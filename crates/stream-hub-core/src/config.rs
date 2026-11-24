use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const CONFIG_VERSION: u32 = 1;
pub const APP_DIR: &str = "stream-hub";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("unsupported configuration version {found}; expected {expected}")]
    UnsupportedVersion { found: u32, expected: u32 },
    #[error("feedback endpoint must use https: {0}")]
    InsecureFeedbackEndpoint(String),
    #[error("source path must be absolute or start with ~/: {0}")]
    InvalidSourcePath(String),
    #[error("failed to read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to write {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_yaml::Error,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerCommand {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl PlayerCommand {
    pub fn new(
        program: impl Into<String>,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerConfig {
    pub preferred: Option<String>,
    pub commands: BTreeMap<String, PlayerCommand>,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        let mut commands = BTreeMap::new();
        commands.insert(
            "mpv".into(),
            PlayerCommand::new("mpv", ["--force-window=yes", "{url}"]),
        );
        commands.insert("vlc".into(), PlayerCommand::new("vlc", ["{url}"]));
        let browser_program = if cfg!(target_os = "windows") {
            "cmd"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let browser_args: Vec<&str> = if cfg!(target_os = "windows") {
            vec!["/c", "start", "", "{url}"]
        } else {
            vec!["{url}"]
        };
        commands.insert(
            "browser".into(),
            PlayerCommand::new(browser_program, browser_args),
        );
        Self {
            preferred: None,
            commands,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceConfig {
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub enabled_presets: Vec<String>,
    pub max_bytes: u64,
    pub max_entries: usize,
}

impl Default for SourceConfig {
    fn default() -> Self {
        Self {
            path: None,
            enabled_presets: Vec::new(),
            max_bytes: 1024 * 1024,
            max_entries: 1_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleConfig {
    pub max_staleness_hours: u64,
    pub timeout_seconds: u64,
    pub max_response_bytes: u64,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            max_staleness_hours: 48,
            timeout_seconds: 15,
            max_response_bytes: 16 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackConfig {
    pub endpoint: String,
}

impl FeedbackConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !self.endpoint.starts_with("https://") {
            return Err(ConfigError::InsecureFeedbackEndpoint(self.endpoint.clone()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub player: PlayerConfig,
    pub source: SourceConfig,
    pub schedule: ScheduleConfig,
    pub feedback: Option<FeedbackConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            player: PlayerConfig::default(),
            source: SourceConfig::default(),
            schedule: ScheduleConfig::default(),
            feedback: None,
        }
    }
}

impl Config {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.version != CONFIG_VERSION {
            return Err(ConfigError::UnsupportedVersion {
                found: self.version,
                expected: CONFIG_VERSION,
            });
        }
        if let Some(feedback) = &self.feedback {
            feedback.validate()?;
        }
        Ok(())
    }
}

fn test_root() -> Option<PathBuf> {
    env::var_os("STREAM_HUB_DATA_DIR").map(PathBuf::from)
}

pub fn config_dir() -> PathBuf {
    test_root()
        .unwrap_or_else(|| dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join(APP_DIR)
}

pub fn data_dir() -> PathBuf {
    test_root()
        .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join(APP_DIR)
}

pub fn cache_dir() -> PathBuf {
    test_root()
        .unwrap_or_else(|| dirs::cache_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join(APP_DIR)
}

pub fn logs_dir() -> PathBuf {
    data_dir().join("logs")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.yaml")
}

pub fn ensure_state_dirs() -> Result<(), ConfigError> {
    for dir in [config_dir(), data_dir(), cache_dir(), logs_dir()] {
        fs::create_dir_all(&dir).map_err(|source| ConfigError::Write {
            path: dir.clone(),
            source,
        })?;
    }
    Ok(())
}

pub fn write_default_config() -> Result<(), ConfigError> {
    ensure_state_dirs()?;
    let path = config_path();
    let body = serde_yaml::to_string(&Config::default()).map_err(|source| ConfigError::Parse {
        path: path.clone(),
        source,
    })?;
    fs::write(&path, body).map_err(|source| ConfigError::Write { path, source })
}

fn unknown_keys(value: &serde_yaml::Value, known: &[&str]) -> Vec<String> {
    let Some(mapping) = value.as_mapping() else {
        return Vec::new();
    };
    mapping
        .keys()
        .filter_map(|key| key.as_str().map(str::to_owned))
        .filter(|key| !known.contains(&key.as_str()))
        .collect()
}

pub fn load() -> Result<(Config, Vec<String>), ConfigError> {
    ensure_state_dirs()?;
    let path = config_path();
    if !path.exists() {
        write_default_config()?;
        return Ok((Config::default(), Vec::new()));
    }
    let body = fs::read_to_string(&path).map_err(|source| ConfigError::Read {
        path: path.clone(),
        source,
    })?;
    let raw: serde_yaml::Value =
        serde_yaml::from_str(&body).map_err(|source| ConfigError::Parse {
            path: path.clone(),
            source,
        })?;
    let mut warnings = Vec::new();
    for key in unknown_keys(
        &raw,
        &["version", "player", "source", "schedule", "feedback"],
    ) {
        warnings.push(format!(
            "{path:?}: ignoring unknown configuration key {key:?}"
        ));
    }
    let config: Config = serde_yaml::from_str(&body).map_err(|source| ConfigError::Parse {
        path: path.clone(),
        source,
    })?;
    config.validate()?;
    Ok((config, warnings))
}

pub fn save(config: &Config) -> Result<(), ConfigError> {
    config.validate()?;
    ensure_state_dirs()?;
    let path = config_path();
    let body = serde_yaml::to_string(config).map_err(|source| ConfigError::Parse {
        path: path.clone(),
        source,
    })?;
    fs::write(&path, body).map_err(|source| ConfigError::Write { path, source })
}

pub fn source_path_from_input(input: &str) -> Result<Option<PathBuf>, ConfigError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let expanded = if trimmed == "~" {
        dirs::home_dir()
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        dirs::home_dir().map(|home| home.join(rest))
    } else {
        None
    };
    let path = expanded.unwrap_or_else(|| PathBuf::from(trimmed));
    if !path.is_absolute() {
        return Err(ConfigError::InvalidSourcePath(trimmed.to_owned()));
    }
    Ok(Some(path))
}

pub fn is_app_data_path(path: &Path) -> bool {
    path.starts_with(config_dir()) || path.starts_with(data_dir()) || path.starts_with(cache_dir())
}
