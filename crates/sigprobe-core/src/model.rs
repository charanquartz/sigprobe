use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JtagTransport {
    #[default]
    Jtag,
    Swd,
}

impl JtagTransport {
    pub fn openocd_name(self) -> &'static str {
        match self {
            Self::Jtag => "jtag",
            Self::Swd => "swd",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Jtag => "JTAG",
            Self::Swd => "SWD",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JtagHeaderLayout {
    #[default]
    Arm10Pin,
    Arm20Pin,
}

impl JtagHeaderLayout {
    pub fn label(self) -> &'static str {
        match self {
            Self::Arm10Pin => "10-Pin Cortex",
            Self::Arm20Pin => "20-Pin ARM",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpiBitOrder {
    #[default]
    MsbFirst,
    LsbFirst,
}

impl SpiBitOrder {
    pub fn label(self) -> &'static str {
        match self {
            Self::MsbFirst => "MSB First",
            Self::LsbFirst => "LSB First",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenesasFamily {
    #[default]
    RCarGen34,
    RzG2V2,
    RaCortexM,
    Rx,
    Rh850,
    Rl78,
}

impl RenesasFamily {
    pub const ALL: &'static [RenesasFamily] = &[
        Self::RCarGen34,
        Self::RzG2V2,
        Self::RaCortexM,
        Self::Rx,
        Self::Rh850,
        Self::Rl78,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::RCarGen34 => "R-Car Gen3 / Gen4",
            Self::RzG2V2 => "RZ/G2 & RZ/V2",
            Self::RaCortexM => "RA (Cortex-M)",
            Self::Rx => "RX Family",
            Self::Rh850 => "RH850 Automotive",
            Self::Rl78 => "RL78 Low-Power",
        }
    }

    pub fn default_baud(self) -> u32 {
        match self {
            Self::RCarGen34 | Self::RzG2V2 | Self::RaCortexM | Self::Rx | Self::Rh850 => 115_200,
            Self::Rl78 => 115_200,
        }
    }

    pub fn expected_vdd_mv(self) -> u32 {
        match self {
            Self::RCarGen34 => 1_800,
            Self::RzG2V2 | Self::RaCortexM | Self::Rx | Self::Rl78 => 3_300,
            Self::Rh850 => 5_000,
        }
    }

    pub fn debug_protocol(self) -> &'static str {
        match self {
            Self::RCarGen34 => "JTAG / CoreSight",
            Self::RzG2V2 => "JTAG / SWD",
            Self::RaCortexM => "SWD / JTAG",
            Self::Rx => "FINE / JTAG",
            Self::Rh850 => "LPD4 / JTAG",
            Self::Rl78 => "TOOL0 (1-wire)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomUsbRule {
    pub vid: u16,
    pub pid: Option<u16>,
    pub target: TargetKind,
    pub label: String,
}

impl CustomUsbRule {
    pub fn vid_pid_display(&self) -> String {
        match self.pid {
            Some(p) => format!("{:04x}:{:04x}", self.vid, p),
            None => format!("{:04x}:*", self.vid),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark (Graphite)",
            Self::Light => "Light",
            Self::System => "Follow System",
        }
    }
}

fn default_true() -> bool {
    true
}
fn default_session_log_max_entries() -> usize {
    300
}
fn default_audit_log_max_events() -> usize {
    2_000
}
fn default_audit_log_max_age_days() -> u32 {
    30
}
fn default_flash_timeout_min_secs() -> u64 {
    60
}
fn default_flash_timeout_max_secs() -> u64 {
    1_800
}
fn default_flash_history_limit() -> usize {
    5
}
fn default_mcp_http_bind() -> String {
    "127.0.0.1:8787".into()
}
fn default_mcp_task_ttl_mins() -> u64 {
    60
}
fn default_mcp_max_tasks() -> usize {
    64
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeConfig {
    pub jtag_transport: JtagTransport,
    pub jtag_tck_khz: u32,
    pub jtag_header: JtagHeaderLayout,
    pub jtag_custom_cfg: Option<String>,
    pub jtag_target_cfg: Option<String>,
    pub cheetah_max_khz: u32,
    pub cheetah_spi_mode: u8,
    pub cheetah_bit_order: SpiBitOrder,
    pub cheetah_ss_line: u8,
    pub cheetah_target_power: bool,
    pub cheetah_lib_path: Option<String>,
    pub renesas_family: RenesasFamily,
    pub renesas_baud: u32,
    pub poll_interval_ms: u64,
    #[serde(default)]
    pub device_aliases: HashMap<String, String>,
    #[serde(default)]
    pub custom_usb_rules: Vec<CustomUsbRule>,
    // --- Appearance & Startup ---
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub default_mode: FaultProfile,
    #[serde(default)]
    pub start_paused: bool,
    #[serde(default = "default_true")]
    pub show_toasts: bool,
    #[serde(default = "default_true")]
    pub usb_hotplug_enabled: bool,
    // --- Logs & Retention ---
    #[serde(default = "default_session_log_max_entries")]
    pub session_log_max_entries: usize,
    #[serde(default)]
    pub session_log_max_age_secs: u64,
    #[serde(default = "default_true")]
    pub audit_log_enabled: bool,
    #[serde(default = "default_audit_log_max_events")]
    pub audit_log_max_events: usize,
    #[serde(default = "default_audit_log_max_age_days")]
    pub audit_log_max_age_days: u32,
    #[serde(default)]
    pub audit_log_path: Option<String>,
    // --- Flasher Safety & Defaults ---
    #[serde(default = "default_true")]
    pub flash_confirm_live: bool,
    #[serde(default = "default_true")]
    pub flash_erase_before_write: bool,
    #[serde(default = "default_true")]
    pub flash_verify_after_write: bool,
    #[serde(default = "default_true")]
    pub flash_reset_after_flash: bool,
    #[serde(default = "default_flash_timeout_min_secs")]
    pub flash_timeout_min_secs: u64,
    #[serde(default = "default_flash_timeout_max_secs")]
    pub flash_timeout_max_secs: u64,
    #[serde(default = "default_flash_history_limit")]
    pub flash_history_limit: usize,
    // --- AI Agent & MCP 2026-07-28 ---
    #[serde(default)]
    pub mcp_allow_writes_default: bool,
    #[serde(default = "default_mcp_http_bind")]
    pub mcp_http_bind: String,
    #[serde(default)]
    pub mcp_http_allowed_origins: Vec<String>,
    #[serde(default)]
    pub mcp_http_auth_token: Option<String>,
    #[serde(default = "default_mcp_task_ttl_mins")]
    pub mcp_task_ttl_mins: u64,
    #[serde(default = "default_mcp_max_tasks")]
    pub mcp_max_tasks: usize,
}

impl Default for ProbeConfig {
    fn default() -> Self {
        Self {
            jtag_transport: JtagTransport::Jtag,
            jtag_tck_khz: 1_000,
            jtag_header: JtagHeaderLayout::Arm10Pin,
            jtag_custom_cfg: None,
            jtag_target_cfg: None,
            cheetah_max_khz: 40_000,
            cheetah_spi_mode: 0,
            cheetah_bit_order: SpiBitOrder::MsbFirst,
            cheetah_ss_line: 0,
            cheetah_target_power: false,
            cheetah_lib_path: None,
            renesas_family: RenesasFamily::RCarGen34,
            renesas_baud: 115_200,
            poll_interval_ms: 1_500,
            device_aliases: HashMap::new(),
            custom_usb_rules: Vec::new(),
            theme_mode: ThemeMode::Dark,
            default_mode: FaultProfile::LiveHardware,
            start_paused: false,
            show_toasts: true,
            usb_hotplug_enabled: true,
            session_log_max_entries: default_session_log_max_entries(),
            session_log_max_age_secs: 0,
            audit_log_enabled: true,
            audit_log_max_events: default_audit_log_max_events(),
            audit_log_max_age_days: default_audit_log_max_age_days(),
            audit_log_path: None,
            flash_confirm_live: true,
            flash_erase_before_write: true,
            flash_verify_after_write: true,
            flash_reset_after_flash: true,
            flash_timeout_min_secs: default_flash_timeout_min_secs(),
            flash_timeout_max_secs: default_flash_timeout_max_secs(),
            flash_history_limit: default_flash_history_limit(),
            mcp_allow_writes_default: false,
            mcp_http_bind: default_mcp_http_bind(),
            mcp_http_allowed_origins: Vec::new(),
            mcp_http_auth_token: None,
            mcp_task_ttl_mins: default_mcp_task_ttl_mins(),
            mcp_max_tasks: default_mcp_max_tasks(),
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JtagTapDevice {
    pub index: usize,
    pub idcode: u32,
    pub manufacturer: String,
    pub part_number: u16,
    pub version: u8,
    pub ir_length: u8,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpiFlashInfo {
    pub jedec_bytes: [u8; 3],
    pub vendor: String,
    pub capacity_label: String,
    pub sr1: Option<u8>,
    pub sr2: Option<u8>,
    pub busy: bool,
    pub write_enabled: bool,
    pub block_protect_bits: u8,
    pub quad_enabled: bool,
}

impl SpiFlashInfo {
    pub fn summary(&self) -> String {
        format!(
            "{} {} ({:02X} {:02X} {:02X})",
            self.vendor,
            self.capacity_label,
            self.jedec_bytes[0],
            self.jedec_bytes[1],
            self.jedec_bytes[2]
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopbackResult {
    pub bytes_sent: usize,
    pub bit_errors: usize,
    pub ber: f64,
    pub rtt_ms: f64,
    pub passed: bool,
    pub summary: String,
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

    /// Stable unique identifier across polls for multi-device fleet tracking.
    pub fn stable_id(&self, prefix: &str) -> String {
        let ser = self.serial.trim();
        if !ser.is_empty() {
            format!("{prefix}:{:04x}:{:04x}:{ser}", self.vid, self.pid)
        } else {
            format!(
                "{prefix}:{:04x}:{:04x}:{}",
                self.vid, self.pid, self.sysfs_name
            )
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetSnapshot {
    pub device_id: String,
    pub slot_index: usize,
    pub alias: Option<String>,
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
    pub cheetah_flash: Option<SpiFlashInfo>,
    pub cheetah_flash_jedec: Option<String>,
    pub loopback: Option<LoopbackResult>,
    pub renesas_family_hint: Option<String>,
    pub history_signal: Vec<u8>,
    pub history_voltage_mv: Vec<u32>,
    pub last_updated: DateTime<Utc>,
}

impl TargetSnapshot {
    pub fn display_label(&self) -> String {
        if let Some(alias) = self.alias.as_deref().filter(|s| !s.trim().is_empty()) {
            alias.to_string()
        } else if self.slot_index > 0 {
            format!("{} #{}", self.kind.short_name(), self.slot_index + 1)
        } else {
            self.title.clone()
        }
    }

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
    pub device_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaultProfile {
    #[default]
    LiveHardware,
    SimMultiBoardFleet,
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
        Self::SimMultiBoardFleet,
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
            Self::SimMultiBoardFleet => "Sim: 6-Board Lab Fleet",
            Self::SimNominal => "Sim: 3-Board Nominal",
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
pub struct DeviceSoakStats {
    pub device_id: String,
    pub label: String,
    pub kind: TargetKind,
    pub cycles: u32,
    pub pass_cycles: u32,
    pub degraded_cycles: u32,
    pub fail_cycles: u32,
    pub min_signal: u8,
    pub max_signal: u8,
    pub avg_signal: f64,
    pub p95_latency_ms: f64,
    pub max_flaps: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SoakStatus {
    pub running: bool,
    pub target_cycles: u32,
    pub completed_cycles: u32,
    pub started_at: Option<DateTime<Utc>>,
    pub devices: Vec<DeviceSoakStats>,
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
    /// Unlimited connected hardware channels across JTAG, Cheetah SPI, and Renesas boards.
    pub devices: Vec<TargetSnapshot>,
    /// Primary slots kept for direct access and backward compatibility.
    pub jtag: TargetSnapshot,
    pub cheetah: TargetSnapshot,
    pub renesas: TargetSnapshot,
    pub soak: SoakStatus,
    pub logs: Vec<LogEntry>,
    pub poll_duration_ms: u64,
    pub captured_at: DateTime<Utc>,
}

impl BenchSnapshot {
    pub fn devices_of(&self, kind: TargetKind) -> Vec<&TargetSnapshot> {
        self.devices.iter().filter(|d| d.kind == kind).collect()
    }

    pub fn connected_count(&self) -> usize {
        self.devices.iter().filter(|d| d.state.is_present()).count()
    }

    pub fn total_flaps(&self) -> u32 {
        self.devices
            .iter()
            .map(|d| d.metrics.disconnect_flaps)
            .sum()
    }

    pub fn total_faults(&self) -> (usize, usize) {
        let mut fail = 0;
        let mut warn = 0;
        for d in &self.devices {
            let (_, w, f) = d.count_by_severity();
            warn += w;
            fail += f;
        }
        (fail, warn)
    }

    pub fn overall_health_pct(&self) -> u8 {
        let mut sum: u32 = 0;
        let mut connected: u32 = 0;
        for t in &self.devices {
            if t.state.is_present() {
                sum += u32::from(t.metrics.signal_strength_pct);
                connected += 1;
            }
        }
        sum.checked_div(connected).unwrap_or(0) as u8
    }
}
