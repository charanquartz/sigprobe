pub mod baseline;
pub mod cheetah;
pub mod config;
pub mod flasher;
pub mod jtag;
pub mod mcp;
pub mod mcp_http;
pub mod model;
pub mod renesas;
pub mod report;
pub mod simulator;
pub mod soak;
pub mod sysfs;

use crate::cheetah::run_all_cheetah_diagnostics;
use crate::jtag::{detect_openocd_version, run_all_jtag_diagnostics};
use crate::model::{
    BenchSnapshot, CheckSeverity, CustomUsbRule, FaultProfile, LogEntry, ProbeConfig, TargetKind,
    TargetSnapshot,
};
use crate::renesas::run_all_renesas_diagnostics;
use crate::simulator::build_simulated_snapshot;
use crate::soak::SoakRunner;
use crate::sysfs::{host_summary, scan_usb_devices, user_in_group};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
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
    prev_connected: HashMap<String, bool>,
    connected_since: HashMap<String, Instant>,
    disconnect_flaps: HashMap<String, u32>,
    history_signal: HashMap<String, Vec<u8>>,
    history_voltage: HashMap<String, Vec<u32>>,
    soak: SoakRunner,
    logs: Vec<LogEntry>,
}

impl Default for BenchMonitor {
    fn default() -> Self {
        Self::new(FaultProfile::LiveHardware)
    }
}

impl BenchMonitor {
    pub fn new(mode: FaultProfile) -> Self {
        Self::with_config(mode, ProbeConfig::default())
    }

    pub fn with_config(mode: FaultProfile, config: ProbeConfig) -> Self {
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
            config,
            tick: 0,
            prev_connected: HashMap::new(),
            connected_since: HashMap::new(),
            disconnect_flaps: HashMap::new(),
            history_signal: HashMap::new(),
            history_voltage: HashMap::new(),
            soak: SoakRunner::default(),
            logs: Vec::new(),
        };
        monitor.push_log(
            CheckSeverity::Info,
            None,
            None,
            format!(
                "Engine started ({}) | OpenOCD: {}",
                mode.label(),
                monitor
                    .openocd_version
                    .as_deref()
                    .unwrap_or("not installed")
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
                None,
                format!(
                    "Config updated: {} {} kHz | Cheetah M{} <= {} kHz | {} {} baud",
                    config.jtag_transport.label(),
                    config.jtag_tck_khz,
                    config.cheetah_spi_mode,
                    config.cheetah_max_khz,
                    config.renesas_family.label(),
                    config.renesas_baud
                ),
            );
            self.config = config;
            self.prune_logs();
        }
    }

    pub fn set_device_alias(&mut self, device_id: &str, alias: Option<String>) {
        let clean = alias
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        match clean {
            Some(name) => {
                self.config
                    .device_aliases
                    .insert(device_id.to_string(), name.clone());
                self.push_log(
                    CheckSeverity::Info,
                    None,
                    Some(device_id.to_string()),
                    format!("Device alias set to `{name}`."),
                );
            }
            None => {
                self.config.device_aliases.remove(device_id);
                self.push_log(
                    CheckSeverity::Info,
                    None,
                    Some(device_id.to_string()),
                    "Device alias cleared.".into(),
                );
            }
        }
    }

    pub fn add_custom_usb_rule(&mut self, rule: CustomUsbRule) {
        self.push_log(
            CheckSeverity::Info,
            Some(rule.target),
            None,
            format!(
                "Added custom USB rule {} -> {} ({})",
                rule.vid_pid_display(),
                rule.target.short_name(),
                rule.label
            ),
        );
        self.config
            .custom_usb_rules
            .retain(|r| !(r.vid == rule.vid && r.pid == rule.pid));
        self.config.custom_usb_rules.push(rule);
    }

    pub fn remove_custom_usb_rule(&mut self, index: usize) {
        if index < self.config.custom_usb_rules.len() {
            let removed = self.config.custom_usb_rules.remove(index);
            self.push_log(
                CheckSeverity::Info,
                Some(removed.target),
                None,
                format!("Removed custom USB rule {}.", removed.vid_pid_display()),
            );
        }
    }

    pub fn start_soak(&mut self, cycles: u32) {
        self.soak.start(cycles);
        self.push_log(
            CheckSeverity::Info,
            None,
            None,
            if cycles == 0 {
                "Continuous multi-device soak test started.".into()
            } else {
                format!("Soak stress test started ({cycles} cycles).")
            },
        );
    }

    pub fn stop_soak(&mut self) {
        if self.soak.is_running() {
            self.soak.stop();
            self.push_log(CheckSeverity::Info, None, None, "Soak test stopped.".into());
        }
    }

    pub fn soak_running(&self) -> bool {
        self.soak.is_running()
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
            self.soak.stop();
            self.push_log(
                CheckSeverity::Info,
                None,
                None,
                format!("Mode switched: {}", mode.label()),
            );
        }
    }

    pub fn reset_flaps(&mut self) {
        self.disconnect_flaps.clear();
        self.push_log(
            CheckSeverity::Info,
            None,
            None,
            "Flap counters reset.".into(),
        );
    }

    pub fn clear_logs(&mut self) {
        self.logs.clear();
    }

    pub fn logs(&self) -> &[LogEntry] {
        &self.logs
    }

    pub fn prune_logs(&mut self) -> usize {
        let before = self.logs.len();
        let max_age_secs = self.config.session_log_max_age_secs;
        if max_age_secs > 0 {
            let cutoff = Utc::now() - chrono::Duration::seconds(max_age_secs as i64);
            self.logs.retain(|e| e.timestamp >= cutoff);
        }
        let max_entries = self.config.session_log_max_entries.clamp(25, 10_000);
        if self.logs.len() > max_entries {
            let excess = self.logs.len() - max_entries;
            self.logs.drain(0..excess);
        }
        before.saturating_sub(self.logs.len())
    }

    pub fn push_log(
        &mut self,
        level: CheckSeverity,
        target: Option<TargetKind>,
        device_id: Option<String>,
        message: String,
    ) {
        self.logs.push(LogEntry {
            timestamp: Utc::now(),
            level,
            target,
            device_id,
            message,
        });
        self.prune_logs();
    }

    fn update_connection_tracker(
        &mut self,
        device_id: &str,
        kind: TargetKind,
        is_connected: bool,
        label: &str,
    ) -> (u32, u64) {
        let was_connected = self.prev_connected.get(device_id).copied();
        match (was_connected, is_connected) {
            (Some(true), false) => {
                *self
                    .disconnect_flaps
                    .entry(device_id.to_string())
                    .or_insert(0) += 1;
                self.connected_since.remove(device_id);
                let flaps = self.disconnect_flaps[device_id];
                self.push_log(
                    CheckSeverity::Warn,
                    Some(kind),
                    Some(device_id.to_string()),
                    format!("Disconnected: {label} (flaps: {flaps})"),
                );
            }
            (Some(false), true) | (None, true) => {
                self.connected_since
                    .insert(device_id.to_string(), Instant::now());
                self.push_log(
                    CheckSeverity::Pass,
                    Some(kind),
                    Some(device_id.to_string()),
                    format!("Connected: {label}"),
                );
            }
            _ => {}
        }
        self.prev_connected
            .insert(device_id.to_string(), is_connected);
        let flaps = self.disconnect_flaps.get(device_id).copied().unwrap_or(0);
        let uptime = self
            .connected_since
            .get(device_id)
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0);
        (flaps, uptime)
    }

    pub fn sample(&mut self, run_active_probe: bool) -> BenchSnapshot {
        let start = Instant::now();
        self.tick = self.tick.wrapping_add(1);

        if self.mode.is_simulated() {
            if run_active_probe {
                self.push_log(
                    CheckSeverity::Info,
                    None,
                    None,
                    format!("Active probe run ({})", self.mode.label()),
                );
            }

            let mut snap = build_simulated_snapshot(
                self.mode,
                &self.config,
                self.tick,
                self.hostname.clone(),
                self.kernel.clone(),
                self.openocd_version.clone(),
                self.user_in_plugdev,
                self.user_in_dialout,
                &self.history_signal,
                &self.history_voltage,
                self.soak.status(),
                self.logs.clone(),
                start.elapsed().as_millis().max(1) as u64,
            );

            for d in &snap.devices {
                self.history_signal
                    .insert(d.device_id.clone(), d.history_signal.clone());
                self.history_voltage
                    .insert(d.device_id.clone(), d.history_voltage_mv.clone());
                let present = d.state.is_present();
                let _ = self.update_connection_tracker(
                    &d.device_id,
                    d.kind,
                    present,
                    &d.display_label(),
                );
            }

            self.soak.record_cycle(&snap.devices);
            snap.soak = self.soak.status();
            snap.logs = self.logs.clone();
            snap.poll_duration_ms = start.elapsed().as_millis().max(1) as u64;
            return snap;
        }

        let usb_devices = scan_usb_devices(&self.config.custom_usb_rules);

        // Track connection attach/detach transitions across all detected device IDs
        let mut active_ids: HashSet<String> = HashSet::new();
        let mut uptime_map: HashMap<String, u64> = HashMap::new();

        for dev in &usb_devices {
            if let Some(kind) = dev.matched_target {
                let prefix = match kind {
                    TargetKind::Jtag => "jtag",
                    TargetKind::Cheetah => "cheetah",
                    TargetKind::Renesas => "renesas",
                };
                let id = dev.stable_id(prefix);
                active_ids.insert(id.clone());
                let (_, up) = self.update_connection_tracker(&id, kind, true, &dev.probe_label);
                uptime_map.insert(id, up);
            }
        }

        // Mark previously connected live IDs that disappeared as disconnected
        let prev_live: Vec<String> = self
            .prev_connected
            .iter()
            .filter_map(|(id, &was)| {
                if was && !active_ids.contains(id) {
                    Some(id.clone())
                } else {
                    None
                }
            })
            .collect();
        for missing_id in prev_live {
            let kind = if missing_id.starts_with("jtag:") {
                TargetKind::Jtag
            } else if missing_id.starts_with("cheetah:") {
                TargetKind::Cheetah
            } else {
                TargetKind::Renesas
            };
            let _ = self.update_connection_tracker(&missing_id, kind, false, &missing_id);
        }

        if run_active_probe {
            self.push_log(
                CheckSeverity::Info,
                None,
                None,
                format!(
                    "Active probe run ({} {} kHz, Cheetah <= {} kHz, UART {} baud)",
                    self.config.jtag_transport.label(),
                    self.config.jtag_tck_khz,
                    self.config.cheetah_max_khz,
                    self.config.renesas_baud
                ),
            );
        }

        let jtag_list = run_all_jtag_diagnostics(
            &usb_devices,
            self.openocd_version.as_deref(),
            &self.config,
            run_active_probe,
            &self.disconnect_flaps,
            &uptime_map,
            &self.history_signal,
            &self.history_voltage,
        );
        let cheetah_list = run_all_cheetah_diagnostics(
            &usb_devices,
            &self.config,
            run_active_probe,
            &self.disconnect_flaps,
            &uptime_map,
            &self.history_signal,
            &self.history_voltage,
        );
        let renesas_list = run_all_renesas_diagnostics(
            &usb_devices,
            &self.config,
            self.user_in_dialout,
            &self.disconnect_flaps,
            &uptime_map,
            &self.history_signal,
            &self.history_voltage,
        );

        let jtag = jtag_list[0].clone();
        let cheetah = cheetah_list[0].clone();
        let renesas = renesas_list[0].clone();

        let mut devices: Vec<TargetSnapshot> = Vec::new();
        devices.extend(jtag_list);
        devices.extend(cheetah_list);
        devices.extend(renesas_list);

        for d in &devices {
            self.history_signal
                .insert(d.device_id.clone(), d.history_signal.clone());
            self.history_voltage
                .insert(d.device_id.clone(), d.history_voltage_mv.clone());
        }

        self.soak.record_cycle(&devices);

        BenchSnapshot {
            mode: self.mode,
            config: self.config.clone(),
            hostname: self.hostname.clone(),
            kernel: self.kernel.clone(),
            openocd_version: self.openocd_version.clone(),
            user_in_plugdev: self.user_in_plugdev,
            user_in_dialout: self.user_in_dialout,
            all_usb_devices: usb_devices,
            devices,
            jtag,
            cheetah,
            renesas,
            soak: self.soak.status(),
            logs: self.logs.clone(),
            poll_duration_ms: start.elapsed().as_millis().max(1) as u64,
            captured_at: Utc::now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ConnectionState, JtagHeaderLayout, RenesasFamily};

    #[test]
    fn simulated_multi_board_fleet_supports_six_simultaneous_devices() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimMultiBoardFleet);
        let snap = monitor.sample(true);
        assert_eq!(snap.devices.len(), 6);
        assert_eq!(snap.connected_count(), 6);
        assert_eq!(snap.devices_of(TargetKind::Jtag).len(), 2);
        assert_eq!(snap.devices_of(TargetKind::Cheetah).len(), 2);
        assert_eq!(snap.devices_of(TargetKind::Renesas).len(), 2);
        assert!(snap.overall_health_pct() >= 85);
    }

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
        assert!(snap.cheetah.cheetah_flash.is_some());
    }

    #[test]
    fn device_aliases_and_custom_usb_rules_update_snapshots() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimMultiBoardFleet);
        monitor.set_device_alias(
            "jtag:1366:0101:000801945210",
            Some("Station-1 Golden".into()),
        );
        monitor.add_custom_usb_rule(CustomUsbRule {
            vid: 0xdead,
            pid: Some(0xbeef),
            target: TargetKind::Renesas,
            label: "Internal Fixture".into(),
        });
        assert_eq!(monitor.config().custom_usb_rules.len(), 1);
        let snap = monitor.sample(true);
        assert_eq!(snap.jtag.display_label(), "Station-1 Golden");

        monitor.set_device_alias("jtag:1366:0101:000801945210", None);
        monitor.remove_custom_usb_rule(0);
        assert!(monitor.config().custom_usb_rules.is_empty());
    }

    #[test]
    fn lowering_jtag_tck_mitigates_weak_clock_fault() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimWeakJtagClock);
        let degraded = monitor.sample(true);
        assert_eq!(degraded.jtag.state, ConnectionState::Degraded);

        monitor.set_config(ProbeConfig {
            jtag_tck_khz: 500,
            jtag_header: JtagHeaderLayout::Arm20Pin,
            ..ProbeConfig::default()
        });
        let mitigated = monitor.sample(true);
        assert_eq!(mitigated.jtag.state, ConnectionState::Connected);
        assert!(mitigated.jtag.metrics.signal_strength_pct >= 80);
        assert_eq!(mitigated.jtag.pins.len(), 20);
    }

    #[test]
    fn renesas_family_presets_adjust_expected_rail_voltage() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimNominal);
        monitor.set_config(ProbeConfig {
            renesas_family: RenesasFamily::Rh850,
            ..ProbeConfig::default()
        });
        let snap = monitor.sample(true);
        let mv = snap.renesas.metrics.vtarget_mv.expect("rail mv");
        assert!((4800..=5200).contains(&mv));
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
    fn soak_test_accumulates_through_bench_monitor() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimMultiBoardFleet);
        monitor.start_soak(4);
        assert!(monitor.soak_running());
        let mut last = monitor.sample(false);
        for _ in 0..3 {
            last = monitor.sample(false);
        }
        assert!(!monitor.soak_running());
        assert_eq!(last.soak.completed_cycles, 4);
        assert_eq!(last.soak.devices.len(), 6);
    }

    #[test]
    fn report_exports_valid_json_markdown_and_csv() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimMultiBoardFleet);
        let snap = monitor.sample(true);
        let json = report::export_json(&snap).expect("json export");
        assert!(json.contains("\"devices\""));
        assert!(json.contains("\"cheetah_flash\""));
        let md = report::export_markdown(&snap);
        assert!(md.contains("# SigProbe Hardware Diagnostic Report"));
        assert!(md.contains("Winbond"));
        assert!(md.contains("Macronix"));
        let csv = report::export_csv(&snap);
        assert_eq!(csv.lines().count(), 7);
    }
}
