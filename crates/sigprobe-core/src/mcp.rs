use crate::BenchMonitor;
use crate::baseline::{GoldenBaseline, compare_against_baseline};
use crate::cheetah::{run_spi_loopback_test, transceive_spi_raw};
use crate::config::{default_config_path, save_default_config};
use crate::flasher::{
    FirmwareFormat, FlashJobConfig, FlashOpKind, RenesasFlashPreset, VirtualFlashStore,
    check_expected_hashes, crc32_ieee, diff_firmware_files, execute_flash_operation,
    format_hex_dump, inspect_firmware_file, parse_byte_length, parse_u64_addr,
};
use crate::jtag::{openocd_interface_for, run_openocd_tcl_command};
use crate::model::{
    BenchSnapshot, CheckSeverity, ConnectionState, CustomUsbRule, FaultProfile, ProbeConfig,
    TargetKind, TargetSnapshot, UsbDeviceInfo,
};
use crate::renesas::{run_uart_loopback_test, scan_uart_autobaud, uart_send_receive};
use crate::report::{
    UDEV_RULES_TEMPLATE, export_baseline_diff_markdown, export_csv, export_json, export_markdown,
};
use crate::sysfs::HARDWARE_SIGNATURES;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Latest stable Model Context Protocol specification revision implemented by SigProbe.
pub const MCP_PROTOCOL_VERSION: &str = "2026-07-28";
/// All protocol versions accepted across modern stateless (`2026-07-28`) and legacy handshake clients.
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &[
    "2026-07-28",
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];
pub const MCP_META_PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
pub const MCP_META_CLIENT_INFO: &str = "io.modelcontextprotocol/clientInfo";
pub const MCP_META_CLIENT_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
pub const MCP_META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";
pub const MCP_EXT_TASKS: &str = "io.modelcontextprotocol/tasks";
pub const MCP_ERR_UNSUPPORTED_VERSION: i32 = -32022;
pub const SERVER_NAME: &str = "sigprobe";
const DEFAULT_PAGE_SIZE: usize = 50;
const TASK_TTL_MS: u64 = 3_600_000;
const TASK_POLL_MS: u64 = 250;

const ICON_DIAG_SVG: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%2338bdf8' stroke-width='2'%3E%3Cpath d='M3 12h4l3-7 4 14 3-7h4'/%3E%3C/svg%3E";
const ICON_JTAG_SVG: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%2360a5fa' stroke-width='2'%3E%3Crect x='6' y='6' width='12' height='12' rx='2'/%3E%3Cpath d='M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4'/%3E%3C/svg%3E";
const ICON_SPI_SVG: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%2334d399' stroke-width='2'%3E%3Cpath d='M4 17h4V7h4v10h4V7h4'/%3E%3C/svg%3E";
const ICON_UART_SVG: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%23a78bfa' stroke-width='2'%3E%3Crect x='3' y='5' width='18' height='14' rx='2'/%3E%3Cpath d='M7 10l3 2-3 2M12 14h5'/%3E%3C/svg%3E";
const ICON_FLASH_SVG: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%23fbbf24' stroke-width='2'%3E%3Cpath d='M13 2L4 14h7l-1 8 9-12h-7l1-8z'/%3E%3C/svg%3E";
const ICON_SYS_SVG: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%2394a3b8' stroke-width='2'%3E%3Ccircle cx='12' cy='12' r='3'/%3E%3Cpath d='M12 2v3M12 19v3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M2 12h3M19 12h3M4.9 19.1L7 17M17 7l2.1-2.1'/%3E%3C/svg%3E";

fn icon_for_category(category: &str) -> Value {
    let src = match category {
        "JTAG / SWD" => ICON_JTAG_SVG,
        "SPI / Cheetah" => ICON_SPI_SVG,
        "Renesas UART" => ICON_UART_SVG,
        "Flasher" => ICON_FLASH_SVG,
        "Config" | "Lab / System" => ICON_SYS_SVG,
        _ => ICON_DIAG_SVG,
    };
    json!([{ "src": src, "mimeType": "image/svg+xml", "sizes": ["any"] }])
}

#[derive(Debug, Clone)]
pub struct McpServerOptions {
    /// When false (default), destructive tools (`sigprobe_flash_write`, `sigprobe_flash_erase`)
    /// are blocked at the server boundary even if the agent passes `confirm: true`.
    pub allow_writes: bool,
    /// Optional JSONL audit log path shared with the GUI Agent Hub.
    pub audit_log_path: Option<PathBuf>,
    /// Origin label recorded in audit events (`"mcp"`, `"http"`, or `"sandbox"`).
    pub source: String,
}

impl Default for McpServerOptions {
    fn default() -> Self {
        Self {
            allow_writes: false,
            audit_log_path: Some(default_audit_log_path()),
            source: "mcp".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct McpToolSpec {
    pub name: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    pub supports_task: bool,
    pub example_args_json: &'static str,
    pub input_schema: Value,
    pub output_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentAuditEvent {
    pub timestamp: DateTime<Utc>,
    pub source: String,
    pub tool: String,
    pub mode: String,
    pub ok: bool,
    pub denied: bool,
    pub duration_ms: u64,
    pub summary: String,
    pub args_preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnoseFinding {
    pub severity: String,
    pub target: String,
    pub title: String,
    pub evidence: String,
    pub remediation: Vec<String>,
    pub suggested_tools: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnoseReport {
    pub mode: String,
    pub health_pct: u8,
    pub connected: usize,
    pub total: usize,
    pub ok: bool,
    pub findings: Vec<DiagnoseFinding>,
    pub host_notes: Vec<String>,
}

/// Public snapshot of an `io.modelcontextprotocol/tasks` task entry (also displayed in the GUI).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpTaskSnapshot {
    pub task_id: String,
    pub tool: String,
    pub status: String,
    pub progress: u32,
    pub total: u32,
    pub message: String,
    pub created_at: DateTime<Utc>,
    pub last_updated_at: DateTime<Utc>,
    pub ttl_ms: u64,
    pub poll_interval_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_requests: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_payload: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
}

#[derive(Debug, Clone)]
enum PendingApproval {
    FlashOp { tool_name: String, args: Value },
}

struct TaskRecord {
    snapshot: McpTaskSnapshot,
    cancel_flag: Arc<AtomicBool>,
    pending_approval: Option<PendingApproval>,
}

#[derive(Default)]
struct TaskStore {
    next_id: AtomicU64,
    tasks: Mutex<HashMap<String, TaskRecord>>,
}

impl TaskStore {
    fn alloc_id(&self, prefix: &str) -> String {
        let n = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        format!("{prefix}_{}_{n}", std::process::id())
    }

    fn insert_with_cap(&self, record: TaskRecord, max_tasks: usize) {
        let cap = max_tasks.clamp(5, 512);
        if let Ok(mut map) = self.tasks.lock() {
            while map.len() >= cap {
                if let Some(oldest) = map
                    .iter()
                    .filter(|(_, r)| {
                        matches!(
                            r.snapshot.status.as_str(),
                            "completed" | "failed" | "cancelled"
                        )
                    })
                    .min_by_key(|(_, r)| r.snapshot.last_updated_at)
                    .map(|(k, _)| k.clone())
                {
                    map.remove(&oldest);
                } else {
                    break;
                }
            }
            map.insert(record.snapshot.task_id.clone(), record);
        }
    }

    fn get(&self, task_id: &str) -> Option<McpTaskSnapshot> {
        self.tasks
            .lock()
            .ok()
            .and_then(|m| m.get(task_id).map(|r| r.snapshot.clone()))
    }

    fn list(&self) -> Vec<McpTaskSnapshot> {
        let mut items: Vec<McpTaskSnapshot> = self
            .tasks
            .lock()
            .map(|m| m.values().map(|r| r.snapshot.clone()).collect())
            .unwrap_or_default();
        items.sort_by_key(|t| std::cmp::Reverse(t.last_updated_at));
        items
    }

    fn update_progress(&self, task_id: &str, progress: u32, total: u32, message: String) {
        if let Ok(mut map) = self.tasks.lock()
            && let Some(rec) = map.get_mut(task_id)
        {
            rec.snapshot.progress = progress;
            rec.snapshot.total = total;
            rec.snapshot.message = message;
            rec.snapshot.last_updated_at = Utc::now();
        }
    }

    fn finish(&self, task_id: &str, status: &str, message: String, payload: Value, is_error: bool) {
        if let Ok(mut map) = self.tasks.lock()
            && let Some(rec) = map.get_mut(task_id)
        {
            rec.snapshot.status = status.into();
            rec.snapshot.message = message;
            rec.snapshot.result_payload = Some(payload);
            rec.snapshot.is_error = Some(is_error);
            rec.snapshot.input_requests = None;
            rec.snapshot.request_state = None;
            rec.pending_approval = None;
            rec.snapshot.last_updated_at = Utc::now();
        }
    }

    fn take_pending(&self, task_id: &str) -> Option<(McpTaskSnapshot, PendingApproval)> {
        let mut map = self.tasks.lock().ok()?;
        let rec = map.get_mut(task_id)?;
        let pending = rec.pending_approval.take()?;
        Some((rec.snapshot.clone(), pending))
    }

    fn cancel(&self, task_id: &str) -> Option<McpTaskSnapshot> {
        let mut map = self.tasks.lock().ok()?;
        let rec = map.get_mut(task_id)?;
        rec.cancel_flag.store(true, Ordering::SeqCst);
        if matches!(rec.snapshot.status.as_str(), "working" | "input_required") {
            rec.snapshot.status = "cancelled".into();
            rec.snapshot.message = "Cancelled by client via tasks/cancel".into();
            rec.snapshot.input_requests = None;
            rec.snapshot.request_state = None;
            rec.pending_approval = None;
            rec.snapshot.last_updated_at = Utc::now();
        }
        Some(rec.snapshot.clone())
    }
}

/// Default XDG state location for the live agent audit stream (`~/.local/state/sigprobe/agent-events.jsonl`).
pub fn default_audit_log_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg)
            .join("sigprobe")
            .join("agent-events.jsonl");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("sigprobe")
        .join("agent-events.jsonl")
}

/// Resolves the effective JSONL audit log path from `ProbeConfig` (honoring custom path & default).
pub fn resolve_audit_log_path(cfg: &ProbeConfig) -> PathBuf {
    if let Some(ref custom) = cfg.audit_log_path
        && !custom.trim().is_empty()
    {
        return PathBuf::from(custom.trim());
    }
    default_audit_log_path()
}

pub fn append_audit_event(path: &Path, event: &AgentAuditEvent) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let line =
        serde_json::to_string(event).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{line}")?;
    Ok(())
}

/// Prunes the JSONL audit log according to `max_events` and `max_age_days` (`0` = no age limit).
/// Returns the number of entries removed.
pub fn prune_audit_log(path: &Path, max_events: usize, max_age_days: u32) -> io::Result<usize> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Ok(0);
    };
    let mut parsed: Vec<(DateTime<Utc>, String)> = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(ev) = serde_json::from_str::<AgentAuditEvent>(trimmed) {
            parsed.push((ev.timestamp, trimmed.to_string()));
        }
    }
    let before = parsed.len();
    if max_age_days > 0 {
        let cutoff = Utc::now() - chrono::Duration::days(i64::from(max_age_days));
        parsed.retain(|(ts, _)| *ts >= cutoff);
    }
    let cap = max_events.clamp(50, 50_000);
    if parsed.len() > cap {
        let drop_n = parsed.len() - cap;
        parsed.drain(0..drop_n);
    }
    let removed = before.saturating_sub(parsed.len());
    if removed > 0 {
        let mut out = String::new();
        for (_, l) in parsed {
            out.push_str(&l);
            out.push('\n');
        }
        fs::write(path, out)?;
    }
    Ok(removed)
}

/// Loads up to `limit` most-recent agent audit events (newest first).
pub fn load_audit_events(path: &Path, limit: usize) -> Vec<AgentAuditEvent> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut events: Vec<AgentAuditEvent> = raw
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                None
            } else {
                serde_json::from_str::<AgentAuditEvent>(trimmed).ok()
            }
        })
        .collect();
    events.reverse();
    events.truncate(limit);
    events
}

pub fn clear_audit_log(path: &Path) -> io::Result<()> {
    if path.exists() {
        fs::write(path, "")?;
    }
    Ok(())
}

/// Analyzes a `BenchSnapshot` and produces prioritized root-cause findings,
/// exact Linux remediation commands, and suggested next agent tool calls.
pub fn diagnose_snapshot(snap: &BenchSnapshot) -> DiagnoseReport {
    let mut findings = Vec::new();
    let mut host_notes = Vec::new();

    if snap.openocd_version.is_none() {
        host_notes.push("OpenOCD not installed on host".into());
        findings.push(DiagnoseFinding {
            severity: "warn".into(),
            target: "host".into(),
            title: "OpenOCD binary missing".into(),
            evidence: "Unable to execute `openocd --version` in PATH.".into(),
            remediation: vec![
                "Install OpenOCD with `sudo apt install openocd` (or distro equivalent).".into(),
            ],
            suggested_tools: vec!["sigprobe_scan".into()],
        });
    } else if let Some(ver) = &snap.openocd_version {
        host_notes.push(format!("OpenOCD ready: {ver}"));
    }

    if !snap.user_in_plugdev || !snap.user_in_dialout {
        let mut missing = Vec::new();
        if !snap.user_in_plugdev {
            missing.push("plugdev");
        }
        if !snap.user_in_dialout {
            missing.push("dialout");
        }
        let joined = missing.join(",");
        host_notes.push(format!("User missing Linux group(s): {joined}"));
        findings.push(DiagnoseFinding {
            severity: "warn".into(),
            target: "host".into(),
            title: format!("Missing device access group(s): {joined}"),
            evidence: format!(
                "plugdev={}, dialout={}",
                snap.user_in_plugdev, snap.user_in_dialout
            ),
            remediation: vec![
                format!("Run `sudo usermod -aG {joined} \"$USER\"` and re-login."),
                "Install udev rules via `sigprobe-cli udev-rules` -> /etc/udev/rules.d/99-sigprobe.rules.".into(),
            ],
            suggested_tools: vec![
                "sigprobe_usb_permission_check".into(),
                "sigprobe_udev_rules".into(),
                "sigprobe_list_usb".into(),
            ],
        });
    }

    let connected = snap.connected_count();
    if !snap.mode.is_simulated() && connected == 0 {
        findings.push(DiagnoseFinding {
            severity: "info".into(),
            target: "bench".into(),
            title: "No live hardware probes detected on USB".into(),
            evidence: format!(
                "Scanned {} USB device(s); none matched built-in or custom probe rules.",
                snap.all_usb_devices
                    .iter()
                    .filter(|d| !d.is_root_hub)
                    .count()
            ),
            remediation: vec![
                "Verify USB cable data lines and hub power.".into(),
                "Inspect raw USB descriptors with `sigprobe_list_usb` or map a fixture using `sigprobe_config_set_rule`.".into(),
                "For dry-run validation without hardware, start `sigprobe-cli --mode sim-fleet mcp`.".into(),
            ],
            suggested_tools: vec!["sigprobe_list_usb".into(), "sigprobe_config_set_rule".into()],
        });
    }

    for dev in &snap.devices {
        let label = dev.display_label();
        let suggested = match dev.kind {
            TargetKind::Jtag => vec![
                "sigprobe_device_detail".into(),
                "sigprobe_tck_sweep".into(),
                "sigprobe_openocd_cmd".into(),
                "sigprobe_mem_dump".into(),
            ],
            TargetKind::Cheetah => vec![
                "sigprobe_device_detail".into(),
                "sigprobe_spi_sweep".into(),
                "sigprobe_spi_xfer".into(),
                "sigprobe_spi_loopback".into(),
            ],
            TargetKind::Renesas => vec![
                "sigprobe_device_detail".into(),
                "sigprobe_uart_autobaud".into(),
                "sigprobe_uart_loopback".into(),
                "sigprobe_uart_cmd".into(),
            ],
        };

        match dev.state {
            ConnectionState::PermissionDenied => {
                findings.push(DiagnoseFinding {
                    severity: "fail".into(),
                    target: label.clone(),
                    title: format!("{label}: USB permission denied"),
                    evidence: dev
                        .usb_device
                        .as_ref()
                        .map(|u| {
                            format!(
                                "{} ({}) rw={}/{}",
                                u.dev_node,
                                u.vid_pid(),
                                if u.readable { "r" } else { "-" },
                                if u.writable { "w" } else { "-" }
                            )
                        })
                        .unwrap_or_else(|| dev.adapter_name.clone()),
                    remediation: vec![
                        "Install assets/99-sigprobe.rules into /etc/udev/rules.d/ and reload udev."
                            .into(),
                        "Ensure ModemManager ignores debug probes (`ID_MM_DEVICE_IGNORE=\"1\"`)."
                            .into(),
                    ],
                    suggested_tools: vec![
                        "sigprobe_usb_permission_check".into(),
                        "sigprobe_udev_rules".into(),
                    ],
                });
            }
            ConnectionState::Degraded => {
                findings.push(DiagnoseFinding {
                    severity: "warn".into(),
                    target: label.clone(),
                    title: format!(
                        "{label}: Degraded link ({}%)",
                        dev.metrics.signal_strength_pct
                    ),
                    evidence: format!(
                        "rail={}mV clock={}kHz flaps={}",
                        dev.metrics
                            .vtarget_mv
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "none".into()),
                        dev.metrics
                            .max_stable_khz
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "none".into()),
                        dev.metrics.disconnect_flaps
                    ),
                    remediation: vec![
                        "Lower clock speed, inspect VTref / GND continuity, and check cable shielding."
                            .into(),
                    ],
                    suggested_tools: suggested.clone(),
                });
            }
            ConnectionState::Disconnected | ConnectionState::Connected => {}
        }

        if dev.metrics.disconnect_flaps > 0 {
            findings.push(DiagnoseFinding {
                severity: "warn".into(),
                target: label.clone(),
                title: format!(
                    "{label}: USB disconnect flaps detected ({})",
                    dev.metrics.disconnect_flaps
                ),
                evidence: format!(
                    "{} flap event(s) during session.",
                    dev.metrics.disconnect_flaps
                ),
                remediation: vec![
                    "Replace USB cable, bypass passive hubs, and check target rail brownouts."
                        .into(),
                ],
                suggested_tools: vec!["sigprobe_soak".into()],
            });
        }

        for check in &dev.checks {
            if matches!(check.status, CheckSeverity::Fail | CheckSeverity::Warn) {
                let mut rem = Vec::new();
                if let Some(r) = &check.remediation {
                    rem.push(r.clone());
                }
                findings.push(DiagnoseFinding {
                    severity: match check.status {
                        CheckSeverity::Fail => "fail".into(),
                        _ => "warn".into(),
                    },
                    target: label.clone(),
                    title: format!("{label}: {}", check.name),
                    evidence: format!(
                        "Measured: {} | Expected: {} | {}",
                        check.measured, check.expected, check.detail
                    ),
                    remediation: rem,
                    suggested_tools: suggested.clone(),
                });
            }
        }
    }

    let has_fail = findings.iter().any(|f| f.severity == "fail");
    DiagnoseReport {
        mode: snap.mode.label().into(),
        health_pct: snap.overall_health_pct(),
        connected,
        total: snap.devices.len(),
        ok: !has_fail && findings.iter().all(|f| f.severity != "warn"),
        findings,
        host_notes,
    }
}

fn generic_object_output(props: Value) -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": props
    })
}

#[allow(clippy::too_many_arguments)]
fn ro_tool(
    name: &'static str,
    title: &'static str,
    category: &'static str,
    description: &'static str,
    example_args_json: &'static str,
    input_schema: Value,
    output_schema: Value,
) -> McpToolSpec {
    McpToolSpec {
        name,
        title,
        category,
        description,
        read_only: true,
        destructive: false,
        idempotent: true,
        supports_task: false,
        example_args_json,
        input_schema,
        output_schema,
    }
}

/// Complete catalog of all 34 SigProbe MCP tools (read-only diagnostics, sweeps,
/// memory/reset debugging, config rules, audit queries, tasks, and gated flash writers).
pub fn mcp_tools() -> Vec<McpToolSpec> {
    let any_obj = generic_object_output(json!({}));
    vec![
        ro_tool(
            "sigprobe_scan",
            "Scan Bench Hardware",
            "Diagnostics",
            "Scan connected USB probes, host environment, OpenOCD version, and plugdev/dialout groups without active bus writes.",
            "{}",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            generic_object_output(json!({
                "mode": { "type": "string" },
                "devices": { "type": "array" },
                "all_usb_devices": { "type": "array" },
                "openocd_version": { "type": ["string", "null"] }
            })),
        ),
        ro_tool(
            "sigprobe_check",
            "Active Bench Diagnostics",
            "Diagnostics",
            "Run full active diagnostics across all connected JTAG/SWD, Cheetah SPI, and Renesas boards and return structured telemetry.",
            "{}",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            generic_object_output(json!({
                "mode": { "type": "string" },
                "devices": { "type": "array" },
                "poll_duration_ms": { "type": "integer" }
            })),
        ),
        ro_tool(
            "sigprobe_diagnose",
            "Root-Cause Diagnosis",
            "Diagnostics",
            "Analyze bench faults, rail drift, permissions, and disconnect flaps into prioritized root-cause findings with exact remediation steps.",
            "{\"active_probe\": true}",
            json!({
                "type": "object",
                "properties": {
                    "active_probe": { "type": "boolean", "description": "Run an active hardware probe before diagnosing (default true)." }
                }
            }),
            generic_object_output(json!({
                "ok": { "type": "boolean" },
                "health_pct": { "type": "integer" },
                "connected": { "type": "integer" },
                "total": { "type": "integer" },
                "findings": { "type": "array" },
                "host_notes": { "type": "array" }
            })),
        ),
        ro_tool(
            "sigprobe_device_detail",
            "Device Detail & Pinout",
            "Diagnostics",
            "Return full telemetry, pin states, rail voltage, TAP chain, JEDEC/SR registers, UART counters, and checks for one channel slot.",
            "{\"kind\": \"jtag\", \"slot\": 0}",
            json!({
                "type": "object",
                "required": ["kind"],
                "properties": {
                    "kind": { "type": "string", "enum": ["jtag", "cheetah", "renesas"] },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 },
                    "active_probe": { "type": "boolean", "default": true }
                }
            }),
            any_obj.clone(),
        ),
        ro_tool(
            "sigprobe_list_usb",
            "List USB Devices",
            "Diagnostics",
            "List Linux /sys/bus/usb devices with VID:PID, speed, power draw (mA), driver, rw permissions, and tty nodes.",
            "{\"include_root_hubs\": false}",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Case-insensitive filter for VID:PID, label, driver, or product." },
                    "include_root_hubs": { "type": "boolean", "description": "Include Linux USB root hubs." }
                }
            }),
            generic_object_output(json!({ "devices": { "type": "array" } })),
        ),
        ro_tool(
            "sigprobe_usb_permission_check",
            "USB Permission Audit",
            "Diagnostics",
            "Audit plugdev/dialout membership, udev rule coverage, ModemManager ignore flags, and node rw permissions for probes or a VID:PID.",
            "{\"vid_pid\": \"1679:2002\"}",
            json!({
                "type": "object",
                "properties": {
                    "vid_pid": { "type": "string", "description": "Optional VID:PID filter (e.g. 045b:0232)." }
                }
            }),
            generic_object_output(json!({
                "plugdev": { "type": "boolean" },
                "dialout": { "type": "boolean" },
                "udev_rule_installed": { "type": "boolean" },
                "devices": { "type": "array" },
                "recommendations": { "type": "array" }
            })),
        ),
        ro_tool(
            "sigprobe_tck_sweep",
            "JTAG TCK Frequency Sweep",
            "JTAG / SWD",
            "Inspect TCK/SWCLK frequency sweep pass rates, jitter, BER, and maximum clean clock for a JTAG/SWD slot.",
            "{\"slot\": 0}",
            json!({
                "type": "object",
                "properties": { "slot": { "type": "integer", "minimum": 0, "default": 0 } }
            }),
            generic_object_output(json!({
                "slot": { "type": "integer" },
                "max_stable_khz": { "type": ["integer", "null"] },
                "points": { "type": "array" }
            })),
        ),
        ro_tool(
            "sigprobe_openocd_cmd",
            "OpenOCD TCL Command",
            "JTAG / SWD",
            "Execute an OpenOCD TCL command on a selected JTAG/SWD probe slot (e.g. scan_chain, targets, adapter speed).",
            "{\"command\": \"scan_chain\", \"slot\": 0}",
            json!({
                "type": "object",
                "required": ["command"],
                "properties": {
                    "command": { "type": "string", "description": "OpenOCD TCL command string." },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 }
                }
            }),
            generic_object_output(json!({
                "command": { "type": "string" },
                "slot": { "type": "integer" },
                "output": { "type": "string" }
            })),
        ),
        McpToolSpec {
            name: "sigprobe_target_reset",
            title: "Target Reset (JTAG/SWD)",
            category: "JTAG / SWD",
            description: "Reset a connected JTAG/SWD target with mode `halt`, `run`, or `init` via OpenOCD (simulated cleanly in sim modes).",
            read_only: false,
            destructive: false,
            idempotent: true,
            supports_task: false,
            example_args_json: "{\"mode\": \"halt\", \"slot\": 0}",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["halt", "run", "init"], "default": "halt" },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 }
                }
            }),
            output_schema: generic_object_output(json!({
                "mode": { "type": "string" },
                "slot": { "type": "integer" },
                "output": { "type": "string" }
            })),
        },
        ro_tool(
            "sigprobe_mem_dump",
            "Memory Hex Dump",
            "JTAG / SWD",
            "Read arbitrary target memory bytes (up to 4 KiB) via OpenOCD or virtual flash and return formatted hex/ASCII + CRC-32 without leaving files.",
            "{\"addr\": \"0x00000000\", \"len\": \"128\", \"slot\": 0}",
            json!({
                "type": "object",
                "properties": {
                    "addr": { "type": "string", "default": "0x00000000" },
                    "len": { "type": "string", "default": "128" },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 }
                }
            }),
            generic_object_output(json!({
                "addr": { "type": "string" },
                "bytes": { "type": "integer" },
                "crc32": { "type": "string" },
                "hex_dump": { "type": "string" }
            })),
        ),
        ro_tool(
            "sigprobe_spi_sweep",
            "Cheetah SPI Bitrate Sweep",
            "SPI / Cheetah",
            "Inspect Total Phase Cheetah SPI bitrate sweep pass rates, jitter, BER, and JEDEC/SR1/SR2 status for a slot.",
            "{\"slot\": 0}",
            json!({
                "type": "object",
                "properties": { "slot": { "type": "integer", "minimum": 0, "default": 0 } }
            }),
            generic_object_output(json!({
                "slot": { "type": "integer" },
                "max_stable_khz": { "type": ["integer", "null"] },
                "flash": { "type": ["object", "null"] },
                "points": { "type": "array" }
            })),
        ),
        ro_tool(
            "sigprobe_spi_xfer",
            "Raw SPI Hex Transfer",
            "SPI / Cheetah",
            "Perform a raw hex SPI transfer via Total Phase Cheetah (e.g. 9F 00 00 00 for JEDEC flash ID).",
            "{\"hex\": \"9F 00 00 00\", \"slot\": 0}",
            json!({
                "type": "object",
                "required": ["hex"],
                "properties": {
                    "hex": { "type": "string", "description": "Space-separated hex TX bytes." },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 }
                }
            }),
            generic_object_output(json!({
                "hex": { "type": "string" },
                "slot": { "type": "integer" },
                "output": { "type": "string" }
            })),
        ),
        ro_tool(
            "sigprobe_spi_loopback",
            "SPI 64B Loopback BER",
            "SPI / Cheetah",
            "Run a 64-byte MOSI-to-MISO PRBS loopback BER test on a Cheetah SPI slot.",
            "{\"slot\": 0}",
            json!({
                "type": "object",
                "properties": { "slot": { "type": "integer", "minimum": 0, "default": 0 } }
            }),
            generic_object_output(json!({
                "passed": { "type": "boolean" },
                "ber": { "type": "number" },
                "bit_errors": { "type": "integer" },
                "summary": { "type": "string" }
            })),
        ),
        ro_tool(
            "sigprobe_uart_cmd",
            "Renesas SCIF UART Command",
            "Renesas UART",
            "Send a console command line and read the response from a Renesas SCIF / USB-UART port.",
            "{\"command\": \"bdinfo\", \"slot\": 0}",
            json!({
                "type": "object",
                "required": ["command"],
                "properties": {
                    "command": { "type": "string", "description": "Console line to send (newline appended)." },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 }
                }
            }),
            generic_object_output(json!({
                "command": { "type": "string" },
                "slot": { "type": "integer" },
                "output": { "type": "string" }
            })),
        ),
        ro_tool(
            "sigprobe_uart_autobaud",
            "UART Auto-Baud Scan",
            "Renesas UART",
            "Scan standard baud rates on a Renesas SCIF UART port and rank printable ASCII scores.",
            "{\"slot\": 0}",
            json!({
                "type": "object",
                "properties": { "slot": { "type": "integer", "minimum": 0, "default": 0 } }
            }),
            generic_object_output(json!({
                "best_baud": { "type": "integer" },
                "candidates": { "type": "array" }
            })),
        ),
        ro_tool(
            "sigprobe_uart_loopback",
            "UART TX/RX Loopback Test",
            "Renesas UART",
            "Run a TX-to-RX UART loopback integrity check on a Renesas serial bridge.",
            "{\"slot\": 0}",
            json!({
                "type": "object",
                "properties": { "slot": { "type": "integer", "minimum": 0, "default": 0 } }
            }),
            generic_object_output(json!({
                "passed": { "type": "boolean" },
                "ber": { "type": "number" },
                "summary": { "type": "string" }
            })),
        ),
        McpToolSpec {
            name: "sigprobe_soak",
            title: "Multi-Board Soak Test",
            category: "Lab / System",
            description: "Run a multi-cycle signal stability and p95 latency soak test. Returns a durable `io.modelcontextprotocol/tasks` handle when the client supports tasks and `as_task=true` (or streams progress notifications when `progressToken` is supplied).",
            read_only: true,
            destructive: false,
            idempotent: true,
            supports_task: true,
            example_args_json: "{\"cycles\": 3, \"interval_ms\": 10, \"as_task\": false}",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "cycles": { "type": "integer", "minimum": 1, "maximum": 100, "default": 5 },
                    "interval_ms": { "type": "integer", "minimum": 0, "maximum": 5000, "default": 20 },
                    "as_task": { "type": "boolean", "default": false, "description": "Run asynchronously as a durable MCP task when client supports io.modelcontextprotocol/tasks." }
                }
            }),
            output_schema: generic_object_output(json!({
                "completed_cycles": { "type": "integer" },
                "devices": { "type": "array" }
            })),
        },
        ro_tool(
            "sigprobe_baseline_capture",
            "Capture Golden Baseline",
            "Lab / System",
            "Capture a Golden Baseline snapshot of the current bench (optionally saving JSON to disk).",
            "{\"name\": \"Lab Golden\"}",
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "default": "Golden Bench" },
                    "output_path": { "type": "string", "description": "Optional path to save baseline JSON." }
                }
            }),
            any_obj.clone(),
        ),
        ro_tool(
            "sigprobe_baseline_diff",
            "Compare Against Baseline",
            "Lab / System",
            "Compare live/simulated bench state against a saved Golden Baseline JSON file.",
            "{\"baseline_path\": \"/tmp/golden.json\", \"markdown\": false}",
            json!({
                "type": "object",
                "required": ["baseline_path"],
                "properties": {
                    "baseline_path": { "type": "string" },
                    "markdown": { "type": "boolean", "default": false }
                }
            }),
            any_obj.clone(),
        ),
        ro_tool(
            "sigprobe_report_export",
            "Export Fleet Report",
            "Lab / System",
            "Export the current diagnostic snapshot as Markdown, JSON, or CSV (optionally saving to disk).",
            "{\"format\": \"markdown\"}",
            json!({
                "type": "object",
                "properties": {
                    "format": { "type": "string", "enum": ["markdown", "json", "csv"], "default": "markdown" },
                    "output_path": { "type": "string" },
                    "active_probe": { "type": "boolean", "default": true }
                }
            }),
            generic_object_output(json!({
                "format": { "type": "string" },
                "bytes": { "type": "integer" },
                "content": { "type": "string" }
            })),
        ),
        ro_tool(
            "sigprobe_capabilities",
            "Server Capabilities Catalog",
            "Lab / System",
            "Return the complete catalog of supported MCP protocol versions, extensions, USB probe signatures, OpenOCD mappings, flash presets, and firmware formats.",
            "{}",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            any_obj.clone(),
        ),
        ro_tool(
            "sigprobe_audit_query",
            "Query Agent Audit Log",
            "Lab / System",
            "Query recent tool calls from the shared JSONL audit log (filter by tool substring, errors, denied, or writes).",
            "{\"limit\": 20, \"filter\": \"all\"}",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "default": 20 },
                    "filter": { "type": "string", "enum": ["all", "errors", "denied", "writes"], "default": "all" },
                    "tool": { "type": "string" }
                }
            }),
            generic_object_output(json!({
                "path": { "type": "string" },
                "count": { "type": "integer" },
                "events": { "type": "array" }
            })),
        ),
        ro_tool(
            "sigprobe_config_get",
            "Get Active ProbeConfig",
            "Config",
            "Read the active SigProbe configuration including transport defaults, bay aliases, and custom USB VID:PID rules.",
            "{}",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            any_obj.clone(),
        ),
        McpToolSpec {
            name: "sigprobe_config_set_alias",
            title: "Set Device Bay Alias",
            category: "Config",
            description: "Assign or clear a human-readable bay alias for a probe device_id (optionally persisted to ~/.config/sigprobe/config.json).",
            read_only: false,
            destructive: false,
            idempotent: true,
            supports_task: false,
            example_args_json: "{\"device_id\": \"jtag:1366:0101:000801945210\", \"alias\": \"Bay-1 R-Car\", \"persist\": false}",
            input_schema: json!({
                "type": "object",
                "required": ["device_id", "alias"],
                "properties": {
                    "device_id": { "type": "string" },
                    "alias": { "type": "string", "description": "Empty string clears the alias." },
                    "persist": { "type": "boolean", "default": true }
                }
            }),
            output_schema: any_obj.clone(),
        },
        McpToolSpec {
            name: "sigprobe_config_set_rule",
            title: "Add Custom USB Probe Rule",
            category: "Config",
            description: "Map a custom USB VID:PID (or VID:*) fixture to JTAG, Cheetah, or Renesas detection.",
            read_only: false,
            destructive: false,
            idempotent: true,
            supports_task: false,
            example_args_json: "{\"vid\": \"0x1234\", \"pid\": \"0x5678\", \"target\": \"renesas\", \"label\": \"Lab Bring-Up\", \"persist\": false}",
            input_schema: json!({
                "type": "object",
                "required": ["vid", "target", "label"],
                "properties": {
                    "vid": { "type": "string", "description": "Hex vendor ID (e.g. 0x1234 or 1234)." },
                    "pid": { "type": "string", "description": "Optional hex product ID or '*' for wildcard." },
                    "target": { "type": "string", "enum": ["jtag", "cheetah", "renesas"] },
                    "label": { "type": "string" },
                    "persist": { "type": "boolean", "default": true }
                }
            }),
            output_schema: any_obj.clone(),
        },
        ro_tool(
            "sigprobe_udev_rules",
            "Linux udev Rules Template",
            "Lab / System",
            "Return the built-in 99-sigprobe.rules file and exact Linux install command (includes ID_MM_DEVICE_IGNORE).",
            "{}",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            generic_object_output(json!({
                "path": { "type": "string" },
                "install_cmd": { "type": "string" },
                "rules": { "type": "string" }
            })),
        ),
        ro_tool(
            "sigprobe_flash_presets",
            "List Flash Target Presets",
            "Flasher",
            "List all verified Renesas & multi-MCU OpenOCD flash presets with default base addresses, sector sizes, and target `.cfg` scripts.",
            "{}",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            generic_object_output(json!({ "presets": { "type": "array" } })),
        ),
        ro_tool(
            "sigprobe_flash_inspect",
            "Inspect Firmware Image",
            "Flasher",
            "Parse and checksum a firmware image (.bin, .hex, .srec, .mot, .elf, .uf2) with optional expected CRC-32/SHA-256 verification.",
            "{\"file\": \"/tmp/sigprobe-renesas-sample.mot\", \"addr\": \"0x00000000\"}",
            json!({
                "type": "object",
                "required": ["file"],
                "properties": {
                    "file": { "type": "string" },
                    "addr": { "type": "string", "default": "0x00000000" },
                    "expect_crc32": { "type": "string" },
                    "expect_sha256": { "type": "string" }
                }
            }),
            any_obj.clone(),
        ),
        ro_tool(
            "sigprobe_flash_diff",
            "Cross-Format Firmware Diff",
            "Flasher",
            "Compare any two firmware images across formats (.mot, .hex, .bin, .elf, .uf2) byte by byte.",
            "{\"file_a\": \"a.mot\", \"file_b\": \"b.bin\", \"addr\": \"0x00000000\"}",
            json!({
                "type": "object",
                "required": ["file_a", "file_b"],
                "properties": {
                    "file_a": { "type": "string" },
                    "file_b": { "type": "string" },
                    "addr": { "type": "string", "default": "0x00000000" }
                }
            }),
            any_obj.clone(),
        ),
        ro_tool(
            "sigprobe_flash_blank_check",
            "Flash Blank Check (0xFF)",
            "Flasher",
            "Check whether target flash sectors are blank (0xFF).",
            "{\"bank\": 0, \"addr\": \"0x00000000\", \"len\": \"64K\", \"slot\": 0}",
            json!({
                "type": "object",
                "properties": {
                    "bank": { "type": "integer", "default": 0 },
                    "addr": { "type": "string", "default": "0x00000000" },
                    "len": { "type": "string", "default": "64K" },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 },
                    "target_cfg": { "type": "string" }
                }
            }),
            any_obj.clone(),
        ),
        ro_tool(
            "sigprobe_flash_verify",
            "Verify Target Flash",
            "Flasher",
            "Verify target flash against a firmware image (with optional expected CRC-32/SHA-256 hash gates).",
            "{\"file\": \"/tmp/sigprobe-renesas-sample.mot\", \"slot\": 0}",
            json!({
                "type": "object",
                "required": ["file"],
                "properties": {
                    "file": { "type": "string" },
                    "bank": { "type": "integer", "default": 0 },
                    "addr": { "type": "string", "default": "0x00000000" },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 },
                    "target_cfg": { "type": "string" },
                    "expect_crc32": { "type": "string" },
                    "expect_sha256": { "type": "string" }
                }
            }),
            any_obj.clone(),
        ),
        ro_tool(
            "sigprobe_flash_read",
            "Readback / Dump Flash",
            "Flasher",
            "Readback/dump target flash memory into a local binary file and report CRC-32/SHA-256.",
            "{\"output\": \"/tmp/dump.bin\", \"len\": \"4K\", \"slot\": 0}",
            json!({
                "type": "object",
                "properties": {
                    "output": { "type": "string", "description": "Optional output path; defaults to a unique temp file." },
                    "bank": { "type": "integer", "default": 0 },
                    "addr": { "type": "string", "default": "0x00000000" },
                    "len": { "type": "string", "default": "4K" },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 },
                    "target_cfg": { "type": "string" }
                }
            }),
            any_obj.clone(),
        ),
        McpToolSpec {
            name: "sigprobe_flash_write",
            title: "Program Flash Image",
            category: "Flasher",
            description: "DESTRUCTIVE: Program a firmware image to target flash. Requires server --allow-writes AND confirm=true (in 2026-07-28 mode, omitting confirm returns MRTR/task `input_required` elicitation).",
            read_only: false,
            destructive: true,
            idempotent: false,
            supports_task: true,
            example_args_json: "{\"file\": \"/tmp/sigprobe-renesas-sample.mot\", \"confirm\": false, \"slot\": 0}",
            input_schema: json!({
                "type": "object",
                "required": ["file"],
                "properties": {
                    "file": { "type": "string" },
                    "confirm": { "type": "boolean", "description": "Must be true to authorize writing flash; omit in 2026-07-28 mode to trigger elicitation." },
                    "bank": { "type": "integer", "default": 0 },
                    "addr": { "type": "string", "default": "0x00000000" },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 },
                    "erase_before_write": { "type": "boolean", "default": true },
                    "full_bank_erase": { "type": "boolean", "default": false },
                    "verify_after_write": { "type": "boolean", "default": true },
                    "reset_after_flash": { "type": "boolean", "default": true },
                    "target_cfg": { "type": "string" },
                    "expect_crc32": { "type": "string" },
                    "expect_sha256": { "type": "string" }
                }
            }),
            output_schema: any_obj.clone(),
        },
        McpToolSpec {
            name: "sigprobe_flash_erase",
            title: "Erase Target Flash",
            category: "Flasher",
            description: "DESTRUCTIVE: Erase target flash range or full bank. Requires server --allow-writes AND confirm=true (in 2026-07-28 mode, omitting confirm returns MRTR/task `input_required` elicitation).",
            read_only: false,
            destructive: true,
            idempotent: false,
            supports_task: true,
            example_args_json: "{\"addr\": \"0x00000000\", \"len\": \"64K\", \"full\": false, \"confirm\": false}",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "confirm": { "type": "boolean", "description": "Must be true to authorize erasing flash; omit in 2026-07-28 mode to trigger elicitation." },
                    "bank": { "type": "integer", "default": 0 },
                    "addr": { "type": "string", "default": "0x00000000" },
                    "len": { "type": "string", "default": "64K" },
                    "full": { "type": "boolean", "default": false },
                    "slot": { "type": "integer", "minimum": 0, "default": 0 },
                    "target_cfg": { "type": "string" }
                }
            }),
            output_schema: any_obj,
        },
    ]
}

pub fn mcp_resources() -> Value {
    json!([
        {
            "uri": "sigprobe://bench/snapshot",
            "name": "Bench Snapshot (JSON)",
            "description": "Latest multi-board hardware diagnostic snapshot.",
            "mimeType": "application/json",
            "icons": icon_for_category("Diagnostics")
        },
        {
            "uri": "sigprobe://bench/report.md",
            "name": "Bench Diagnostic Report (Markdown)",
            "description": "Human-readable diagnostic report across all connected channels.",
            "mimeType": "text/markdown",
            "icons": icon_for_category("Diagnostics")
        },
        {
            "uri": "sigprobe://config/current",
            "name": "Active Probe Config",
            "description": "Active ProbeConfig JSON including aliases and custom USB VID:PID rules.",
            "mimeType": "application/json",
            "icons": icon_for_category("Config")
        },
        {
            "uri": "sigprobe://system/udev-rules",
            "name": "Linux udev Rules (99-sigprobe.rules)",
            "description": "Non-root USB/serial access rules with ModemManager ignore flags.",
            "mimeType": "text/plain",
            "icons": icon_for_category("Lab / System")
        },
        {
            "uri": "sigprobe://system/probes",
            "name": "Supported Hardware & Flasher Catalog",
            "description": "All built-in USB probe VID:PID signatures, OpenOCD interface mappings, flash presets, firmware formats, and MCP extensions.",
            "mimeType": "application/json",
            "icons": icon_for_category("Lab / System")
        }
    ])
}

pub fn mcp_resource_templates() -> Value {
    json!([
        {
            "uriTemplate": "sigprobe://device/{kind}/{slot}",
            "name": "Channel Telemetry & Pinout",
            "description": "Live telemetry, rail voltage, TAP chain, JEDEC registers, UART stats, and pins for one probe slot (`kind`: jtag|cheetah|renesas).",
            "mimeType": "application/json",
            "icons": icon_for_category("Diagnostics")
        },
        {
            "uriTemplate": "sigprobe://device/{kind}/{slot}/checks",
            "name": "Channel Diagnostic Checks",
            "description": "Diagnostic check rows and remediation steps for a single channel slot.",
            "mimeType": "application/json",
            "icons": icon_for_category("Diagnostics")
        },
        {
            "uriTemplate": "sigprobe://flash/preset/{family}",
            "name": "Flash Target Preset",
            "description": "Default base address, sector size, OpenOCD target `.cfg`, and transport for a family preset (e.g. rcar, rz, stm32f4, rp2040, esp32s3).",
            "mimeType": "application/json",
            "icons": icon_for_category("Flasher")
        },
        {
            "uriTemplate": "sigprobe://audit/recent/{limit}",
            "name": "Recent Agent Audit Events",
            "description": "Most recent JSONL audit events across MCP stdio, Streamable HTTP, and the GUI sandbox.",
            "mimeType": "application/json",
            "icons": icon_for_category("Lab / System")
        }
    ])
}

pub fn mcp_prompts() -> Value {
    json!([
        {
            "name": "diagnose_bench",
            "description": "Run scan, full check, and root-cause diagnosis, then propose minimal fixes for every fault or warning.",
            "arguments": [],
            "icons": icon_for_category("Diagnostics")
        },
        {
            "name": "verify_firmware_release",
            "description": "Inspect a firmware image, enforce golden CRC-32/SHA-256 gates, and verify it against target flash without writing.",
            "arguments": [
                { "name": "file", "description": "Path to firmware image", "required": true },
                { "name": "expect_crc32", "description": "Expected IEEE CRC-32 hex", "required": false }
            ],
            "icons": icon_for_category("Flasher")
        },
        {
            "name": "regression_check",
            "description": "Run a short stability soak (or async task) and compare the bench against a saved Golden Baseline.",
            "arguments": [
                { "name": "baseline_path", "description": "Path to Golden Baseline JSON", "required": true }
            ],
            "icons": icon_for_category("Lab / System")
        },
        {
            "name": "debug_usb_permissions",
            "description": "Audit Linux USB nodes, plugdev/dialout groups, ModemManager ignore flags, and udev rules for non-root probe access.",
            "arguments": [
                { "name": "vid_pid", "description": "Optional VID:PID to focus on (e.g. 045b:0232)", "required": false }
            ],
            "icons": icon_for_category("Lab / System")
        },
        {
            "name": "inspect_boot_failure",
            "description": "Collect JTAG chain, memory dump around the reset vector, TCK sweep, and Renesas SCIF UART console output to isolate boot failures.",
            "arguments": [
                { "name": "addr", "description": "Reset vector / boot base address", "required": false },
                { "name": "slot", "description": "Probe slot index", "required": false }
            ],
            "icons": icon_for_category("JTAG / SWD")
        }
    ])
}

/// Machine-readable capability catalog exposed via CLI, tool, and `sigprobe://system/probes`.
pub fn probe_catalog_json() -> Value {
    let probes: Vec<Value> = HARDWARE_SIGNATURES
        .iter()
        .map(|s| {
            let fake = UsbDeviceInfo {
                sysfs_name: String::new(),
                bus_num: 0,
                dev_num: 0,
                dev_node: String::new(),
                vid: s.vid,
                pid: s.pid.unwrap_or(0),
                manufacturer: String::new(),
                product: String::new(),
                serial: String::new(),
                speed_mbps: None,
                max_power_ma: None,
                driver: None,
                readable: false,
                writable: false,
                is_root_hub: false,
                matched_target: Some(s.target),
                probe_label: s.label.into(),
                tty_nodes: Vec::new(),
            };
            json!({
                "vid": format!("{:04x}", s.vid),
                "pid": s.pid.map(|p| format!("{p:04x}")).unwrap_or_else(|| "*".into()),
                "target": s.target.short_name(),
                "label": s.label,
                "openocd_interface": s.pid.and_then(|_| openocd_interface_for(&fake))
            })
        })
        .collect();

    let presets: Vec<Value> = RenesasFlashPreset::ALL
        .iter()
        .map(|p| {
            json!({
                "label": p.label(),
                "default_base_addr": format!("0x{:08X}", p.default_base_addr()),
                "default_sector_bytes": p.default_sector_size(),
                "target_cfg": p.default_target_cfg(),
                "transport": p.recommended_transport().label()
            })
        })
        .collect();

    let formats: Vec<&str> = [
        FirmwareFormat::RawBinary,
        FirmwareFormat::IntelHex,
        FirmwareFormat::MotorolaSrec,
        FirmwareFormat::Elf,
        FirmwareFormat::Uf2,
    ]
    .iter()
    .map(|f| f.label())
    .collect();

    let modes: Vec<&str> = FaultProfile::ALL.iter().map(|m| m.label()).collect();

    json!({
        "name": SERVER_NAME,
        "version": env!("CARGO_PKG_VERSION"),
        "protocol_version": MCP_PROTOCOL_VERSION,
        "supported_protocol_versions": SUPPORTED_PROTOCOL_VERSIONS,
        "transports": ["stdio", "streamable_http"],
        "extensions": [MCP_EXT_TASKS],
        "features": [
            "server/discover",
            "stateless_per_request_meta",
            "unsupported_version_error_-32022",
            "output_schema",
            "icons",
            "pagination",
            "cache_hints_ttl_scope",
            "resource_templates",
            "completion/complete",
            "io.modelcontextprotocol/tasks",
            "mrtr_elicitation_input_required",
            "notifications/progress",
            "notifications/cancelled",
            "streamable_http_origin_403"
        ],
        "tool_count": mcp_tools().len(),
        "resource_count": mcp_resources().as_array().map(|a| a.len()).unwrap_or(0),
        "resource_template_count": mcp_resource_templates().as_array().map(|a| a.len()).unwrap_or(0),
        "prompt_count": mcp_prompts().as_array().map(|a| a.len()).unwrap_or(0),
        "firmware_formats": formats,
        "modes": modes,
        "flash_presets": presets,
        "usb_signatures": probes,
        "config_path": default_config_path().display().to_string(),
        "audit_log_path": default_audit_log_path().display().to_string()
    })
}

/// Generates ready-to-paste MCP client configuration for stdio OR Streamable HTTP (`2026-07-28`).
pub fn generate_mcp_client_config(
    client: &str,
    exe_path: &str,
    mode_arg: &str,
    allow_writes: bool,
) -> String {
    generate_mcp_client_config_with_transport(
        client,
        exe_path,
        mode_arg,
        allow_writes,
        "stdio",
        "http://127.0.0.1:8787/mcp",
    )
}

pub fn generate_mcp_client_config_with_transport(
    client: &str,
    exe_path: &str,
    mode_arg: &str,
    allow_writes: bool,
    transport: &str,
    http_url: &str,
) -> String {
    if transport.eq_ignore_ascii_case("http") {
        return match client.to_ascii_lowercase().as_str() {
            "codex" => format!(
                "# ~/.codex/config.toml (MCP {MCP_PROTOCOL_VERSION} Streamable HTTP)\n[mcp_servers.sigprobe]\nurl = \"{http_url}\"\nhttp_headers = {{ \"MCP-Protocol-Version\" = \"{MCP_PROTOCOL_VERSION}\" }}\n"
            ),
            _ => {
                let payload = json!({
                    "mcpServers": {
                        "sigprobe": {
                            "type": "streamable-http",
                            "url": http_url,
                            "headers": {
                                "MCP-Protocol-Version": MCP_PROTOCOL_VERSION
                            }
                        }
                    }
                });
                serde_json::to_string_pretty(&payload).unwrap_or_default()
            }
        };
    }

    let mut args = vec!["--mode".to_string(), mode_arg.to_string(), "mcp".into()];
    if allow_writes {
        args.push("--allow-writes".into());
    }

    match client.to_ascii_lowercase().as_str() {
        "codex" => {
            let quoted_args = args
                .iter()
                .map(|a| format!("\"{a}\""))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "# ~/.codex/config.toml (MCP {MCP_PROTOCOL_VERSION} stdio)\n[mcp_servers.sigprobe]\ncommand = \"{exe_path}\"\nargs = [{quoted_args}]\n"
            )
        }
        _ => {
            let payload = json!({
                "mcpServers": {
                    "sigprobe": {
                        "command": exe_path,
                        "args": args
                    }
                }
            });
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        }
    }
}

pub struct McpServer {
    monitor: BenchMonitor,
    vflash: VirtualFlashStore,
    options: McpServerOptions,
    last_snapshot: Option<BenchSnapshot>,
    tasks: Arc<TaskStore>,
    cancelled_requests: Arc<Mutex<HashSet<String>>>,
}

impl McpServer {
    pub fn new(mode: FaultProfile, config: ProbeConfig, options: McpServerOptions) -> Self {
        Self {
            monitor: BenchMonitor::with_config(mode, config),
            vflash: VirtualFlashStore::default(),
            options,
            last_snapshot: None,
            tasks: Arc::new(TaskStore::default()),
            cancelled_requests: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn mode(&self) -> FaultProfile {
        self.monitor.mode()
    }

    pub fn set_mode(&mut self, mode: FaultProfile) {
        self.monitor.set_mode(mode);
    }

    pub fn set_config(&mut self, config: ProbeConfig) {
        if self.options.source != "test" {
            self.options.audit_log_path = if config.audit_log_enabled {
                Some(resolve_audit_log_path(&config))
            } else {
                None
            };
        }
        self.monitor.set_config(config);
    }

    fn task_ttl_ms(&self) -> u64 {
        let mins = self.monitor.config().mcp_task_ttl_mins.clamp(1, 10_080);
        if mins == 0 {
            TASK_TTL_MS
        } else {
            mins * 60_000
        }
    }

    fn max_tasks(&self) -> usize {
        self.monitor.config().mcp_max_tasks.clamp(5, 512)
    }

    pub fn set_allow_writes(&mut self, allow: bool) {
        self.options.allow_writes = allow;
    }

    pub fn allow_writes(&self) -> bool {
        self.options.allow_writes
    }

    pub fn list_tasks(&self) -> Vec<McpTaskSnapshot> {
        self.tasks.list()
    }

    pub fn run_stdio(&mut self) -> io::Result<()> {
        let stdin = io::stdin();
        let stdout = io::stdout();
        let mut reader = BufReader::new(stdin.lock());
        let mut writer = io::BufWriter::new(stdout.lock());
        let mut line = String::new();

        eprintln!(
            "sigprobe MCP server ready (mode={}, allow_writes={}, protocol={}, extensions=[{}])",
            self.monitor.mode().label(),
            self.options.allow_writes,
            MCP_PROTOCOL_VERSION,
            MCP_EXT_TASKS
        );

        loop {
            line.clear();
            let n = reader.read_line(&mut line)?;
            if n == 0 {
                break;
            }
            let (resp, notifications) = self.handle_json_rpc_with_notifications(&line);
            for note in notifications {
                writeln!(writer, "{note}")?;
            }
            if let Some(body) = resp {
                writeln!(writer, "{body}")?;
            }
            writer.flush()?;
        }
        Ok(())
    }

    /// Processes a single JSON-RPC 2.0 line and returns `Some(json_response)` for requests,
    /// or `None` for blank lines and notifications.
    pub fn handle_json_rpc_line(&mut self, line: &str) -> Option<String> {
        self.handle_json_rpc_with_notifications(line).0
    }

    /// Processes a single JSON-RPC 2.0 line and returns `(optional_response, emitted_notifications)`.
    /// Emitted notifications include `notifications/progress` frames for SSE or stdio streaming.
    pub fn handle_json_rpc_with_notifications(
        &mut self,
        line: &str,
    ) -> (Option<String>, Vec<Value>) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return (None, Vec::new());
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                return (
                    Some(
                        json_rpc_error(Value::Null, -32700, &format!("Parse error: {e}"))
                            .to_string(),
                    ),
                    Vec::new(),
                );
            }
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        // Handle client-to-server cancellation notification even without `id`.
        if id.is_none() {
            if method == "notifications/cancelled"
                && let Some(req_id) = params.get("requestId")
                && let Ok(mut set) = self.cancelled_requests.lock()
            {
                set.insert(req_id.to_string());
            }
            return (None, Vec::new());
        }

        let req_id = id.expect("checked Some");
        let meta = params.get("_meta").and_then(Value::as_object);
        let meta_ver = meta
            .and_then(|m| m.get(MCP_META_PROTOCOL_VERSION))
            .and_then(Value::as_str);

        // Enforce strict per-request version validation under MCP 2026-07-28 (`-32022`).
        if let Some(ver) = meta_ver
            && !SUPPORTED_PROTOCOL_VERSIONS.contains(&ver)
        {
            let err = json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {
                    "code": MCP_ERR_UNSUPPORTED_VERSION,
                    "message": "Unsupported protocol version",
                    "data": {
                        "supported": SUPPORTED_PROTOCOL_VERSIONS,
                        "requested": ver
                    }
                }
            });
            return (Some(err.to_string()), Vec::new());
        }

        let is_modern = meta_ver == Some(MCP_PROTOCOL_VERSION)
            || (meta_ver.is_none() && method == "server/discover");
        let client_supports_tasks = meta
            .and_then(|m| m.get(MCP_META_CLIENT_CAPABILITIES))
            .and_then(|c| c.get("extensions"))
            .and_then(|e| e.get(MCP_EXT_TASKS))
            .is_some();
        let progress_token = meta.and_then(|m| m.get("progressToken")).cloned();

        let mut notifications = Vec::new();
        let cursor = params.get("cursor").and_then(Value::as_str);

        let response = match method {
            // --- MCP 2026-07-28 mandatory stateless discovery ---
            "server/discover" => json_rpc_ok(
                req_id,
                json!({
                    "resultType": "complete",
                    "supportedVersions": SUPPORTED_PROTOCOL_VERSIONS,
                    "capabilities": server_capabilities(),
                    "_meta": {
                        MCP_META_SERVER_INFO: server_info()
                    },
                    "instructions": server_instructions(),
                    "ttlMs": 300_000,
                    "cacheScope": "public"
                }),
            ),
            // --- Legacy stateful handshake (2024-11-05 .. 2025-11-25) ---
            "initialize" => {
                let requested = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or(MCP_PROTOCOL_VERSION);
                let negotiated = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
                    requested
                } else {
                    MCP_PROTOCOL_VERSION
                };
                json_rpc_ok(
                    req_id,
                    json!({
                        "protocolVersion": negotiated,
                        "capabilities": server_capabilities(),
                        "serverInfo": server_info(),
                        "instructions": server_instructions()
                    }),
                )
            }
            "ping" => json_rpc_ok(req_id, json!({})),
            "tools/list" => {
                let all: Vec<Value> = mcp_tools()
                    .into_iter()
                    .map(|t| {
                        let mut obj = json!({
                            "name": t.name,
                            "title": t.title,
                            "description": t.description,
                            "icons": icon_for_category(t.category),
                            "inputSchema": t.input_schema,
                            "outputSchema": t.output_schema,
                            "annotations": {
                                "title": t.title,
                                "readOnlyHint": t.read_only,
                                "destructiveHint": t.destructive,
                                "idempotentHint": t.idempotent,
                                "openWorldHint": false
                            }
                        });
                        if t.supports_task {
                            obj["execution"] = json!({ "taskSupport": "optional" });
                        }
                        obj
                    })
                    .collect();
                let (page, next_cursor) = paginate(all, cursor, DEFAULT_PAGE_SIZE);
                let mut res = json!({ "tools": page });
                if let Some(nc) = next_cursor {
                    res["nextCursor"] = json!(nc);
                }
                if is_modern {
                    res["resultType"] = json!("complete");
                    res["ttlMs"] = json!(300_000);
                    res["cacheScope"] = json!("public");
                }
                json_rpc_ok(req_id, res)
            }
            "tools/call" => {
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return (
                        Some(
                            json_rpc_error(req_id, -32602, "Missing tool `name` parameter")
                                .to_string(),
                        ),
                        Vec::new(),
                    );
                };
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));

                let result = self.handle_tools_call(
                    name,
                    &args,
                    is_modern,
                    client_supports_tasks,
                    progress_token,
                    &mut notifications,
                );
                json_rpc_ok(req_id, result)
            }
            "resources/list" => {
                let all = mcp_resources().as_array().cloned().unwrap_or_default();
                let (page, next_cursor) = paginate(all, cursor, DEFAULT_PAGE_SIZE);
                let mut res = json!({ "resources": page });
                if let Some(nc) = next_cursor {
                    res["nextCursor"] = json!(nc);
                }
                if is_modern {
                    res["resultType"] = json!("complete");
                    res["ttlMs"] = json!(60_000);
                    res["cacheScope"] = json!("public");
                }
                json_rpc_ok(req_id, res)
            }
            "resources/templates/list" => {
                let all = mcp_resource_templates()
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let (page, next_cursor) = paginate(all, cursor, DEFAULT_PAGE_SIZE);
                let mut res = json!({ "resourceTemplates": page });
                if let Some(nc) = next_cursor {
                    res["nextCursor"] = json!(nc);
                }
                if is_modern {
                    res["resultType"] = json!("complete");
                    res["ttlMs"] = json!(300_000);
                    res["cacheScope"] = json!("public");
                }
                json_rpc_ok(req_id, res)
            }
            "resources/read" => {
                let Some(uri) = params.get("uri").and_then(Value::as_str) else {
                    return (
                        Some(
                            json_rpc_error(req_id, -32602, "Missing resource `uri` parameter")
                                .to_string(),
                        ),
                        Vec::new(),
                    );
                };
                match self.read_resource(uri) {
                    Ok((mime, text)) => {
                        let mut res = json!({
                            "contents": [{ "uri": uri, "mimeType": mime, "text": text }]
                        });
                        if is_modern {
                            res["resultType"] = json!("complete");
                            res["ttlMs"] = json!(5_000);
                            res["cacheScope"] = json!("private");
                        }
                        json_rpc_ok(req_id, res)
                    }
                    Err(e) => json_rpc_error(req_id, -32602, &e),
                }
            }
            "prompts/list" => {
                let all = mcp_prompts().as_array().cloned().unwrap_or_default();
                let (page, next_cursor) = paginate(all, cursor, DEFAULT_PAGE_SIZE);
                let mut res = json!({ "prompts": page });
                if let Some(nc) = next_cursor {
                    res["nextCursor"] = json!(nc);
                }
                if is_modern {
                    res["resultType"] = json!("complete");
                    res["ttlMs"] = json!(300_000);
                    res["cacheScope"] = json!("public");
                }
                json_rpc_ok(req_id, res)
            }
            "prompts/get" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let p_args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match build_prompt_response(name, &p_args) {
                    Ok(mut val) => {
                        if is_modern {
                            val["resultType"] = json!("complete");
                        }
                        json_rpc_ok(req_id, val)
                    }
                    Err(e) => json_rpc_error(req_id, -32602, &e),
                }
            }
            "completion/complete" => {
                let ref_obj = params.get("ref").cloned().unwrap_or_else(|| json!({}));
                let arg = params.get("argument").cloned().unwrap_or_else(|| json!({}));
                let values = self.complete_argument(&ref_obj, &arg);
                let total = values.len();
                let mut res = json!({
                    "completion": {
                        "values": values,
                        "total": total,
                        "hasMore": false
                    }
                });
                if is_modern {
                    res["resultType"] = json!("complete");
                }
                json_rpc_ok(req_id, res)
            }
            // --- MCP 2026-07-28 `io.modelcontextprotocol/tasks` extension ---
            "tasks/get" => {
                let Some(task_id) = params.get("taskId").and_then(Value::as_str) else {
                    return (
                        Some(
                            json_rpc_error(req_id, -32602, "Missing `taskId` parameter")
                                .to_string(),
                        ),
                        Vec::new(),
                    );
                };
                match self.tasks.get(task_id) {
                    Some(task) => json_rpc_ok(req_id, task_to_mcp_result(&task)),
                    None => json_rpc_error(req_id, -32602, &format!("Unknown taskId: {task_id}")),
                }
            }
            "tasks/update" => {
                let Some(task_id) = params.get("taskId").and_then(Value::as_str) else {
                    return (
                        Some(
                            json_rpc_error(req_id, -32602, "Missing `taskId` parameter")
                                .to_string(),
                        ),
                        Vec::new(),
                    );
                };
                match self.handle_task_update(task_id, &params) {
                    Ok(task) => json_rpc_ok(req_id, task_to_mcp_result(&task)),
                    Err(e) => json_rpc_error(req_id, -32602, &e),
                }
            }
            "tasks/cancel" => {
                let Some(task_id) = params.get("taskId").and_then(Value::as_str) else {
                    return (
                        Some(
                            json_rpc_error(req_id, -32602, "Missing `taskId` parameter")
                                .to_string(),
                        ),
                        Vec::new(),
                    );
                };
                match self.tasks.cancel(task_id) {
                    Some(task) => json_rpc_ok(req_id, json!({ "status": task.status })),
                    None => json_rpc_error(req_id, -32602, &format!("Unknown taskId: {task_id}")),
                }
            }
            other => json_rpc_error(req_id, -32601, &format!("Method not found: {other}")),
        };
        (Some(response.to_string()), notifications)
    }

    fn handle_tools_call(
        &mut self,
        name: &str,
        args: &Value,
        is_modern: bool,
        client_supports_tasks: bool,
        progress_token: Option<Value>,
        notifications: &mut Vec<Value>,
    ) -> Value {
        // 1. Check destructive flash elicitation / MRTR flow when armed and `confirm` omitted.
        let is_flash_write = matches!(name, "sigprobe_flash_write" | "sigprobe_flash_erase");
        if is_flash_write && self.options.allow_writes && args.get("confirm").is_none() && is_modern
        {
            let target_desc = if name == "sigprobe_flash_write" {
                format!(
                    "Write firmware `{}` to flash @ {}",
                    args.get("file").and_then(Value::as_str).unwrap_or("?"),
                    args.get("addr")
                        .and_then(Value::as_str)
                        .unwrap_or("0x00000000")
                )
            } else {
                format!(
                    "Erase target flash @ {} (len {}, full={})",
                    args.get("addr")
                        .and_then(Value::as_str)
                        .unwrap_or("0x00000000"),
                    args.get("len").and_then(Value::as_str).unwrap_or("64K"),
                    args.get("full").and_then(Value::as_bool).unwrap_or(false)
                )
            };

            let input_requests = json!({
                "confirm_flash": {
                    "method": "elicitation/create",
                    "params": {
                        "mode": "form",
                        "message": format!("Confirm destructive hardware operation: {target_desc}"),
                        "requestedSchema": {
                            "type": "object",
                            "required": ["approve"],
                            "properties": {
                                "approve": {
                                    "type": "boolean",
                                    "description": "Set true to authorize modifying target flash memory."
                                }
                            }
                        }
                    }
                }
            });
            let req_state = self.tasks.alloc_id("elicit");

            if client_supports_tasks {
                let task_id = self.tasks.alloc_id("task");
                let now = Utc::now();
                let snap = McpTaskSnapshot {
                    task_id: task_id.clone(),
                    tool: name.to_string(),
                    status: "input_required".into(),
                    progress: 0,
                    total: 1,
                    message: format!("Awaiting approval: {target_desc}"),
                    created_at: now,
                    last_updated_at: now,
                    ttl_ms: self.task_ttl_ms(),
                    poll_interval_ms: TASK_POLL_MS,
                    input_requests: Some(input_requests),
                    request_state: Some(req_state),
                    result_payload: None,
                    is_error: None,
                };
                self.tasks.insert_with_cap(
                    TaskRecord {
                        snapshot: snap.clone(),
                        cancel_flag: Arc::new(AtomicBool::new(false)),
                        pending_approval: Some(PendingApproval::FlashOp {
                            tool_name: name.to_string(),
                            args: args.clone(),
                        }),
                    },
                    self.max_tasks(),
                );
                return task_to_mcp_result(&snap);
            }

            return json!({
                "resultType": "input_required",
                "inputRequests": input_requests,
                "requestState": req_state
            });
        }

        // 2. Async durable task execution for `sigprobe_soak` when negotiated.
        if name == "sigprobe_soak"
            && client_supports_tasks
            && args
                .get("as_task")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            return self.spawn_soak_task(args);
        }

        // 3. Emit progress notifications for soak if progressToken was provided.
        if name == "sigprobe_soak"
            && let Some(tok) = progress_token
        {
            let cycles = args
                .get("cycles")
                .and_then(Value::as_u64)
                .unwrap_or(5)
                .clamp(1, 100) as u32;
            let interval_ms = args
                .get("interval_ms")
                .and_then(Value::as_u64)
                .unwrap_or(20)
                .min(5_000);
            let start = Instant::now();
            self.monitor.start_soak(cycles);
            let mut last = self.monitor.sample(true);
            notifications.push(progress_notification(&tok, 1, cycles, "Soak cycle 1"));
            for i in 1..cycles {
                if interval_ms > 0 {
                    thread::sleep(Duration::from_millis(interval_ms));
                }
                last = self.monitor.sample(true);
                notifications.push(progress_notification(
                    &tok,
                    i + 1,
                    cycles,
                    &format!("Soak cycle {}/{cycles}", i + 1),
                ));
            }
            self.monitor.stop_soak();
            self.last_snapshot = Some(last.clone());
            let payload = serde_json::to_value(&last.soak).unwrap_or(json!({}));
            let summary = format!(
                "Soak completed {}/{} cycles across {} channel(s)",
                last.soak.completed_cycles,
                cycles,
                last.soak.devices.len()
            );
            self.log_audit(
                name,
                true,
                false,
                start.elapsed().as_millis() as u64,
                &summary,
                args,
            );
            let pretty = serde_json::to_string_pretty(&payload).unwrap_or(summary);
            let mut res = json!({
                "content": [{ "type": "text", "text": pretty }],
                "structuredContent": payload,
                "isError": false
            });
            if is_modern {
                res["resultType"] = json!("complete");
            }
            return res;
        }

        // 4. Synchronous tool execution
        let (ok, payload, summary) = self.call_tool(name, args);
        let pretty = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| summary.clone());
        let mut res = json!({
            "content": [{ "type": "text", "text": pretty }],
            "structuredContent": payload,
            "isError": !ok
        });
        if is_modern {
            res["resultType"] = json!("complete");
        }
        res
    }

    fn spawn_soak_task(&self, args: &Value) -> Value {
        let cycles = args
            .get("cycles")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .clamp(1, 100) as u32;
        let interval_ms = args
            .get("interval_ms")
            .and_then(Value::as_u64)
            .unwrap_or(50)
            .min(5_000);
        let task_id = self.tasks.alloc_id("task");
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let now = Utc::now();
        let snap = McpTaskSnapshot {
            task_id: task_id.clone(),
            tool: "sigprobe_soak".into(),
            status: "working".into(),
            progress: 0,
            total: cycles,
            message: format!("Queued soak ({cycles} cycles)"),
            created_at: now,
            last_updated_at: now,
            ttl_ms: self.task_ttl_ms(),
            poll_interval_ms: TASK_POLL_MS,
            input_requests: None,
            request_state: None,
            result_payload: None,
            is_error: None,
        };
        self.tasks.insert_with_cap(
            TaskRecord {
                snapshot: snap.clone(),
                cancel_flag: Arc::clone(&cancel_flag),
                pending_approval: None,
            },
            self.max_tasks(),
        );

        let mode = self.monitor.mode();
        let cfg = self.monitor.config().clone();
        let store = Arc::clone(&self.tasks);
        let audit_path = self.options.audit_log_path.clone();
        let source = self.options.source.clone();
        let tid = task_id.clone();
        let args_clone = args.clone();

        thread::spawn(move || {
            let start = Instant::now();
            let mut mon = BenchMonitor::with_config(mode, cfg);
            mon.start_soak(cycles);
            let mut last = mon.sample(true);
            store.update_progress(&tid, 1, cycles, format!("Soak cycle 1/{cycles}"));
            for i in 1..cycles {
                if cancel_flag.load(Ordering::SeqCst) {
                    mon.stop_soak();
                    store.finish(
                        &tid,
                        "cancelled",
                        format!("Cancelled at cycle {i}/{cycles}"),
                        json!({ "cancelled": true, "completed_cycles": i }),
                        false,
                    );
                    return;
                }
                if interval_ms > 0 {
                    thread::sleep(Duration::from_millis(interval_ms));
                }
                last = mon.sample(true);
                store.update_progress(
                    &tid,
                    i + 1,
                    cycles,
                    format!("Soak cycle {}/{cycles}", i + 1),
                );
            }
            mon.stop_soak();
            let payload = serde_json::to_value(&last.soak).unwrap_or(json!({}));
            let summary = format!(
                "Task soak completed {}/{} cycles across {} channel(s)",
                last.soak.completed_cycles,
                cycles,
                last.soak.devices.len()
            );
            store.finish(&tid, "completed", summary.clone(), payload, false);
            if let Some(p) = audit_path {
                let _ = append_audit_event(
                    &p,
                    &AgentAuditEvent {
                        timestamp: Utc::now(),
                        source,
                        tool: "sigprobe_soak".into(),
                        mode: mode.label().into(),
                        ok: true,
                        denied: false,
                        duration_ms: start.elapsed().as_millis() as u64,
                        summary,
                        args_preview: truncate_preview(&args_clone.to_string(), 140),
                    },
                );
            }
        });

        task_to_mcp_result(&snap)
    }

    fn handle_task_update(
        &mut self,
        task_id: &str,
        params: &Value,
    ) -> Result<McpTaskSnapshot, String> {
        let Some((snap, pending)) = self.tasks.take_pending(task_id) else {
            return Err(format!("Task `{task_id}` is not awaiting input."));
        };
        let approved = params
            .get("responses")
            .and_then(|r| r.get("confirm_flash"))
            .map(|cf| {
                let action = cf.get("action").and_then(Value::as_str).unwrap_or("accept");
                let ok_flag = cf
                    .get("content")
                    .and_then(|c| c.get("approve"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                action == "accept" && ok_flag
            })
            .or_else(|| params.get("approve").and_then(Value::as_bool))
            .unwrap_or(false);

        match pending {
            PendingApproval::FlashOp {
                tool_name,
                mut args,
            } => {
                if !approved {
                    self.tasks.finish(
                        task_id,
                        "cancelled",
                        "User declined flash operation via tasks/update".into(),
                        json!({ "cancelled": true, "reason": "declined" }),
                        false,
                    );
                    self.log_audit(
                        &tool_name,
                        false,
                        true,
                        0,
                        "Declined via tasks/update elicitation",
                        &args,
                    );
                    return self
                        .tasks
                        .get(task_id)
                        .ok_or_else(|| "Task vanished".into());
                }
                if let Some(obj) = args.as_object_mut() {
                    obj.insert("confirm".into(), json!(true));
                }
                let (ok, payload, summary) = self.call_tool(&tool_name, &args);
                self.tasks.finish(
                    task_id,
                    if ok { "completed" } else { "failed" },
                    summary,
                    payload,
                    !ok,
                );
                let _ = snap;
                self.tasks
                    .get(task_id)
                    .ok_or_else(|| "Task vanished".into())
            }
        }
    }

    fn complete_argument(&mut self, ref_obj: &Value, arg: &Value) -> Vec<String> {
        let arg_name = arg.get("name").and_then(Value::as_str).unwrap_or("");
        let prefix = arg
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let uri = ref_obj.get("uri").and_then(Value::as_str).unwrap_or("");
        let candidates: Vec<String> = match arg_name {
            "kind" => vec!["jtag".into(), "cheetah".into(), "renesas".into()],
            "slot" => vec!["0".into(), "1".into()],
            "limit" => vec!["10".into(), "25".into(), "50".into(), "100".into()],
            "family" => vec![
                "rcar".into(),
                "rcar-gen2".into(),
                "rz".into(),
                "rz-five".into(),
                "rza1".into(),
                "ra".into(),
                "rx".into(),
                "rh850".into(),
                "rl78".into(),
                "synergy".into(),
                "stm32f4".into(),
                "stm32h7".into(),
                "rp2040".into(),
                "nrf52".into(),
                "esp32s3".into(),
            ],
            "addr" => vec![
                "0x00000000".into(),
                "0x08000000".into(),
                "0x10000000".into(),
                "0x20000000".into(),
                "0x40000000".into(),
            ],
            "file" => vec!["/tmp/sigprobe-renesas-sample.mot".into()],
            "baseline_path" => vec!["/tmp/sigprobe-golden.json".into()],
            "vid_pid" => {
                let snap = self.monitor.sample(false);
                snap.all_usb_devices
                    .iter()
                    .filter(|d| !d.is_root_hub)
                    .map(UsbDeviceInfo::vid_pid)
                    .collect()
            }
            _ => {
                if uri.contains("flash/preset") {
                    vec![
                        "rcar".into(),
                        "rz".into(),
                        "stm32f4".into(),
                        "rp2040".into(),
                    ]
                } else {
                    Vec::new()
                }
            }
        };
        let mut out: Vec<String> = candidates
            .into_iter()
            .filter(|c| prefix.is_empty() || c.to_ascii_lowercase().starts_with(&prefix))
            .collect();
        out.sort();
        out.dedup();
        out.truncate(100);
        out
    }

    fn read_resource(&mut self, uri: &str) -> Result<(&'static str, String), String> {
        match uri {
            "sigprobe://bench/snapshot" => {
                let snap = self.monitor.sample(false);
                self.last_snapshot = Some(snap.clone());
                serde_json::to_string_pretty(&snap)
                    .map(|s| ("application/json", s))
                    .map_err(|e| e.to_string())
            }
            "sigprobe://bench/report.md" => {
                let snap = self
                    .last_snapshot
                    .clone()
                    .unwrap_or_else(|| self.monitor.sample(false));
                Ok(("text/markdown", export_markdown(&snap)))
            }
            "sigprobe://config/current" => serde_json::to_string_pretty(self.monitor.config())
                .map(|s| ("application/json", s))
                .map_err(|e| e.to_string()),
            "sigprobe://system/udev-rules" => Ok(("text/plain", UDEV_RULES_TEMPLATE.to_string())),
            "sigprobe://system/probes" => serde_json::to_string_pretty(&probe_catalog_json())
                .map(|s| ("application/json", s))
                .map_err(|e| e.to_string()),
            _ if uri.starts_with("sigprobe://device/") => {
                let rest = &uri["sigprobe://device/".len()..];
                let parts: Vec<&str> = rest.split('/').collect();
                if parts.len() < 2 {
                    return Err(format!("Invalid device template URI: {uri}"));
                }
                let kind = parse_target_kind(parts[0])?;
                let slot: usize = parts[1]
                    .parse()
                    .map_err(|_| format!("Invalid slot index in URI: {uri}"))?;
                let checks_only = parts.get(2) == Some(&"checks");
                let snap = self.monitor.sample(false);
                let devs = snap.devices_of(kind);
                let dev = devs
                    .get(slot)
                    .ok_or_else(|| format!("No {} device at slot {slot}", kind.short_name()))?;
                let val = if checks_only {
                    json!({ "device": dev.display_label(), "checks": dev.checks })
                } else {
                    serde_json::to_value(dev).map_err(|e| e.to_string())?
                };
                serde_json::to_string_pretty(&val)
                    .map(|s| ("application/json", s))
                    .map_err(|e| e.to_string())
            }
            _ if uri.starts_with("sigprobe://flash/preset/") => {
                let family = &uri["sigprobe://flash/preset/".len()..];
                let q = family.to_ascii_lowercase();
                let preset = RenesasFlashPreset::ALL
                    .iter()
                    .copied()
                    .find(|p| {
                        p.label().to_ascii_lowercase().contains(&q)
                            || p.default_target_cfg()
                                .unwrap_or("")
                                .to_ascii_lowercase()
                                .contains(&q)
                    })
                    .ok_or_else(|| format!("No flash preset matching `{family}`"))?;
                let val = json!({
                    "label": preset.label(),
                    "default_base_addr": format!("0x{:08X}", preset.default_base_addr()),
                    "default_sector_bytes": preset.default_sector_size(),
                    "target_cfg": preset.default_target_cfg(),
                    "transport": preset.recommended_transport().label()
                });
                serde_json::to_string_pretty(&val)
                    .map(|s| ("application/json", s))
                    .map_err(|e| e.to_string())
            }
            _ if uri.starts_with("sigprobe://audit/recent/") => {
                let lim_s = &uri["sigprobe://audit/recent/".len()..];
                let limit: usize = lim_s.parse().unwrap_or(20).clamp(1, 200);
                let path = self
                    .options
                    .audit_log_path
                    .clone()
                    .unwrap_or_else(default_audit_log_path);
                let events = load_audit_events(&path, limit);
                serde_json::to_string_pretty(
                    &json!({ "path": path.display().to_string(), "events": events }),
                )
                .map(|s| ("application/json", s))
                .map_err(|e| e.to_string())
            }
            _ => Err(format!("Unknown resource URI: {uri}")),
        }
    }

    fn log_audit(
        &self,
        tool: &str,
        ok: bool,
        denied: bool,
        duration_ms: u64,
        summary: &str,
        args: &Value,
    ) {
        if let Some(ref path) = self.options.audit_log_path {
            let event = AgentAuditEvent {
                timestamp: Utc::now(),
                source: self.options.source.clone(),
                tool: tool.to_string(),
                mode: self.monitor.mode().label().to_string(),
                ok,
                denied,
                duration_ms,
                summary: truncate_preview(summary, 180),
                args_preview: truncate_preview(&args.to_string(), 140),
            };
            let _ = append_audit_event(path, &event);
            let cfg = self.monitor.config();
            if let Ok(meta) = fs::metadata(path)
                && meta.len() > (cfg.audit_log_max_events.max(50) as u64) * 320
            {
                let _ = prune_audit_log(path, cfg.audit_log_max_events, cfg.audit_log_max_age_days);
            }
        }
    }

    /// Executes a named SigProbe MCP tool and appends an audit event if configured.
    /// Returns `(ok, structured_json_payload, short_summary)`.
    pub fn call_tool(&mut self, name: &str, args: &Value) -> (bool, Value, String) {
        let start = Instant::now();
        let mut denied = false;
        let (ok, payload, summary) = self.dispatch_tool(name, args, &mut denied);
        let duration_ms = start.elapsed().as_millis() as u64;
        self.log_audit(name, ok, denied, duration_ms, &summary, args);
        (ok, payload, summary)
    }

    fn dispatch_tool(
        &mut self,
        name: &str,
        args: &Value,
        denied: &mut bool,
    ) -> (bool, Value, String) {
        let sim = self.monitor.mode().is_simulated();
        let cfg = self.monitor.config().clone();

        match name {
            "sigprobe_scan" => {
                let snap = self.monitor.sample(false);
                self.last_snapshot = Some(snap.clone());
                let summary = format!(
                    "Scanned {}/{} connected (health {}%, {} ms)",
                    snap.connected_count(),
                    snap.devices.len(),
                    snap.overall_health_pct(),
                    snap.poll_duration_ms
                );
                (
                    true,
                    serde_json::to_value(&snap).unwrap_or(json!({})),
                    summary,
                )
            }
            "sigprobe_check" => {
                let snap = self.monitor.sample(true);
                self.last_snapshot = Some(snap.clone());
                let (fails, warns) = snap.total_faults();
                let summary = format!(
                    "Active check: {}/{} connected, health {}%, {}F/{}W",
                    snap.connected_count(),
                    snap.devices.len(),
                    snap.overall_health_pct(),
                    fails,
                    warns
                );
                (
                    fails == 0,
                    serde_json::to_value(&snap).unwrap_or(json!({})),
                    summary,
                )
            }
            "sigprobe_diagnose" => {
                let active = args
                    .get("active_probe")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let snap = self.monitor.sample(active);
                self.last_snapshot = Some(snap.clone());
                let report = diagnose_snapshot(&snap);
                let summary = format!(
                    "Diagnose: {} finding(s), health {}%, ok={}",
                    report.findings.len(),
                    report.health_pct,
                    report.ok
                );
                (
                    true,
                    serde_json::to_value(&report).unwrap_or(json!({})),
                    summary,
                )
            }
            "sigprobe_device_detail" => {
                let kind_s = args.get("kind").and_then(Value::as_str).unwrap_or("jtag");
                let kind = match parse_target_kind(kind_s) {
                    Ok(k) => k,
                    Err(e) => return err_tool(&e),
                };
                let slot = arg_usize(args, "slot", 0);
                let active = args
                    .get("active_probe")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let snap = self.monitor.sample(active);
                self.last_snapshot = Some(snap.clone());
                let devs = snap.devices_of(kind);
                let Some(dev) = devs.get(slot) else {
                    return err_tool(&format!("No {} device at slot {slot}", kind.short_name()));
                };
                let summary = format!(
                    "{} [{}] — {} ({}%)",
                    dev.display_label(),
                    kind.short_name(),
                    dev.state.label(),
                    dev.metrics.signal_strength_pct
                );
                (
                    true,
                    serde_json::to_value(dev).unwrap_or(json!({})),
                    summary,
                )
            }
            "sigprobe_list_usb" => {
                let include_hubs = args
                    .get("include_root_hubs")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let query = args
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let snap = self.monitor.sample(false);
                self.last_snapshot = Some(snap.clone());
                let devs: Vec<&UsbDeviceInfo> = snap
                    .all_usb_devices
                    .iter()
                    .filter(|d| include_hubs || !d.is_root_hub)
                    .filter(|d| {
                        query.is_empty()
                            || d.probe_label.to_ascii_lowercase().contains(&query)
                            || d.vid_pid().contains(&query)
                            || d.product.to_ascii_lowercase().contains(&query)
                            || d.driver
                                .as_deref()
                                .unwrap_or("")
                                .to_ascii_lowercase()
                                .contains(&query)
                    })
                    .collect();
                let summary = format!("Listed {} USB device(s)", devs.len());
                (true, json!({ "devices": devs }), summary)
            }
            "sigprobe_usb_permission_check" => {
                let filter = args
                    .get("vid_pid")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let snap = self.monitor.sample(false);
                let udev_installed = Path::new("/etc/udev/rules.d/99-sigprobe.rules").exists();
                let devs: Vec<Value> = snap
                    .all_usb_devices
                    .iter()
                    .filter(|d| !d.is_root_hub)
                    .filter(|d| filter.is_empty() || d.vid_pid().contains(&filter))
                    .map(|d| {
                        json!({
                            "vid_pid": d.vid_pid(),
                            "label": d.probe_label,
                            "dev_node": d.dev_node,
                            "readable": d.readable,
                            "writable": d.writable,
                            "matched_target": d.matched_target.map(|t| t.short_name()),
                            "driver": d.driver,
                            "tty_nodes": d.tty_nodes
                        })
                    })
                    .collect();
                let mut recs = Vec::new();
                if !udev_installed {
                    recs.push("Install /etc/udev/rules.d/99-sigprobe.rules (see sigprobe_udev_rules) and run udevadm reload.".to_string());
                }
                if !snap.user_in_plugdev {
                    recs.push("Run `sudo usermod -aG plugdev \"$USER\"` and re-login.".to_string());
                }
                if !snap.user_in_dialout {
                    recs.push("Run `sudo usermod -aG dialout \"$USER\"` and re-login.".to_string());
                }
                let ok = snap.user_in_plugdev && snap.user_in_dialout && udev_installed;
                (
                    true,
                    json!({
                        "ok": ok,
                        "plugdev": snap.user_in_plugdev,
                        "dialout": snap.user_in_dialout,
                        "udev_rule_installed": udev_installed,
                        "devices": devs,
                        "recommendations": recs
                    }),
                    format!(
                        "Permission audit: plugdev={}, dialout={}, udev={}",
                        snap.user_in_plugdev, snap.user_in_dialout, udev_installed
                    ),
                )
            }
            "sigprobe_tck_sweep" => self.sweep_for(TargetKind::Jtag, arg_usize(args, "slot", 0)),
            "sigprobe_spi_sweep" => self.sweep_for(TargetKind::Cheetah, arg_usize(args, "slot", 0)),
            "sigprobe_openocd_cmd" => {
                let Some(cmd) = args.get("command").and_then(Value::as_str) else {
                    return err_tool("Missing required argument `command`.");
                };
                let slot = arg_usize(args, "slot", 0);
                let snap = self.monitor.sample(false);
                let jtags = snap.devices_of(TargetKind::Jtag);
                let usb = jtags.get(slot).and_then(|d| d.usb_device.as_ref());
                match run_openocd_tcl_command(usb, &cfg, cmd, sim) {
                    Ok(out) => (
                        true,
                        json!({ "command": cmd, "slot": slot, "output": out }),
                        format!("OpenOCD `{cmd}` ok"),
                    ),
                    Err(e) => err_tool(&e),
                }
            }
            "sigprobe_target_reset" => {
                let mode = args.get("mode").and_then(Value::as_str).unwrap_or("halt");
                if !matches!(mode, "halt" | "run" | "init") {
                    return err_tool("Invalid reset mode; expected `halt`, `run`, or `init`.");
                }
                let slot = arg_usize(args, "slot", 0);
                let cmd = format!("reset {mode}");
                let snap = self.monitor.sample(false);
                let jtags = snap.devices_of(TargetKind::Jtag);
                let usb = jtags.get(slot).and_then(|d| d.usb_device.as_ref());
                match run_openocd_tcl_command(usb, &cfg, &cmd, sim) {
                    Ok(out) => (
                        true,
                        json!({ "mode": mode, "slot": slot, "output": out }),
                        format!("Target reset `{mode}` ok on JTAG slot #{slot}"),
                    ),
                    Err(e) => err_tool(&e),
                }
            }
            "sigprobe_mem_dump" => {
                let addr_s = args
                    .get("addr")
                    .and_then(Value::as_str)
                    .unwrap_or("0x00000000");
                let len_s = args.get("len").and_then(Value::as_str).unwrap_or("128");
                let base = match parse_u64_addr(addr_s) {
                    Ok(a) => a,
                    Err(e) => return err_tool(&e),
                };
                let len = match parse_byte_length(len_s) {
                    Ok(l) => l.clamp(1, 4096),
                    Err(e) => return err_tool(&e),
                };
                let slot = arg_usize(args, "slot", 0);
                if sim {
                    let bank = args.get("bank").and_then(Value::as_u64).unwrap_or(0) as u32;
                    let data = self.vflash.read(slot, bank, base as usize, len);
                    let crc = crc32_ieee(&data);
                    let hex_dump = format_hex_dump(&data, base, len);
                    (
                        true,
                        json!({
                            "addr": format!("0x{base:08X}"),
                            "bytes": data.len(),
                            "crc32": format!("0x{crc:08X}"),
                            "hex_dump": hex_dump
                        }),
                        format!("Dumped {} B @ 0x{base:08X} (CRC32 0x{crc:08X})", data.len()),
                    )
                } else {
                    let tmp = std::env::temp_dir().join(format!(
                        "sigprobe-memdump-{}-{}.bin",
                        std::process::id(),
                        Utc::now().timestamp_millis()
                    ));
                    let job = FlashJobConfig {
                        preset: RenesasFlashPreset::from_family(cfg.renesas_family),
                        base_address: base,
                        length: len,
                        ..FlashJobConfig::default()
                    };
                    let snap = self.monitor.sample(false);
                    let jtags = snap.devices_of(TargetKind::Jtag);
                    let usb = jtags.get(slot).and_then(|d| d.usb_device.as_ref());
                    let res = execute_flash_operation(
                        FlashOpKind::Readback,
                        slot,
                        usb,
                        &cfg,
                        &job,
                        None,
                        Some(&tmp),
                        false,
                        &mut self.vflash,
                    );
                    let bytes = fs::read(&tmp).ok();
                    let _ = fs::remove_file(&tmp);
                    if res.ok
                        && let Some(data) = bytes
                    {
                        let crc = crc32_ieee(&data);
                        (
                            true,
                            json!({
                                "addr": format!("0x{base:08X}"),
                                "bytes": data.len(),
                                "crc32": format!("0x{crc:08X}"),
                                "hex_dump": format_hex_dump(&data, base, len)
                            }),
                            format!("Dumped {} B @ 0x{base:08X} (CRC32 0x{crc:08X})", data.len()),
                        )
                    } else {
                        err_tool(&res.summary)
                    }
                }
            }
            "sigprobe_spi_xfer" => {
                let Some(hex) = args.get("hex").and_then(Value::as_str) else {
                    return err_tool("Missing required argument `hex`.");
                };
                let slot = arg_usize(args, "slot", 0);
                match transceive_spi_raw(slot, &cfg, hex, sim) {
                    Ok(out) => (
                        true,
                        json!({ "hex": hex, "slot": slot, "output": out }),
                        format!("SPI transfer `{hex}` ok"),
                    ),
                    Err(e) => err_tool(&e),
                }
            }
            "sigprobe_spi_loopback" => {
                let slot = arg_usize(args, "slot", 0);
                let sim_fault = self.monitor.mode() == FaultProfile::SimCheetahMisoStuck;
                match run_spi_loopback_test(slot, &cfg, sim, sim_fault) {
                    Ok(res) => (
                        res.passed,
                        serde_json::to_value(&res).unwrap_or(json!({})),
                        res.summary,
                    ),
                    Err(e) => err_tool(&e),
                }
            }
            "sigprobe_uart_cmd" => {
                let Some(cmd) = args.get("command").and_then(Value::as_str) else {
                    return err_tool("Missing required argument `command`.");
                };
                let slot = arg_usize(args, "slot", 0);
                let snap = self.monitor.sample(false);
                let renesas = snap.devices_of(TargetKind::Renesas);
                let port = renesas
                    .get(slot)
                    .and_then(|d| d.uart.as_ref())
                    .map(|u| u.port.as_str());
                match uart_send_receive(port, cfg.renesas_baud, cmd, sim) {
                    Ok(out) => (
                        true,
                        json!({ "command": cmd, "slot": slot, "output": out }),
                        format!("UART `{cmd}` ok"),
                    ),
                    Err(e) => err_tool(&e),
                }
            }
            "sigprobe_uart_autobaud" => {
                let slot = arg_usize(args, "slot", 0);
                let snap = self.monitor.sample(false);
                let renesas = snap.devices_of(TargetKind::Renesas);
                let port = renesas
                    .get(slot)
                    .and_then(|d| d.uart.as_ref())
                    .map(|u| u.port.as_str());
                match scan_uart_autobaud(port, sim) {
                    Ok((best, list)) => (
                        true,
                        json!({ "best_baud": best, "candidates": list }),
                        format!("Auto-baud detected {best} baud"),
                    ),
                    Err(e) => err_tool(&e),
                }
            }
            "sigprobe_uart_loopback" => {
                let slot = arg_usize(args, "slot", 0);
                let snap = self.monitor.sample(false);
                let renesas = snap.devices_of(TargetKind::Renesas);
                let port = renesas
                    .get(slot)
                    .and_then(|d| d.uart.as_ref())
                    .map(|u| u.port.as_str());
                let sim_fault = self.monitor.mode() == FaultProfile::SimRenesasUartErrors;
                match run_uart_loopback_test(port, cfg.renesas_baud, sim, sim_fault) {
                    Ok(res) => (
                        res.passed,
                        serde_json::to_value(&res).unwrap_or(json!({})),
                        res.summary,
                    ),
                    Err(e) => err_tool(&e),
                }
            }
            "sigprobe_soak" => {
                let cycles = args
                    .get("cycles")
                    .and_then(Value::as_u64)
                    .unwrap_or(5)
                    .clamp(1, 100) as u32;
                let interval_ms = args
                    .get("interval_ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(20)
                    .min(5_000);
                self.monitor.start_soak(cycles);
                let mut last = self.monitor.sample(true);
                for _ in 1..cycles {
                    if interval_ms > 0 {
                        thread::sleep(Duration::from_millis(interval_ms));
                    }
                    last = self.monitor.sample(true);
                }
                self.monitor.stop_soak();
                self.last_snapshot = Some(last.clone());
                let summary = format!(
                    "Soak completed {}/{} cycles across {} channel(s)",
                    last.soak.completed_cycles,
                    cycles,
                    last.soak.devices.len()
                );
                (
                    true,
                    serde_json::to_value(&last.soak).unwrap_or(json!({})),
                    summary,
                )
            }
            "sigprobe_baseline_capture" => {
                let bname = args
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Golden Bench")
                    .to_string();
                let snap = self.monitor.sample(true);
                self.last_snapshot = Some(snap.clone());
                let base = GoldenBaseline::capture(bname.clone(), &snap);
                if let Some(out_path) = args.get("output_path").and_then(Value::as_str) {
                    match serde_json::to_string_pretty(&base)
                        .map_err(|e| e.to_string())
                        .and_then(|s| fs::write(out_path, s).map_err(|e| e.to_string()))
                    {
                        Ok(()) => {}
                        Err(e) => return err_tool(&format!("Failed to write baseline: {e}")),
                    }
                }
                let summary = format!(
                    "Captured baseline '{bname}' ({} active device(s))",
                    base.devices.len()
                );
                (
                    true,
                    serde_json::to_value(&base).unwrap_or(json!({})),
                    summary,
                )
            }
            "sigprobe_baseline_diff" => {
                let Some(path) = args.get("baseline_path").and_then(Value::as_str) else {
                    return err_tool("Missing required argument `baseline_path`.");
                };
                let markdown = args
                    .get("markdown")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let base: GoldenBaseline = match fs::read_to_string(path)
                    .map_err(|e| e.to_string())
                    .and_then(|raw| serde_json::from_str(&raw).map_err(|e| e.to_string()))
                {
                    Ok(b) => b,
                    Err(e) => return err_tool(&format!("Failed to load baseline: {e}")),
                };
                let snap = self.monitor.sample(true);
                self.last_snapshot = Some(snap.clone());
                let diff = compare_against_baseline(&base, &snap);
                let reg = diff.has_regressions();
                let payload = if markdown {
                    json!({
                        "regression": reg,
                        "markdown": export_baseline_diff_markdown(&diff)
                    })
                } else {
                    serde_json::to_value(&diff).unwrap_or(json!({}))
                };
                (
                    !reg,
                    payload,
                    if reg {
                        "Baseline diff detected regression(s)".into()
                    } else {
                        "Baseline diff passed (all match)".into()
                    },
                )
            }
            "sigprobe_report_export" => {
                let format = args
                    .get("format")
                    .and_then(Value::as_str)
                    .unwrap_or("markdown");
                let active = args
                    .get("active_probe")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let snap = self.monitor.sample(active);
                self.last_snapshot = Some(snap.clone());
                let content = match format {
                    "json" => match export_json(&snap) {
                        Ok(s) => s,
                        Err(e) => return err_tool(&e.to_string()),
                    },
                    "csv" => export_csv(&snap),
                    _ => export_markdown(&snap),
                };
                if let Some(out) = args.get("output_path").and_then(Value::as_str)
                    && let Err(e) = fs::write(out, &content)
                {
                    return err_tool(&format!("Failed to write report: {e}"));
                }
                let bytes = content.len();
                (
                    true,
                    json!({ "format": format, "bytes": bytes, "content": content }),
                    format!("Exported {format} report ({bytes} bytes)"),
                )
            }
            "sigprobe_capabilities" => {
                let cat = probe_catalog_json();
                (
                    true,
                    cat,
                    format!(
                        "Capabilities: MCP {MCP_PROTOCOL_VERSION}, {} tools, {} extensions",
                        mcp_tools().len(),
                        1
                    ),
                )
            }
            "sigprobe_audit_query" => {
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(20)
                    .clamp(1, 200) as usize;
                let filter = args.get("filter").and_then(Value::as_str).unwrap_or("all");
                let tool_q = args
                    .get("tool")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let path = self
                    .options
                    .audit_log_path
                    .clone()
                    .unwrap_or_else(default_audit_log_path);
                let events: Vec<AgentAuditEvent> = load_audit_events(&path, 200)
                    .into_iter()
                    .filter(|e| match filter {
                        "errors" => !e.ok && !e.denied,
                        "denied" => e.denied,
                        "writes" => matches!(
                            e.tool.as_str(),
                            "sigprobe_flash_write" | "sigprobe_flash_erase"
                        ),
                        _ => true,
                    })
                    .filter(|e| tool_q.is_empty() || e.tool.to_ascii_lowercase().contains(&tool_q))
                    .take(limit)
                    .collect();
                let count = events.len();
                (
                    true,
                    json!({ "path": path.display().to_string(), "count": count, "events": events }),
                    format!("Returned {count} audit event(s)"),
                )
            }
            "sigprobe_config_get" => (
                true,
                serde_json::to_value(self.monitor.config()).unwrap_or(json!({})),
                format!(
                    "Config loaded ({} aliases, {} custom USB rules)",
                    self.monitor.config().device_aliases.len(),
                    self.monitor.config().custom_usb_rules.len()
                ),
            ),
            "sigprobe_config_set_alias" => {
                let (Some(dev_id), Some(alias)) = (
                    args.get("device_id").and_then(Value::as_str),
                    args.get("alias").and_then(Value::as_str),
                ) else {
                    return err_tool("Missing required `device_id` and `alias` arguments.");
                };
                let persist = args.get("persist").and_then(Value::as_bool).unwrap_or(true);
                let mut next = self.monitor.config().clone();
                if alias.trim().is_empty() {
                    next.device_aliases.remove(dev_id);
                } else {
                    next.device_aliases
                        .insert(dev_id.to_string(), alias.trim().to_string());
                }
                self.monitor.set_config(next.clone());
                if persist && let Err(e) = save_default_config(&next) {
                    return err_tool(&format!("Failed to persist config: {e}"));
                }
                (
                    true,
                    serde_json::to_value(&next).unwrap_or(json!({})),
                    format!("Updated alias for {dev_id} (persist={persist})"),
                )
            }
            "sigprobe_config_set_rule" => {
                let (Some(vid_s), Some(target_s), Some(label)) = (
                    args.get("vid").and_then(Value::as_str),
                    args.get("target").and_then(Value::as_str),
                    args.get("label").and_then(Value::as_str),
                ) else {
                    return err_tool("Missing required `vid`, `target`, and `label` arguments.");
                };
                let vid = match parse_u16_hex(vid_s) {
                    Ok(v) => v,
                    Err(e) => return err_tool(&e),
                };
                let pid = match args.get("pid").and_then(Value::as_str) {
                    None | Some("*") | Some("") => None,
                    Some(p) => match parse_u16_hex(p) {
                        Ok(v) => Some(v),
                        Err(e) => return err_tool(&e),
                    },
                };
                let target = match parse_target_kind(target_s) {
                    Ok(t) => t,
                    Err(e) => return err_tool(&e),
                };
                let persist = args.get("persist").and_then(Value::as_bool).unwrap_or(true);
                let rule = CustomUsbRule {
                    vid,
                    pid,
                    target,
                    label: label.to_string(),
                };
                let mut next = self.monitor.config().clone();
                next.custom_usb_rules
                    .retain(|r| !(r.vid == rule.vid && r.pid == rule.pid));
                let vp = rule.vid_pid_display();
                next.custom_usb_rules.push(rule);
                self.monitor.set_config(next.clone());
                if persist && let Err(e) = save_default_config(&next) {
                    return err_tool(&format!("Failed to persist config: {e}"));
                }
                (
                    true,
                    serde_json::to_value(&next).unwrap_or(json!({})),
                    format!(
                        "Added custom USB rule {vp} -> {} (persist={persist})",
                        target.short_name()
                    ),
                )
            }
            "sigprobe_flash_presets" => {
                let presets: Vec<Value> = RenesasFlashPreset::ALL
                    .iter()
                    .map(|p| {
                        json!({
                            "label": p.label(),
                            "default_base_addr": format!("0x{:08X}", p.default_base_addr()),
                            "default_sector_bytes": p.default_sector_size(),
                            "target_cfg": p.default_target_cfg(),
                            "transport": p.recommended_transport().label()
                        })
                    })
                    .collect();
                let n = presets.len();
                (
                    true,
                    json!({ "presets": presets }),
                    format!("Listed {n} verified flash presets"),
                )
            }
            "sigprobe_flash_inspect" => {
                let Some(file) = args.get("file").and_then(Value::as_str) else {
                    return err_tool("Missing required argument `file`.");
                };
                let addr = match parse_u64_addr(
                    args.get("addr")
                        .and_then(Value::as_str)
                        .unwrap_or("0x00000000"),
                ) {
                    Ok(a) => a,
                    Err(e) => return err_tool(&e),
                };
                let parsed = match inspect_firmware_file(Path::new(file), addr) {
                    Ok(p) => p,
                    Err(e) => return err_tool(&e),
                };
                if let Err(e) = check_expected_hashes(
                    &parsed.info,
                    args.get("expect_crc32").and_then(Value::as_str),
                    args.get("expect_sha256").and_then(Value::as_str),
                ) {
                    return err_tool(&format!("Hash check failed: {e}"));
                }
                let summary = format!(
                    "Inspected {} ({} B, CRC32 0x{:08X})",
                    parsed.info.format.label(),
                    parsed.info.payload_bytes,
                    parsed.info.crc32
                );
                (
                    true,
                    serde_json::to_value(&parsed.info).unwrap_or(json!({})),
                    summary,
                )
            }
            "sigprobe_flash_diff" => {
                let (Some(a), Some(b)) = (
                    args.get("file_a").and_then(Value::as_str),
                    args.get("file_b").and_then(Value::as_str),
                ) else {
                    return err_tool("Missing required arguments `file_a` and `file_b`.");
                };
                let addr = match parse_u64_addr(
                    args.get("addr")
                        .and_then(Value::as_str)
                        .unwrap_or("0x00000000"),
                ) {
                    Ok(a) => a,
                    Err(e) => return err_tool(&e),
                };
                match diff_firmware_files(Path::new(a), Path::new(b), addr) {
                    Ok((ia, ib, diff)) => {
                        let summary = if diff.passed {
                            format!("MATCH: all {} bytes identical", diff.total_bytes)
                        } else {
                            format!(
                                "MISMATCH: {}/{} bytes differ",
                                diff.mismatched_bytes, diff.total_bytes
                            )
                        };
                        (
                            diff.passed,
                            json!({ "file_a": ia, "file_b": ib, "diff": diff }),
                            summary,
                        )
                    }
                    Err(e) => err_tool(&e),
                }
            }
            "sigprobe_flash_blank_check"
            | "sigprobe_flash_verify"
            | "sigprobe_flash_read"
            | "sigprobe_flash_write"
            | "sigprobe_flash_erase" => self.dispatch_flash_tool(name, args, denied),
            "sigprobe_udev_rules" => (
                true,
                json!({
                    "path": "/etc/udev/rules.d/99-sigprobe.rules",
                    "install_cmd": "sudo cp assets/99-sigprobe.rules /etc/udev/rules.d/ && sudo udevadm control --reload-rules && sudo udevadm trigger && sudo usermod -aG plugdev,dialout \"$USER\"",
                    "rules": UDEV_RULES_TEMPLATE
                }),
                "Returned 99-sigprobe.rules template".into(),
            ),
            other => err_tool(&format!("Unknown tool: {other}")),
        }
    }

    fn sweep_for(&mut self, kind: TargetKind, slot: usize) -> (bool, Value, String) {
        let snap = self.monitor.sample(true);
        self.last_snapshot = Some(snap.clone());
        let devs = snap.devices_of(kind);
        let Some(dev): Option<&&TargetSnapshot> = devs.get(slot) else {
            return err_tool(&format!("No {} device at slot {slot}", kind.short_name()));
        };
        let payload = json!({
            "slot": slot,
            "device": dev.display_label(),
            "max_stable_khz": dev.metrics.max_stable_khz,
            "flash": dev.cheetah_flash,
            "points": dev.metrics.clock_sweep
        });
        let summary = format!(
            "{} sweep: max clean {} kHz across {} step(s)",
            dev.display_label(),
            dev.metrics
                .max_stable_khz
                .map(|v| v.to_string())
                .unwrap_or_else(|| "?".into()),
            dev.metrics.clock_sweep.len()
        );
        (true, payload, summary)
    }

    fn dispatch_flash_tool(
        &mut self,
        name: &str,
        args: &Value,
        denied: &mut bool,
    ) -> (bool, Value, String) {
        let is_write = matches!(name, "sigprobe_flash_write" | "sigprobe_flash_erase");
        if is_write {
            if !self.options.allow_writes {
                *denied = true;
                return err_tool(
                    "Refused: write/erase tools are disabled. Restart with `--allow-writes` (or arm writes in the Agent Hub sandbox).",
                );
            }
            if args.get("confirm").and_then(Value::as_bool) != Some(true) {
                *denied = true;
                return err_tool(
                    "Refused: destructive flash operation requires `confirm: true` in tool arguments.",
                );
            }
        }

        let bank = args.get("bank").and_then(Value::as_u64).unwrap_or(0) as u32;
        let slot = arg_usize(args, "slot", 0);
        let base = match parse_u64_addr(
            args.get("addr")
                .and_then(Value::as_str)
                .unwrap_or("0x00000000"),
        ) {
            Ok(a) => a,
            Err(e) => return err_tool(&e),
        };
        let len_default = if name == "sigprobe_flash_read" {
            "4K"
        } else {
            "64K"
        };
        let length = match parse_byte_length(
            args.get("len")
                .and_then(Value::as_str)
                .unwrap_or(len_default),
        ) {
            Ok(l) => l,
            Err(e) => return err_tool(&e),
        };
        let target_cfg = args
            .get("target_cfg")
            .and_then(Value::as_str)
            .map(ToString::to_string);

        let image_path = args.get("file").and_then(Value::as_str).map(PathBuf::from);
        let output_path = args
            .get("output")
            .and_then(Value::as_str)
            .map(PathBuf::from);

        if matches!(name, "sigprobe_flash_write" | "sigprobe_flash_verify")
            && (args.get("expect_crc32").is_some() || args.get("expect_sha256").is_some())
        {
            let Some(ref p) = image_path else {
                return err_tool("Missing required argument `file`.");
            };
            let check = inspect_firmware_file(p, base).and_then(|parsed| {
                check_expected_hashes(
                    &parsed.info,
                    args.get("expect_crc32").and_then(Value::as_str),
                    args.get("expect_sha256").and_then(Value::as_str),
                )
            });
            if let Err(e) = check {
                *denied = true;
                return err_tool(&format!("Refused — hash gate failed: {e}"));
            }
        }

        let op = match name {
            "sigprobe_flash_blank_check" => FlashOpKind::BlankCheck,
            "sigprobe_flash_verify" => FlashOpKind::Verify,
            "sigprobe_flash_read" => FlashOpKind::Readback,
            "sigprobe_flash_write" => FlashOpKind::Write,
            "sigprobe_flash_erase" => FlashOpKind::Erase,
            _ => unreachable!(),
        };

        let job = FlashJobConfig {
            preset: RenesasFlashPreset::from_family(self.monitor.config().renesas_family),
            bank,
            base_address: base,
            length,
            erase_before_write: args
                .get("erase_before_write")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            full_bank_erase: args
                .get("full")
                .or_else(|| args.get("full_bank_erase"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            verify_after_write: args
                .get("verify_after_write")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            reset_after_flash: args
                .get("reset_after_flash")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            target_cfg_override: target_cfg,
        };

        let snap = self.monitor.sample(false);
        let jtags = snap.devices_of(TargetKind::Jtag);
        let usb = jtags.get(slot).and_then(|d| d.usb_device.as_ref());
        let res = execute_flash_operation(
            op,
            slot,
            usb,
            self.monitor.config(),
            &job,
            image_path.as_deref(),
            output_path.as_deref(),
            self.monitor.mode().is_simulated(),
            &mut self.vflash,
        );
        let summary = res.summary.clone();
        (
            res.ok,
            serde_json::to_value(&res).unwrap_or(json!({})),
            summary,
        )
    }
}

fn server_info() -> Value {
    json!({
        "name": SERVER_NAME,
        "version": env!("CARGO_PKG_VERSION")
    })
}

fn server_capabilities() -> Value {
    json!({
        "tools": { "listChanged": false },
        "resources": { "subscribe": false, "listChanged": false },
        "prompts": { "listChanged": false },
        "completions": {},
        "extensions": {
            MCP_EXT_TASKS: {}
        }
    })
}

fn server_instructions() -> &'static str {
    "MCP 2026-07-28 stateless server (with legacy initialize back-compat) for JTAG/SWD, Total Phase Cheetah SPI, and Renesas hardware. Start with `server/discover` (or `sigprobe_diagnose`). Destructive flash writes/erases require --allow-writes and confirm=true (or respond to MRTR/task `input_required` elicitation)."
}

fn task_to_mcp_result(t: &McpTaskSnapshot) -> Value {
    let mut obj = json!({
        "resultType": "task",
        "taskId": t.task_id,
        "status": t.status,
        "progress": t.progress,
        "total": t.total,
        "message": t.message,
        "createdAt": t.created_at.to_rfc3339(),
        "lastUpdatedAt": t.last_updated_at.to_rfc3339(),
        "ttlMs": t.ttl_ms,
        "pollIntervalMs": t.poll_interval_ms
    });
    if let Some(ref ir) = t.input_requests {
        obj["inputRequests"] = ir.clone();
    }
    if let Some(ref rs) = t.request_state {
        obj["requestState"] = json!(rs);
    }
    if let Some(ref p) = t.result_payload {
        let pretty = serde_json::to_string_pretty(p).unwrap_or_default();
        obj["content"] = json!([{ "type": "text", "text": pretty }]);
        obj["structuredContent"] = p.clone();
        obj["isError"] = json!(t.is_error.unwrap_or(false));
    }
    obj
}

fn progress_notification(token: &Value, progress: u32, total: u32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/progress",
        "params": {
            "progressToken": token,
            "progress": progress,
            "total": total,
            "message": message
        }
    })
}

fn paginate(
    items: Vec<Value>,
    cursor: Option<&str>,
    page_size: usize,
) -> (Vec<Value>, Option<String>) {
    let offset = cursor
        .and_then(|c| c.parse::<usize>().ok())
        .unwrap_or(0)
        .min(items.len());
    let end = (offset + page_size).min(items.len());
    let page = items[offset..end].to_vec();
    let next = if end < items.len() {
        Some(end.to_string())
    } else {
        None
    };
    (page, next)
}

fn parse_target_kind(raw: &str) -> Result<TargetKind, String> {
    match raw.to_ascii_lowercase().as_str() {
        "jtag" | "swd" => Ok(TargetKind::Jtag),
        "cheetah" | "spi" => Ok(TargetKind::Cheetah),
        "renesas" | "uart" => Ok(TargetKind::Renesas),
        _ => Err(format!(
            "Unknown target kind `{raw}` (expected jtag, cheetah, or renesas)."
        )),
    }
}

fn parse_u16_hex(raw: &str) -> Result<u16, String> {
    let s = raw.trim().trim_start_matches("0x").trim_start_matches("0X");
    u16::from_str_radix(s, 16).map_err(|_| format!("Invalid 16-bit hex value `{raw}`"))
}

fn build_prompt_response(name: &str, args: &Value) -> Result<Value, String> {
    let text = match name {
        "diagnose_bench" => {
            "Call `sigprobe_scan`, then `sigprobe_check`, then `sigprobe_diagnose`. Summarize connected probes, rail voltages, clock sweep limits, any failing checks, and exact remediation commands.".to_string()
        }
        "verify_firmware_release" => {
            let file = args
                .get("file")
                .and_then(Value::as_str)
                .ok_or("Missing prompt argument `file`.")?;
            let crc = args
                .get("expect_crc32")
                .and_then(Value::as_str)
                .unwrap_or("");
            if crc.is_empty() {
                format!(
                    "Inspect `{file}` with `sigprobe_flash_inspect`, check blank/verify state via `sigprobe_flash_verify` (read-only), and report CRC-32, SHA-256, and match status."
                )
            } else {
                format!(
                    "Inspect `{file}` with `sigprobe_flash_inspect` enforcing `expect_crc32=\"{crc}\"`, verify against target via `sigprobe_flash_verify`, and report any mismatch."
                )
            }
        }
        "regression_check" => {
            let path = args
                .get("baseline_path")
                .and_then(Value::as_str)
                .ok_or("Missing prompt argument `baseline_path`.")?;
            format!(
                "Run `sigprobe_soak` (cycles=5, as_task=true if tasks extension supported), then call `sigprobe_baseline_diff` against `{path}` with `markdown=true`, and report signal/rail/clock regressions."
            )
        }
        "debug_usb_permissions" => {
            let vp = args.get("vid_pid").and_then(Value::as_str).unwrap_or("");
            if vp.is_empty() {
                "Call `sigprobe_usb_permission_check`, `sigprobe_list_usb`, and `sigprobe_udev_rules`. Report missing groups, udev rules, ModemManager ignore flags, and exact commands to fix permissions.".into()
            } else {
                format!(
                    "Call `sigprobe_usb_permission_check` for `vid_pid=\"{vp}\"` and `sigprobe_udev_rules`, then report node rw status and exact udev/group commands."
                )
            }
        }
        "inspect_boot_failure" => {
            let addr = args
                .get("addr")
                .and_then(Value::as_str)
                .unwrap_or("0x00000000");
            let slot = args.get("slot").and_then(Value::as_str).unwrap_or("0");
            format!(
                "Inspect JTAG slot `{slot}` via `sigprobe_device_detail`, run `sigprobe_tck_sweep`, read 256 bytes at `{addr}` via `sigprobe_mem_dump`, and check Renesas SCIF output via `sigprobe_uart_autobaud` + `sigprobe_uart_cmd`."
            )
        }
        _ => return Err(format!("Unknown prompt: {name}")),
    };

    Ok(json!({
        "description": format!("SigProbe guided workflow: {name}"),
        "messages": [
            {
                "role": "user",
                "content": { "type": "text", "text": text }
            }
        ]
    }))
}

fn json_rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn json_rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn err_tool(msg: &str) -> (bool, Value, String) {
    (false, json!({ "error": msg }), msg.to_string())
}

fn arg_usize(args: &Value, key: &str, default: usize) -> usize {
    args.get(key)
        .and_then(Value::as_u64)
        .map(|v| v as usize)
        .unwrap_or(default)
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flasher::generate_sample_srec;

    #[test]
    fn mcp_2026_discover_version_error_templates_completions_and_icons() {
        let mut srv = McpServer::new(
            FaultProfile::SimMultiBoardFleet,
            ProbeConfig::default(),
            McpServerOptions {
                allow_writes: false,
                audit_log_path: None,
                source: "test".into(),
            },
        );

        // Mandatory 2026-07-28 stateless discovery
        let disc_raw = srv
            .handle_json_rpc_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
            )
            .unwrap();
        let disc: Value = serde_json::from_str(&disc_raw).unwrap();
        assert_eq!(disc["result"]["resultType"], "complete");
        assert_eq!(disc["result"]["supportedVersions"][0], "2026-07-28");
        assert!(
            disc["result"]["capabilities"]["extensions"]
                .get(MCP_EXT_TASKS)
                .is_some()
        );
        assert_eq!(
            disc["result"]["_meta"][MCP_META_SERVER_INFO]["name"],
            "sigprobe"
        );

        // Unsupported version returns -32022
        let bad_ver_raw = srv
            .handle_json_rpc_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"1999-01-01"}}}"#,
            )
            .unwrap();
        let bad_ver: Value = serde_json::from_str(&bad_ver_raw).unwrap();
        assert_eq!(bad_ver["error"]["code"], -32022);
        assert_eq!(bad_ver["error"]["data"]["requested"], "1999-01-01");

        // Legacy handshake still works
        let init_raw = srv
            .handle_json_rpc_line(
                r#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
            )
            .unwrap();
        let init: Value = serde_json::from_str(&init_raw).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");

        // Tools include outputSchema & icons and count == 34
        let tools_raw = srv
            .handle_json_rpc_line(
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
            )
            .unwrap();
        let tools: Value = serde_json::from_str(&tools_raw).unwrap();
        let arr = tools["result"]["tools"].as_array().unwrap();
        assert_eq!(arr.len(), 34);
        assert!(arr[0].get("outputSchema").is_some());
        assert!(arr[0].get("icons").is_some());
        assert_eq!(tools["result"]["resultType"], "complete");

        // Resource templates list + dynamic read
        let tmpl_raw = srv
            .handle_json_rpc_line(r#"{"jsonrpc":"2.0","id":5,"method":"resources/templates/list"}"#)
            .unwrap();
        let tmpl: Value = serde_json::from_str(&tmpl_raw).unwrap();
        assert_eq!(
            tmpl["result"]["resourceTemplates"]
                .as_array()
                .unwrap()
                .len(),
            4
        );

        let dev_res_raw = srv
            .handle_json_rpc_line(
                r#"{"jsonrpc":"2.0","id":6,"method":"resources/read","params":{"uri":"sigprobe://device/jtag/0/checks"}}"#,
            )
            .unwrap();
        let dev_res: Value = serde_json::from_str(&dev_res_raw).unwrap();
        let text = dev_res["result"]["contents"][0]["text"].as_str().unwrap();
        assert!(text.contains("checks"));

        // Argument completions
        let comp_raw = srv
            .handle_json_rpc_line(
                r#"{"jsonrpc":"2.0","id":7,"method":"completion/complete","params":{"ref":{"type":"ref/resource","uri":"sigprobe://flash/preset/{family}"},"argument":{"name":"family","value":"r"}}}"#,
            )
            .unwrap();
        let comp: Value = serde_json::from_str(&comp_raw).unwrap();
        let vals = comp["result"]["completion"]["values"].as_array().unwrap();
        assert!(vals.iter().any(|v| v == "rcar"));
    }

    #[test]
    fn mcp_mrtr_elicitation_tasks_and_progress_work() {
        let dir = std::env::temp_dir().join(format!("sigprobe-mcp26-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let fw_path = dir.join("fw.mot");
        fs::write(&fw_path, generate_sample_srec(0, 4096, "MCP26")).unwrap();

        let mut srv = McpServer::new(
            FaultProfile::SimMultiBoardFleet,
            ProbeConfig::default(),
            McpServerOptions {
                allow_writes: true,
                audit_log_path: None,
                source: "test".into(),
            },
        );

        // MRTR input_required when confirm omitted in 2026-07-28 mode without tasks extension
        let req = json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "_meta": { MCP_META_PROTOCOL_VERSION: "2026-07-28" },
                "name": "sigprobe_flash_write",
                "arguments": { "file": fw_path.display().to_string() }
            }
        });
        let mrtr: Value =
            serde_json::from_str(&srv.handle_json_rpc_line(&req.to_string()).unwrap()).unwrap();
        assert_eq!(mrtr["result"]["resultType"], "input_required");
        assert!(mrtr["result"]["inputRequests"]["confirm_flash"].is_object());

        // Task-backed input_required -> tasks/update approve -> completed
        let treq = json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "_meta": {
                    MCP_META_PROTOCOL_VERSION: "2026-07-28",
                    MCP_META_CLIENT_CAPABILITIES: { "extensions": { MCP_EXT_TASKS: {} } }
                },
                "name": "sigprobe_flash_write",
                "arguments": { "file": fw_path.display().to_string() }
            }
        });
        let tres: Value =
            serde_json::from_str(&srv.handle_json_rpc_line(&treq.to_string()).unwrap()).unwrap();
        assert_eq!(tres["result"]["resultType"], "task");
        assert_eq!(tres["result"]["status"], "input_required");
        let task_id = tres["result"]["taskId"].as_str().unwrap().to_string();

        let upd = json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tasks/update",
            "params": {
                "taskId": task_id,
                "responses": {
                    "confirm_flash": { "action": "accept", "content": { "approve": true } }
                }
            }
        });
        let ures: Value =
            serde_json::from_str(&srv.handle_json_rpc_line(&upd.to_string()).unwrap()).unwrap();
        assert_eq!(ures["result"]["status"], "completed");
        assert_eq!(ures["result"]["structuredContent"]["bytes_processed"], 4096);

        // Progress notifications emitted for soak with progressToken
        let soak_req = json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": {
                "_meta": { MCP_META_PROTOCOL_VERSION: "2026-07-28", "progressToken": "p1" },
                "name": "sigprobe_soak",
                "arguments": { "cycles": 2, "interval_ms": 0 }
            }
        });
        let (soak_resp, notes) = srv.handle_json_rpc_with_notifications(&soak_req.to_string());
        assert!(soak_resp.is_some());
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0]["method"], "notifications/progress");

        // Async task soak -> poll until completed
        let async_req = json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "tools/call",
            "params": {
                "_meta": {
                    MCP_META_PROTOCOL_VERSION: "2026-07-28",
                    MCP_META_CLIENT_CAPABILITIES: { "extensions": { MCP_EXT_TASKS: {} } }
                },
                "name": "sigprobe_soak",
                "arguments": { "cycles": 2, "interval_ms": 5, "as_task": true }
            }
        });
        let ares: Value =
            serde_json::from_str(&srv.handle_json_rpc_line(&async_req.to_string()).unwrap())
                .unwrap();
        let soak_tid = ares["result"]["taskId"].as_str().unwrap().to_string();
        let mut completed = false;
        for _ in 0..40 {
            let poll = json!({ "jsonrpc": "2.0", "id": 15, "method": "tasks/get", "params": { "taskId": soak_tid } });
            let pres: Value =
                serde_json::from_str(&srv.handle_json_rpc_line(&poll.to_string()).unwrap())
                    .unwrap();
            if pres["result"]["status"] == "completed" {
                completed = true;
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert!(completed);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_write_double_lock_and_audit_log_work() {
        let dir = std::env::temp_dir().join(format!("sigprobe-mcp-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let audit_path = dir.join("events.jsonl");
        let fw_path = dir.join("fw.mot");
        fs::write(&fw_path, generate_sample_srec(0, 4096, "MCP-TEST")).unwrap();

        let mut ro = McpServer::new(
            FaultProfile::SimMultiBoardFleet,
            ProbeConfig::default(),
            McpServerOptions {
                allow_writes: false,
                audit_log_path: Some(audit_path.clone()),
                source: "mcp".into(),
            },
        );
        let (ok, _, msg) = ro.call_tool(
            "sigprobe_flash_write",
            &json!({ "file": fw_path.display().to_string(), "confirm": true }),
        );
        assert!(!ok);
        assert!(msg.contains("--allow-writes"));

        ro.set_allow_writes(true);
        let (ok2, _, msg2) = ro.call_tool(
            "sigprobe_flash_write",
            &json!({ "file": fw_path.display().to_string(), "confirm": false }),
        );
        assert!(!ok2);
        assert!(msg2.contains("confirm: true"));

        let (ok3, payload3, _) = ro.call_tool(
            "sigprobe_flash_write",
            &json!({ "file": fw_path.display().to_string(), "confirm": true }),
        );
        assert!(ok3);
        assert_eq!(payload3["bytes_processed"], 4096);

        let events = load_audit_events(&audit_path, 10);
        assert_eq!(events.len(), 3);
        assert!(events[0].ok);
        assert!(events[1].denied);
        assert!(events[2].denied);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn diagnose_mem_dump_and_config_generators_work() {
        let mut srv = McpServer::new(
            FaultProfile::SimFloatingVtref,
            ProbeConfig::default(),
            McpServerOptions {
                allow_writes: false,
                audit_log_path: None,
                source: "test".into(),
            },
        );
        let (ok, payload, _) =
            srv.call_tool("sigprobe_mem_dump", &json!({ "addr": "0x0", "len": "64" }));
        assert!(ok);
        assert_eq!(payload["bytes"], 64);

        let (ok_c, _, _) = srv.call_tool(
            "sigprobe_config_set_rule",
            &json!({ "vid": "0x1234", "pid": "0x5678", "target": "renesas", "label": "Test", "persist": false }),
        );
        assert!(ok_c);

        let mut mon = BenchMonitor::new(FaultProfile::SimFloatingVtref);
        let snap = mon.sample(true);
        let rep = diagnose_snapshot(&snap);
        assert!(!rep.ok);
        assert!(!rep.findings.is_empty());

        let codex = generate_mcp_client_config_with_transport(
            "codex",
            "/usr/bin/sigprobe-cli",
            "sim-fleet",
            false,
            "http",
            "http://127.0.0.1:8787/mcp",
        );
        assert!(codex.contains("http://127.0.0.1:8787/mcp"));
        assert!(codex.contains("2026-07-28"));

        let claude = generate_mcp_client_config("claude", "/usr/bin/sigprobe-cli", "live", true);
        assert!(claude.contains("--allow-writes"));
    }
}
