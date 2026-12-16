#![allow(dead_code, clippy::new_without_default)]

use std::time::Duration;

use crate::config::Config;

#[derive(Debug, Clone)]
pub struct ProbeConfig {
    pub target: Option<String>,
    pub interval: Duration,
}

impl Default for ProbeConfig {
    fn default() -> Self {
        Self {
            target: None,
            interval: Duration::from_secs(300),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProbeStatus {
    Idle,
    Probing,
    Success {
        throughput: f64,
        latency: Duration,
        jitter: Duration,
        last_success: std::time::Instant,
    },
    Failed {
        last_attempt: std::time::Instant,
        error: String,
    },
}

#[derive(Debug, Clone)]
pub struct NetworkCapability {
    pub headroom_mbps: f64,
    pub latency_ms: u64,
    pub jitter_ms: u64,
    pub last_probe: std::time::Instant,
    pub probe_age_ms: u64,
    pub status: ProbeStatus,
}

impl NetworkCapability {
    pub fn new() -> Self {
        let now = std::time::Instant::now();
        Self {
            headroom_mbps: 0.0,
            latency_ms: 0,
            jitter_ms: 0,
            last_probe: now,
            probe_age_ms: 0,
            status: ProbeStatus::Idle,
        }
    }

    pub fn update_from_probe(&mut self, throughput_mbps: f64, latency_ms: u64, jitter_ms: u64) {
        self.headroom_mbps = throughput_mbps;
        self.latency_ms = latency_ms;
        self.jitter_ms = jitter_ms;
        self.last_probe = std::time::Instant::now();
        self.probe_age_ms = 0;
        self.status = ProbeStatus::Success {
            throughput: throughput_mbps,
            latency: Duration::from_millis(latency_ms),
            jitter: Duration::from_millis(jitter_ms),
            last_success: self.last_probe,
        };
    }

    pub fn mark_failed(&mut self, error: String) {
        self.status = ProbeStatus::Failed {
            last_attempt: std::time::Instant::now(),
            error,
        };
        self.probe_age_ms = self.last_probe.elapsed().as_millis() as u64;
    }

    pub fn update_age(&mut self) {
        self.probe_age_ms = self.last_probe.elapsed().as_millis() as u64;
    }

    pub fn can_probe(&self, config: &Config) -> bool {
        config.source.path.is_some() || self.status == ProbeStatus::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn default_probe_config_has_no_target() {
        let config = ProbeConfig::default();
        assert!(config.target.is_none());
        assert_eq!(config.interval, Duration::from_secs(300));
    }

    #[test]
    fn network_capability_defaults() {
        let cap = NetworkCapability::new();
        assert_eq!(cap.headroom_mbps, 0.0);
        assert_eq!(cap.latency_ms, 0);
        assert_eq!(cap.jitter_ms, 0);
        assert!(matches!(cap.status, ProbeStatus::Idle));
    }

    #[test]
    fn network_capability_update_from_probe() {
        let mut cap = NetworkCapability::new();
        cap.update_from_probe(5.2, 42, 5);
        assert_eq!(cap.headroom_mbps, 5.2);
        assert_eq!(cap.latency_ms, 42);
        assert_eq!(cap.jitter_ms, 5);
        assert!(matches!(cap.status, ProbeStatus::Success { .. }));
    }

    #[test]
    fn network_capability_mark_failed() {
        let mut cap = NetworkCapability::new();
        cap.mark_failed("timeout".into());
        assert!(matches!(cap.status, ProbeStatus::Failed { .. }));
    }

    #[test]
    fn network_capability_update_age() {
        let mut cap = NetworkCapability::new();
        cap.update_age();
        let _ = cap.probe_age_ms;
    }

    #[test]
    fn network_capability_can_probe_with_no_target() {
        let cap = NetworkCapability::new();
        let config = Config::default();
        assert!(cap.can_probe(&config));
    }

    #[test]
    fn network_capability_can_probe_with_source_path() {
        let mut cap = NetworkCapability::new();
        cap.status = ProbeStatus::Idle;
        let mut config = Config::default();
        config.source.path = Some(std::path::PathBuf::from("/some/path.yaml"));
        assert!(cap.can_probe(&config));
    }
}
