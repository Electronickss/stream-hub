use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::diagnostics;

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
    #[error("schedule lookahead must be between 1 and 30 days; found {0}")]
    InvalidLookahead(u8),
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LeagueFilter {
    Nfl,
    Cfb,
    #[default]
    Both,
}

impl LeagueFilter {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nfl => "nfl",
            Self::Cfb => "cfb",
            Self::Both => "both",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "nfl" => Some(Self::Nfl),
            "cfb" => Some(Self::Cfb),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    pub fn includes(self, league: &str) -> bool {
        match self {
            Self::Nfl => league.eq_ignore_ascii_case("nfl"),
            Self::Cfb => league.eq_ignore_ascii_case("cfb"),
            Self::Both => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleConfig {
    pub lookahead_days: u8,
    pub league_filter: LeagueFilter,
    pub max_staleness_hours: u64,
    pub timeout_seconds: u64,
    pub max_response_bytes: u64,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            lookahead_days: 7,
            league_filter: LeagueFilter::Both,
            max_staleness_hours: 48,
            timeout_seconds: 15,
            max_response_bytes: 16 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    #[default]
    List,
    Detail,
    Grid,
    Board,
}

impl ViewMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Detail => "detail",
            Self::Grid => "grid",
            Self::Board => "board",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewConfig {
    pub mode: ViewMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssetConfig {
    pub enabled: bool,
}

impl Default for AssetConfig {
    fn default() -> Self {
        Self { enabled: true }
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
    pub view: ViewConfig,
    pub assets: AssetConfig,
    pub feedback: Option<FeedbackConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            player: PlayerConfig::default(),
            source: SourceConfig::default(),
            schedule: ScheduleConfig::default(),
            view: ViewConfig::default(),
            assets: AssetConfig::default(),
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
        if !(1..=30).contains(&self.schedule.lookahead_days) {
            return Err(ConfigError::InvalidLookahead(self.schedule.lookahead_days));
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
    write_default_config_to(&config_path())
}

pub fn write_default_config_to(path: &Path) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| ConfigError::Write {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let body = serde_yaml::to_string(&Config::default()).map_err(|source| ConfigError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    fs::write(path, body).map_err(|source| ConfigError::Write {
        path: path.to_path_buf(),
        source,
    })
}

fn section<'a>(
    root: &'a mut serde_yaml::Mapping,
    name: &str,
    path: &Path,
    warnings: &mut Vec<String>,
) -> Option<&'a mut serde_yaml::Mapping> {
    let key = serde_yaml::Value::String(name.to_owned());
    let entry = root
        .entry(key)
        .or_insert_with(|| serde_yaml::Value::Mapping(serde_yaml::Mapping::new()));
    if entry.as_mapping_mut().is_none() {
        warnings.push(format!(
            "{}: replacing invalid {name:?} section with defaults",
            path.display()
        ));
        *entry = serde_yaml::Value::Mapping(serde_yaml::Mapping::new());
    }
    entry.as_mapping_mut()
}

fn sanitize_u64_field(
    section: &mut serde_yaml::Mapping,
    field: &str,
    min: u64,
    max: u64,
    default: u64,
    warnings: &mut Vec<String>,
    path: &Path,
) {
    let key = serde_yaml::Value::String(field.to_owned());
    let invalid = section.get(&key).is_some_and(|value| {
        !value
            .as_u64()
            .is_some_and(|number| (min..=max).contains(&number))
    });
    if invalid {
        warnings.push(format!(
            "{}: invalid schedule.{field}; using {default}",
            path.display()
        ));
        section.insert(key, serde_yaml::to_value(default).unwrap());
    }
}

fn sanitize_config_values(raw: &mut serde_yaml::Value, warnings: &mut Vec<String>, path: &Path) {
    let Some(root) = raw.as_mapping_mut() else {
        return;
    };
    if let Some(schedule) = section(root, "schedule", path, warnings) {
        let key = serde_yaml::Value::String("lookahead_days".to_owned());
        let invalid = schedule
            .get(&key)
            .is_some_and(|value| !value.as_u64().is_some_and(|days| (1..=30).contains(&days)));
        if schedule.get(&key).is_none() || invalid {
            if invalid {
                warnings.push(format!(
                    "{}: invalid schedule.lookahead_days; using 7",
                    path.display()
                ));
            }
            schedule.insert(key, serde_yaml::to_value(7).unwrap());
        }
        let league_key = serde_yaml::Value::String("league_filter".to_owned());
        let has_league = schedule.get(&league_key).is_some();
        let league_value = schedule
            .get(&league_key)
            .and_then(|value| value.as_str())
            .map(str::to_owned);
        let canonical_league = league_value.as_deref().and_then(|filter| {
            if filter.eq_ignore_ascii_case("nfl") {
                Some(LeagueFilter::Nfl)
            } else if filter.eq_ignore_ascii_case("cfb") {
                Some(LeagueFilter::Cfb)
            } else if filter.eq_ignore_ascii_case("both") {
                Some(LeagueFilter::Both)
            } else {
                None
            }
        });
        match canonical_league {
            Some(filter) => {
                schedule.insert(
                    league_key,
                    serde_yaml::Value::String(filter.as_str().to_owned()),
                );
            }
            None => {
                if has_league {
                    warnings.push(format!(
                        "{}: invalid schedule.league_filter; using both",
                        path.display()
                    ));
                }
                schedule.insert(
                    league_key,
                    serde_yaml::Value::String(LeagueFilter::Both.as_str().to_owned()),
                );
            }
        }
        sanitize_u64_field(schedule, "timeout_seconds", 1, 300, 15, warnings, path);
        sanitize_u64_field(
            schedule,
            "max_response_bytes",
            1,
            64 * 1024 * 1024,
            16 * 1024 * 1024,
            warnings,
            path,
        );
        sanitize_u64_field(
            schedule,
            "max_staleness_hours",
            1,
            8_760,
            48,
            warnings,
            path,
        );
    }
    if let Some(view) = section(root, "view", path, warnings) {
        let key = serde_yaml::Value::String("mode".to_owned());
        let invalid = view.get(&key).is_some_and(|value| {
            !value
                .as_str()
                .is_some_and(|mode| matches!(mode, "list" | "detail" | "grid" | "board"))
        });
        if view.get(&key).is_none() || invalid {
            if invalid {
                warnings.push(format!("{}: invalid view.mode; using list", path.display()));
            }
            view.insert(key, serde_yaml::Value::String("list".to_owned()));
        }
    }
    if let Some(assets) = section(root, "assets", path, warnings) {
        let key = serde_yaml::Value::String("enabled".to_owned());
        let invalid = assets
            .get(&key)
            .is_some_and(|value| value.as_bool().is_none());
        if assets.get(&key).is_none() || invalid {
            if invalid {
                warnings.push(format!(
                    "{}: invalid assets.enabled; using true",
                    path.display()
                ));
            }
            assets.insert(key, serde_yaml::to_value(true).unwrap());
        }
    }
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
    let result = load_inner();
    match &result {
        Ok((_, warnings)) => diagnostics::info(
            "config",
            format!(
                "config loaded from {} with {} warning(s)",
                config_path().display(),
                warnings.len()
            ),
        ),
        Err(error) => diagnostics::error("config", format!("config load failed: {error}")),
    }
    result
}

fn load_inner() -> Result<(Config, Vec<String>), ConfigError> {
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
    let mut raw: serde_yaml::Value =
        serde_yaml::from_str(&body).map_err(|source| ConfigError::Parse {
            path: path.clone(),
            source,
        })?;
    let mut warnings = Vec::new();
    for key in unknown_keys(
        &raw,
        &[
            "version", "player", "source", "schedule", "view", "assets", "feedback",
        ],
    ) {
        warnings.push(format!(
            "{path:?}: ignoring unknown configuration key {key:?}"
        ));
    }
    sanitize_config_values(&mut raw, &mut warnings, &path);
    let config: Config = serde_yaml::from_value(raw).map_err(|source| ConfigError::Parse {
        path: path.clone(),
        source,
    })?;
    config.validate()?;
    Ok((config, warnings))
}

pub fn save(config: &Config) -> Result<(), ConfigError> {
    let result = save_inner(config);
    match &result {
        Ok(()) => diagnostics::info(
            "config",
            format!("config saved to {}", config_path().display()),
        ),
        Err(error) => diagnostics::error("config", format!("config save failed: {error}")),
    }
    result
}

fn save_inner(config: &Config) -> Result<(), ConfigError> {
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
