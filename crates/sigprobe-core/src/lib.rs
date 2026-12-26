pub mod cheetah;
pub mod jtag;
pub mod model;
pub mod renesas;
pub mod report;
pub mod simulator;
pub mod sysfs;

use crate::cheetah::run_cheetah_diagnostics;
use crate::jtag::{detect_openocd_version, run_jtag_diagnostics};
use crate::model::{
    BenchSnapshot, CheckSeverity, ConnectionState, FaultProfile, LogEntry, ProbeConfig, TargetKind,
};
use crate::renesas::run_renesas_diagnostics;
use crate::simulator::build_simulated_snapshot;
use crate::sysfs::{host_summary, scan_usb_devices, user_in_group};
use chrono::Utc;
use std::collections::HashMap;
use std::time::Instant;

pub struct BenchMonitor {
    hostname: String,
    kernel: String,
    openocd_version: Option<String>,
    user_in_plugdev: bool,
    user_in_dialout: bool,
    mode: FaultProfile,
    config: ProbeConfig,
    tick: u64,
    prev_connected: HashMap<TargetKind, bool>,
    connected_since: HashMap<TargetKind, Instant>,
    disconnect_flaps: HashMap<TargetKind, u32>,
    history_signal: HashMap<TargetKind, Vec<u8>>,
    history_voltage: HashMap<TargetKind, Vec<u32>>,
    logs: Vec<LogEntry>,
}

impl Default for BenchMonitor {
    fn default() -> Self {
        Self::new(FaultProfile::LiveHardware)
    }
}

impl BenchMonitor {
    pub fn new(mode: FaultProfile) -> Self {
        let (hostname, kernel) = host_summary();
        let openocd_version = detect_openocd_version();
        let user_in_plugdev = user_in_group("plugdev");
        let user_in_dialout = user_in_group("dialout");

        let mut monitor = Self {
            hostname,
            kernel,
            openocd_version,
            user_in_plugdev,
            user_in_dialout,
            mode,
            config: ProbeConfig::default(),
            tick: 0,
            prev_connected: HashMap::new(),
            connected_since: HashMap::new(),
            disconnect_flaps: HashMap::new(),
            history_signal: HashMap::new(),
            history_voltage: HashMap::new(),
            logs: Vec::new(),
        };
        monitor.push_log(
            CheckSeverity::Info,
            None,
            format!(
                "Engine started ({}) | OpenOCD: {}",
                mode.label(),
                monitor.openocd_version.as_deref().unwrap_or("not installed")
            ),
        );
        monitor
    }

    pub fn mode(&self) -> FaultProfile {
        self.mode
    }

    pub fn config(&self) -> &ProbeConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: ProbeConfig) {
        if self.config != config {
            self.push_log(
                CheckSeverity::Info,
                None,
                format!(
                    "Config updated: JTAG {} kHz | Cheetah max {} kHz | UART {} baud",
                    config.jtag_tck_khz, config.cheetah_max_khz, config.renesas_baud
                ),
            );
            self.config = config;
        }
    }

    pub fn set_mode(&mut self, mode: FaultProfile) {
        if self.mode != mode {
            self.mode = mode;
            self.tick = 0;
            self.history_signal.clear();
            self.history_voltage.clear();
            self.disconnect_flaps.clear();
            self.prev_connected.clear();
            self.connected_since.clear();
            self.push_log(
                CheckSeverity::Info,
                None,
                format!("Mode switched: {}", mode.label()),
            );
        }
    }

    pub fn reset_flaps(&mut self) {
        self.disconnect_flaps.clear();
        self.push_log(CheckSeverity::Info, None, "Flap counters reset.".into());
    }

    pub fn push_log(&mut self, level: CheckSeverity, target: Option<TargetKind>, message: String) {
        self.logs.push(LogEntry {
            timestamp: Utc::now(),
            level,
            target,
            message,
        });
        if self.logs.len() > 200 {
            let excess = self.logs.len() - 200;
            self.logs.drain(0..excess);
        }
    }

    fn update_connection_tracker(
        &mut self,
        kind: TargetKind,
        is_connected: bool,
        label: &str,
    ) -> (u32, u64) {
        let was_connected = self.prev_connected.get(&kind).copied();
        match (was_connected, is_connected) {
            (Some(true), false) => {
                *self.disconnect_flaps.entry(kind).or_insert(0) += 1;
                self.connected_since.remove(&kind);
                let flaps = self.disconnect_flaps[&kind];
                self.push_log(
                    CheckSeverity::Warn,
                    Some(kind),
                    format!("Disconnected: {label} (flaps: {flaps})"),
                );
            }
            (Some(false), true) | (None, true) => {
                self.connected_since.insert(kind, Instant::now());
                self.push_log(
                    CheckSeverity::Pass,
                    Some(kind),
                    format!("Connected: {label}"),
                );
            }
            _ => {}
        }
        self.prev_connected.insert(kind, is_connected);
        let flaps = self.disconnect_flaps.get(&kind).copied().unwrap_or(0);
        let uptime = self
            .connected_since
            .get(&kind)
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0);
        (flaps, uptime)
    }

    pub fn sample(&mut self, run_active_probe: bool) -> BenchSnapshot {
        self.tick = self.tick.wrapping_add(1);

        if self.mode.is_simulated() {
            if run_active_probe {
                self.push_log(
                    CheckSeverity::Info,
                    None,
                    format!("Active probe run ({})", self.mode.label()),
                );
            }

            let snap = build_simulated_snapshot(
                self.mode,
                &self.config,
                self.tick,
                self.hostname.clone(),
                self.kernel.clone(),
                self.openocd_version.clone(),
                self.user_in_plugdev,
                self.user_in_dialout,
                self.history_signal.get(&TargetKind::Jtag).map(Vec::as_slice).unwrap_or(&[]),
                self.history_voltage.get(&TargetKind::Jtag).map(Vec::as_slice).unwrap_or(&[]),
                self.history_signal.get(&TargetKind::Cheetah).map(Vec::as_slice).unwrap_or(&[]),
                self.history_voltage.get(&TargetKind::Cheetah).map(Vec::as_slice).unwrap_or(&[]),
                self.history_signal.get(&TargetKind::Renesas).map(Vec::as_slice).unwrap_or(&[]),
                self.history_voltage.get(&TargetKind::Renesas).map(Vec::as_slice).unwrap_or(&[]),
                self.logs.clone(),
            );

            self.history_signal.insert(TargetKind::Jtag, snap.jtag.history_signal.clone());
            self.history_voltage.insert(TargetKind::Jtag, snap.jtag.history_voltage_mv.clone());
            self.history_signal.insert(TargetKind::Cheetah, snap.cheetah.history_signal.clone());
            self.history_voltage.insert(TargetKind::Cheetah, snap.cheetah.history_voltage_mv.clone());
            self.history_signal.insert(TargetKind::Renesas, snap.renesas.history_signal.clone());
            self.history_voltage.insert(TargetKind::Renesas, snap.renesas.history_voltage_mv.clone());

            for t in [&snap.jtag, &snap.cheetah, &snap.renesas] {
                let present = t.state != ConnectionState::Disconnected;
                let _ = self.update_connection_tracker(t.kind, present, &t.adapter_name);
            }

            let mut out = snap;
            out.logs = self.logs.clone();
            return out;
        }

        let usb_devices = scan_usb_devices();

        let jtag_present = usb_devices.iter().any(|d| d.matched_target == Some(TargetKind::Jtag));
        let jtag_name = usb_devices
            .iter()
            .find(|d| d.matched_target == Some(TargetKind::Jtag))
            .map(|d| d.probe_label.clone())
            .unwrap_or_else(|| "JTAG Probe".into());
        let (jtag_flaps, jtag_uptime) =
            self.update_connection_tracker(TargetKind::Jtag, jtag_present, &jtag_name);

        let cheetah_present = usb_devices
            .iter()
            .any(|d| d.matched_target == Some(TargetKind::Cheetah));
        let cheetah_name = usb_devices
            .iter()
            .find(|d| d.matched_target == Some(TargetKind::Cheetah))
            .map(|d| d.probe_label.clone())
            .unwrap_or_else(|| "Cheetah SPI".into());
        let (cheetah_flaps, cheetah_uptime) =
            self.update_connection_tracker(TargetKind::Cheetah, cheetah_present, &cheetah_name);

        let renesas_present = usb_devices
            .iter()
            .any(|d| d.matched_target == Some(TargetKind::Renesas))
            || !sysfs::scan_all_serial_nodes().is_empty();
        let renesas_name = usb_devices
            .iter()
            .find(|d| d.matched_target == Some(TargetKind::Renesas))
            .map(|d| d.probe_label.clone())
            .unwrap_or_else(|| "Renesas Board".into());
        let (renesas_flaps, renesas_uptime) =
            self.update_connection_tracker(TargetKind::Renesas, renesas_present, &renesas_name);

        if run_active_probe {
            self.push_log(
                CheckSeverity::Info,
                None,
                format!(
                    "Active probe run (JTAG {} kHz, Cheetah <= {} kHz, UART {} baud)",
                    self.config.jtag_tck_khz,
                    self.config.cheetah_max_khz,
                    self.config.renesas_baud
                ),
            );
        }

        let jtag = run_jtag_diagnostics(
            &usb_devices,
            self.openocd_version.as_deref(),
            &self.config,
            run_active_probe,
            jtag_flaps,
            jtag_uptime,
            self.history_signal.get(&TargetKind::Jtag).map(Vec::as_slice).unwrap_or(&[]),
            self.history_voltage.get(&TargetKind::Jtag).map(Vec::as_slice).unwrap_or(&[]),
        );
        let cheetah = run_cheetah_diagnostics(
            &usb_devices,
            &self.config,
            run_active_probe,
            cheetah_flaps,
            cheetah_uptime,
            self.history_signal.get(&TargetKind::Cheetah).map(Vec::as_slice).unwrap_or(&[]),
            self.history_voltage.get(&TargetKind::Cheetah).map(Vec::as_slice).unwrap_or(&[]),
        );
        let renesas = run_renesas_diagnostics(
            &usb_devices,
            &self.config,
            self.user_in_dialout,
            renesas_flaps,
            renesas_uptime,
            self.history_signal.get(&TargetKind::Renesas).map(Vec::as_slice).unwrap_or(&[]),
            self.history_voltage.get(&TargetKind::Renesas).map(Vec::as_slice).unwrap_or(&[]),
        );

        self.history_signal.insert(TargetKind::Jtag, jtag.history_signal.clone());
        self.history_voltage.insert(TargetKind::Jtag, jtag.history_voltage_mv.clone());
        self.history_signal.insert(TargetKind::Cheetah, cheetah.history_signal.clone());
        self.history_voltage.insert(TargetKind::Cheetah, cheetah.history_voltage_mv.clone());
        self.history_signal.insert(TargetKind::Renesas, renesas.history_signal.clone());
        self.history_voltage.insert(TargetKind::Renesas, renesas.history_voltage_mv.clone());

        BenchSnapshot {
            mode: self.mode,
            config: self.config.clone(),
            hostname: self.hostname.clone(),
            kernel: self.kernel.clone(),
            openocd_version: self.openocd_version.clone(),
            user_in_plugdev: self.user_in_plugdev,
            user_in_dialout: self.user_in_dialout,
            all_usb_devices: usb_devices,
            jtag,
            cheetah,
            renesas,
            logs: self.logs.clone(),
            captured_at: Utc::now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulated_nominal_snapshot_passes_all_targets() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimNominal);
        let snap = monitor.sample(true);
        assert_eq!(snap.jtag.state, ConnectionState::Connected);
        assert_eq!(snap.cheetah.state, ConnectionState::Connected);
        assert_eq!(snap.renesas.state, ConnectionState::Connected);
        assert!(snap.overall_health_pct() >= 90);
        assert_eq!(snap.jtag.jtag_taps.len(), 2);
        assert!(
            snap.cheetah
                .cheetah_flash_jedec
                .as_deref()
                .unwrap_or("")
                .contains("Winbond")
        );
    }

    #[test]
    fn lowering_jtag_tck_mitigates_weak_clock_fault() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimWeakJtagClock);
        let degraded = monitor.sample(true);
        assert_eq!(degraded.jtag.state, ConnectionState::Degraded);

        monitor.set_config(ProbeConfig {
            jtag_tck_khz: 500,
            ..ProbeConfig::default()
        });
        let mitigated = monitor.sample(true);
        assert_eq!(mitigated.jtag.state, ConnectionState::Connected);
        assert!(mitigated.jtag.metrics.signal_strength_pct >= 80);
    }

    #[test]
    fn simulated_faults_degrade_exact_target() {
        let mut m1 = BenchMonitor::new(FaultProfile::SimFloatingVtref);
        let s1 = m1.sample(true);
        assert_eq!(s1.jtag.state, ConnectionState::Degraded);
        assert!(s1.jtag.metrics.signal_strength_pct < 30);

        let mut m2 = BenchMonitor::new(FaultProfile::SimCheetahMisoStuck);
        let s2 = m2.sample(true);
        assert_eq!(s2.cheetah.state, ConnectionState::Degraded);
        assert!(s2.cheetah.cheetah_flash_jedec.is_none());

        let mut m3 = BenchMonitor::new(FaultProfile::SimRenesasUartErrors);
        let s3 = m3.sample(true);
        assert_eq!(s3.renesas.state, ConnectionState::Degraded);
        assert!(s3.renesas.uart.unwrap().framing_errors > 0);
    }

    #[test]
    fn report_exports_valid_json_and_markdown() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimNominal);
        let snap = monitor.sample(true);
        let json = report::export_json(&snap).expect("json export");
        assert!(json.contains("\"jtag\""));
        assert!(json.contains("\"cheetah\""));
        assert!(json.contains("\"renesas\""));
        let md = report::export_markdown(&snap);
        assert!(md.contains("# SigProbe Hardware Diagnostic Report"));
        assert!(md.contains("Winbond"));
    }
}
