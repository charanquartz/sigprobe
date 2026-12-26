use crate::model::BenchSnapshot;
use std::fmt::Write;

/// Exports a full bench diagnostic snapshot as pretty-printed JSON.
pub fn export_json(snapshot: &BenchSnapshot) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(snapshot)
}

/// Exports a human-readable Markdown hardware bench diagnostic report.
pub fn export_markdown(snapshot: &BenchSnapshot) -> String {
    let mut md = String::with_capacity(4096);
    let _ = writeln!(md, "# SigProbe Hardware Diagnostic Report\n");
    let _ = writeln!(
        md,
        "- **Captured:** {}",
        snapshot.captured_at.format("%Y-%m-%d %H:%M:%S UTC")
    );
    let _ = writeln!(
        md,
        "- **Host:** `{}` (Linux `{}`)",
        snapshot.hostname, snapshot.kernel
    );
    let _ = writeln!(md, "- **Mode:** {}", snapshot.mode.label());
    let _ = writeln!(
        md,
        "- **OpenOCD:** {}",
        snapshot.openocd_version.as_deref().unwrap_or("Not installed")
    );
    let _ = writeln!(
        md,
        "- **Groups:** `plugdev={}` | `dialout={}`",
        snapshot.user_in_plugdev, snapshot.user_in_dialout
    );
    let _ = writeln!(
        md,
        "- **Overall Connected Signal Health:** **{}%**\n",
        snapshot.overall_health_pct()
    );

    let _ = writeln!(md, "## Summary\n");
    let _ = writeln!(
        md,
        "| Target | State | Signal | VTref/Rail | Max Clock | Flaps | Adapter |"
    );
    let _ = writeln!(md, "| :--- | :--- | ---: | ---: | ---: | ---: | :--- |");
    for t in snapshot.targets() {
        let rail = t
            .metrics
            .vtarget_mv
            .map(|v| format!("{:.2} V", f64::from(v) / 1000.0))
            .unwrap_or_else(|| "—".into());
        let clk = t
            .metrics
            .max_stable_khz
            .map(|k| {
                if k >= 1000 {
                    format!("{:.1} MHz", f64::from(k) / 1000.0)
                } else {
                    format!("{k} kHz")
                }
            })
            .unwrap_or_else(|| "—".into());
        let _ = writeln!(
            md,
            "| {} | {} | {}% | {} | {} | {} | {} |",
            t.kind.short_name(),
            t.state.label(),
            t.metrics.signal_strength_pct,
            rail,
            clk,
            t.metrics.disconnect_flaps,
            t.adapter_name
        );
    }

    for t in snapshot.targets() {
        let _ = writeln!(md, "\n## {} — {}\n", t.title, t.state.label());
        let _ = writeln!(md, "| Check | Category | Status | Measured | Expected |");
        let _ = writeln!(md, "| :--- | :--- | :--- | :--- | :--- |");
        for c in &t.checks {
            let _ = writeln!(
                md,
                "| {} | {} | **{}** | `{}` | `{}` |",
                c.name,
                c.category,
                c.status.label(),
                c.measured,
                c.expected
            );
        }

        if !t.jtag_taps.is_empty() {
            let _ = writeln!(md, "\n### Detected JTAG TAPs\n");
            let _ = writeln!(md, "| # | IDCODE | Manufacturer | Part | Rev | IR | Status |");
            let _ = writeln!(md, "| ---: | :--- | :--- | :--- | ---: | ---: | :--- |");
            for tap in &t.jtag_taps {
                let _ = writeln!(
                    md,
                    "| {} | `0x{:08X}` | {} | `0x{:04X}` | {} | {} | {} |",
                    tap.index,
                    tap.idcode,
                    tap.manufacturer,
                    tap.part_number,
                    tap.version,
                    tap.ir_length,
                    tap.status
                );
            }
        }

        if let Some(u) = &t.uart {
            let _ = writeln!(md, "\n### Renesas UART Telemetry (`{}` @ {} baud)\n", u.port, u.baud_rate);
            let _ = writeln!(
                md,
                "- Modem lines: `CTS={}` `DSR={}` `DCD={}` `RTS={}` `DTR={}`",
                u.cts, u.dsr, u.dcd, u.rts, u.dtr
            );
            let _ = writeln!(
                md,
                "- Hardware error counters: `framing={}` `parity={}` `overrun={}` `break={}`",
                u.framing_errors, u.parity_errors, u.overrun_errors, u.break_count
            );
        }

        let remediations: Vec<_> = t
            .checks
            .iter()
            .filter_map(|c| c.remediation.as_ref().map(|r| (&c.name, r)))
            .collect();
        if !remediations.is_empty() {
            let _ = writeln!(md, "\n### Recommended Actions\n");
            for (name, rem) in remediations {
                let _ = writeln!(md, "- **{name}:** {rem}");
            }
        }
    }

    md
}

/// Returns the built-in Linux udev rules file content for non-root hardware access.
pub const UDEV_RULES_TEMPLATE: &str = include_str!("../../../assets/99-sigprobe.rules");
