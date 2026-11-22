use std::fs;
use std::future::Future;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::data_dir;

pub const LAYOUT_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum LayoutError {
    #[error("unsupported layout version {found}; expected {expected}")]
    UnsupportedVersion { found: u32, expected: u32 },
    #[error("layout IO failed at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("layout JSON failed at {path:?}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Display {
    pub id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}

impl Display {
    pub fn bounds(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }

    pub fn contains(&self, rect: Rect) -> bool {
        rect.x >= self.x
            && rect.y >= self.y
            && rect.x.saturating_add(rect.width as i32) <= self.x.saturating_add(self.width as i32)
            && rect.y.saturating_add(rect.height as i32)
                <= self.y.saturating_add(self.height as i32)
    }
}

pub trait DisplayProvider: Send + Sync {
    fn enumerate(&self) -> impl Future<Output = Vec<Display>> + Send;
}

#[derive(Debug, Clone, Default)]
pub struct FakeDisplayProvider {
    pub displays: Vec<Display>,
}

impl DisplayProvider for FakeDisplayProvider {
    async fn enumerate(&self) -> Vec<Display> {
        self.displays.clone()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutMode {
    Grid,
    PopOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutRecord {
    pub stream_id: String,
    pub mode: LayoutMode,
    pub display_id: String,
    #[serde(default)]
    pub tile: Option<usize>,
    #[serde(default)]
    pub placement: Option<Placement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutState {
    pub version: u32,
    #[serde(default)]
    pub records: Vec<LayoutRecord>,
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            version: LAYOUT_VERSION,
            records: Vec::new(),
        }
    }
}

impl LayoutState {
    pub fn validate(&self) -> Result<(), LayoutError> {
        if self.version != LAYOUT_VERSION {
            return Err(LayoutError::UnsupportedVersion {
                found: self.version,
                expected: LAYOUT_VERSION,
            });
        }
        Ok(())
    }
}

pub fn state_path() -> PathBuf {
    data_dir().join("layout-state.json")
}

pub fn load_state() -> Result<LayoutState, LayoutError> {
    let path = state_path();
    if !path.exists() {
        return Ok(LayoutState::default());
    }
    let body = fs::read_to_string(&path).map_err(|source| LayoutError::Io {
        path: path.clone(),
        source,
    })?;
    let state: LayoutState = serde_json::from_str(&body).map_err(|source| LayoutError::Json {
        path: path.clone(),
        source,
    })?;
    state.validate()?;
    Ok(state)
}

pub fn save_state(state: &LayoutState) -> Result<(), LayoutError> {
    state.validate()?;
    let path = state_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| LayoutError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let body = serde_json::to_string_pretty(state).map_err(|source| LayoutError::Json {
        path: path.clone(),
        source,
    })?;
    fs::write(&path, body).map_err(|source| LayoutError::Io { path, source })
}

pub fn grid_bounds(area: Rect, count: usize) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let columns = (count as f64).sqrt().ceil() as u32;
    let rows = (count as u32).div_ceil(columns).max(1);
    let tile_width = area.width / columns;
    let tile_height = area.height / rows;
    (0..count)
        .map(|index| Rect {
            x: area.x + ((index as u32 % columns) * tile_width) as i32,
            y: area.y + ((index as u32 / columns) * tile_height) as i32,
            width: tile_width,
            height: tile_height,
        })
        .collect()
}

pub fn fit_to_display(rect: Rect, display: &Display) -> Rect {
    let width = rect.width.min(display.width);
    let height = rect.height.min(display.height);
    Rect {
        x: rect.x.clamp(
            display.x,
            display
                .x
                .saturating_add(display.width as i32 - width as i32),
        ),
        y: rect.y.clamp(
            display.y,
            display
                .y
                .saturating_add(display.height as i32 - height as i32),
        ),
        width,
        height,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlacementStatus {
    Verified,
    Attempted,
    Manual,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowBackendKind {
    Win32,
    AppKit,
    X11,
    Wayland,
    #[serde(other)]
    #[default]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub status: PlacementStatus,
    #[serde(default)]
    pub backend: WindowBackendKind,
    pub requested: Rect,
    pub actual: Option<Rect>,
    #[serde(default)]
    pub reason: Option<String>,
}

pub fn verify_placement(requested: Rect, actual: Option<Rect>, display: &Display) -> Placement {
    let (status, reason) = match actual {
        Some(actual) if actual == requested && display.contains(actual) => {
            (PlacementStatus::Verified, None)
        }
        Some(actual) if !display.contains(actual) => (
            PlacementStatus::Attempted,
            Some("window is outside the target display".into()),
        ),
        Some(_) => (PlacementStatus::Attempted, None),
        None => (
            PlacementStatus::Manual,
            Some("window placement could not be verified".into()),
        ),
    };
    Placement {
        status,
        backend: WindowBackendKind::Unknown,
        requested,
        actual,
        reason,
    }
}

pub fn native_placement(
    backend: WindowBackendKind,
    requested: Rect,
    reason: Option<String>,
) -> Placement {
    Placement {
        status: PlacementStatus::Attempted,
        backend,
        requested,
        actual: None,
        reason,
    }
}

pub fn manual_placement(
    backend: WindowBackendKind,
    requested: Rect,
    reason: impl Into<String>,
) -> Placement {
    Placement {
        status: PlacementStatus::Manual,
        backend,
        requested,
        actual: None,
        reason: Some(reason.into()),
    }
}

pub fn resolve_disconnects(state: &LayoutState, displays: &[Display]) -> LayoutState {
    let primary = displays
        .iter()
        .find(|display| display.primary)
        .or_else(|| displays.first())
        .map(|display| display.id.clone());
    let Some(primary) = primary else {
        return state.clone();
    };
    let mut resolved = state.clone();
    for record in &mut resolved.records {
        if !displays
            .iter()
            .any(|display| display.id == record.display_id)
        {
            record.display_id = primary.clone();
        }
    }
    resolved
}

pub fn primary_display(displays: &[Display]) -> Option<&Display> {
    displays
        .iter()
        .find(|display| display.primary)
        .or_else(|| displays.first())
}
