use crate::model::{BenchSnapshot, ConnectionState, JtagTapDevice, TargetKind, TargetSnapshot};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineDevice {
    pub device_id: String,
    pub label: String,
    pub kind: TargetKind,
    pub state: ConnectionState,
    pub signal_strength_pct: u8,
    pub vtarget_mv: Option<u32>,
    pub max_stable_khz: Option<u32>,
    pub tap_idcodes: Vec<u32>,
    pub flash_jedec: Option<String>,
    pub uart_errors: u32,
    pub unhealthy_pins: Vec<String>,
}

impl BaselineDevice {
    fn from_target(t: &TargetSnapshot) -> Self {
        let uart_errors = t
            .uart
            .as_ref()
            .map(|u| u.framing_errors + u.parity_errors + u.overrun_errors)
            .unwrap_or(0);
        let unhealthy_pins = t
            .pins
            .iter()
            .filter(|p| !p.healthy)
            .map(|p| format!("P{} {}", p.pin_number, p.name))
            .collect();
        Self {
            device_id: t.device_id.clone(),
            label: t.display_label(),
            kind: t.kind,
            state: t.state,
            signal_strength_pct: t.metrics.signal_strength_pct,
            vtarget_mv: t.metrics.vtarget_mv,
            max_stable_khz: t.metrics.max_stable_khz,
            tap_idcodes: t
                .jtag_taps
                .iter()
                .map(|d: &JtagTapDevice| d.idcode)
                .collect(),
            flash_jedec: t.cheetah_flash_jedec.clone(),
            uart_errors,
            unhealthy_pins,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldenBaseline {
    pub name: String,
    pub captured_at: DateTime<Utc>,
    pub devices: Vec<BaselineDevice>,
}

impl GoldenBaseline {
    pub fn capture(name: impl Into<String>, snap: &BenchSnapshot) -> Self {
        let devices = snap
            .devices
            .iter()
            .filter(|d| d.state.is_present())
            .map(BaselineDevice::from_target)
            .collect();
        Self {
            name: name.into(),
            captured_at: Utc::now(),
            devices,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffVerdict {
    Match,
    Improved,
    Regressed,
    Missing,
    Added,
}

impl DiffVerdict {
    pub fn label(self) -> &'static str {
        match self {
            Self::Match => "MATCH",
            Self::Improved => "IMPROVED",
            Self::Regressed => "REGRESSED",
            Self::Missing => "MISSING",
            Self::Added => "NEW",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceDiffEntry {
    pub device_id: String,
    pub label: String,
    pub kind: TargetKind,
    pub verdict: DiffVerdict,
    pub signal_delta: i16,
    pub voltage_delta_mv: Option<i32>,
    pub clock_delta_khz: Option<i32>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineDiffReport {
    pub baseline_name: String,
    pub baseline_time: DateTime<Utc>,
    pub compared_at: DateTime<Utc>,
    pub entries: Vec<DeviceDiffEntry>,
}

impl BaselineDiffReport {
    pub fn has_regressions(&self) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(e.verdict, DiffVerdict::Regressed | DiffVerdict::Missing))
    }
}

pub fn compare_against_baseline(
    baseline: &GoldenBaseline,
    current: &BenchSnapshot,
) -> BaselineDiffReport {
    let cur_map: HashMap<&str, &TargetSnapshot> = current
        .devices
        .iter()
        .filter(|d| d.state.is_present())
        .map(|d| (d.device_id.as_str(), d))
        .collect();
    let base_map: HashMap<&str, &BaselineDevice> = baseline
        .devices
        .iter()
        .map(|d| (d.device_id.as_str(), d))
        .collect();

    let mut entries = Vec::new();

    for b in &baseline.devices {
        match cur_map.get(b.device_id.as_str()) {
            None => {
                entries.push(DeviceDiffEntry {
                    device_id: b.device_id.clone(),
                    label: b.label.clone(),
                    kind: b.kind,
                    verdict: DiffVerdict::Missing,
                    signal_delta: -i16::from(b.signal_strength_pct),
                    voltage_delta_mv: None,
                    clock_delta_khz: None,
                    notes: vec![
                        "Device present in golden baseline is currently disconnected.".into(),
                    ],
                });
            }
            Some(cur) => {
                let c = BaselineDevice::from_target(cur);
                let sig_delta = i16::from(c.signal_strength_pct) - i16::from(b.signal_strength_pct);
                let volt_delta = match (c.vtarget_mv, b.vtarget_mv) {
                    (Some(cv), Some(bv)) => Some(cv as i32 - bv as i32),
                    _ => None,
                };
                let clk_delta = match (c.max_stable_khz, b.max_stable_khz) {
                    (Some(cc), Some(bc)) => Some(cc as i32 - bc as i32),
                    _ => None,
                };

                let mut notes = Vec::new();
                let mut regressed = false;
                let mut improved = false;

                if sig_delta <= -8 {
                    regressed = true;
                    notes.push(format!(
                        "Signal dropped by {}% ({}% -> {}%)",
                        -sig_delta, b.signal_strength_pct, c.signal_strength_pct
                    ));
                } else if sig_delta >= 8 {
                    improved = true;
                    notes.push(format!("Signal improved by +{sig_delta}%"));
                }

                if let Some(dv) = volt_delta
                    && dv.abs() >= 150
                {
                    regressed = true;
                    notes.push(format!("Target rail shifted by {dv:+} mV"));
                }

                if let Some(dc) = clk_delta
                    && dc < 0
                {
                    regressed = true;
                    notes.push(format!("Max clean clock dropped by {} kHz", -dc));
                }

                if b.tap_idcodes != c.tap_idcodes {
                    regressed = true;
                    notes.push(format!(
                        "JTAG TAP chain changed ({} -> {} TAPs)",
                        b.tap_idcodes.len(),
                        c.tap_idcodes.len()
                    ));
                }

                if b.flash_jedec != c.flash_jedec {
                    regressed = true;
                    notes.push(format!(
                        "SPI Flash JEDEC changed ({} -> {})",
                        b.flash_jedec.as_deref().unwrap_or("none"),
                        c.flash_jedec.as_deref().unwrap_or("none")
                    ));
                }

                if c.uart_errors > b.uart_errors {
                    regressed = true;
                    notes.push(format!(
                        "UART errors increased (+{})",
                        c.uart_errors - b.uart_errors
                    ));
                }

                if c.unhealthy_pins.len() > b.unhealthy_pins.len() {
                    regressed = true;
                    notes.push(format!("Pin faults: {}", c.unhealthy_pins.join(", ")));
                }

                if notes.is_empty() {
                    notes.push("Within tolerance of golden baseline.".into());
                }

                let verdict = if regressed {
                    DiffVerdict::Regressed
                } else if improved {
                    DiffVerdict::Improved
                } else {
                    DiffVerdict::Match
                };

                entries.push(DeviceDiffEntry {
                    device_id: b.device_id.clone(),
                    label: c.label,
                    kind: b.kind,
                    verdict,
                    signal_delta: sig_delta,
                    voltage_delta_mv: volt_delta,
                    clock_delta_khz: clk_delta,
                    notes,
                });
            }
        }
    }

    for cur in current.devices.iter().filter(|d| d.state.is_present()) {
        if !base_map.contains_key(cur.device_id.as_str()) {
            entries.push(DeviceDiffEntry {
                device_id: cur.device_id.clone(),
                label: cur.display_label(),
                kind: cur.kind,
                verdict: DiffVerdict::Added,
                signal_delta: i16::from(cur.metrics.signal_strength_pct),
                voltage_delta_mv: None,
                clock_delta_khz: None,
                notes: vec!["New device not present in golden baseline.".into()],
            });
        }
    }

    BaselineDiffReport {
        baseline_name: baseline.name.clone(),
        baseline_time: baseline.captured_at,
        compared_at: Utc::now(),
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BenchMonitor;
    use crate::model::FaultProfile;

    #[test]
    fn baseline_diff_detects_regressions_and_matches() {
        let mut m_good = BenchMonitor::new(FaultProfile::SimNominal);
        let good_snap = m_good.sample(true);
        let baseline = GoldenBaseline::capture("Lab Golden", &good_snap);

        let same_diff = compare_against_baseline(&baseline, &good_snap);
        assert!(!same_diff.has_regressions());
        assert_eq!(same_diff.entries.len(), 3);

        let mut m_bad = BenchMonitor::new(FaultProfile::SimFloatingVtref);
        let bad_snap = m_bad.sample(true);
        let bad_diff = compare_against_baseline(&baseline, &bad_snap);
        assert!(bad_diff.has_regressions());
        let jtag_entry = bad_diff
            .entries
            .iter()
            .find(|e| e.kind == TargetKind::Jtag)
            .expect("jtag diff entry");
        assert_eq!(jtag_entry.verdict, DiffVerdict::Regressed);
        assert!(jtag_entry.signal_delta < -50);
    }
}
