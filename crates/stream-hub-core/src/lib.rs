pub mod config;
pub mod discovery;
pub mod error;
pub mod layout;
pub mod mpv_ipc;
pub mod playback;
pub mod reports;
pub mod schedule;
pub mod source;
pub mod team_assets;

pub use error::{CoreError, Result};
