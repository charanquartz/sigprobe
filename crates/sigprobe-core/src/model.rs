use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeConfig {
    pub jtag_tck_khz: u32,
    pub jtag_custom_cfg: Option<String>,
    pub cheetah_max_khz: u32,
    pub renesas_baud: u32,
}

impl Default for ProbeConfig {
    fn default() -> Self {
        Self {
            jtag_tck_khz: 1_000,
            jtag_custom_cfg: None,
            cheetah_max_khz: 40_000,
            renesas_baud: 115_200,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    Jtag,
    Cheetah,
    Renesas,
}

impl TargetKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Jtag => "JTAG / SWD",
            Self::Cheetah => "Cheetah SPI",
            Self::Renesas => "Renesas Board",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Jtag => "JTAG",
            Self::Cheetah => "Cheetah",
            Self::Renesas => "Renesas",
        }
    }
}

impl fmt::Display for TargetKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Connected,
    Degraded,
    PermissionDenied,
    Disconnected,
}

impl ConnectionState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Connected => "Connected",
            Self::Degraded => "Degraded",
            Self::PermissionDenied => "Permission Denied",
            Self::Disconnected => "Disconnected",
        }
    }

    pub fn is_present(self) -> bool {
        !matches!(self, Self::Disconnected)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckSeverity {
    Pass,
    Info,
    Skipped,
    Warn,
    Fail,
}

impl CheckSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Info => "INFO",
            Self::Skipped => "SKIP",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticCheck {
    pub id: String,
    pub target: TargetKind,
    pub category: String,
    pub name: String,
    pub status: CheckSeverity,
    pub measured: String,
    pub expected: String,
    pub detail: String,
    pub remediation: Option<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinLogicLevel {
    High,
    Low,
    Clocking,
    Floating,
    Shorted,
    Ground,
    Power,
    NotConnected,
    Unavailable,
}

impl PinLogicLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::High => "HIGH",
            Self::Low => "LOW",
            Self::Clocking => "CLK",
            Self::Floating => "FLOAT",
            Self::Shorted => "SHORT",
            Self::Ground => "GND",
            Self::Power => "PWR",
            Self::NotConnected => "NC",
            Self::Unavailable => "N/A",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinReading {
    pub pin_number: u8,
    pub name: String,
    pub role: String,
    pub voltage_mv: Option<u32>,
    pub level: PinLogicLevel,
    pub healthy: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClockSweepPoint {
    pub freq_khz: u32,
    pub pass_rate_pct: f64,
    pub ber: f64,
    pub jitter_ns: f64,
    pub ok: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SignalMetrics {
    pub signal_strength_pct: u8,
    pub vtarget_mv: Option<u32>,
    pub max_stable_khz: Option<u32>,
    pub bit_error_rate: Option<f64>,
    pub latency_ms: Option<f64>,
    pub usb_speed_mbps: Option<u32>,
    pub usb_power_ma: Option<u32>,
    pub disconnect_flaps: u32,
    pub uptime_secs: u64,
    pub clock_sweep: Vec<ClockSweepPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JtagTapDevice {
    pub index: usize,
    pub idcode: u32,
    pub manufacturer: String,
    pub part_number: u16,
    pub version: u8,
    pub ir_length: u8,
    pub status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UartTelemetry {
    pub port: String,
    pub baud_rate: u32,
    pub accessible: bool,
    pub modem_supported: bool,
    pub icount_supported: bool,
    pub cts: bool,
    pub dsr: bool,
    pub dcd: bool,
    pub ri: bool,
    pub rts: bool,
    pub dtr: bool,
    pub framing_errors: u32,
    pub parity_errors: u32,
    pub overrun_errors: u32,
    pub break_count: u32,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub banner_preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsbDeviceInfo {
    pub sysfs_name: String,
    pub bus_num: u8,
    pub dev_num: u8,
    pub dev_node: String,
    pub vid: u16,
    pub pid: u16,
    pub manufacturer: String,
    pub product: String,
    pub serial: String,
    pub speed_mbps: Option<u32>,
    pub max_power_ma: Option<u32>,
    pub driver: Option<String>,
    pub readable: bool,
    pub writable: bool,
    pub is_root_hub: bool,
    pub matched_target: Option<TargetKind>,
    pub probe_label: String,
    pub tty_nodes: Vec<String>,
}

impl UsbDeviceInfo {
    pub fn vid_pid(&self) -> String {
        format!("{:04x}:{:04x}", self.vid, self.pid)
    }

    pub fn accessible(&self) -> bool {
        self.readable && self.writable
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetSnapshot {
    pub kind: TargetKind,
    pub title: String,
    pub subtitle: String,
    pub state: ConnectionState,
    pub adapter_name: String,
    pub usb_device: Option<UsbDeviceInfo>,
    pub metrics: SignalMetrics,
    pub pins: Vec<PinReading>,
    pub checks: Vec<DiagnosticCheck>,
    pub jtag_taps: Vec<JtagTapDevice>,
    pub uart: Option<UartTelemetry>,
    pub cheetah_driver_loaded: Option<bool>,
    pub cheetah_flash_jedec: Option<String>,
    pub renesas_family_hint: Option<String>,
    pub history_signal: Vec<u8>,
    pub history_voltage_mv: Vec<u32>,
    pub last_updated: DateTime<Utc>,
}

impl TargetSnapshot {
    pub fn count_by_severity(&self) -> (usize, usize, usize) {
        let mut pass = 0;
        let mut warn = 0;
        let mut fail = 0;
        for c in &self.checks {
            match c.status {
                CheckSeverity::Pass => pass += 1,
                CheckSeverity::Warn => warn += 1,
                CheckSeverity::Fail => fail += 1,
                CheckSeverity::Info | CheckSeverity::Skipped => {}
            }
        }
        (pass, warn, fail)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: DateTime<Utc>,
    pub level: CheckSeverity,
    pub target: Option<TargetKind>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaultProfile {
    #[default]
    LiveHardware,
    SimNominal,
    SimWeakJtagClock,
    SimFloatingVtref,
    SimIntermittentUsb,
    SimCheetahMisoStuck,
    SimRenesasUartErrors,
}

impl FaultProfile {
    pub const ALL: &'static [FaultProfile] = &[
        Self::LiveHardware,
        Self::SimNominal,
        Self::SimWeakJtagClock,
        Self::SimFloatingVtref,
        Self::SimIntermittentUsb,
        Self::SimCheetahMisoStuck,
        Self::SimRenesasUartErrors,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LiveHardware => "Live Hardware",
            Self::SimNominal => "Sim: Nominal Bench",
            Self::SimWeakJtagClock => "Sim: Weak JTAG Clock",
            Self::SimFloatingVtref => "Sim: Floating VTref",
            Self::SimIntermittentUsb => "Sim: Intermittent USB",
            Self::SimCheetahMisoStuck => "Sim: Cheetah MISO Stuck",
            Self::SimRenesasUartErrors => "Sim: Renesas UART Fault",
        }
    }

    pub fn is_simulated(self) -> bool {
        !matches!(self, Self::LiveHardware)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchSnapshot {
    pub mode: FaultProfile,
    pub config: ProbeConfig,
    pub hostname: String,
    pub kernel: String,
    pub openocd_version: Option<String>,
    pub user_in_plugdev: bool,
    pub user_in_dialout: bool,
    pub all_usb_devices: Vec<UsbDeviceInfo>,
    pub jtag: TargetSnapshot,
    pub cheetah: TargetSnapshot,
    pub renesas: TargetSnapshot,
    pub logs: Vec<LogEntry>,
    pub captured_at: DateTime<Utc>,
}

impl BenchSnapshot {
    pub fn targets(&self) -> [&TargetSnapshot; 3] {
        [&self.jtag, &self.cheetah, &self.renesas]
    }

    pub fn overall_health_pct(&self) -> u8 {
        let mut sum: u32 = 0;
        let mut connected_count: u32 = 0;
        for t in self.targets() {
            if t.state.is_present() {
                sum += u32::from(t.metrics.signal_strength_pct);
                connected_count += 1;
            }
        }
        sum.checked_div(connected_count).unwrap_or(0) as u8
    }
}
