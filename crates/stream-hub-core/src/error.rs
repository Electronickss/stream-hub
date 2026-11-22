use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("configuration error: {0}")]
    Config(#[from] crate::config::ConfigError),
    #[error("schedule error: {0}")]
    Schedule(#[from] crate::schedule::ScheduleError),
    #[error("source error: {0}")]
    Source(#[from] crate::source::SourceError),
    #[error("playback error: {0}")]
    Playback(#[from] crate::playback::PlaybackError),
    #[error("layout error: {0}")]
    Layout(#[from] crate::layout::LayoutError),
    #[error("preset report error: {0}")]
    Report(#[from] crate::reports::ReportError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, CoreError>;
