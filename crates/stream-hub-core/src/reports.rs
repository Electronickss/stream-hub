use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::{Config, data_dir};
use crate::source::Candidate;

pub const REPORT_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum ReportError {
    #[error("unsupported report version {found}; expected {expected}")]
    UnsupportedVersion { found: u32, expected: u32 },
    #[error("operator endpoint must use https")]
    InsecureEndpoint,
    #[error("report IO failed at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("report JSON failed at {path:?}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("forwarding to operator failed: {0}")]
    Forward(#[from] reqwest::Error),
    #[error("operator returned HTTP {0}")]
    Status(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestResult {
    Pass,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetTestReport {
    pub id: String,
    pub preset: String,
    pub result: TestResult,
    pub tester: String,
    pub notes: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ReportFile {
    version: u32,
    reports: Vec<PresetTestReport>,
}

impl Default for ReportFile {
    fn default() -> Self {
        Self {
            version: REPORT_VERSION,
            reports: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    NotConfigured,
}

pub fn report_path() -> PathBuf {
    data_dir().join("reports").join("preset-tests.json")
}

pub fn load() -> Result<Vec<PresetTestReport>, ReportError> {
    let path = report_path();
    if !path.exists() {
        return Ok(Vec::new());
    }
    let body = fs::read_to_string(&path).map_err(|source| ReportError::Io {
        path: path.clone(),
        source,
    })?;
    let file: ReportFile = serde_json::from_str(&body).map_err(|source| ReportError::Json {
        path: path.clone(),
        source,
    })?;
    if file.version != REPORT_VERSION {
        return Err(ReportError::UnsupportedVersion {
            found: file.version,
            expected: REPORT_VERSION,
        });
    }
    Ok(file.reports)
}

pub fn record(report: PresetTestReport) -> Result<Vec<PresetTestReport>, ReportError> {
    let mut reports = load()?;
    reports.push(report);
    let path = report_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| ReportError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let file = ReportFile {
        version: REPORT_VERSION,
        reports: reports.clone(),
    };
    let body = serde_json::to_string_pretty(&file).map_err(|source| ReportError::Json {
        path: path.clone(),
        source,
    })?;
    fs::write(&path, body).map_err(|source| ReportError::Io { path, source })?;
    Ok(reports)
}

pub fn apply_to_candidates(reports: &[PresetTestReport], candidates: &mut [Candidate]) {
    for candidate in candidates.iter_mut() {
        let preset = match &candidate.origin {
            crate::source::CandidateOrigin::Discovered { preset } => preset.as_str(),
            crate::source::CandidateOrigin::Manual => continue,
        };
        candidate.human_pass = reports
            .iter()
            .any(|report| report.preset == preset && report.result == TestResult::Pass);
    }
}

pub async fn forward(config: &Config, report: &PresetTestReport) -> Result<Delivery, ReportError> {
    let Some(endpoint) = config.feedback.as_ref() else {
        return Ok(Delivery::NotConfigured);
    };
    if !endpoint.endpoint.starts_with("https://") {
        return Err(ReportError::InsecureEndpoint);
    }
    let client = reqwest::Client::new();
    let response = client.post(&endpoint.endpoint).json(report).send().await?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(ReportError::Status(status));
    }
    Ok(Delivery::Sent)
}

pub fn latest_preset_result(reports: &[PresetTestReport], preset: &str) -> Option<TestResult> {
    reports
        .iter()
        .filter(|report| report.preset == preset)
        .max_by_key(|report| report.created_at)
        .map(|report| report.result)
}
