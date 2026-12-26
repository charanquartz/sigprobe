use crate::model::{ConnectionState, DeviceSoakStats, SoakStatus, TargetKind, TargetSnapshot};
use chrono::{DateTime, Utc};
use std::collections::HashMap;

struct DeviceAccum {
    label: String,
    kind: TargetKind,
    cycles: u32,
    pass_cycles: u32,
    degraded_cycles: u32,
    fail_cycles: u32,
    min_signal: u8,
    max_signal: u8,
    sum_signal: u64,
    latencies: Vec<f64>,
    max_flaps: u32,
}

#[derive(Default)]
pub struct SoakRunner {
    running: bool,
    target_cycles: u32,
    completed_cycles: u32,
    started_at: Option<DateTime<Utc>>,
    accum: HashMap<String, DeviceAccum>,
    order: Vec<String>,
}

impl SoakRunner {
    pub fn start(&mut self, target_cycles: u32) {
        self.running = true;
        self.target_cycles = target_cycles;
        self.completed_cycles = 0;
        self.started_at = Some(Utc::now());
        self.accum.clear();
        self.order.clear();
    }

    pub fn stop(&mut self) {
        self.running = false;
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn record_cycle(&mut self, devices: &[TargetSnapshot]) {
        if !self.running {
            return;
        }
        self.completed_cycles = self.completed_cycles.saturating_add(1);

        for d in devices {
            let entry = self.accum.entry(d.device_id.clone()).or_insert_with(|| {
                self.order.push(d.device_id.clone());
                DeviceAccum {
                    label: d.display_label(),
                    kind: d.kind,
                    cycles: 0,
                    pass_cycles: 0,
                    degraded_cycles: 0,
                    fail_cycles: 0,
                    min_signal: u8::MAX,
                    max_signal: 0,
                    sum_signal: 0,
                    latencies: Vec::new(),
                    max_flaps: 0,
                }
            });

            entry.label = d.display_label();
            entry.cycles += 1;
            match d.state {
                ConnectionState::Connected => entry.pass_cycles += 1,
                ConnectionState::Degraded | ConnectionState::PermissionDenied => {
                    entry.degraded_cycles += 1;
                }
                ConnectionState::Disconnected => entry.fail_cycles += 1,
            }

            let sig = d.metrics.signal_strength_pct;
            entry.min_signal = entry.min_signal.min(sig);
            entry.max_signal = entry.max_signal.max(sig);
            entry.sum_signal += u64::from(sig);
            entry.max_flaps = entry.max_flaps.max(d.metrics.disconnect_flaps);
            if let Some(lat) = d.metrics.latency_ms {
                entry.latencies.push(lat);
                if entry.latencies.len() > 500 {
                    entry.latencies.remove(0);
                }
            }
        }

        if self.target_cycles > 0 && self.completed_cycles >= self.target_cycles {
            self.running = false;
        }
    }

    pub fn status(&self) -> SoakStatus {
        let devices = self
            .order
            .iter()
            .filter_map(|id| self.accum.get(id).map(|a| (id, a)))
            .map(|(id, a)| {
                let avg = if a.cycles > 0 {
                    a.sum_signal as f64 / f64::from(a.cycles)
                } else {
                    0.0
                };
                let p95 = percentile_95(&a.latencies);
                DeviceSoakStats {
                    device_id: id.clone(),
                    label: a.label.clone(),
                    kind: a.kind,
                    cycles: a.cycles,
                    pass_cycles: a.pass_cycles,
                    degraded_cycles: a.degraded_cycles,
                    fail_cycles: a.fail_cycles,
                    min_signal: if a.min_signal == u8::MAX {
                        0
                    } else {
                        a.min_signal
                    },
                    max_signal: a.max_signal,
                    avg_signal: avg,
                    p95_latency_ms: p95,
                    max_flaps: a.max_flaps,
                }
            })
            .collect();

        SoakStatus {
            running: self.running,
            target_cycles: self.target_cycles,
            completed_cycles: self.completed_cycles,
            started_at: self.started_at,
            devices,
        }
    }
}

pub fn percentile_95(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let idx = (((sorted.len() - 1) as f64) * 0.95).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BenchMonitor;
    use crate::model::FaultProfile;

    #[test]
    fn soak_runner_completes_fixed_cycles_across_six_devices() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimMultiBoardFleet);
        let mut soak = SoakRunner::default();
        soak.start(5);
        for _ in 0..5 {
            let snap = monitor.sample(true);
            soak.record_cycle(&snap.devices);
        }
        let st = soak.status();
        assert!(!st.running);
        assert_eq!(st.completed_cycles, 5);
        assert_eq!(st.devices.len(), 6);
        assert!(st.devices.iter().all(|d| d.cycles == 5));
    }

    #[test]
    fn percentile_95_calculates_expected_tail() {
        let vals: Vec<f64> = (1..=20).map(f64::from).collect();
        assert!((percentile_95(&vals) - 19.0).abs() <= 1.0);
        assert_eq!(percentile_95(&[]), 0.0);
    }
}
