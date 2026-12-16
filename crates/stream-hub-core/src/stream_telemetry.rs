#![allow(dead_code, clippy::derivable_impls, clippy::unnecessary_min_or_max)]

use std::collections::BTreeMap;
use std::time::Instant;

use crate::schedule::CacheState;

#[derive(Debug, Clone, PartialEq)]
pub enum TelemetryState {
    Available {
        bitrate_kbps: f64,
        resolution: (u16, u16),
        frame_rate: f64,
        dropped_frames: u64,
        cache_state: CacheState,
    },
    Unavailable,
    Stale {
        age_ms: u64,
        last_state: Option<Box<TelemetryState>>,
    },
}

#[derive(Debug, Clone)]
pub struct TelemetrySample {
    pub timestamp: Instant,
    pub bitrate_kbps: f64,
    pub resolution: (u16, u16),
    pub frame_rate: f64,
    pub dropped_frames: u64,
    pub cache_state: CacheState,
}

#[derive(Debug, Clone)]
pub struct StreamTelemetry {
    pub state: TelemetryState,
    pub samples: BTreeMap<String, Vec<TelemetrySample>>,
    pub window_size: usize,
}

impl StreamTelemetry {
    pub fn new(window_size: usize) -> Self {
        Self {
            state: TelemetryState::Unavailable,
            samples: BTreeMap::new(),
            window_size,
        }
    }

    pub fn record_sample(&mut self, stream_id: &str, sample: TelemetrySample) {
        self.samples
            .entry(stream_id.to_owned())
            .or_default()
            .push(sample);
        if let Some(samples) = self.samples.get_mut(stream_id) {
            while samples.len() > self.window_size {
                samples.remove(0);
            }
            if let Some(latest) = samples.last() {
                self.state = TelemetryState::Available {
                    bitrate_kbps: latest.bitrate_kbps,
                    resolution: latest.resolution,
                    frame_rate: latest.frame_rate,
                    dropped_frames: latest.dropped_frames,
                    cache_state: latest.cache_state,
                };
            }
        }
    }

    pub fn get_samples(&self, stream_id: &str) -> Option<&[TelemetrySample]> {
        self.samples.get(stream_id).map(|s| s.as_slice())
    }

    pub fn get_state(&self) -> &TelemetryState {
        &self.state
    }

    pub fn handle_disconnect(&mut self, stream_id: &str) {
        if let Some(samples) = self.samples.get(stream_id) {
            if !samples.is_empty() {
                let last_age = self.samples.get(stream_id).and_then(|s| {
                    s.last().map(|sample| {
                        u64::try_from(sample.timestamp.elapsed().as_millis()).unwrap_or(u64::MAX)
                    })
                });
                self.state = TelemetryState::Stale {
                    age_ms: last_age.unwrap_or(0),
                    last_state: Some(Box::new(self.state.clone())),
                };
            } else {
                self.state = TelemetryState::Unavailable;
            }
        } else {
            self.state = TelemetryState::Unavailable;
        }
    }

    pub fn is_available(&self) -> bool {
        matches!(self.state, TelemetryState::Available { .. })
    }

    pub fn is_stale(&self) -> bool {
        matches!(self.state, TelemetryState::Stale { .. })
    }

    pub fn is_unavailable(&self) -> bool {
        matches!(self.state, TelemetryState::Unavailable)
    }
}

impl Default for StreamTelemetry {
    fn default() -> Self {
        Self::new(20)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn default_telemetry_has_window_size_20() {
        let tele = StreamTelemetry::default();
        assert_eq!(tele.window_size, 20);
        assert!(tele.is_unavailable());
    }

    #[test]
    fn record_sample_updates_state() {
        let mut tele = StreamTelemetry::new(20);
        let sample = TelemetrySample {
            timestamp: Instant::now(),
            bitrate_kbps: 5.2,
            resolution: (1920, 1080),
            frame_rate: 30.0,
            dropped_frames: 0,
            cache_state: CacheState::Fresh,
        };
        tele.record_sample("stream-1", sample);
        assert!(tele.is_available());
        assert_eq!(
            tele.get_state(),
            &TelemetryState::Available {
                bitrate_kbps: 5.2,
                resolution: (1920, 1080),
                frame_rate: 30.0,
                dropped_frames: 0,
                cache_state: CacheState::Fresh,
            }
        );
    }

    #[test]
    fn record_sample_trims_window() {
        let mut tele = StreamTelemetry::new(3);
        let now = Instant::now();
        for i in 0..5 {
            let sample = TelemetrySample {
                timestamp: now + std::time::Duration::from_millis(i * 100),
                bitrate_kbps: 5.0 + (i as f64) * 0.1,
                resolution: (1280, 720),
                frame_rate: 30.0,
                dropped_frames: i,
                cache_state: CacheState::Fresh,
            };
            tele.record_sample("stream-1", sample);
        }
        let samples = tele.get_samples("stream-1").unwrap();
        assert_eq!(samples.len(), 3);
    }

    #[test]
    fn get_samples_returns_none_for_unknown_stream() {
        let tele = StreamTelemetry::new(20);
        assert!(tele.get_samples("unknown-stream").is_none());
    }

    #[test]
    fn handle_disconnect_marks_stale() {
        let mut tele = StreamTelemetry::new(20);
        let sample = TelemetrySample {
            timestamp: Instant::now(),
            bitrate_kbps: 5.2,
            resolution: (1920, 1080),
            frame_rate: 30.0,
            dropped_frames: 0,
            cache_state: CacheState::Fresh,
        };
        tele.record_sample("stream-1", sample);
        assert!(tele.is_available());
        tele.handle_disconnect("stream-1");
        assert!(tele.is_stale());
    }

    #[test]
    fn handle_disconnect_unknown_stream_unavailable() {
        let mut tele = StreamTelemetry::new(20);
        tele.handle_disconnect("unknown-stream");
        assert!(tele.is_unavailable());
    }
}
