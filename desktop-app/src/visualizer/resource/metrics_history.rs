use bevy::prelude::Resource;
use std::{
    collections::{HashMap, VecDeque},
    time::SystemTime,
};
use uuid::Uuid;

const MAX_SAMPLES: usize = 120;

/// A sample contains only values successfully returned by the monitored server.
#[derive(Clone, Debug)]
pub struct Sample {
    pub at: SystemTime,
    pub cpu: f32,
    pub ram: f32,
    pub disk: f32,
    segment: u64,
}

impl Sample {
    pub fn same_segment(&self, other: &Self) -> bool {
        self.segment == other.segment
    }
}

#[derive(Default)]
struct History {
    samples: VecDeque<Sample>,
    segment: u64,
    current: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum Metric {
    Cpu,
    Ram,
    Disk,
}
impl Metric {
    fn value(self, sample: &Sample) -> f32 {
        match self {
            Self::Cpu => sample.cpu,
            Self::Ram => sample.ram,
            Self::Disk => sample.disk,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertState {
    Unavailable,
    Normal,
    Pending { consecutive: usize, required: usize },
    Alert,
}

/// Settings and samples last only for this application run, and are shared across servers.
#[derive(Resource)]
pub struct MetricsHistory {
    histories: HashMap<Uuid, History>,
    pub cpu_threshold: f32,
    pub ram_threshold: f32,
    pub disk_threshold: f32,
    pub minimum_samples: usize,
}

impl Default for MetricsHistory {
    fn default() -> Self {
        Self {
            histories: HashMap::new(),
            cpu_threshold: 0.85,
            ram_threshold: 0.85,
            disk_threshold: 0.90,
            minimum_samples: 3,
        }
    }
}

impl MetricsHistory {
    /// Record a successful reading (fractions in 0..=1). Invalid data breaks
    /// continuity rather than creating a fake value or a false alert.
    pub fn record(&mut self, uuid: Uuid, cpu: f32, ram: f32, disk: f32) -> bool {
        if ![cpu, ram, disk]
            .iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
        {
            self.mark_gap(uuid);
            return false;
        }
        let history = self.histories.entry(uuid).or_default();
        history.samples.push_back(Sample {
            at: SystemTime::now(),
            cpu,
            ram,
            disk,
            segment: history.segment,
        });
        if history.samples.len() > MAX_SAMPLES {
            history.samples.pop_front();
        }
        history.current = true;
        true
    }

    /// Call on failed reads so alerts cannot span missing observations.
    pub fn mark_gap(&mut self, uuid: Uuid) {
        let history = self.histories.entry(uuid).or_default();
        if history.current {
            history.segment = history.segment.wrapping_add(1);
        }
        history.current = false;
    }

    pub fn samples(&self, uuid: Uuid) -> impl Iterator<Item = &Sample> {
        self.histories
            .get(&uuid)
            .into_iter()
            .flat_map(|history| history.samples.iter())
    }

    pub fn alert(&self, uuid: Uuid, metric: Metric) -> AlertState {
        let Some(history) = self.histories.get(&uuid) else {
            return AlertState::Unavailable;
        };
        if !history.current {
            return AlertState::Unavailable;
        }
        let threshold = match metric {
            Metric::Cpu => self.cpu_threshold,
            Metric::Ram => self.ram_threshold,
            Metric::Disk => self.disk_threshold,
        };
        let Some(last) = history.samples.back() else {
            return AlertState::Unavailable;
        };
        if metric.value(last) < threshold {
            return AlertState::Normal;
        }
        let consecutive = history
            .samples
            .iter()
            .rev()
            .take_while(|sample| {
                sample.segment == last.segment && metric.value(sample) >= threshold
            })
            .count();
        let required = self.minimum_samples.clamp(1, MAX_SAMPLES);
        if consecutive >= required {
            AlertState::Alert
        } else {
            AlertState::Pending {
                consecutive,
                required,
            }
        }
    }

    /// Clear when changing sessions so reused UUIDs cannot inherit stale readings.
    pub fn clear(&mut self) {
        self.histories.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_requires_consecutive_samples_and_recovers() {
        let id = Uuid::new_v4();
        let mut h = MetricsHistory::default();
        assert_eq!(h.alert(id, Metric::Cpu), AlertState::Unavailable);
        h.record(id, 0.9, 0.2, 0.2);
        h.record(id, 0.95, 0.2, 0.2);
        assert_eq!(
            h.alert(id, Metric::Cpu),
            AlertState::Pending {
                consecutive: 2,
                required: 3
            }
        );
        h.record(id, 0.9, 0.2, 0.2);
        assert_eq!(h.alert(id, Metric::Cpu), AlertState::Alert);
        h.record(id, 0.1, 0.2, 0.2);
        assert_eq!(h.alert(id, Metric::Cpu), AlertState::Normal);
    }

    #[test]
    fn failure_and_invalid_values_break_continuity_without_faking_samples() {
        let id = Uuid::new_v4();
        let mut h = MetricsHistory::default();
        h.minimum_samples = 2;
        h.record(id, 0.9, 0.2, 0.2);
        h.mark_gap(id);
        assert_eq!(h.alert(id, Metric::Cpu), AlertState::Unavailable);
        h.record(id, 0.9, 0.2, 0.2);
        assert_eq!(
            h.alert(id, Metric::Cpu),
            AlertState::Pending {
                consecutive: 1,
                required: 2
            }
        );
        assert!(!h.record(id, f32::NAN, 0.0, 0.0));
        assert_eq!(h.samples(id).count(), 2);
        assert_eq!(h.alert(id, Metric::Cpu), AlertState::Unavailable);
        assert!(
            !h.samples(id)
                .next()
                .unwrap()
                .same_segment(h.samples(id).last().unwrap())
        );
    }

    #[test]
    fn history_is_bounded_and_isolated_by_server() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut h = MetricsHistory::default();
        for _ in 0..130 {
            h.record(a, 0.3, 0.4, 0.5);
        }
        h.record(b, 0.7, 0.8, 0.9);
        assert_eq!(h.samples(a).count(), 120);
        assert_eq!(h.samples(b).count(), 1);
        h.clear();
        assert_eq!(h.samples(a).count(), 0);
    }
}
