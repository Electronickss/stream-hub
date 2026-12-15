#![allow(dead_code)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::device_capability::DeviceCapability;
use crate::network_capability::{NetworkCapability, ProbeStatus};
use crate::source::{Candidate, CandidateHealth, CandidateOrigin};

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SelectionState {
    Stable,
    Suspect {
        event_key: String,
        degraded_since: Instant,
    },
    Switching {
        event_key: String,
        cooldown_until: Instant,
    },
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct SelectionPolicy {
    pub evaluation_window: Duration,
    pub switch_margin_mbps: f64,
    pub cooldown_duration: Duration,
    pub min_signal_threshold: f64,
    pub per_game_pins: BTreeMap<String, bool>,
}

#[allow(dead_code)]
impl SelectionPolicy {
    pub fn new(_config: &Config) -> Self {
        Self {
            evaluation_window: Duration::from_secs(30),
            switch_margin_mbps: 1.0,
            cooldown_duration: Duration::from_secs(120),
            min_signal_threshold: 0.5,
            per_game_pins: BTreeMap::new(),
        }
    }

    pub fn is_pinned(&self, game_id: &str) -> bool {
        self.per_game_pins.get(game_id).copied().unwrap_or(false)
    }
}

#[allow(dead_code)]
pub fn has_sufficient_signal(network: &NetworkCapability) -> bool {
    !matches!(network.status, ProbeStatus::Idle) && network.headroom_mbps >= 0.5
}

impl SelectionPolicy {
    pub fn should_auto_switch(
        &self,
        game_id: &str,
        candidate: &Candidate,
        _device: &DeviceCapability,
        network: &NetworkCapability,
    ) -> bool {
        if self.is_pinned(game_id) {
            return false;
        }
        if !has_sufficient_signal(network) {
            return false;
        }
        candidate.health == CandidateHealth::Ok || network.headroom_mbps >= 0.5
    }

    pub fn score_candidate(
        &self,
        candidate: &Candidate,
        device: &DeviceCapability,
        _network: &NetworkCapability,
    ) -> f64 {
        let base = candidate.priority as f64;
        let headroom_bonus = if candidate.health == CandidateHealth::Ok {
            0.5
        } else {
            0.0
        };
        let capacity_ok = device.active_streams < device.capacity();
        base + headroom_bonus * (if capacity_ok { 1.0 } else { 0.5 })
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct SelectionDecision {
    pub candidate: Candidate,
    pub state: SelectionState,
    pub reason: String,
}

impl Default for Candidate {
    fn default() -> Self {
        Candidate {
            id: "default".into(),
            game_id: "default".into(),
            channel: None,
            fallback_key: None,
            url: "https://example.invalid/stream".into(),
            label: "default".into(),
            source_id: "default".into(),
            order: 0,
            priority: 0,
            player: None,
            origin: CandidateOrigin::Discovered {
                preset: "default".into(),
            },
            health: CandidateHealth::Unknown,
            human_pass: false,
            discovered_at: None,
            reason: "default".into(),
            playable: false,
            over_under: None,
            total: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn policy_defaults() {
        let config = crate::config::Config::default();
        let policy = SelectionPolicy::new(&config);
        assert_eq!(policy.evaluation_window, Duration::from_secs(30));
        assert_eq!(policy.switch_margin_mbps, 1.0);
        assert_eq!(policy.cooldown_duration, Duration::from_secs(120));
        assert_eq!(policy.min_signal_threshold, 0.5);
    }

    #[test]
    fn is_pinned_false_by_default() {
        let policy = SelectionPolicy::new(&crate::config::Config::default());
        assert!(!policy.is_pinned("some-game-id"));
    }

    #[test]
    fn is_pinned_true_when_set() {
        let mut policy = SelectionPolicy::new(&crate::config::Config::default());
        policy.per_game_pins.insert("2024_01_KC_BAL".into(), true);
        assert!(policy.is_pinned("2024_01_KC_BAL"));
    }

    #[test]
    fn has_sufficient_signal_with_probe() {
        let network = NetworkCapability {
            headroom_mbps: 5.0,
            latency_ms: 50,
            jitter_ms: 5,
            last_probe: std::time::Instant::now(),
            probe_age_ms: 0,
            status: ProbeStatus::Success {
                throughput: 5.0,
                latency: Duration::from_millis(50),
                jitter: Duration::from_millis(5),
                last_success: std::time::Instant::now(),
            },
        };
        assert!(has_sufficient_signal(&network));
    }

    #[test]
    fn has_sufficient_signal_idle_returns_false() {
        let network = NetworkCapability {
            headroom_mbps: 5.0,
            latency_ms: 50,
            jitter_ms: 5,
            last_probe: std::time::Instant::now(),
            probe_age_ms: 0,
            status: ProbeStatus::Idle,
        };
        assert!(!has_sufficient_signal(&network));
    }

    #[test]
    fn should_auto_switch_with_good_candidate() {
        let policy = SelectionPolicy::new(&crate::config::Config::default());
        let device = crate::device_capability::DeviceCapability::new(
            &crate::config::PlayerConfig::default(),
        );

        let network = NetworkCapability {
            headroom_mbps: 5.0,
            latency_ms: 50,
            jitter_ms: 5,
            last_probe: std::time::Instant::now(),
            probe_age_ms: 0,
            status: ProbeStatus::Success {
                throughput: 5.0,
                latency: Duration::from_millis(50),
                jitter: Duration::from_millis(5),
                last_success: std::time::Instant::now(),
            },
        };

        let candidate = Candidate {
            id: "cand-0".into(),
            game_id: "2024_01_KC_BAL".into(),
            channel: None,
            fallback_key: None,
            url: "https://example.invalid/stream".into(),
            label: "test".into(),
            source_id: "src".into(),
            order: 0,
            priority: 10,
            player: None,
            origin: CandidateOrigin::Manual,
            health: CandidateHealth::Ok,
            human_pass: false,
            discovered_at: None,
            reason: "test".into(),
            playable: true,
            over_under: None,
            total: None,
        };

        assert!(policy.should_auto_switch("game-id", &candidate, &device, &network));
    }

    #[test]
    fn should_not_switch_when_pinned() {
        let mut policy = SelectionPolicy::new(&crate::config::Config::default());
        policy.per_game_pins.insert("2024_01_KC_BAL".into(), true);

        let device = crate::device_capability::DeviceCapability::new(
            &crate::config::PlayerConfig::default(),
        );

        let network = NetworkCapability {
            headroom_mbps: 5.0,
            latency_ms: 50,
            jitter_ms: 5,
            last_probe: std::time::Instant::now(),
            probe_age_ms: 0,
            status: ProbeStatus::Success {
                throughput: 5.0,
                latency: Duration::from_millis(50),
                jitter: Duration::from_millis(5),
                last_success: std::time::Instant::now(),
            },
        };

        let candidate = Candidate {
            id: "cand-0".into(),
            game_id: "2024_01_KC_BAL".into(),
            channel: None,
            fallback_key: None,
            url: "https://example.invalid/stream".into(),
            label: "test".into(),
            source_id: "src".into(),
            order: 0,
            priority: 10,
            player: None,
            origin: CandidateOrigin::Manual,
            health: CandidateHealth::Ok,
            human_pass: false,
            discovered_at: None,
            reason: "test".into(),
            playable: true,
            over_under: None,
            total: None,
        };

        assert!(!policy.should_auto_switch("2024_01_KC_BAL", &candidate, &device, &network));
    }

    #[test]
    fn score_candidate_priority_based() {
        let policy = SelectionPolicy::new(&crate::config::Config::default());
        let device = crate::device_capability::DeviceCapability::new(
            &crate::config::PlayerConfig::default(),
        );
        let network = NetworkCapability {
            headroom_mbps: 5.0,
            latency_ms: 50,
            jitter_ms: 5,
            last_probe: std::time::Instant::now(),
            probe_age_ms: 0,
            status: ProbeStatus::Success {
                throughput: 5.0,
                latency: Duration::from_millis(50),
                jitter: Duration::from_millis(5),
                last_success: std::time::Instant::now(),
            },
        };

        let candidate = Candidate {
            id: "cand-0".into(),
            game_id: "2024_01_KC_BAL".into(),
            channel: None,
            fallback_key: None,
            url: "https://example.invalid/stream".into(),
            label: "test".into(),
            source_id: "src".into(),
            order: 0,
            priority: 10,
            player: None,
            origin: CandidateOrigin::Manual,
            health: CandidateHealth::Ok,
            human_pass: false,
            discovered_at: None,
            reason: "test".into(),
            playable: true,
            over_under: None,
            total: None,
        };

        let score = policy.score_candidate(&candidate, &device, &network);
        // base=10 + headroom_bonus(0.5) * capacity_factor(1.0) = 10.5
        assert!(score > 10.0);
        assert!(score < 11.0);
    }
}
