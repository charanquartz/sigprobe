use clap::{Parser, Subcommand, ValueEnum};
use sigprobe_core::model::{BenchSnapshot, CheckSeverity, ConnectionState, FaultProfile, ProbeConfig};
use sigprobe_core::report::{UDEV_RULES_TEMPLATE, export_json, export_markdown};
use sigprobe_core::BenchMonitor;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "sigprobe-cli",
    version,
    about = "Linux hardware diagnostic CLI for JTAG, Total Phase Cheetah SPI, and Renesas boards"
)]
struct Cli {
    /// Hardware mode or simulated fault scenario
    #[arg(long, value_enum, default_value_t = CliMode::Live)]
    mode: CliMode,

    /// Target JTAG TCK frequency in kHz
    #[arg(long, default_value_t = 1000)]
    jtag_khz: u32,

    /// Maximum Cheetah SPI sweep bitrate in kHz (1000..=40000)
    #[arg(long, default_value_t = 40000)]
    cheetah_max_khz: u32,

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
    SimNominal,
    SimWeakJtag,
    SimFloatingVtref,
    SimIntermittentUsb,
    SimCheetahMiso,
    SimRenesasUart,
}

impl From<CliMode> for FaultProfile {
    fn from(m: CliMode) -> Self {
        match m {
            CliMode::Live => FaultProfile::LiveHardware,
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
enum ExportFormat {
    Json,
    Markdown,
}

#[derive(Subcommand)]
enum Commands {
    /// Scan USB probes and serial nodes without running active transactions
    Scan,
    /// Run full active diagnostics (OpenOCD TAP scan, Cheetah SPI sweep, UART ioctls)
    Check {
        /// Output raw JSON
        #[arg(long)]
        json: bool,
    },
    /// Continuously monitor connection state, signal score, and disconnect flaps
    Watch {
        #[arg(long, default_value_t = 1500)]
        interval_ms: u64,
        #[arg(long, default_value_t = 0)]
        count: u64,
    },
    /// Export diagnostic report as JSON or Markdown
    Report {
        #[arg(long, value_enum, default_value_t = ExportFormat::Markdown)]
        format: ExportFormat,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Print Linux udev rules for non-root USB and serial access
    UdevRules,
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
        "SigProbe | {} ({}) | {} | OpenOCD: {}",
        snap.hostname,
        snap.kernel,
        snap.mode.label(),
        snap.openocd_version.as_deref().unwrap_or("not installed")
    );
    println!("{}", "-".repeat(86));
    println!(
        "{:<8} {:<10} {:>6}  {:<7} {:<8} {:<6} ADAPTER",
        "TARGET", "STATE", "SIGNAL", "RAIL", "MAX_CLK", "FLAPS"
    );
    for t in snap.targets() {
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
        println!(
            "{:<8} {}  {:>5}%  {:<7} {:<8} {:<6} {}",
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
                    tap.index, tap.idcode, tap.manufacturer, tap.part_number, tap.version, tap.status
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

fn main() {
    let cli = Cli::parse();
    let use_color = !cli.no_color && std::env::var_os("NO_COLOR").is_none();
    let mut monitor = BenchMonitor::new(cli.mode.into());
    monitor.set_config(ProbeConfig {
        jtag_tck_khz: cli.jtag_khz.clamp(10, 50_000),
        jtag_custom_cfg: None,
        cheetah_max_khz: cli.cheetah_max_khz.clamp(1000, 40_000),
        renesas_baud: cli.uart_baud,
    });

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
                println!("\nSampled: {}", snap.captured_at.format("%H:%M:%S UTC"));
                n += 1;
                if count > 0 && n >= count {
                    break;
                }
                thread::sleep(Duration::from_millis(interval_ms.max(250)));
            }
        }
        Commands::Report { format, output } => {
            let snap = monitor.sample(true);
            let content = match format {
                ExportFormat::Json => export_json(&snap).expect("serialize JSON"),
                ExportFormat::Markdown => export_markdown(&snap),
            };
            if let Some(path) = output {
                fs::write(&path, &content).expect("write report file");
                println!("Wrote {}", path.display());
            } else {
                println!("{content}");
            }
        }
        Commands::UdevRules => {
            print!("{UDEV_RULES_TEMPLATE}");
        }
    }
}
