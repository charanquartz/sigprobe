use clap::{Parser, Subcommand, ValueEnum};
use sigprobe_core::BenchMonitor;
use sigprobe_core::baseline::{GoldenBaseline, compare_against_baseline};
use sigprobe_core::cheetah::{run_spi_loopback_test, transceive_spi_raw};
use sigprobe_core::flasher::{
    FlashJobConfig, FlashOpKind, RenesasFlashPreset, VirtualFlashStore, check_expected_hashes,
    diff_firmware_files, execute_flash_operation, generate_sample_srec, inspect_firmware_file,
    parse_byte_length, parse_u64_addr,
};
use sigprobe_core::jtag::run_openocd_tcl_command;
use sigprobe_core::mcp::{
    McpServer, McpServerOptions, default_audit_log_path, diagnose_snapshot,
    generate_mcp_client_config_with_transport, probe_catalog_json,
};
use sigprobe_core::mcp_http::{McpHttpConfig, run_mcp_http_blocking};
use sigprobe_core::model::{
    BenchSnapshot, CheckSeverity, ConnectionState, FaultProfile, JtagHeaderLayout, JtagTransport,
    ProbeConfig, RenesasFamily, TargetKind,
};
use sigprobe_core::renesas::{run_uart_loopback_test, scan_uart_autobaud, uart_send_receive};
use sigprobe_core::report::{
    UDEV_RULES_TEMPLATE, export_baseline_diff_markdown, export_csv, export_json, export_markdown,
};
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "sigprobe-cli",
    version,
    about = "Linux hardware diagnostic CLI for multi-board JTAG/SWD, Total Phase Cheetah SPI, and Renesas boards"
)]
struct Cli {
    /// Hardware mode or simulated scenario
    #[arg(long, value_enum, default_value_t = CliMode::Live)]
    mode: CliMode,

    /// JTAG/SWD transport protocol
    #[arg(long, value_enum, default_value_t = CliTransport::Jtag)]
    jtag_transport: CliTransport,

    /// JTAG IDC header pinout layout
    #[arg(long, value_enum, default_value_t = CliHeader::Pin10)]
    jtag_header: CliHeader,

    /// Target JTAG TCK frequency in kHz
    #[arg(long, default_value_t = 1000)]
    jtag_khz: u32,

    /// Maximum Cheetah SPI sweep bitrate in kHz (1000..=40000)
    #[arg(long, default_value_t = 40000)]
    cheetah_max_khz: u32,

    /// Cheetah SPI clock mode (0..=3)
    #[arg(long, default_value_t = 0)]
    spi_mode: u8,

    /// Renesas board family preset
    #[arg(long, value_enum, default_value_t = CliRenesasFamily::Rcar)]
    renesas_family: CliRenesasFamily,

    /// Expected Renesas SCIF UART baud rate
    #[arg(long, default_value_t = 115200)]
    uart_baud: u32,

    /// Disable ANSI color codes
    #[arg(long)]
    no_color: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Copy, Clone, ValueEnum)]
enum CliMode {
    Live,
    SimFleet,
    SimNominal,
    SimWeakJtag,
    SimFloatingVtref,
    SimIntermittentUsb,
    SimCheetahMiso,
    SimRenesasUart,
}

impl CliMode {
    fn as_flag(self) -> &'static str {
        match self {
            CliMode::Live => "live",
            CliMode::SimFleet => "sim-fleet",
            CliMode::SimNominal => "sim-nominal",
            CliMode::SimWeakJtag => "sim-weak-jtag",
            CliMode::SimFloatingVtref => "sim-floating-vtref",
            CliMode::SimIntermittentUsb => "sim-intermittent-usb",
            CliMode::SimCheetahMiso => "sim-cheetah-miso",
            CliMode::SimRenesasUart => "sim-renesas-uart",
        }
    }
}

impl From<CliMode> for FaultProfile {
    fn from(m: CliMode) -> Self {
        match m {
            CliMode::Live => FaultProfile::LiveHardware,
            CliMode::SimFleet => FaultProfile::SimMultiBoardFleet,
            CliMode::SimNominal => FaultProfile::SimNominal,
            CliMode::SimWeakJtag => FaultProfile::SimWeakJtagClock,
            CliMode::SimFloatingVtref => FaultProfile::SimFloatingVtref,
            CliMode::SimIntermittentUsb => FaultProfile::SimIntermittentUsb,
            CliMode::SimCheetahMiso => FaultProfile::SimCheetahMisoStuck,
            CliMode::SimRenesasUart => FaultProfile::SimRenesasUartErrors,
        }
    }
}

#[derive(Copy, Clone, ValueEnum)]
enum CliTransport {
    Jtag,
    Swd,
}

impl From<CliTransport> for JtagTransport {
    fn from(t: CliTransport) -> Self {
        match t {
            CliTransport::Jtag => JtagTransport::Jtag,
            CliTransport::Swd => JtagTransport::Swd,
        }
    }
}

#[derive(Copy, Clone, ValueEnum)]
enum CliHeader {
    Pin10,
    Pin20,
}

impl From<CliHeader> for JtagHeaderLayout {
    fn from(h: CliHeader) -> Self {
        match h {
            CliHeader::Pin10 => JtagHeaderLayout::Arm10Pin,
            CliHeader::Pin20 => JtagHeaderLayout::Arm20Pin,
        }
    }
}

#[derive(Copy, Clone, ValueEnum)]
enum CliRenesasFamily {
    Rcar,
    Rz,
    Ra,
    Rx,
    Rh850,
    Rl78,
}

impl From<CliRenesasFamily> for RenesasFamily {
    fn from(f: CliRenesasFamily) -> Self {
        match f {
            CliRenesasFamily::Rcar => RenesasFamily::RCarGen34,
            CliRenesasFamily::Rz => RenesasFamily::RzG2V2,
            CliRenesasFamily::Ra => RenesasFamily::RaCortexM,
            CliRenesasFamily::Rx => RenesasFamily::Rx,
            CliRenesasFamily::Rh850 => RenesasFamily::Rh850,
            CliRenesasFamily::Rl78 => RenesasFamily::Rl78,
        }
    }
}

#[derive(Copy, Clone, ValueEnum)]
enum ExportFormat {
    Json,
    Markdown,
    Csv,
}

#[derive(Subcommand)]
enum BaselineAction {
    /// Capture current connected bench state as a Golden Baseline JSON file
    Capture {
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value = "Golden Bench")]
        name: String,
    },
    /// Compare current bench state against a saved Golden Baseline (exits 2 on regression)
    Diff {
        file: PathBuf,
        #[arg(long)]
        markdown: bool,
    },
}

#[derive(Subcommand)]
enum FlashAction {
    /// Inspect firmware (.bin/.hex/.srec/.mot/.elf/.uf2) and print CRC-32, SHA-256, and load range
    Inspect {
        file: PathBuf,
        #[arg(long, default_value = "0x00000000")]
        addr: String,
        /// Fail if file IEEE CRC-32 does not match this hex value
        #[arg(long)]
        expect_crc32: Option<String>,
        /// Fail if file SHA-256 does not match this 64-char hex digest
        #[arg(long)]
        expect_sha256: Option<String>,
    },
    /// Compare two firmware images (supports cross-format .mot/.hex/.bin/.elf/.uf2 diffs)
    Diff {
        file_a: PathBuf,
        file_b: PathBuf,
        #[arg(long, default_value = "0x00000000")]
        addr: String,
    },
    /// Print sha256sum-compatible digest and IEEE CRC-32 for a firmware image
    Checksum {
        file: PathBuf,
        #[arg(long, default_value = "0x00000000")]
        addr: String,
        #[arg(long)]
        json: bool,
    },
    /// Erase flash bank or address range on a JTAG-connected Renesas target
    Erase {
        #[arg(long, default_value_t = 0)]
        bank: u32,
        #[arg(long, default_value = "0x00000000")]
        addr: String,
        #[arg(long, default_value = "64K")]
        len: String,
        #[arg(long)]
        full: bool,
        #[arg(long)]
        target_cfg: Option<String>,
        /// Confirm modifying a real target (required on live hardware)
        #[arg(long)]
        yes: bool,
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Check whether target flash sectors are blank (0xFF)
    BlankCheck {
        #[arg(long, default_value_t = 0)]
        bank: u32,
        #[arg(long, default_value = "0x00000000")]
        addr: String,
        #[arg(long, default_value = "64K")]
        len: String,
        #[arg(long)]
        target_cfg: Option<String>,
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Program firmware image over JTAG/SWD with optional pre-erase, CRC/byte verify, and reset
    Write {
        file: PathBuf,
        #[arg(long, default_value_t = 0)]
        bank: u32,
        #[arg(long, default_value = "0x00000000")]
        addr: String,
        #[arg(long)]
        no_erase: bool,
        #[arg(long)]
        full_erase: bool,
        #[arg(long)]
        no_verify: bool,
        #[arg(long)]
        no_reset: bool,
        #[arg(long)]
        target_cfg: Option<String>,
        /// Fail before touching flash if image IEEE CRC-32 does not match
        #[arg(long)]
        expect_crc32: Option<String>,
        /// Fail before touching flash if image SHA-256 does not match
        #[arg(long)]
        expect_sha256: Option<String>,
        /// Confirm modifying a real target (required on live hardware)
        #[arg(long)]
        yes: bool,
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Verify target flash contents against a local firmware image (CRC-32, SHA-256 & byte diff)
    Verify {
        file: PathBuf,
        #[arg(long, default_value_t = 0)]
        bank: u32,
        #[arg(long, default_value = "0x00000000")]
        addr: String,
        #[arg(long)]
        target_cfg: Option<String>,
        /// Fail if image IEEE CRC-32 does not match before verifying target
        #[arg(long)]
        expect_crc32: Option<String>,
        /// Fail if image SHA-256 does not match before verifying target
        #[arg(long)]
        expect_sha256: Option<String>,
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Readback / dump flash memory from a Renesas JTAG target to a local binary file
    Read {
        output: PathBuf,
        #[arg(long, default_value_t = 0)]
        bank: u32,
        #[arg(long, default_value = "0x00000000")]
        addr: String,
        #[arg(long, default_value = "4K")]
        len: String,
        #[arg(long)]
        target_cfg: Option<String>,
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Generate a valid Motorola S-Record (.mot) sample firmware image for testing
    GenerateSample {
        output: PathBuf,
        #[arg(long, default_value = "0x00000000")]
        addr: String,
        #[arg(long, default_value = "4K")]
        len: String,
    },
}

#[derive(Subcommand)]
enum Commands {
    /// Scan all connected USB probes and serial nodes without active transactions
    Scan,
    /// Run full active diagnostics across all connected boards (JTAG, Cheetah, Renesas)
    Check {
        /// Output raw JSON
        #[arg(long)]
        json: bool,
    },
    /// Continuously monitor all connected hardware channels
    Watch {
        #[arg(long, default_value_t = 1500)]
        interval_ms: u64,
        #[arg(long, default_value_t = 0)]
        count: u64,
    },
    /// Run a multi-cycle soak / stress test across all connected boards
    Soak {
        #[arg(long, default_value_t = 10)]
        cycles: u32,
        #[arg(long, default_value_t = 250)]
        interval_ms: u64,
        #[arg(long)]
        json: bool,
    },
    /// Capture or compare Golden Baseline hardware regression snapshots
    Baseline {
        #[command(subcommand)]
        action: BaselineAction,
    },
    /// Flash, erase, blank-check, verify, checksum, and readback Renesas JTAG/SWD images
    Flash {
        #[command(subcommand)]
        action: FlashAction,
    },
    /// Execute a raw OpenOCD TCL command against a JTAG probe slot
    OpenocdCmd {
        command: String,
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Shift raw hex bytes over Total Phase Cheetah SPI (e.g. "9F 00 00 00")
    SpiXfer {
        hex: String,
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Run 64-byte PRBS MOSI<->MISO SPI loopback integrity test
    SpiLoopback {
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Send an interactive command to a Renesas SCIF UART console
    UartCmd {
        command: String,
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Scan standard baud rates on a Renesas SCIF UART console
    UartAutobaud {
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Run 64-byte TX<->RX UART loopback integrity test
    UartLoopback {
        #[arg(long, default_value_t = 0)]
        slot: usize,
    },
    /// Export full fleet diagnostic report as Markdown, JSON, or CSV
    Report {
        #[arg(long, value_enum, default_value_t = ExportFormat::Markdown)]
        format: ExportFormat,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Print Linux udev rules for non-root USB and serial access
    UdevRules,
    /// Run a stateless MCP 2026-07-28 JSON-RPC 2.0 server over stdio (with legacy handshake support)
    Mcp {
        /// Enable destructive flash write/erase tools (still requires confirm=true or MRTR elicitation)
        #[arg(long)]
        allow_writes: bool,
        /// Custom JSONL audit log path (defaults to XDG state sigprobe/agent-events.jsonl)
        #[arg(long)]
        audit_log: Option<PathBuf>,
        /// Disable writing tool-call events to the JSONL audit log
        #[arg(long)]
        no_audit_log: bool,
    },
    /// Run a stateless MCP 2026-07-28 Streamable HTTP server (`POST /mcp`, `GET /health`)
    McpHttp {
        /// Bind address (default localhost-only for security)
        #[arg(long, default_value = "127.0.0.1:8787")]
        bind: String,
        /// Enable destructive flash write/erase tools (still requires confirm=true or MRTR elicitation)
        #[arg(long)]
        allow_writes: bool,
        /// Additional allowed HTTP Origin values (localhost/127.0.0.1 are always allowed)
        #[arg(long = "allowed-origin")]
        allowed_origins: Vec<String>,
        /// Optional Bearer token required on POST /mcp
        #[arg(long)]
        auth_token: Option<String>,
        /// Custom JSONL audit log path
        #[arg(long)]
        audit_log: Option<PathBuf>,
        /// Disable writing tool-call events to the JSONL audit log
        #[arg(long)]
        no_audit_log: bool,
    },
    /// Run structured root-cause fault diagnosis with remediation commands & next tool calls
    Diagnose {
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Print ready-to-paste MCP client configuration for Antigravity, Claude, Codex, or Cursor
    AgentConfig {
        /// Target AI agent client format
        #[arg(long, default_value = "antigravity")]
        client: String,
        /// Transport mode: `stdio` or `http` (Streamable HTTP)
        #[arg(long, default_value = "stdio")]
        transport: String,
        /// Endpoint URL used when `--transport http`
        #[arg(long, default_value = "http://127.0.0.1:8787/mcp")]
        url: String,
        /// Include --allow-writes in generated stdio MCP server args
        #[arg(long)]
        allow_writes: bool,
    },
    /// Print machine-readable catalog of supported probes, flash presets, formats, and MCP tools
    Capabilities {
        /// Output compact single-line JSON
        #[arg(long)]
        compact: bool,
    },
}

fn fmt_state(state: ConnectionState, color: bool) -> &'static str {
    if !color {
        return match state {
            ConnectionState::Connected => "CONNECTED",
            ConnectionState::Degraded => "DEGRADED ",
            ConnectionState::PermissionDenied => "NO_PERM  ",
            ConnectionState::Disconnected => "DISCONN  ",
        };
    }
    match state {
        ConnectionState::Connected => "\x1b[1;32mCONNECTED\x1b[0m",
        ConnectionState::Degraded => "\x1b[1;33mDEGRADED \x1b[0m",
        ConnectionState::PermissionDenied => "\x1b[1;35mNO_PERM  \x1b[0m",
        ConnectionState::Disconnected => "\x1b[1;31mDISCONN  \x1b[0m",
    }
}

fn fmt_sev(sev: CheckSeverity, color: bool) -> &'static str {
    if !color {
        return sev.label();
    }
    match sev {
        CheckSeverity::Pass => "\x1b[32mPASS\x1b[0m",
        CheckSeverity::Info => "\x1b[36mINFO\x1b[0m",
        CheckSeverity::Skipped => "\x1b[90mSKIP\x1b[0m",
        CheckSeverity::Warn => "\x1b[33mWARN\x1b[0m",
        CheckSeverity::Fail => "\x1b[31mFAIL\x1b[0m",
    }
}

fn print_summary(snap: &BenchSnapshot, verbose: bool, color: bool) {
    println!(
        "SigProbe | {} ({}) | {} | Devices: {}/{} | Health: {}% | OpenOCD: {}",
        snap.hostname,
        snap.kernel,
        snap.mode.label(),
        snap.connected_count(),
        snap.devices.len(),
        snap.overall_health_pct(),
        snap.openocd_version.as_deref().unwrap_or("not installed")
    );
    println!("{}", "-".repeat(102));
    println!(
        "{:<18} {:<8} {:<10} {:>6}  {:<7} {:<8} {:<5} ADAPTER",
        "CHANNEL", "TYPE", "STATE", "SIGNAL", "RAIL", "MAX_CLK", "FLAPS"
    );
    for t in &snap.devices {
        let rail = t
            .metrics
            .vtarget_mv
            .map(|v| format!("{:.2}V", f64::from(v) / 1000.0))
            .unwrap_or_else(|| "-".into());
        let clk = t
            .metrics
            .max_stable_khz
            .map(|k| {
                if k >= 1000 {
                    format!("{:.1}MHz", f64::from(k) / 1000.0)
                } else {
                    format!("{k}kHz")
                }
            })
            .unwrap_or_else(|| "-".into());
        let label = t.display_label();
        let label_cut: String = label.chars().take(17).collect();
        println!(
            "{:<18} {:<8} {}  {:>5}%  {:<7} {:<8} {:<5} {}",
            label_cut,
            t.kind.short_name(),
            fmt_state(t.state, color),
            t.metrics.signal_strength_pct,
            rail,
            clk,
            t.metrics.disconnect_flaps,
            t.adapter_name
        );

        if verbose {
            for c in &t.checks {
                println!(
                    "  [{}] {:<36} {} (exp: {})",
                    fmt_sev(c.status, color),
                    c.name,
                    c.measured,
                    c.expected
                );
                if let Some(rem) = &c.remediation {
                    println!("         Fix: {rem}");
                }
            }
            for tap in &t.jtag_taps {
                println!(
                    "  TAP #{} 0x{:08X} | {} | Part 0x{:04X} Rev {} | {}",
                    tap.index,
                    tap.idcode,
                    tap.manufacturer,
                    tap.part_number,
                    tap.version,
                    tap.status
                );
            }
            if let Some(flash) = &t.cheetah_flash {
                println!(
                    "  FLASH {} | SR1={:?} SR2={:?} | BUSY:{} WEL:{} BP:{} QE:{}",
                    flash.summary(),
                    flash.sr1,
                    flash.sr2,
                    flash.busy,
                    flash.write_enabled,
                    flash.block_protect_bits,
                    flash.quad_enabled
                );
            }
            if let Some(u) = &t.uart {
                println!(
                    "  UART {} @ {} | CTS:{} DSR:{} DCD:{} | Err F:{} P:{} O:{} BRK:{}",
                    u.port,
                    u.baud_rate,
                    u.cts,
                    u.dsr,
                    u.dcd,
                    u.framing_errors,
                    u.parity_errors,
                    u.overrun_errors,
                    u.break_count
                );
            }
            println!();
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let use_color = !cli.no_color && std::env::var_os("NO_COLOR").is_none();
    let profile: FaultProfile = cli.mode.into();
    let config = ProbeConfig {
        jtag_transport: cli.jtag_transport.into(),
        jtag_tck_khz: cli.jtag_khz.clamp(10, 50_000),
        jtag_header: cli.jtag_header.into(),
        cheetah_max_khz: cli.cheetah_max_khz.clamp(1000, 40_000),
        cheetah_spi_mode: cli.spi_mode.min(3),
        renesas_family: cli.renesas_family.into(),
        renesas_baud: cli.uart_baud,
        ..ProbeConfig::default()
    };

    let mut monitor = BenchMonitor::with_config(profile, config.clone());

    match cli.command {
        Commands::Scan => {
            let snap = monitor.sample(false);
            print_summary(&snap, false, use_color);
        }
        Commands::Check { json } => {
            let snap = monitor.sample(true);
            if json {
                println!("{}", export_json(&snap).expect("serialize snapshot"));
            } else {
                print_summary(&snap, true, use_color);
            }
        }
        Commands::Watch { interval_ms, count } => {
            let mut n = 0u64;
            loop {
                let snap = monitor.sample(false);
                print!("\x1b[2J\x1b[H");
                print_summary(&snap, false, use_color);
                println!(
                    "\nSampled: {} ({} ms)",
                    snap.captured_at.format("%H:%M:%S UTC"),
                    snap.poll_duration_ms
                );
                n += 1;
                if count > 0 && n >= count {
                    break;
                }
                thread::sleep(Duration::from_millis(interval_ms.max(250)));
            }
        }
        Commands::Soak {
            cycles,
            interval_ms,
            json,
        } => {
            let total = cycles.max(1);
            monitor.start_soak(total);
            let mut last = monitor.sample(true);
            for _ in 1..total {
                if interval_ms > 0 {
                    thread::sleep(Duration::from_millis(interval_ms));
                }
                last = monitor.sample(true);
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&last.soak).expect("serialize soak")
                );
            } else {
                println!(
                    "SigProbe Soak Report ({} cycles | {})",
                    last.soak.completed_cycles,
                    last.mode.label()
                );
                println!("{}", "-".repeat(92));
                println!(
                    "{:<20} {:<8} {:>5} {:>5} {:>5} {:>15} {:>10} {:>6}",
                    "DEVICE", "TYPE", "PASS", "DEGR", "FAIL", "MIN/AVG/MAX", "P95_LAT", "FLAPS"
                );
                for d in &last.soak.devices {
                    let lbl: String = d.label.chars().take(19).collect();
                    println!(
                        "{:<20} {:<8} {:>5} {:>5} {:>5} {:>3}%/{:>5.1}%/{:>3}% {:>8.1}ms {:>6}",
                        lbl,
                        d.kind.short_name(),
                        d.pass_cycles,
                        d.degraded_cycles,
                        d.fail_cycles,
                        d.min_signal,
                        d.avg_signal,
                        d.max_signal,
                        d.p95_latency_ms,
                        d.max_flaps
                    );
                }
            }
        }
        Commands::Baseline { action } => match action {
            BaselineAction::Capture { output, name } => {
                let snap = monitor.sample(true);
                let base = GoldenBaseline::capture(name, &snap);
                let payload = serde_json::to_string_pretty(&base).expect("serialize baseline");
                if let Err(e) = fs::write(&output, payload) {
                    eprintln!("Failed to write {}: {e}", output.display());
                    return ExitCode::from(1);
                }
                println!(
                    "Captured Golden Baseline '{}' ({} devices) -> {}",
                    base.name,
                    base.devices.len(),
                    output.display()
                );
            }
            BaselineAction::Diff { file, markdown } => {
                let raw = match fs::read_to_string(&file) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("Failed to read {}: {e}", file.display());
                        return ExitCode::from(1);
                    }
                };
                let base: GoldenBaseline = match serde_json::from_str(&raw) {
                    Ok(b) => b,
                    Err(e) => {
                        eprintln!("Invalid baseline JSON: {e}");
                        return ExitCode::from(1);
                    }
                };
                let snap = monitor.sample(true);
                let diff = compare_against_baseline(&base, &snap);
                if markdown {
                    print!("{}", export_baseline_diff_markdown(&diff));
                } else {
                    println!(
                        "Baseline Diff vs '{}' (regressions: {})",
                        diff.baseline_name,
                        diff.has_regressions()
                    );
                    for e in &diff.entries {
                        println!(
                            "  [{:<9}] {:<20} sig {:+}% | {}",
                            e.verdict.label(),
                            e.label,
                            e.signal_delta,
                            e.notes.join("; ")
                        );
                    }
                }
                if diff.has_regressions() {
                    return ExitCode::from(2);
                }
            }
        },
        Commands::Flash { action } => {
            let preset = RenesasFlashPreset::from_family(config.renesas_family);
            let mut vflash = VirtualFlashStore::default();
            let snap = monitor.sample(false);
            let jtag_devs = snap.devices_of(TargetKind::Jtag);

            match action {
                FlashAction::GenerateSample { output, addr, len } => {
                    let base = match parse_u64_addr(&addr) {
                        Ok(a) => a,
                        Err(e) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    };
                    let bytes = match parse_byte_length(&len) {
                        Ok(l) => l,
                        Err(e) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    };
                    let srec = generate_sample_srec(base, bytes, "SIGPROBE-RENESAS-TEST");
                    if let Err(e) = fs::write(&output, srec) {
                        eprintln!("Write failed: {e}");
                        return ExitCode::from(1);
                    }
                    println!(
                        "Generated sample Motorola S-Record ({bytes} B @ 0x{base:08X}) -> {}",
                        output.display()
                    );
                }
                FlashAction::Inspect {
                    file,
                    addr,
                    expect_crc32,
                    expect_sha256,
                } => {
                    let base = match parse_u64_addr(&addr) {
                        Ok(a) => a,
                        Err(e) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    };
                    if expect_crc32.is_some() || expect_sha256.is_some() {
                        match inspect_firmware_file(&file, base).and_then(|p| {
                            check_expected_hashes(
                                &p.info,
                                expect_crc32.as_deref(),
                                expect_sha256.as_deref(),
                            )
                        }) {
                            Ok(()) => {}
                            Err(e) => {
                                eprintln!("Hash check FAILED: {e}");
                                return ExitCode::from(1);
                            }
                        }
                    }
                    let job = FlashJobConfig {
                        preset,
                        base_address: base,
                        ..FlashJobConfig::default()
                    };
                    let res = execute_flash_operation(
                        FlashOpKind::Inspect,
                        0,
                        None,
                        &config,
                        &job,
                        Some(&file),
                        None,
                        profile.is_simulated(),
                        &mut vflash,
                    );
                    print_flash_result(&res);
                    if !res.ok {
                        return ExitCode::from(1);
                    }
                }
                FlashAction::Diff {
                    file_a,
                    file_b,
                    addr,
                } => {
                    let base = match parse_u64_addr(&addr) {
                        Ok(a) => a,
                        Err(e) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    };
                    match diff_firmware_files(&file_a, &file_b, base) {
                        Ok((ia, ib, diff)) => {
                            println!(
                                "A: {} ({}, {} B, CRC32 0x{:08X})",
                                ia.path,
                                ia.format.label(),
                                ia.payload_bytes,
                                ia.crc32
                            );
                            println!(
                                "B: {} ({}, {} B, CRC32 0x{:08X})",
                                ib.path,
                                ib.format.label(),
                                ib.payload_bytes,
                                ib.crc32
                            );
                            if diff.passed {
                                println!("MATCH: all {} bytes identical.", diff.total_bytes);
                            } else {
                                println!(
                                    "MISMATCH: {} / {} byte(s) differ (first @ 0x{:08X}, A=0x{:02X}, B={})",
                                    diff.mismatched_bytes,
                                    diff.total_bytes,
                                    diff.first_mismatch_addr.unwrap_or(base),
                                    diff.first_expected.unwrap_or(0),
                                    diff.first_actual
                                        .map(|v| format!("0x{v:02X}"))
                                        .unwrap_or_else(|| "EOF".into())
                                );
                                return ExitCode::from(2);
                            }
                        }
                        Err(e) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    }
                }
                FlashAction::Checksum { file, addr, json } => {
                    let base = match parse_u64_addr(&addr) {
                        Ok(a) => a,
                        Err(e) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    };
                    match inspect_firmware_file(&file, base) {
                        Ok(parsed) => {
                            if json {
                                println!(
                                    "{}",
                                    serde_json::to_string_pretty(&parsed.info)
                                        .expect("serialize checksum info")
                                );
                            } else {
                                println!(
                                    "{}  {}  (crc32=0x{:08X}, format={}, bytes={})",
                                    parsed.info.sha256,
                                    parsed.info.path,
                                    parsed.info.crc32,
                                    parsed.info.format.label(),
                                    parsed.info.payload_bytes
                                );
                            }
                        }
                        Err(e) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    }
                }
                FlashAction::Erase {
                    bank,
                    addr,
                    len,
                    full,
                    target_cfg,
                    slot,
                    yes,
                } => {
                    if !profile.is_simulated() && !yes {
                        eprintln!(
                            "Refusing to modify live target flash without --yes (this cannot be undone)."
                        );
                        return ExitCode::from(2);
                    }
                    let (base, length) = match (parse_u64_addr(&addr), parse_byte_length(&len)) {
                        (Ok(a), Ok(l)) => (a, l),
                        (Err(e), _) | (_, Err(e)) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    };
                    let job = FlashJobConfig {
                        preset,
                        bank,
                        base_address: base,
                        length,
                        full_bank_erase: full,
                        target_cfg_override: target_cfg,
                        ..FlashJobConfig::default()
                    };
                    let usb = jtag_devs.get(slot).and_then(|d| d.usb_device.as_ref());
                    let res = execute_flash_operation(
                        FlashOpKind::Erase,
                        slot,
                        usb,
                        &config,
                        &job,
                        None,
                        None,
                        profile.is_simulated(),
                        &mut vflash,
                    );
                    print_flash_result(&res);
                    if !res.ok {
                        return ExitCode::from(1);
                    }
                }
                FlashAction::BlankCheck {
                    bank,
                    addr,
                    len,
                    target_cfg,
                    slot,
                } => {
                    let (base, length) = match (parse_u64_addr(&addr), parse_byte_length(&len)) {
                        (Ok(a), Ok(l)) => (a, l),
                        (Err(e), _) | (_, Err(e)) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    };
                    let job = FlashJobConfig {
                        preset,
                        bank,
                        base_address: base,
                        length,
                        target_cfg_override: target_cfg,
                        ..FlashJobConfig::default()
                    };
                    let usb = jtag_devs.get(slot).and_then(|d| d.usb_device.as_ref());
                    let res = execute_flash_operation(
                        FlashOpKind::BlankCheck,
                        slot,
                        usb,
                        &config,
                        &job,
                        None,
                        None,
                        profile.is_simulated(),
                        &mut vflash,
                    );
                    print_flash_result(&res);
                    if !res.ok {
                        return ExitCode::from(2);
                    }
                }
                FlashAction::Write {
                    file,
                    bank,
                    addr,
                    no_erase,
                    full_erase,
                    no_verify,
                    no_reset,
                    target_cfg,
                    expect_crc32,
                    expect_sha256,
                    slot,
                    yes,
                } => {
                    if !profile.is_simulated() && !yes {
                        eprintln!(
                            "Refusing to modify live target flash without --yes (this cannot be undone)."
                        );
                        return ExitCode::from(2);
                    }
                    let base = match parse_u64_addr(&addr) {
                        Ok(a) => a,
                        Err(e) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    };
                    if expect_crc32.is_some() || expect_sha256.is_some() {
                        match inspect_firmware_file(&file, base).and_then(|p| {
                            check_expected_hashes(
                                &p.info,
                                expect_crc32.as_deref(),
                                expect_sha256.as_deref(),
                            )
                        }) {
                            Ok(()) => {}
                            Err(e) => {
                                eprintln!("Refusing to flash — hash check FAILED: {e}");
                                return ExitCode::from(1);
                            }
                        }
                    }
                    let job = FlashJobConfig {
                        preset,
                        bank,
                        base_address: base,
                        erase_before_write: !no_erase,
                        full_bank_erase: full_erase,
                        verify_after_write: !no_verify,
                        reset_after_flash: !no_reset,
                        target_cfg_override: target_cfg,
                        ..FlashJobConfig::default()
                    };
                    let usb = jtag_devs.get(slot).and_then(|d| d.usb_device.as_ref());
                    let res = execute_flash_operation(
                        FlashOpKind::Write,
                        slot,
                        usb,
                        &config,
                        &job,
                        Some(&file),
                        None,
                        profile.is_simulated(),
                        &mut vflash,
                    );
                    print_flash_result(&res);
                    if !res.ok {
                        return ExitCode::from(1);
                    }
                }
                FlashAction::Verify {
                    file,
                    bank,
                    addr,
                    target_cfg,
                    expect_crc32,
                    expect_sha256,
                    slot,
                } => {
                    let base = match parse_u64_addr(&addr) {
                        Ok(a) => a,
                        Err(e) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    };
                    if expect_crc32.is_some() || expect_sha256.is_some() {
                        match inspect_firmware_file(&file, base).and_then(|p| {
                            check_expected_hashes(
                                &p.info,
                                expect_crc32.as_deref(),
                                expect_sha256.as_deref(),
                            )
                        }) {
                            Ok(()) => {}
                            Err(e) => {
                                eprintln!("Hash check FAILED: {e}");
                                return ExitCode::from(1);
                            }
                        }
                    }
                    let job = FlashJobConfig {
                        preset,
                        bank,
                        base_address: base,
                        target_cfg_override: target_cfg,
                        ..FlashJobConfig::default()
                    };
                    let usb = jtag_devs.get(slot).and_then(|d| d.usb_device.as_ref());
                    let res = execute_flash_operation(
                        FlashOpKind::Verify,
                        slot,
                        usb,
                        &config,
                        &job,
                        Some(&file),
                        None,
                        profile.is_simulated(),
                        &mut vflash,
                    );
                    print_flash_result(&res);
                    if !res.ok {
                        return ExitCode::from(2);
                    }
                }
                FlashAction::Read {
                    output,
                    bank,
                    addr,
                    len,
                    target_cfg,
                    slot,
                } => {
                    let (base, length) = match (parse_u64_addr(&addr), parse_byte_length(&len)) {
                        (Ok(a), Ok(l)) => (a, l),
                        (Err(e), _) | (_, Err(e)) => {
                            eprintln!("Error: {e}");
                            return ExitCode::from(1);
                        }
                    };
                    let job = FlashJobConfig {
                        preset,
                        bank,
                        base_address: base,
                        length,
                        target_cfg_override: target_cfg,
                        ..FlashJobConfig::default()
                    };
                    let usb = jtag_devs.get(slot).and_then(|d| d.usb_device.as_ref());
                    let res = execute_flash_operation(
                        FlashOpKind::Readback,
                        slot,
                        usb,
                        &config,
                        &job,
                        None,
                        Some(&output),
                        profile.is_simulated(),
                        &mut vflash,
                    );
                    print_flash_result(&res);
                    if !res.ok {
                        return ExitCode::from(1);
                    }
                }
            }
        }
        Commands::OpenocdCmd { command, slot } => {
            let snap = monitor.sample(false);
            let devs = snap.devices_of(TargetKind::Jtag);
            let usb = devs.get(slot).and_then(|d| d.usb_device.as_ref());
            match run_openocd_tcl_command(usb, &config, &command, profile.is_simulated()) {
                Ok(out) => println!("{out}"),
                Err(e) => {
                    eprintln!("Error: {e}");
                    return ExitCode::from(1);
                }
            }
        }
        Commands::SpiXfer { hex, slot } => {
            match transceive_spi_raw(slot, &config, &hex, profile.is_simulated()) {
                Ok(out) => println!("{out}"),
                Err(e) => {
                    eprintln!("Error: {e}");
                    return ExitCode::from(1);
                }
            }
        }
        Commands::SpiLoopback { slot } => {
            let sim_fault = profile == FaultProfile::SimCheetahMisoStuck;
            match run_spi_loopback_test(slot, &config, profile.is_simulated(), sim_fault) {
                Ok(res) => {
                    println!("{}", res.summary);
                    if !res.passed {
                        return ExitCode::from(2);
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    return ExitCode::from(1);
                }
            }
        }
        Commands::UartCmd { command, slot } => {
            let snap = monitor.sample(false);
            let devs = snap.devices_of(TargetKind::Renesas);
            let port = devs
                .get(slot)
                .and_then(|d| d.uart.as_ref())
                .map(|u| u.port.as_str());
            match uart_send_receive(port, config.renesas_baud, &command, profile.is_simulated()) {
                Ok(out) => println!("{out}"),
                Err(e) => {
                    eprintln!("Error: {e}");
                    return ExitCode::from(1);
                }
            }
        }
        Commands::UartAutobaud { slot } => {
            let snap = monitor.sample(false);
            let devs = snap.devices_of(TargetKind::Renesas);
            let port = devs
                .get(slot)
                .and_then(|d| d.uart.as_ref())
                .map(|u| u.port.as_str());
            match scan_uart_autobaud(port, profile.is_simulated()) {
                Ok((best, list)) => {
                    println!("Detected best SCIF baud: {best}");
                    for c in list {
                        println!(
                            "  {:>7} baud | score {:>3}% ({}/{} ASCII) | {}",
                            c.baud, c.score_pct, c.printable_bytes, c.total_bytes, c.preview
                        );
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    return ExitCode::from(1);
                }
            }
        }
        Commands::UartLoopback { slot } => {
            let snap = monitor.sample(false);
            let devs = snap.devices_of(TargetKind::Renesas);
            let port = devs
                .get(slot)
                .and_then(|d| d.uart.as_ref())
                .map(|u| u.port.as_str());
            let sim_fault = profile == FaultProfile::SimRenesasUartErrors;
            match run_uart_loopback_test(
                port,
                config.renesas_baud,
                profile.is_simulated(),
                sim_fault,
            ) {
                Ok(res) => {
                    println!("{}", res.summary);
                    if !res.passed {
                        return ExitCode::from(2);
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    return ExitCode::from(1);
                }
            }
        }
        Commands::Report { format, output } => {
            let snap = monitor.sample(true);
            let content = match format {
                ExportFormat::Json => export_json(&snap).expect("serialize JSON"),
                ExportFormat::Markdown => export_markdown(&snap),
                ExportFormat::Csv => export_csv(&snap),
            };
            if let Some(path) = output {
                if let Err(e) = fs::write(&path, &content) {
                    eprintln!("Failed to write {}: {e}", path.display());
                    return ExitCode::from(1);
                }
                println!("Wrote {}", path.display());
            } else if content.ends_with('\n') {
                print!("{content}");
            } else {
                println!("{content}");
            }
        }
        Commands::UdevRules => {
            print!("{UDEV_RULES_TEMPLATE}");
        }
        Commands::Mcp {
            allow_writes,
            audit_log,
            no_audit_log,
        } => {
            let audit_log_path = if no_audit_log {
                None
            } else {
                Some(audit_log.unwrap_or_else(default_audit_log_path))
            };
            let mut server = McpServer::new(
                profile,
                config,
                McpServerOptions {
                    allow_writes,
                    audit_log_path,
                    source: "mcp".into(),
                },
            );
            if let Err(e) = server.run_stdio() {
                eprintln!("MCP server error: {e}");
                return ExitCode::from(1);
            }
        }
        Commands::McpHttp {
            bind,
            allow_writes,
            allowed_origins,
            auth_token,
            audit_log,
            no_audit_log,
        } => {
            let audit_log_path = if no_audit_log {
                None
            } else {
                Some(audit_log.unwrap_or_else(default_audit_log_path))
            };
            let server = Arc::new(Mutex::new(McpServer::new(
                profile,
                config,
                McpServerOptions {
                    allow_writes,
                    audit_log_path,
                    source: "http".into(),
                },
            )));
            if let Err(e) = run_mcp_http_blocking(
                server,
                McpHttpConfig {
                    bind,
                    allowed_origins,
                    auth_token,
                },
            ) {
                eprintln!("MCP HTTP server error: {e}");
                return ExitCode::from(1);
            }
        }
        Commands::Diagnose { json } => {
            let snap = monitor.sample(true);
            let report = diagnose_snapshot(&snap);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serialize diagnose report")
                );
            } else {
                println!(
                    "SigProbe Diagnosis | {} | Health: {}% | Connected: {}/{} | Findings: {}",
                    report.mode,
                    report.health_pct,
                    report.connected,
                    report.total,
                    report.findings.len()
                );
                for note in &report.host_notes {
                    println!("  Host: {note}");
                }
                for f in &report.findings {
                    println!(
                        "\n[{}] {} — {}",
                        f.severity.to_ascii_uppercase(),
                        f.target,
                        f.title
                    );
                    println!("  Evidence: {}", f.evidence);
                    for r in &f.remediation {
                        println!("  Fix: {r}");
                    }
                    if !f.suggested_tools.is_empty() {
                        println!("  Next tools: {}", f.suggested_tools.join(", "));
                    }
                }
            }
            if report.findings.iter().any(|f| f.severity == "fail") {
                return ExitCode::from(2);
            }
        }
        Commands::AgentConfig {
            client,
            transport,
            url,
            allow_writes,
        } => {
            let exe = std::env::current_exe()
                .ok()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "sigprobe-cli".into());
            print!(
                "{}",
                generate_mcp_client_config_with_transport(
                    &client,
                    &exe,
                    cli.mode.as_flag(),
                    allow_writes,
                    &transport,
                    &url,
                )
            );
            println!();
        }
        Commands::Capabilities { compact } => {
            let cat = probe_catalog_json();
            let text = if compact {
                serde_json::to_string(&cat)
            } else {
                serde_json::to_string_pretty(&cat)
            }
            .expect("serialize capabilities");
            println!("{text}");
        }
    }

    ExitCode::SUCCESS
}

fn print_flash_result(res: &sigprobe_core::flasher::FlashOpResult) {
    println!(
        "[{}] {} — {}",
        if res.ok { "PASS" } else { "FAIL" },
        res.op.label(),
        res.summary
    );
    for step in &res.steps {
        println!("  • {step}");
    }
    if let Some(crc) = res.expected_crc32 {
        println!("  Expected CRC-32 : 0x{crc:08X}");
    }
    if let Some(crc) = res.target_crc32 {
        println!("  Target   CRC-32 : 0x{crc:08X}");
    }
    if let Some(sha) = &res.expected_sha256 {
        println!("  Expected SHA-256: {sha}");
    }
    if let Some(sha) = &res.target_sha256 {
        println!("  Target   SHA-256: {sha}");
    }
    if let Some(hex) = &res.hex_preview {
        println!("\nData Preview:\n{hex}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_fleet_soak_spi_and_flash_subcommands() {
        let c1 = Cli::try_parse_from([
            "sigprobe-cli",
            "--mode",
            "sim-fleet",
            "soak",
            "--cycles",
            "5",
        ])
        .expect("parse soak");
        assert!(matches!(c1.mode, CliMode::SimFleet));

        let c2 = Cli::try_parse_from([
            "sigprobe-cli",
            "--mode",
            "sim-nominal",
            "--spi-mode",
            "3",
            "spi-xfer",
            "9F 00 00 00",
        ])
        .expect("parse spi-xfer");
        assert_eq!(c2.spi_mode, 3);

        let c3 = Cli::try_parse_from([
            "sigprobe-cli",
            "--mode",
            "sim-fleet",
            "--jtag-transport",
            "swd",
            "--jtag-header",
            "pin20",
            "--renesas-family",
            "rh850",
            "report",
            "--format",
            "csv",
        ])
        .expect("parse csv report");
        assert!(matches!(c3.jtag_transport, CliTransport::Swd));
        assert!(matches!(c3.renesas_family, CliRenesasFamily::Rh850));

        let c4 = Cli::try_parse_from([
            "sigprobe-cli",
            "--mode",
            "sim-fleet",
            "flash",
            "write",
            "ipl.mot",
            "--addr",
            "0x00000000",
            "--slot",
            "1",
        ])
        .expect("parse flash write");
        assert!(matches!(c4.command, Commands::Flash { .. }));

        let c5 = Cli::try_parse_from([
            "sigprobe-cli",
            "--mode",
            "sim-fleet",
            "mcp",
            "--allow-writes",
        ])
        .expect("parse mcp");
        assert!(matches!(c5.command, Commands::Mcp { .. }));

        let c6 = Cli::try_parse_from([
            "sigprobe-cli",
            "--mode",
            "sim-weak-jtag",
            "diagnose",
            "--json",
        ])
        .expect("parse diagnose");
        assert!(matches!(c6.command, Commands::Diagnose { .. }));

        let c7 = Cli::try_parse_from([
            "sigprobe-cli",
            "--mode",
            "sim-fleet",
            "mcp-http",
            "--bind",
            "127.0.0.1:8799",
            "--allowed-origin",
            "http://localhost:3000",
        ])
        .expect("parse mcp-http");
        assert!(matches!(c7.command, Commands::McpHttp { .. }));
    }
}
