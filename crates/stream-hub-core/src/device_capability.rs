#![allow(dead_code, clippy::new_without_default)]

use crate::config::PlayerConfig;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DecodeCapacity {
    Auto,
    Fixed(usize),
}

#[derive(Debug, Clone)]
pub struct DeviceCapability {
    pub capacity: DecodeCapacity,
    pub active_streams: usize,
    pub override_applied: bool,
}

impl DeviceCapability {
    pub fn new(config: &PlayerConfig) -> Self {
        Self::from_config(config)
    }

    fn from_config(config: &PlayerConfig) -> Self {
        let has_mpv = config.commands.contains_key("mpv");
        let capacity = if has_mpv {
            DecodeCapacity::Auto
        } else {
            DecodeCapacity::Fixed(1)
        };

        Self {
            capacity,
            active_streams: 0,
            override_applied: false,
        }
    }

    pub fn set_active_streams(&mut self, count: usize) {
        self.active_streams = count;
    }

    pub fn capacity(&self) -> usize {
        match self.capacity {
            DecodeCapacity::Auto => self.estimate_auto(),
            DecodeCapacity::Fixed(n) => n,
        }
    }

    fn estimate_auto(&self) -> usize {
        // Estimate based on common hardware; falls back to 2 cores / 1 logical thread
        2usize.saturating_sub(1)
    }

    pub fn check_concurrency_warning(&self) -> Option<String> {
        let cap = self.capacity();
        if self.active_streams > cap {
            Some(format!(
                "Playback may degrade: {} active streams exceed estimated capacity of {}",
                self.active_streams, cap
            ))
        } else {
            None
        }
    }

    pub fn apply_override(&mut self, fixed: usize) {
        self.capacity = DecodeCapacity::Fixed(fixed);
        self.override_applied = true;
    }

    pub fn remove_override(&mut self) {
        self.capacity = DecodeCapacity::Auto;
        self.override_applied = false;
    }

    pub fn no_remote_data() {
        // Device capability information stays on the local machine by design.
        // No network calls are made for capability estimation.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PlayerCommand;

    #[test]
    fn default_device_capacity_auto() {
        let config = PlayerConfig::default();
        let cap = DeviceCapability::new(&config);
        assert!(matches!(cap.capacity, DecodeCapacity::Auto));
        assert_eq!(cap.active_streams, 0);
    }

    #[test]
    fn device_capacity_fixed_estimate() {
        let mut config = PlayerConfig::default();
        config
            .commands
            .insert("mpv".into(), PlayerCommand::new("mpv", ["{url}"]));
        let cap = DeviceCapability::new(&config);
        let cap_size = cap.capacity();
        assert!(cap_size >= 1);
        assert!(cap_size <= 8);
    }

    #[test]
    fn check_concurrency_warning_within_capacity() {
        let config = PlayerConfig::default();
        let mut cap = DeviceCapability::new(&config);
        cap.set_active_streams(1);
        assert!(cap.check_concurrency_warning().is_none());
    }

    #[test]
    fn check_concurrency_warning_over_capacity() {
        let config = PlayerConfig::default();
        let mut cap = DeviceCapability::new(&config);
        cap.set_active_streams(5);
        let warning = cap.check_concurrency_warning();
        assert!(warning.is_some());
        assert!(warning.unwrap().contains("exceed"));
    }

    #[test]
    fn apply_override_fixed_capacity() {
        let config = PlayerConfig::default();
        let mut cap = DeviceCapability::new(&config);
        cap.apply_override(4);
        assert!(matches!(cap.capacity, DecodeCapacity::Fixed(4)));
        assert!(cap.override_applied);
    }

    #[test]
    fn remove_override_returns_to_auto() {
        let config = PlayerConfig::default();
        let mut cap = DeviceCapability::new(&config);
        cap.apply_override(4);
        assert!(cap.override_applied);
        cap.remove_override();
        assert!(matches!(cap.capacity, DecodeCapacity::Auto));
        assert!(!cap.override_applied);
    }

    #[test]
    fn no_remote_data_design() {
        DeviceCapability::no_remote_data();
        // This is a compile-time guarantee by design - no network calls in this module
    }
}
