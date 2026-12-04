pub mod aggregator;
pub mod config;
pub mod diagnostics;
pub mod discovery;
pub mod error;
pub mod layout;
pub mod mpv_ipc;
pub mod playback;
pub mod reports;
pub mod research_targets;
pub mod resolver;
pub mod schedule;
pub mod session;
pub mod site_profile;
pub mod source;
pub mod team_assets;
pub mod warm_cache;

pub use error::{CoreError, Result};
