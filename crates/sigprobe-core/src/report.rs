use crate::baseline::BaselineDiffReport;
use crate::model::BenchSnapshot;
use std::fmt::Write;

/// Exports a full bench diagnostic snapshot as pretty-printed JSON.
pub fn export_json(snapshot: &BenchSnapshot) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(snapshot)
}

/// Exports all connected hardware channels and check telemetry as RFC 4180 CSV.
pub fn export_csv(snapshot: &BenchSnapshot) -> String {
    let mut csv = String::with_capacity(2048);
    let _ = writeln!(
        csv,
        "timestamp,device_id,label,kind,state,signal_pct,vtarget_mv,max_stable_khz,ber,latency_ms,usb_speed_mbps,flaps,uptime_secs,pass_checks,warn_checks,fail_checks,adapter"
    );
    let ts = snapshot.captured_at.to_rfc3339();
    for d in &snapshot.devices {
        let (p, w, f) = d.count_by_severity();
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            csv_escape(&ts),
            csv_escape(&d.device_id),
            csv_escape(&d.display_label()),
            d.kind.short_name(),
            d.state.label(),
            d.metrics.signal_strength_pct,
            d.metrics
                .vtarget_mv
                .map(|v| v.to_string())
                .unwrap_or_default(),
            d.metrics
                .max_stable_khz
                .map(|v| v.to_string())
                .unwrap_or_default(),
            d.metrics
                .bit_error_rate
                .map(|v| format!("{v:.6}"))
                .unwrap_or_default(),
            d.metrics
                .latency_ms
                .map(|v| format!("{v:.2}"))
                .unwrap_or_default(),
            d.metrics
                .usb_speed_mbps
                .map(|v| v.to_string())
                .unwrap_or_default(),
            d.metrics.disconnect_flaps,
            d.metrics.uptime_secs,
            p,
            w,
            f,
            csv_escape(&d.adapter_name),
        );
    }
    csv
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Exports a human-readable Markdown hardware bench diagnostic report across all devices.
pub fn export_markdown(snapshot: &BenchSnapshot) -> String {
    let mut md = String::with_capacity(6144);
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
        snapshot
            .openocd_version
            .as_deref()
            .unwrap_or("Not installed")
    );
    let _ = writeln!(
        md,
        "- **Groups:** `plugdev={}` | `dialout={}`",
        snapshot.user_in_plugdev, snapshot.user_in_dialout
    );
    let _ = writeln!(
        md,
        "- **Connected Devices:** **{} / {}** | **Overall Signal Health:** **{}%** | **Poll Latency:** {} ms\n",
        snapshot.connected_count(),
        snapshot.devices.len(),
        snapshot.overall_health_pct(),
        snapshot.poll_duration_ms
    );

    let _ = writeln!(md, "## Fleet Summary\n");
    let _ = writeln!(
        md,
        "| Channel | Type | State | Signal | Rail | Max Clock | Flaps | Adapter |"
    );
    let _ = writeln!(
        md,
        "| :--- | :--- | :--- | ---: | ---: | ---: | ---: | :--- |"
    );
    for t in &snapshot.devices {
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
            "| {} | {} | {} | {}% | {} | {} | {} | {} |",
            t.display_label(),
            t.kind.short_name(),
            t.state.label(),
            t.metrics.signal_strength_pct,
            rail,
            clk,
            t.metrics.disconnect_flaps,
            t.adapter_name
        );
    }

    if !snapshot.soak.devices.is_empty() {
        let _ = writeln!(
            md,
            "\n## Soak / Stress Test Summary ({} / {} cycles)\n",
            snapshot.soak.completed_cycles,
            if snapshot.soak.target_cycles == 0 {
                "∞".to_string()
            } else {
                snapshot.soak.target_cycles.to_string()
            }
        );
        let _ = writeln!(
            md,
            "| Device | Cycles | Pass | Degraded | Fail | Min/Avg/Max Signal | p95 Latency | Max Flaps |"
        );
        let _ = writeln!(
            md,
            "| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
        );
        for s in &snapshot.soak.devices {
            let _ = writeln!(
                md,
                "| {} | {} | {} | {} | {} | {}% / {:.1}% / {}% | {:.1} ms | {} |",
                s.label,
                s.cycles,
                s.pass_cycles,
                s.degraded_cycles,
                s.fail_cycles,
                s.min_signal,
                s.avg_signal,
                s.max_signal,
                s.p95_latency_ms,
                s.max_flaps
            );
        }
    }

    for t in &snapshot.devices {
        let _ = writeln!(
            md,
            "\n## {} (`{}`) — {}\n",
            t.display_label(),
            t.device_id,
            t.state.label()
        );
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
            let _ = writeln!(
                md,
                "| # | IDCODE | Manufacturer | Part | Rev | IR | Status |"
            );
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

        if let Some(flash) = &t.cheetah_flash {
            let _ = writeln!(md, "\n### SPI Flash Register Snapshot\n");
            let _ = writeln!(
                md,
                "- **Device:** {} | **SR1:** {} | **SR2:** {} | `BUSY={}` `WEL={}` `BP={}` `QE={}`",
                flash.summary(),
                flash
                    .sr1
                    .map(|v| format!("`0x{v:02X}`"))
                    .unwrap_or_else(|| "—".into()),
                flash
                    .sr2
                    .map(|v| format!("`0x{v:02X}`"))
                    .unwrap_or_else(|| "—".into()),
                flash.busy,
                flash.write_enabled,
                flash.block_protect_bits,
                flash.quad_enabled
            );
        }

        if let Some(u) = &t.uart {
            let _ = writeln!(
                md,
                "\n### Renesas UART Telemetry (`{}` @ {} baud)\n",
                u.port, u.baud_rate
            );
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

/// Exports a golden baseline comparison report as Markdown.
pub fn export_baseline_diff_markdown(diff: &BaselineDiffReport) -> String {
    let mut md = String::with_capacity(2048);
    let _ = writeln!(
        md,
        "# SigProbe Golden Baseline Diff: {}\n",
        diff.baseline_name
    );
    let _ = writeln!(
        md,
        "- **Baseline Captured:** {}",
        diff.baseline_time.format("%Y-%m-%d %H:%M:%S UTC")
    );
    let _ = writeln!(
        md,
        "- **Compared At:** {}",
        diff.compared_at.format("%Y-%m-%d %H:%M:%S UTC")
    );
    let _ = writeln!(
        md,
        "- **Regression Detected:** **{}**\n",
        if diff.has_regressions() { "YES" } else { "NO" }
    );
    let _ = writeln!(
        md,
        "| Device | Type | Verdict | Signal Delta | Rail Delta | Clock Delta | Notes |"
    );
    let _ = writeln!(md, "| :--- | :--- | :--- | ---: | ---: | ---: | :--- |");
    for e in &diff.entries {
        let v_str = e
            .voltage_delta_mv
            .map(|v| format!("{v:+} mV"))
            .unwrap_or_else(|| "—".into());
        let c_str = e
            .clock_delta_khz
            .map(|v| format!("{v:+} kHz"))
            .unwrap_or_else(|| "—".into());
        let _ = writeln!(
            md,
            "| {} | {} | **{}** | {:+}% | {} | {} | {} |",
            e.label,
            e.kind.short_name(),
            e.verdict.label(),
            e.signal_delta,
            v_str,
            c_str,
            e.notes.join("; ")
        );
    }
    md
}

/// Returns the built-in Linux udev rules file content for non-root hardware access.
pub const UDEV_RULES_TEMPLATE: &str = include_str!("../../../assets/99-sigprobe.rules");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BenchMonitor;
    use crate::baseline::{GoldenBaseline, compare_against_baseline};
    use crate::model::FaultProfile;

    #[test]
    fn csv_export_lists_all_six_fleet_devices() {
        let mut monitor = BenchMonitor::new(FaultProfile::SimMultiBoardFleet);
        let snap = monitor.sample(true);
        let csv = export_csv(&snap);
        let lines: Vec<_> = csv.lines().collect();
        // header + 6 boards
        assert_eq!(lines.len(), 7);
        assert!(lines[0].starts_with("timestamp,device_id,label"));
        assert!(csv.contains("jtag:1366:0101"));
        assert!(csv.contains("cheetah:1679:2001"));
        assert!(csv.contains("renesas:045b:0232"));
    }

    #[test]
    fn baseline_diff_markdown_contains_verdicts() {
        let mut m1 = BenchMonitor::new(FaultProfile::SimNominal);
        let s1 = m1.sample(true);
        let base = GoldenBaseline::capture("Golden Bench", &s1);
        let mut m2 = BenchMonitor::new(FaultProfile::SimCheetahMisoStuck);
        let s2 = m2.sample(true);
        let diff = compare_against_baseline(&base, &s2);
        let md = export_baseline_diff_markdown(&diff);
        assert!(md.contains("Regression Detected:** **YES**"));
        assert!(md.contains("REGRESSED"));
    }

    #[test]
    fn udev_rules_cover_modemmanager_ignore_and_major_probes() {
        assert!(UDEV_RULES_TEMPLATE.contains("ID_MM_DEVICE_IGNORE"));
        for vid in [
            "1679", "045b", "1366", "0483", "1fc9", "0451", "1cbe", "303a", "03eb", "04d8", "09fb",
            "1209", "20b7", "067b",
        ] {
            assert!(UDEV_RULES_TEMPLATE.contains(vid), "missing udev VID {vid}");
        }
    }
}
