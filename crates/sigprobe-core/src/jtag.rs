use crate::model::{
    CheckSeverity, ClockSweepPoint, ConnectionState, DiagnosticCheck, JtagHeaderLayout,
    JtagTapDevice, JtagTransport, PinLogicLevel, PinReading, ProbeConfig, SignalMetrics,
    TargetKind, TargetSnapshot, UsbDeviceInfo,
};
use chrono::Utc;
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const OPENOCD_TIMEOUT: Duration = Duration::from_secs(5);

pub fn detect_openocd_version() -> Option<String> {
    let out = Command::new("openocd").arg("--version").output().ok()?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    combined
        .lines()
        .map(str::trim)
        .find(|line| line.contains("Open On-Chip Debugger"))
        .map(ToString::to_string)
}

/// Decodes IEEE 1149.1 32-bit TAP IDCODE:
/// [31:28] version | [27:12] part number | [11:1] JEDEC manufacturer ID | [0] mandatory 1
pub fn decode_idcode(idcode: u32, index: usize, ir_length: u8) -> JtagTapDevice {
    let version = ((idcode >> 28) & 0x0f) as u8;
    let part_number = ((idcode >> 12) & 0xffff) as u16;
    let jedec_id = ((idcode >> 1) & 0x07ff) as u16;
    let valid_lsb = (idcode & 1) == 1 && idcode != 0xffff_ffff && idcode != 0x0000_0000;

    let manufacturer = match jedec_id {
        0x23b => "ARM Ltd (CoreSight)",
        0x023 | 0x223 | 0x019 | 0x010 => "Renesas Electronics",
        0x049 => "AMD / Xilinx",
        0x06e => "Intel / Altera",
        0x020 => "STMicroelectronics",
        0x015 => "NXP Semiconductors",
        0x017 => "Texas Instruments",
        0x0c1 => "Infineon Technologies",
        0x043 => "Lattice Semiconductor",
        0x01f => "Microchip / Atmel",
        0x489 => "SiFive / RISC-V",
        0x007 => "Hitachi / Renesas",
        0x00e => "Freescale / NXP",
        0x029 => "Broadcom",
        0x035 => "Qualcomm",
        _ if !valid_lsb => "Invalid / Bus Fault",
        _ => "JEDEC Vendor",
    };

    let status = if idcode == 0xffff_ffff {
        "All 1s — TDO floating or VTref absent".to_string()
    } else if idcode == 0x0000_0000 {
        "All 0s — TDO shorted low or target held in reset".to_string()
    } else if !valid_lsb {
        "Invalid LSB (0) — clock noise or bit shift".to_string()
    } else {
        "Valid TAP".to_string()
    };

    JtagTapDevice {
        index,
        idcode,
        manufacturer: format!("{manufacturer} (0x{jedec_id:03x})"),
        part_number,
        version,
        ir_length,
        status,
    }
}

pub fn openocd_interface_for(dev: &UsbDeviceInfo) -> Option<&'static str> {
    match (dev.vid, dev.pid) {
        (0x1366, _) => Some("interface/jlink.cfg"),
        (0x0d28, 0x0204)
        | (0x2e8a, 0x000c)
        | (0x1fc9, 0x0143 | 0x0090)
        | (0x03eb, 0x2111 | 0x2141)
        | (0x1a86, 0x8012) => Some("interface/cmsis-dap.cfg"),
        (
            0x0483,
            0x3744 | 0x3748 | 0x374b | 0x374d | 0x374e | 0x374f | 0x3752 | 0x3753 | 0x3754 | 0x3757,
        ) => Some("interface/stlink.cfg"),
        (0x0451, 0xbef3) => Some("interface/xds110.cfg"),
        (0x1cbe, 0x00fd) => Some("interface/ti-icdi.cfg"),
        (0x303a, 0x1001) => Some("interface/esp_usb_jtag.cfg"),
        (0x09fb, 0x6001 | 0x6010) => Some("interface/altera-usb-blaster.cfg"),
        (0x09fb, 0x6810) => Some("interface/usb-blaster-ii.cfg"),
        (0x0403, 0x6010) => Some("interface/ftdi/olimex-arm-usb-ocd-h.cfg"),
        (0x0403, 0x6011) => Some("interface/ftdi/ft232h-module-swd.cfg"),
        (0x0403, 0x6014) => Some("interface/ftdi/um232h.cfg"),
        (0x15ba, _) => Some("interface/ftdi/olimex-arm-usb-tiny-h.cfg"),
        _ => None,
    }
}

#[derive(Debug, Default, Clone)]
pub struct OpenOcdProbeResult {
    pub exit_ok: bool,
    pub timed_out: bool,
    pub vtref_mv: Option<u32>,
    pub taps: Vec<JtagTapDevice>,
    pub all_ones_error: bool,
    pub all_zeros_error: bool,
    pub raw_excerpt: String,
    pub full_output: String,
    pub duration_ms: u64,
}

pub fn parse_openocd_output(combined: &str, exit_ok: bool, duration_ms: u64) -> OpenOcdProbeResult {
    let mut vtref_mv = None;
    let mut taps = Vec::new();
    let mut all_ones_error = false;
    let mut all_zeros_error = false;

    for line in combined.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("vtarget") || lower.contains("vtref") || lower.contains("target voltage")
        {
            for token in line.split_whitespace() {
                let clean = token.trim_end_matches(['V', 'v', ',', ';']);
                if let Ok(volts) = clean.parse::<f64>()
                    && (0.0..=6.0).contains(&volts)
                {
                    vtref_mv = Some((volts * 1000.0).round() as u32);
                    break;
                }
            }
        }
        if lower.contains("all ones") || lower.contains("0xffffffff") {
            all_ones_error = true;
        }
        if lower.contains("all zeroes") || lower.contains("all zeros") {
            all_zeros_error = true;
        }
        if let Some(pos) = lower.find("found: 0x") {
            let hex_start = pos + "found: 0x".len();
            if let Some(slice) = line.get(hex_start..hex_start.saturating_add(8).min(line.len())) {
                let hex: String = slice
                    .chars()
                    .take_while(|c| c.is_ascii_hexdigit())
                    .collect();
                if let Ok(idcode) = u32::from_str_radix(&hex, 16) {
                    taps.push(decode_idcode(idcode, taps.len(), 4));
                }
            }
        } else if let Some(pos) = lower.find("dpidr 0x") {
            let hex_start = pos + "dpidr 0x".len();
            if let Some(slice) = line.get(hex_start..hex_start.saturating_add(8).min(line.len())) {
                let hex: String = slice
                    .chars()
                    .take_while(|c| c.is_ascii_hexdigit())
                    .collect();
                if let Ok(idcode) = u32::from_str_radix(&hex, 16) {
                    taps.push(decode_idcode(idcode, taps.len(), 4));
                }
            }
        }
    }

    let raw_excerpt = combined
        .lines()
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            low.contains("error")
                || low.contains("warn")
                || low.contains("vtarget")
                || low.contains("found:")
                || low.contains("dpidr")
                || low.contains("clock speed")
        })
        .take(6)
        .collect::<Vec<_>>()
        .join(" | ");

    OpenOcdProbeResult {
        exit_ok,
        timed_out: false,
        vtref_mv,
        taps,
        all_ones_error,
        all_zeros_error,
        raw_excerpt,
        full_output: combined.to_string(),
        duration_ms,
    }
}

fn spawn_openocd_with_timeout(args: &[String]) -> (bool, bool, String, u64) {
    let start = Instant::now();
    let child_res = Command::new("openocd")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();

    let Ok(mut child) = child_res else {
        return (
            false,
            false,
            "Failed to spawn openocd binary (check PATH).".into(),
            start.elapsed().as_millis() as u64,
        );
    };

    let mut timed_out = false;
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if start.elapsed() >= OPENOCD_TIMEOUT {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => break None,
        }
    };

    let mut stdout_buf = String::new();
    let mut stderr_buf = String::new();
    if let Some(mut s) = child.stdout.take() {
        let _ = s.read_to_string(&mut stdout_buf);
    }
    if let Some(mut s) = child.stderr.take() {
        let _ = s.read_to_string(&mut stderr_buf);
    }

    let duration_ms = start.elapsed().as_millis() as u64;
    let combined = format!("{stdout_buf}\n{stderr_buf}").trim().to_string();
    (
        exit_status.map(|s| s.success()).unwrap_or(false),
        timed_out,
        combined,
        duration_ms,
    )
}

fn build_openocd_args(
    iface_cfg: &str,
    target_cfg: Option<&str>,
    serial: Option<&str>,
    transport: JtagTransport,
    speed_khz: u32,
    extra_cmds: &[&str],
) -> Vec<String> {
    let mut args = vec!["-f".into(), iface_cfg.into()];
    if let Some(ser) = serial.filter(|s| !s.trim().is_empty()) {
        args.push("-c".into());
        args.push(format!("adapter serial {ser}"));
    }
    args.push("-c".into());
    args.push(format!("transport select {}", transport.openocd_name()));
    if let Some(tcfg) = target_cfg.filter(|s| !s.trim().is_empty()) {
        args.push("-f".into());
        args.push(tcfg.into());
    }
    args.push("-c".into());
    args.push(format!("adapter speed {speed_khz}"));
    for cmd in extra_cmds {
        args.push("-c".into());
        args.push((*cmd).into());
    }
    args
}

fn probe_with_openocd(
    iface_cfg: &str,
    target_cfg: Option<&str>,
    serial: Option<&str>,
    transport: JtagTransport,
    speed_khz: u32,
) -> OpenOcdProbeResult {
    let scan_cmd = match transport {
        JtagTransport::Jtag => "scan_chain",
        JtagTransport::Swd => "dap info",
    };
    let args = build_openocd_args(
        iface_cfg,
        target_cfg,
        serial,
        transport,
        speed_khz,
        &["init", scan_cmd, "shutdown"],
    );
    let (exit_ok, timed_out, combined, duration_ms) = spawn_openocd_with_timeout(&args);
    if timed_out {
        return OpenOcdProbeResult {
            timed_out: true,
            duration_ms,
            raw_excerpt: format!("OpenOCD timed out after {} ms", OPENOCD_TIMEOUT.as_millis()),
            full_output: combined,
            ..Default::default()
        };
    }
    parse_openocd_output(&combined, exit_ok, duration_ms)
}

/// Runs an interactive OpenOCD TCL command against a connected probe (or simulated probe).
pub fn run_openocd_tcl_command(
    usb_dev: Option<&UsbDeviceInfo>,
    config: &ProbeConfig,
    tcl_cmd: &str,
    simulated: bool,
) -> Result<String, String> {
    let trimmed = tcl_cmd.trim();
    if trimmed.is_empty() {
        return Err(
            "Enter an OpenOCD TCL command (e.g. `scan_chain`, `version`, `adapter speed`).".into(),
        );
    }
    if simulated {
        let lower = trimmed.to_ascii_lowercase();
        let reply = if lower == "version" {
            "Open On-Chip Debugger 0.12.0 (sim)".into()
        } else if lower.contains("scan_chain") {
            "   TapName             Enabled  IdCode     Expected   IrLen IrCap IrMask\n\
             -- ------------------- -------- ---------- ---------- ----- ----- ------\n\
              0 coresight.dap          Y     0x4ba00477 0x4ba00477     4 0x01  0x0f\n\
              1 renesas.rcar           Y     0x10440047 0x10440047     5 0x01  0x1f"
                .into()
        } else if lower.contains("adapter speed") {
            format!(
                "adapter speed: {} kHz ({})",
                config.jtag_tck_khz,
                config.jtag_transport.label()
            )
        } else if lower.contains("targets") {
            "    TargetName         Type       Endian TapName            State\n\
             --  ------------------ ---------- ------ ------------------ ------------\n\
              0* rcar.ca76.0        aarch64    little coresight.dap      running"
                .into()
        } else if lower.contains("reset") {
            "JTAG tap: coresight.dap tap/device found: 0x4ba00477\ntarget halted due to debug-request".into()
        } else {
            format!(
                "[sim openocd] executed `{trimmed}` @ {} kHz ({})",
                config.jtag_tck_khz,
                config.jtag_transport.label()
            )
        };
        return Ok(reply);
    }

    let Some(dev) = usb_dev else {
        return Err(
            "No physical JTAG probe attached. Switch to a Simulator profile to test interactively."
                .into(),
        );
    };
    let iface = config
        .jtag_custom_cfg
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| openocd_interface_for(dev))
        .ok_or_else(|| {
            format!(
                "No OpenOCD interface config known for {} ({}).",
                dev.probe_label,
                dev.vid_pid()
            )
        })?;

    let args = build_openocd_args(
        iface,
        config.jtag_target_cfg.as_deref(),
        if dev.serial.is_empty() {
            None
        } else {
            Some(dev.serial.as_str())
        },
        config.jtag_transport,
        config.jtag_tck_khz,
        &["init", trimmed, "shutdown"],
    );
    let (exit_ok, timed_out, combined, duration_ms) = spawn_openocd_with_timeout(&args);
    if timed_out {
        return Err(format!("OpenOCD command timed out after {duration_ms} ms."));
    }
    if exit_ok || !combined.is_empty() {
        Ok(format!("[{duration_ms} ms | ok={exit_ok}]\n{combined}"))
    } else {
        Err("OpenOCD returned no output.".into())
    }
}

/// Runs diagnostics across ALL attached JTAG/SWD probes (supports unlimited simultaneous adapters).
#[allow(clippy::too_many_arguments)]
pub fn run_all_jtag_diagnostics(
    usb_devices: &[UsbDeviceInfo],
    openocd_version: Option<&str>,
    config: &ProbeConfig,
    run_active_probe: bool,
    flaps_map: &HashMap<String, u32>,
    uptime_map: &HashMap<String, u64>,
    hist_sig_map: &HashMap<String, Vec<u8>>,
    hist_mv_map: &HashMap<String, Vec<u32>>,
) -> Vec<TargetSnapshot> {
    let probes: Vec<UsbDeviceInfo> = usb_devices
        .iter()
        .filter(|d| d.matched_target == Some(TargetKind::Jtag))
        .cloned()
        .collect();

    if probes.is_empty() {
        let dev_id = "jtag:none".to_string();
        let prev_sig = hist_sig_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
        let prev_mv = hist_mv_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
        return vec![disconnected_jtag_snapshot(
            dev_id,
            openocd_version,
            config,
            *flaps_map.get("jtag:none").unwrap_or(&0),
            prev_sig,
            prev_mv,
        )];
    }

    probes
        .into_iter()
        .enumerate()
        .map(|(slot_idx, dev)| {
            let dev_id = dev.stable_id("jtag");
            let flaps = *flaps_map.get(&dev_id).unwrap_or(&0);
            let uptime = *uptime_map.get(&dev_id).unwrap_or(&0);
            let prev_sig = hist_sig_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
            let prev_mv = hist_mv_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
            probe_single_jtag(
                dev_id,
                slot_idx,
                dev,
                openocd_version,
                config,
                run_active_probe,
                flaps,
                uptime,
                prev_sig,
                prev_mv,
            )
        })
        .collect()
}

fn disconnected_jtag_snapshot(
    device_id: String,
    openocd_version: Option<&str>,
    config: &ProbeConfig,
    disconnect_flaps: u32,
    prev_signal_history: &[u8],
    prev_voltage_history: &[u32],
) -> TargetSnapshot {
    let mut checks = vec![openocd_binary_check(openocd_version, config)];
    checks.push(DiagnosticCheck {
        id: "jtag.usb_presence".into(),
        target: TargetKind::Jtag,
        category: "Connection".into(),
        name: "USB probe enumeration".into(),
        status: CheckSeverity::Fail,
        measured: "Disconnected".into(),
        expected: "J-Link / FTDI MPSSE / ST-LINK / CMSIS-DAP".into(),
        detail: "No supported JTAG/SWD debug probe found in /sys/bus/usb/devices.".into(),
        remediation: Some(
            "Connect one or more JTAG probes over USB and verify with `lsusb`.".into(),
        ),
        duration_ms: 0,
    });

    let mut history_signal = prev_signal_history.to_vec();
    history_signal.push(0);
    trim_history(&mut history_signal, 60);
    let mut history_voltage = prev_voltage_history.to_vec();
    history_voltage.push(0);
    trim_history(&mut history_voltage, 60);

    TargetSnapshot {
        device_id,
        slot_index: 0,
        alias: None,
        kind: TargetKind::Jtag,
        title: "JTAG / SWD".into(),
        subtitle: "IEEE 1149.1 TAP chain, VTref, and TCK clock integrity".into(),
        state: ConnectionState::Disconnected,
        adapter_name: "None attached".into(),
        usb_device: None,
        metrics: SignalMetrics {
            disconnect_flaps,
            ..Default::default()
        },
        pins: jtag_pins_for_layout(config.jtag_header, None, PinLogicLevel::Unavailable),
        checks,
        jtag_taps: Vec::new(),
        uart: None,
        cheetah_driver_loaded: None,
        cheetah_flash: None,
        cheetah_flash_jedec: None,
        loopback: None,
        renesas_family_hint: None,
        history_signal,
        history_voltage_mv: history_voltage,
        last_updated: Utc::now(),
    }
}

fn openocd_binary_check(openocd_version: Option<&str>, config: &ProbeConfig) -> DiagnosticCheck {
    match openocd_version {
        Some(ver) => DiagnosticCheck {
            id: "jtag.openocd".into(),
            target: TargetKind::Jtag,
            category: "Backend".into(),
            name: "OpenOCD binary".into(),
            status: CheckSeverity::Pass,
            measured: ver.to_string(),
            expected: "openocd >= 0.11".into(),
            detail: format!(
                "Transport: {} | Configured TCK: {} kHz | Header: {}",
                config.jtag_transport.label(),
                config.jtag_tck_khz,
                config.jtag_header.label()
            ),
            remediation: None,
            duration_ms: 0,
        },
        None => DiagnosticCheck {
            id: "jtag.openocd".into(),
            target: TargetKind::Jtag,
            category: "Backend".into(),
            name: "OpenOCD binary".into(),
            status: CheckSeverity::Warn,
            measured: "Not found".into(),
            expected: "openocd in PATH".into(),
            detail: "USB enumeration works via sysfs; active TAP scan requires OpenOCD.".into(),
            remediation: Some("Install via: sudo apt install openocd".into()),
            duration_ms: 0,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn probe_single_jtag(
    device_id: String,
    slot_index: usize,
    dev: UsbDeviceInfo,
    openocd_version: Option<&str>,
    config: &ProbeConfig,
    run_active_probe: bool,
    disconnect_flaps: u32,
    uptime_secs: u64,
    prev_signal_history: &[u8],
    prev_voltage_history: &[u32],
) -> TargetSnapshot {
    let mut checks = vec![openocd_binary_check(openocd_version, config)];
    let mut taps = Vec::new();
    let mut metrics = SignalMetrics {
        disconnect_flaps,
        uptime_secs,
        usb_speed_mbps: dev.speed_mbps,
        usb_power_ma: dev.max_power_ma,
        ..Default::default()
    };
    let mut score: i32 = 100;

    checks.push(DiagnosticCheck {
        id: "jtag.usb_presence".into(),
        target: TargetKind::Jtag,
        category: "Connection".into(),
        name: "USB probe enumeration".into(),
        status: CheckSeverity::Pass,
        measured: format!("{} ({})", dev.probe_label, dev.vid_pid()),
        expected: "Enumerated USB probe".into(),
        detail: format!(
            "Bus {:03} Dev {:03} ({}) | Serial: {} | Driver: {}",
            dev.bus_num,
            dev.dev_num,
            dev.dev_node,
            if dev.serial.is_empty() {
                "N/A"
            } else {
                &dev.serial
            },
            dev.driver.as_deref().unwrap_or("usbfs")
        ),
        remediation: None,
        duration_ms: 1,
    });

    let speed_ok = dev.speed_mbps.unwrap_or(0) >= 12;
    checks.push(DiagnosticCheck {
        id: "jtag.usb_speed".into(),
        target: TargetKind::Jtag,
        category: "Signal".into(),
        name: "USB bus speed & current limit".into(),
        status: if speed_ok {
            CheckSeverity::Pass
        } else {
            score -= 15;
            CheckSeverity::Warn
        },
        measured: format!(
            "{} Mbps / {} mA",
            dev.speed_mbps.unwrap_or(0),
            dev.max_power_ma.unwrap_or(0)
        ),
        expected: ">= 12 Mbps".into(),
        detail: "Read directly from kernel sysfs speed and bMaxPower.".into(),
        remediation: if speed_ok {
            None
        } else {
            Some("Connect probe directly to a host USB 2.0/3.x port.".into())
        },
        duration_ms: 0,
    });

    let perm_ok = dev.accessible();
    checks.push(DiagnosticCheck {
        id: "jtag.permissions".into(),
        target: TargetKind::Jtag,
        category: "Permissions".into(),
        name: "USB device node access".into(),
        status: if perm_ok {
            CheckSeverity::Pass
        } else {
            score -= 35;
            CheckSeverity::Fail
        },
        measured: format!(
            "{} (R:{} W:{})",
            dev.dev_node,
            if dev.readable { "yes" } else { "no" },
            if dev.writable { "yes" } else { "no" }
        ),
        expected: "Read/Write without root".into(),
        detail: if perm_ok {
            "Non-root access confirmed.".into()
        } else {
            "Insufficient permissions on USB device node; OpenOCD will fail to claim interface."
                .into()
        },
        remediation: if perm_ok {
            None
        } else {
            Some("Install assets/99-sigprobe.rules into /etc/udev/rules.d/ and reload udev.".into())
        },
        duration_ms: 0,
    });

    let mut vtref_mv = None;
    let mut tdo_level = PinLogicLevel::Unavailable;
    if run_active_probe && openocd_version.is_some() && perm_ok {
        let iface = config
            .jtag_custom_cfg
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| openocd_interface_for(&dev));

        if let Some(iface_cfg) = iface {
            let serial_opt = if dev.serial.is_empty() {
                None
            } else {
                Some(dev.serial.as_str())
            };
            let res = probe_with_openocd(
                iface_cfg,
                config.jtag_target_cfg.as_deref(),
                serial_opt,
                config.jtag_transport,
                config.jtag_tck_khz,
            );
            vtref_mv = res.vtref_mv;
            metrics.vtarget_mv = vtref_mv;
            metrics.latency_ms = Some(res.duration_ms as f64);
            taps = res.taps;

            if let Some(mv) = vtref_mv {
                let rail_ok = (1650..=5250).contains(&mv);
                checks.push(DiagnosticCheck {
                    id: "jtag.vtref".into(),
                    target: TargetKind::Jtag,
                    category: "Power".into(),
                    name: "Target reference voltage (VTref)".into(),
                    status: if rail_ok {
                        CheckSeverity::Pass
                    } else {
                        score -= 40;
                        CheckSeverity::Fail
                    },
                    measured: format!("{:.2} V ({mv} mV)", f64::from(mv) / 1000.0),
                    expected: "1.80 V – 5.00 V".into(),
                    detail: if rail_ok {
                        "Target VIO rail within logic threshold.".into()
                    } else {
                        "VTref below threshold — target unpowered or Pin 1 open.".into()
                    },
                    remediation: if rail_ok {
                        None
                    } else {
                        Some("Verify target board power and Pin 1 (VTref) / GND continuity.".into())
                    },
                    duration_ms: res.duration_ms,
                });
            } else {
                checks.push(DiagnosticCheck {
                    id: "jtag.vtref".into(),
                    target: TargetKind::Jtag,
                    category: "Power".into(),
                    name: "Target reference voltage (VTref)".into(),
                    status: CheckSeverity::Info,
                    measured: "Not reported by probe".into(),
                    expected: "ADC-capable probe (J-Link / ST-LINK)".into(),
                    detail: "OpenOCD did not report a target voltage reading for this adapter."
                        .into(),
                    remediation: None,
                    duration_ms: 0,
                });
            }

            let chain_ok =
                !res.timed_out && !taps.is_empty() && !res.all_ones_error && !res.all_zeros_error;
            if res.timed_out {
                score -= 45;
            } else if res.all_ones_error {
                tdo_level = PinLogicLevel::Floating;
                score -= 45;
            } else if res.all_zeros_error {
                tdo_level = PinLogicLevel::Shorted;
                score -= 45;
            } else if chain_ok {
                tdo_level = PinLogicLevel::High;
                let mut sweep = Vec::new();
                let mut max_clean = config.jtag_tck_khz;
                for &freq in &[100u32, 500, 1_000, 4_000, 12_000] {
                    if freq > config.jtag_tck_khz {
                        break;
                    }
                    let ok = if freq == config.jtag_tck_khz {
                        true
                    } else {
                        let r = probe_with_openocd(
                            iface_cfg,
                            config.jtag_target_cfg.as_deref(),
                            serial_opt,
                            config.jtag_transport,
                            freq,
                        );
                        !r.timed_out
                            && !r.taps.is_empty()
                            && !r.all_ones_error
                            && !r.all_zeros_error
                    };
                    if ok {
                        max_clean = max_clean.max(freq);
                    }
                    sweep.push(ClockSweepPoint {
                        freq_khz: freq,
                        pass_rate_pct: if ok { 100.0 } else { 0.0 },
                        ber: if ok { 0.0 } else { 1.0 },
                        jitter_ns: 0.0,
                        ok,
                    });
                }
                metrics.max_stable_khz = Some(max_clean);
                metrics.bit_error_rate = Some(0.0);
                metrics.clock_sweep = sweep;
            } else {
                score -= 30;
            }

            checks.push(DiagnosticCheck {
                id: "jtag.scan_chain".into(),
                target: TargetKind::Jtag,
                category: "Protocol".into(),
                name: format!("{} scan chain & IDCODE", config.jtag_transport.label()),
                status: if chain_ok {
                    CheckSeverity::Pass
                } else if res.timed_out || res.all_ones_error || res.all_zeros_error {
                    CheckSeverity::Fail
                } else {
                    CheckSeverity::Warn
                },
                measured: if res.timed_out {
                    "Timed out (5 s)".into()
                } else if !taps.is_empty() {
                    format!("{} TAP(s) @ {} kHz", taps.len(), config.jtag_tck_khz)
                } else if res.all_ones_error {
                    "0xFFFFFFFF (floating TDO)".into()
                } else if res.all_zeros_error {
                    "0x00000000 (stuck low)".into()
                } else {
                    "No TAP response".into()
                },
                expected: ">= 1 valid IEEE 1149.1 TAP / DPIDR".into(),
                detail: if res.raw_excerpt.is_empty() {
                    format!("OpenOCD exited ok={}", res.exit_ok)
                } else {
                    res.raw_excerpt
                },
                remediation: if chain_ok {
                    None
                } else {
                    Some("Check ribbon orientation, transport (JTAG vs SWD), nSRST, and retry at 100 kHz.".into())
                },
                duration_ms: res.duration_ms,
            });
        }
    } else if !run_active_probe {
        checks.push(DiagnosticCheck {
            id: "jtag.scan_chain".into(),
            target: TargetKind::Jtag,
            category: "Protocol".into(),
            name: format!("{} scan chain & IDCODE", config.jtag_transport.label()),
            status: CheckSeverity::Info,
            measured: "Idle (on-demand)".into(),
            expected: "Run Active Probe (Ctrl+R)".into(),
            detail: "Passive USB monitoring active; run an active probe to query OpenOCD.".into(),
            remediation: None,
            duration_ms: 0,
        });
    }

    checks.push(DiagnosticCheck {
        id: "jtag.stability".into(),
        target: TargetKind::Jtag,
        category: "Connection".into(),
        name: "USB stability & disconnect flaps".into(),
        status: if disconnect_flaps == 0 {
            CheckSeverity::Pass
        } else {
            score -= (disconnect_flaps as i32 * 12).min(35);
            CheckSeverity::Warn
        },
        measured: format!("{disconnect_flaps} flap(s) | uptime {uptime_secs}s"),
        expected: "0 disconnects".into(),
        detail: if disconnect_flaps == 0 {
            "Link stable during this session.".into()
        } else {
            "Intermittent USB re-enumeration detected.".into()
        },
        remediation: if disconnect_flaps == 0 {
            None
        } else {
            Some("Check USB cable shielding, hub power, and host-target ground loop.".into())
        },
        duration_ms: 0,
    });

    let final_score = score.clamp(0, 100) as u8;
    metrics.signal_strength_pct = final_score;

    let state = if !perm_ok {
        ConnectionState::PermissionDenied
    } else if final_score >= 75 {
        ConnectionState::Connected
    } else {
        ConnectionState::Degraded
    };

    let mut history_signal = prev_signal_history.to_vec();
    history_signal.push(final_score);
    trim_history(&mut history_signal, 60);

    let mut history_voltage = prev_voltage_history.to_vec();
    history_voltage.push(vtref_mv.unwrap_or(0));
    trim_history(&mut history_voltage, 60);

    let alias = config.device_aliases.get(&device_id).cloned();
    TargetSnapshot {
        device_id,
        slot_index,
        alias,
        kind: TargetKind::Jtag,
        title: "JTAG / SWD".into(),
        subtitle: "IEEE 1149.1 TAP chain, VTref, and TCK clock integrity".into(),
        state,
        adapter_name: format!("{} ({})", dev.probe_label, dev.vid_pid()),
        usb_device: Some(dev),
        metrics,
        pins: jtag_pins_for_layout(config.jtag_header, vtref_mv, tdo_level),
        checks,
        jtag_taps: taps,
        uart: None,
        cheetah_driver_loaded: None,
        cheetah_flash: None,
        cheetah_flash_jedec: None,
        loopback: None,
        renesas_family_hint: None,
        history_signal,
        history_voltage_mv: history_voltage,
        last_updated: Utc::now(),
    }
}

pub fn jtag_pins_for_layout(
    layout: JtagHeaderLayout,
    vtref_mv: Option<u32>,
    tdo_level: PinLogicLevel,
) -> Vec<PinReading> {
    match layout {
        JtagHeaderLayout::Arm10Pin => default_jtag_pins(vtref_mv, tdo_level),
        JtagHeaderLayout::Arm20Pin => arm20_jtag_pins(vtref_mv, tdo_level),
    }
}

/// Physical 10-pin ARM Cortex / JTAG IDC header layout (odd pins left, even pins right).
pub fn default_jtag_pins(vtref_mv: Option<u32>, tdo_level: PinLogicLevel) -> Vec<PinReading> {
    let rail_ok = vtref_mv
        .map(|v| (1650..=5250).contains(&v))
        .unwrap_or(false);
    let active = vtref_mv.is_some();
    let v_str = vtref_mv.unwrap_or(0);

    vec![
        PinReading {
            pin_number: 1,
            name: "VTref".into(),
            role: "Target VIO sense".into(),
            voltage_mv: vtref_mv,
            level: if !active {
                PinLogicLevel::Unavailable
            } else if rail_ok {
                PinLogicLevel::Power
            } else {
                PinLogicLevel::Floating
            },
            healthy: !active || rail_ok,
            note: if rail_ok {
                "Nominal rail".into()
            } else if active {
                "Under-voltage / open".into()
            } else {
                "Not measured".into()
            },
        },
        PinReading {
            pin_number: 2,
            name: "TMS / SWDIO".into(),
            role: "Mode select / SWD I/O".into(),
            voltage_mv: if rail_ok { Some(v_str) } else { None },
            level: if rail_ok {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Pull-up line".into(),
        },
        PinReading {
            pin_number: 3,
            name: "GND".into(),
            role: "Return ground".into(),
            voltage_mv: Some(0),
            level: PinLogicLevel::Ground,
            healthy: true,
            note: "Reference 0 V".into(),
        },
        PinReading {
            pin_number: 4,
            name: "TCK / SWCLK".into(),
            role: "Test clock".into(),
            voltage_mv: if rail_ok { Some(v_str / 2) } else { None },
            level: if rail_ok {
                PinLogicLevel::Clocking
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Probe driven".into(),
        },
        PinReading {
            pin_number: 5,
            name: "GND".into(),
            role: "Return ground".into(),
            voltage_mv: Some(0),
            level: PinLogicLevel::Ground,
            healthy: true,
            note: "Reference 0 V".into(),
        },
        PinReading {
            pin_number: 6,
            name: "TDO / SWO".into(),
            role: "Target data out".into(),
            voltage_mv: match tdo_level {
                PinLogicLevel::High => Some(v_str),
                PinLogicLevel::Shorted => Some(0),
                _ => None,
            },
            level: tdo_level,
            healthy: !matches!(tdo_level, PinLogicLevel::Floating | PinLogicLevel::Shorted),
            note: match tdo_level {
                PinLogicLevel::Floating => "All 1s — floating".into(),
                PinLogicLevel::Shorted => "All 0s — stuck low".into(),
                PinLogicLevel::High => "Valid shift output".into(),
                _ => "Not probed".into(),
            },
        },
        PinReading {
            pin_number: 7,
            name: "KEY".into(),
            role: "Polarization key".into(),
            voltage_mv: None,
            level: PinLogicLevel::NotConnected,
            healthy: true,
            note: "No connect".into(),
        },
        PinReading {
            pin_number: 8,
            name: "TDI".into(),
            role: "Target data in".into(),
            voltage_mv: if rail_ok { Some(v_str) } else { None },
            level: if rail_ok {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Chain input".into(),
        },
        PinReading {
            pin_number: 9,
            name: "GNDDetect".into(),
            role: "Target present sense".into(),
            voltage_mv: Some(0),
            level: PinLogicLevel::Ground,
            healthy: true,
            note: "Grounded on target".into(),
        },
        PinReading {
            pin_number: 10,
            name: "nSRST".into(),
            role: "System reset (active low)".into(),
            voltage_mv: if rail_ok { Some(v_str) } else { None },
            level: if rail_ok {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Deasserted high".into(),
        },
    ]
}

/// Standard 20-pin ARM JTAG IDC header layout (odd pins left, even pins right).
pub fn arm20_jtag_pins(vtref_mv: Option<u32>, tdo_level: PinLogicLevel) -> Vec<PinReading> {
    let rail_ok = vtref_mv
        .map(|v| (1650..=5250).contains(&v))
        .unwrap_or(false);
    let active = vtref_mv.is_some();
    let v = vtref_mv.unwrap_or(0);
    let sig_lvl = if rail_ok {
        PinLogicLevel::High
    } else {
        PinLogicLevel::Unavailable
    };
    let sig_v = if rail_ok { Some(v) } else { None };
    let gnd = |n: u8| PinReading {
        pin_number: n,
        name: "GND".into(),
        role: "Return ground".into(),
        voltage_mv: Some(0),
        level: PinLogicLevel::Ground,
        healthy: true,
        note: "Reference 0 V".into(),
    };

    vec![
        PinReading {
            pin_number: 1,
            name: "VTref".into(),
            role: "Target VIO sense".into(),
            voltage_mv: vtref_mv,
            level: if !active {
                PinLogicLevel::Unavailable
            } else if rail_ok {
                PinLogicLevel::Power
            } else {
                PinLogicLevel::Floating
            },
            healthy: !active || rail_ok,
            note: if rail_ok {
                "Nominal rail".into()
            } else if active {
                "Under-voltage / open".into()
            } else {
                "Not measured".into()
            },
        },
        PinReading {
            pin_number: 2,
            name: "Vsupply".into(),
            role: "Optional supply sense".into(),
            voltage_mv: None,
            level: PinLogicLevel::NotConnected,
            healthy: true,
            note: "Optional / NC".into(),
        },
        PinReading {
            pin_number: 3,
            name: "nTRST".into(),
            role: "TAP reset (active low)".into(),
            voltage_mv: sig_v,
            level: sig_lvl,
            healthy: true,
            note: "Pulled high".into(),
        },
        gnd(4),
        PinReading {
            pin_number: 5,
            name: "TDI".into(),
            role: "Target data in".into(),
            voltage_mv: sig_v,
            level: sig_lvl,
            healthy: true,
            note: "Chain input".into(),
        },
        gnd(6),
        PinReading {
            pin_number: 7,
            name: "TMS / SWDIO".into(),
            role: "Mode select / SWD I/O".into(),
            voltage_mv: sig_v,
            level: sig_lvl,
            healthy: true,
            note: "Pull-up line".into(),
        },
        gnd(8),
        PinReading {
            pin_number: 9,
            name: "TCK / SWCLK".into(),
            role: "Test clock".into(),
            voltage_mv: if rail_ok { Some(v / 2) } else { None },
            level: if rail_ok {
                PinLogicLevel::Clocking
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Probe driven".into(),
        },
        gnd(10),
        PinReading {
            pin_number: 11,
            name: "RTCK".into(),
            role: "Adaptive return clock".into(),
            voltage_mv: None,
            level: PinLogicLevel::NotConnected,
            healthy: true,
            note: "Adaptive clock".into(),
        },
        gnd(12),
        PinReading {
            pin_number: 13,
            name: "TDO / SWO".into(),
            role: "Target data out".into(),
            voltage_mv: match tdo_level {
                PinLogicLevel::High => Some(v),
                PinLogicLevel::Shorted => Some(0),
                _ => None,
            },
            level: tdo_level,
            healthy: !matches!(tdo_level, PinLogicLevel::Floating | PinLogicLevel::Shorted),
            note: match tdo_level {
                PinLogicLevel::Floating => "All 1s — floating".into(),
                PinLogicLevel::Shorted => "All 0s — stuck low".into(),
                PinLogicLevel::High => "Valid shift output".into(),
                _ => "Not probed".into(),
            },
        },
        gnd(14),
        PinReading {
            pin_number: 15,
            name: "nSRST".into(),
            role: "System reset (active low)".into(),
            voltage_mv: sig_v,
            level: sig_lvl,
            healthy: true,
            note: "Deasserted high".into(),
        },
        gnd(16),
        PinReading {
            pin_number: 17,
            name: "DBGRQ".into(),
            role: "Debug request".into(),
            voltage_mv: None,
            level: PinLogicLevel::NotConnected,
            healthy: true,
            note: "Unused".into(),
        },
        gnd(18),
        PinReading {
            pin_number: 19,
            name: "DBGACK".into(),
            role: "Debug acknowledge".into(),
            voltage_mv: None,
            level: PinLogicLevel::NotConnected,
            healthy: true,
            note: "Unused".into(),
        },
        gnd(20),
    ]
}

pub fn trim_history<T>(vec: &mut Vec<T>, max_len: usize) {
    if vec.len() > max_len {
        let excess = vec.len() - max_len;
        vec.drain(0..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_arm_and_renesas_idcodes() {
        let arm = decode_idcode(0x4ba0_0477, 0, 4);
        assert_eq!(arm.version, 4);
        assert_eq!(arm.part_number, 0xba00);
        assert!(arm.manufacturer.contains("ARM"));
        assert_eq!(arm.status, "Valid TAP");

        let renesas = decode_idcode(0x1044_0047, 1, 5);
        assert!(renesas.manufacturer.contains("Renesas"));
        assert_eq!(renesas.status, "Valid TAP");
    }

    #[test]
    fn detects_floating_shorted_and_lsb_fault_idcodes() {
        assert!(decode_idcode(0xffff_ffff, 0, 4).status.contains("floating"));
        assert!(decode_idcode(0x0000_0000, 0, 4).status.contains("shorted"));
        assert!(
            decode_idcode(0x4ba0_0476, 0, 4)
                .status
                .contains("Invalid LSB")
        );
    }

    #[test]
    fn parses_openocd_output_for_vtref_and_multiple_taps() {
        let sample = "\
Info : J-Link V11 compiled Jan 2026
Info : VTarget = 3.298 V
Info : clock speed 4000 kHz
Info : JTAG tap: coresight.dap tap/device found: 0x4ba00477 (mfg: 0x23b)
Info : JTAG tap: renesas.rcar tap/device found: 0x10440047 (mfg: 0x023)
";
        let res = parse_openocd_output(sample, true, 42);
        assert!(res.exit_ok);
        assert_eq!(res.vtref_mv, Some(3298));
        assert_eq!(res.taps.len(), 2);
        assert_eq!(res.taps[0].idcode, 0x4ba0_0477);
        assert_eq!(res.taps[1].idcode, 0x1044_0047);
        assert!(!res.all_ones_error);
        assert!(!res.all_zeros_error);
    }

    #[test]
    fn parses_openocd_swd_dpidr_and_floating_faults() {
        let swd = "Info : SWD DPIDR 0x6ba02477\n";
        let res = parse_openocd_output(swd, true, 12);
        assert_eq!(res.taps.len(), 1);
        assert_eq!(res.taps[0].idcode, 0x6ba0_2477);

        let fault = "Error: JTAG scan chain interrogation failed: all ones\n";
        let r2 = parse_openocd_output(fault, false, 18);
        assert!(r2.all_ones_error);
    }

    #[test]
    fn supports_10_pin_and_20_pin_arm_headers_with_clean_disconnected_state() {
        let p10 =
            jtag_pins_for_layout(JtagHeaderLayout::Arm10Pin, None, PinLogicLevel::Unavailable);
        assert_eq!(p10.len(), 10);
        assert!(p10.iter().all(|p| p.healthy));

        let p20 = jtag_pins_for_layout(JtagHeaderLayout::Arm20Pin, Some(3300), PinLogicLevel::High);
        assert_eq!(p20.len(), 20);
        for (idx, pin) in p20.iter().enumerate() {
            assert_eq!(pin.pin_number as usize, idx + 1);
        }
    }

    #[test]
    fn builds_serial_pinned_openocd_args() {
        let args = build_openocd_args(
            "interface/jlink.cfg",
            Some("target/renesas_rcar_gen3.cfg"),
            Some("000801945210"),
            JtagTransport::Swd,
            4000,
            &["init", "dap info", "shutdown"],
        );
        assert!(args.contains(&"adapter serial 000801945210".to_string()));
        assert!(args.contains(&"transport select swd".to_string()));
        assert!(args.contains(&"target/renesas_rcar_gen3.cfg".to_string()));
        assert!(args.contains(&"adapter speed 4000".to_string()));
    }

    #[test]
    fn simulated_openocd_tcl_runner_responds() {
        let cfg = ProbeConfig::default();
        let out = run_openocd_tcl_command(None, &cfg, "scan_chain", true).expect("sim scan_chain");
        assert!(out.contains("0x4ba00477"));
        assert!(run_openocd_tcl_command(None, &cfg, "   ", true).is_err());
    }
}
