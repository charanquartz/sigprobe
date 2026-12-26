use crate::cheetah::{decode_spi_flash_info, default_cheetah_pins};
use crate::jtag::{decode_idcode, jtag_pins_for_layout, trim_history};
use crate::model::{
    BenchSnapshot, CheckSeverity, ClockSweepPoint, ConnectionState, DiagnosticCheck, FaultProfile,
    LogEntry, PinLogicLevel, ProbeConfig, SignalMetrics, SoakStatus, TargetKind, TargetSnapshot,
    UartTelemetry, UsbDeviceInfo,
};
use crate::renesas::default_renesas_pins;
use chrono::Utc;
use std::collections::HashMap;

#[allow(clippy::too_many_arguments)]
pub fn build_simulated_snapshot(
    profile: FaultProfile,
    config: &ProbeConfig,
    tick: u64,
    hostname: String,
    kernel: String,
    openocd_version: Option<String>,
    user_in_plugdev: bool,
    user_in_dialout: bool,
    hist_sig: &HashMap<String, Vec<u8>>,
    hist_mv: &HashMap<String, Vec<u32>>,
    soak: SoakStatus,
    logs: Vec<LogEntry>,
    poll_duration_ms: u64,
) -> BenchSnapshot {
    let jitter = ((tick.wrapping_mul(37) % 5) as i32) - 2;
    let mut devices = Vec::new();

    if profile == FaultProfile::SimMultiBoardFleet {
        devices.push(sim_jtag_primary(
            FaultProfile::SimNominal,
            config,
            tick,
            jitter,
            hist_sig,
            hist_mv,
        ));
        devices.push(sim_jtag_secondary_ftdi(
            config, tick, jitter, hist_sig, hist_mv,
        ));
        devices.push(sim_cheetah_primary(
            FaultProfile::SimNominal,
            config,
            tick,
            jitter,
            hist_sig,
            hist_mv,
        ));
        devices.push(sim_cheetah_secondary(
            config, tick, jitter, hist_sig, hist_mv,
        ));
        devices.push(sim_renesas_primary(
            FaultProfile::SimNominal,
            config,
            tick,
            jitter,
            hist_sig,
            hist_mv,
        ));
        devices.push(sim_renesas_secondary_rh850(
            config, tick, jitter, hist_sig, hist_mv,
        ));
    } else {
        devices.push(sim_jtag_primary(
            profile, config, tick, jitter, hist_sig, hist_mv,
        ));
        devices.push(sim_cheetah_primary(
            profile, config, tick, jitter, hist_sig, hist_mv,
        ));
        devices.push(sim_renesas_primary(
            profile, config, tick, jitter, hist_sig, hist_mv,
        ));
    }

    let all_usb: Vec<UsbDeviceInfo> = devices
        .iter()
        .filter_map(|d| d.usb_device.clone())
        .collect();

    let jtag = devices
        .iter()
        .find(|d| d.kind == TargetKind::Jtag)
        .cloned()
        .expect("sim always produces jtag");
    let cheetah = devices
        .iter()
        .find(|d| d.kind == TargetKind::Cheetah)
        .cloned()
        .expect("sim always produces cheetah");
    let renesas = devices
        .iter()
        .find(|d| d.kind == TargetKind::Renesas)
        .cloned()
        .expect("sim always produces renesas");

    BenchSnapshot {
        mode: profile,
        config: config.clone(),
        hostname,
        kernel,
        openocd_version: openocd_version
            .or_else(|| Some("Open On-Chip Debugger 0.12.0 (sim)".into())),
        user_in_plugdev,
        user_in_dialout,
        all_usb_devices: all_usb,
        devices,
        jtag,
        cheetah,
        renesas,
        soak,
        logs,
        poll_duration_ms,
        captured_at: Utc::now(),
    }
}

fn push_hist_u8(map: &HashMap<String, Vec<u8>>, id: &str, val: u8) -> Vec<u8> {
    let mut v = map.get(id).cloned().unwrap_or_default();
    v.push(val);
    trim_history(&mut v, 60);
    v
}

fn push_hist_u32(map: &HashMap<String, Vec<u32>>, id: &str, val: u32) -> Vec<u32> {
    let mut v = map.get(id).cloned().unwrap_or_default();
    v.push(val);
    trim_history(&mut v, 60);
    v
}

fn sim_jtag_primary(
    profile: FaultProfile,
    config: &ProbeConfig,
    tick: u64,
    jitter: i32,
    hist_sig: &HashMap<String, Vec<u8>>,
    hist_mv: &HashMap<String, Vec<u32>>,
) -> TargetSnapshot {
    let device_id = "jtag:1366:0101:000801945210".to_string();
    let floating_vtref = profile == FaultProfile::SimFloatingVtref;
    let weak_clock = profile == FaultProfile::SimWeakJtagClock;
    let flaky_usb = profile == FaultProfile::SimIntermittentUsb;
    let usb_dropped_now = flaky_usb && (tick % 6 == 4);
    let weak_clock_mitigated = weak_clock && config.jtag_tck_khz <= 500;

    let usb = if usb_dropped_now {
        None
    } else {
        Some(UsbDeviceInfo {
            sysfs_name: "1-2.1".into(),
            bus_num: 1,
            dev_num: 12,
            dev_node: "/dev/bus/usb/001/012".into(),
            vid: 0x1366,
            pid: 0x0101,
            manufacturer: "SEGGER".into(),
            product: "J-Link PLUS Compact".into(),
            serial: "000801945210".into(),
            speed_mbps: Some(if flaky_usb { 12 } else { 480 }),
            max_power_ma: Some(100),
            driver: Some("usbfs".into()),
            readable: true,
            writable: true,
            is_root_hub: false,
            matched_target: Some(TargetKind::Jtag),
            probe_label: "SEGGER J-Link".into(),
            tty_nodes: Vec::new(),
        })
    };

    let vtref_mv = if usb_dropped_now {
        None
    } else if floating_vtref {
        Some((410 + jitter * 15).clamp(180, 620) as u32)
    } else {
        Some((3296 + jitter * 4) as u32)
    };

    let base_sig: i32 = if usb_dropped_now {
        0
    } else if floating_vtref {
        18
    } else if weak_clock && !weak_clock_mitigated {
        56
    } else if weak_clock_mitigated {
        84
    } else if flaky_usb {
        64
    } else {
        96
    };
    let sig = (base_sig + jitter).clamp(0, 100) as u8;

    let sweep = if usb_dropped_now || floating_vtref {
        vec![
            ClockSweepPoint {
                freq_khz: 100,
                pass_rate_pct: 0.0,
                ber: 1.0,
                jitter_ns: 45.0,
                ok: false,
            },
            ClockSweepPoint {
                freq_khz: 1000,
                pass_rate_pct: 0.0,
                ber: 1.0,
                jitter_ns: 60.0,
                ok: false,
            },
            ClockSweepPoint {
                freq_khz: 4000,
                pass_rate_pct: 0.0,
                ber: 1.0,
                jitter_ns: 80.0,
                ok: false,
            },
        ]
    } else if weak_clock {
        vec![
            ClockSweepPoint {
                freq_khz: 100,
                pass_rate_pct: 100.0,
                ber: 0.0,
                jitter_ns: 3.4,
                ok: true,
            },
            ClockSweepPoint {
                freq_khz: 500,
                pass_rate_pct: 99.8,
                ber: 0.002,
                jitter_ns: 4.8,
                ok: true,
            },
            ClockSweepPoint {
                freq_khz: 1000,
                pass_rate_pct: 96.5,
                ber: 0.035,
                jitter_ns: 7.5,
                ok: false,
            },
            ClockSweepPoint {
                freq_khz: 4000,
                pass_rate_pct: 61.5,
                ber: 0.385,
                jitter_ns: 19.5,
                ok: false,
            },
            ClockSweepPoint {
                freq_khz: 12000,
                pass_rate_pct: 12.0,
                ber: 0.88,
                jitter_ns: 34.0,
                ok: false,
            },
        ]
    } else {
        vec![
            ClockSweepPoint {
                freq_khz: 100,
                pass_rate_pct: 100.0,
                ber: 0.0,
                jitter_ns: 0.8,
                ok: true,
            },
            ClockSweepPoint {
                freq_khz: 500,
                pass_rate_pct: 100.0,
                ber: 0.0,
                jitter_ns: 1.0,
                ok: true,
            },
            ClockSweepPoint {
                freq_khz: 1000,
                pass_rate_pct: 100.0,
                ber: 0.0,
                jitter_ns: 1.2,
                ok: true,
            },
            ClockSweepPoint {
                freq_khz: 4000,
                pass_rate_pct: 100.0,
                ber: 0.0,
                jitter_ns: 1.7,
                ok: true,
            },
            ClockSweepPoint {
                freq_khz: 12000,
                pass_rate_pct: 100.0,
                ber: 0.0,
                jitter_ns: 2.3,
                ok: true,
            },
        ]
    };

    let taps = if usb_dropped_now {
        Vec::new()
    } else if floating_vtref {
        vec![decode_idcode(0xffff_ffff, 0, 4)]
    } else {
        vec![
            decode_idcode(0x4ba0_0477, 0, 4),
            decode_idcode(0x1044_0047, 1, 5),
        ]
    };

    let tdo_level = if usb_dropped_now {
        PinLogicLevel::Unavailable
    } else if floating_vtref {
        PinLogicLevel::Floating
    } else {
        PinLogicLevel::High
    };

    let checks = vec![
        DiagnosticCheck {
            id: "jtag.usb_presence".into(),
            target: TargetKind::Jtag,
            category: "Connection".into(),
            name: "USB probe enumeration".into(),
            status: if usb_dropped_now {
                CheckSeverity::Fail
            } else if flaky_usb {
                CheckSeverity::Warn
            } else {
                CheckSeverity::Pass
            },
            measured: if usb_dropped_now {
                "Disconnected (drop-out)".into()
            } else {
                "SEGGER J-Link PLUS (1366:0101)".into()
            },
            expected: "Stable USB probe".into(),
            detail: if usb_dropped_now {
                "Probe dropped off USB bus.".into()
            } else {
                format!(
                    "Bus 001 Dev 012 | Serial 000801945210 | {} @ {} kHz",
                    config.jtag_transport.label(),
                    config.jtag_tck_khz
                )
            },
            remediation: if flaky_usb {
                Some("Replace USB cable or check host-board ground loop.".into())
            } else {
                None
            },
            duration_ms: 1,
        },
        DiagnosticCheck {
            id: "jtag.vtref".into(),
            target: TargetKind::Jtag,
            category: "Power".into(),
            name: "Target reference voltage (VTref)".into(),
            status: if usb_dropped_now || floating_vtref {
                CheckSeverity::Fail
            } else {
                CheckSeverity::Pass
            },
            measured: vtref_mv
                .map(|v| format!("{:.2} V ({v} mV)", f64::from(v) / 1000.0))
                .unwrap_or_else(|| "N/A".into()),
            expected: "1.80 V – 5.00 V".into(),
            detail: if floating_vtref {
                "VTref collapsed (~0.41 V) — target board unpowered or Pin 1 open.".into()
            } else {
                "Target VIO rail nominal.".into()
            },
            remediation: if floating_vtref {
                Some("Verify board power supply and Pin 1 (VTref) continuity.".into())
            } else {
                None
            },
            duration_ms: 4,
        },
        DiagnosticCheck {
            id: "jtag.scan_chain".into(),
            target: TargetKind::Jtag,
            category: "Protocol".into(),
            name: format!("{} scan chain & IDCODE", config.jtag_transport.label()),
            status: if usb_dropped_now || floating_vtref {
                CheckSeverity::Fail
            } else {
                CheckSeverity::Pass
            },
            measured: if floating_vtref {
                "0xFFFFFFFF (floating TDO)".into()
            } else if usb_dropped_now {
                "Unavailable".into()
            } else {
                "2 TAPs (ARM CoreSight + Renesas)".into()
            },
            expected: "Valid IEEE 1149.1 IDCODEs".into(),
            detail: if floating_vtref {
                "TDO reads all 1s across chain.".into()
            } else {
                "IR lengths (4, 5) and BYPASS loopback passed.".into()
            },
            remediation: if floating_vtref {
                Some("Restore VTref before rescanning.".into())
            } else {
                None
            },
            duration_ms: 9,
        },
        DiagnosticCheck {
            id: "jtag.tck_sweep".into(),
            target: TargetKind::Jtag,
            category: "Signal".into(),
            name: "TCK sweep & BYPASS BER".into(),
            status: if usb_dropped_now || floating_vtref {
                CheckSeverity::Fail
            } else if weak_clock && !weak_clock_mitigated {
                CheckSeverity::Warn
            } else {
                CheckSeverity::Pass
            },
            measured: if weak_clock_mitigated {
                format!("Clean at {} kHz (max 500 kHz)", config.jtag_tck_khz)
            } else if weak_clock {
                format!("Fails at {} kHz (clean <= 500 kHz)", config.jtag_tck_khz)
            } else if usb_dropped_now || floating_vtref {
                "Failed at 100 kHz".into()
            } else {
                "Clean to 12.0 MHz | BER 0.00%".into()
            },
            expected: ">= 1.0 MHz @ BER < 0.1%".into(),
            detail: if weak_clock {
                "High-frequency ringing degrades TDO eye above 500 kHz; try setting TCK to 100–500 kHz.".into()
            } else {
                "Edge timing clean across 100 kHz – 12 MHz.".into()
            },
            remediation: if weak_clock && !weak_clock_mitigated {
                Some(
                    "Lower TCK to <= 500 kHz, shorten ribbon (< 10 cm), or check GND return pins."
                        .into(),
                )
            } else {
                None
            },
            duration_ms: 14,
        },
    ];

    let state = if usb_dropped_now {
        ConnectionState::Disconnected
    } else if floating_vtref || (weak_clock && !weak_clock_mitigated) || flaky_usb {
        ConnectionState::Degraded
    } else {
        ConnectionState::Connected
    };

    let alias = config.device_aliases.get(&device_id).cloned();
    TargetSnapshot {
        device_id: device_id.clone(),
        slot_index: 0,
        alias,
        kind: TargetKind::Jtag,
        title: "JTAG / SWD".into(),
        subtitle: "IEEE 1149.1 TAP chain, VTref, and TCK clock integrity".into(),
        state,
        adapter_name: if usb_dropped_now {
            "SEGGER J-Link (dropped)".into()
        } else {
            "SEGGER J-Link PLUS (1366:0101)".into()
        },
        usb_device: usb,
        metrics: SignalMetrics {
            signal_strength_pct: sig,
            vtarget_mv: vtref_mv,
            max_stable_khz: if usb_dropped_now || floating_vtref {
                Some(0)
            } else if weak_clock {
                Some(500)
            } else {
                Some(12000)
            },
            bit_error_rate: Some(if weak_clock && !weak_clock_mitigated {
                0.035
            } else if floating_vtref {
                1.0
            } else {
                0.0
            }),
            latency_ms: Some(if weak_clock { 14.2 } else { 4.1 }),
            usb_speed_mbps: Some(if flaky_usb { 12 } else { 480 }),
            usb_power_ma: Some(100),
            disconnect_flaps: if flaky_usb {
                ((tick / 6) + 2) as u32
            } else {
                0
            },
            uptime_secs: if flaky_usb { tick % 6 } else { tick * 2 + 45 },
            clock_sweep: sweep,
        },
        pins: jtag_pins_for_layout(config.jtag_header, vtref_mv, tdo_level),
        checks,
        jtag_taps: taps,
        uart: None,
        cheetah_driver_loaded: None,
        cheetah_flash: None,
        cheetah_flash_jedec: None,
        loopback: None,
        renesas_family_hint: None,
        history_signal: push_hist_u8(hist_sig, &device_id, sig),
        history_voltage_mv: push_hist_u32(hist_mv, &device_id, vtref_mv.unwrap_or(0)),
        last_updated: Utc::now(),
    }
}

fn sim_jtag_secondary_ftdi(
    config: &ProbeConfig,
    tick: u64,
    jitter: i32,
    hist_sig: &HashMap<String, Vec<u8>>,
    hist_mv: &HashMap<String, Vec<u32>>,
) -> TargetSnapshot {
    let device_id = "jtag:0403:6010:FT8920A1".to_string();
    let mitigated = config.jtag_tck_khz <= 1000;
    let sig = ((if mitigated { 88 } else { 67 }) + jitter).clamp(0, 100) as u8;
    let vtref_raw = (1804 + jitter * 3) as u32;
    let vtref_mv = Some(vtref_raw);

    let usb = UsbDeviceInfo {
        sysfs_name: "1-2.4".into(),
        bus_num: 1,
        dev_num: 18,
        dev_node: "/dev/bus/usb/001/018".into(),
        vid: 0x0403,
        pid: 0x6010,
        manufacturer: "FTDI".into(),
        product: "FT2232H Dual MPSSE JTAG (Bay 2)".into(),
        serial: "FT8920A1".into(),
        speed_mbps: Some(480),
        max_power_ma: Some(150),
        driver: Some("usbfs".into()),
        readable: true,
        writable: true,
        is_root_hub: false,
        matched_target: Some(TargetKind::Jtag),
        probe_label: "FTDI FT2232H Dual MPSSE".into(),
        tty_nodes: Vec::new(),
    };

    let sweep = vec![
        ClockSweepPoint {
            freq_khz: 100,
            pass_rate_pct: 100.0,
            ber: 0.0,
            jitter_ns: 1.5,
            ok: true,
        },
        ClockSweepPoint {
            freq_khz: 500,
            pass_rate_pct: 100.0,
            ber: 0.0,
            jitter_ns: 2.1,
            ok: true,
        },
        ClockSweepPoint {
            freq_khz: 1000,
            pass_rate_pct: 99.5,
            ber: 0.005,
            jitter_ns: 3.6,
            ok: true,
        },
        ClockSweepPoint {
            freq_khz: 4000,
            pass_rate_pct: 74.0,
            ber: 0.26,
            jitter_ns: 14.2,
            ok: false,
        },
    ];

    let checks = vec![
        DiagnosticCheck {
            id: "jtag.usb_presence".into(),
            target: TargetKind::Jtag,
            category: "Connection".into(),
            name: "USB probe enumeration".into(),
            status: CheckSeverity::Pass,
            measured: "FTDI FT2232H Dual MPSSE (0403:6010)".into(),
            expected: "Stable USB probe".into(),
            detail: "Bus 001 Dev 018 | Serial FT8920A1 | 1.8 V Domain Bay 2".into(),
            remediation: None,
            duration_ms: 1,
        },
        DiagnosticCheck {
            id: "jtag.vtref".into(),
            target: TargetKind::Jtag,
            category: "Power".into(),
            name: "Target reference voltage (VTref)".into(),
            status: CheckSeverity::Pass,
            measured: format!("{:.2} V (1.8 V domain)", f64::from(vtref_raw) / 1000.0),
            expected: "1.80 V – 5.00 V".into(),
            detail: "1.8 V R-Car/RZ low-voltage JTAG domain nominal.".into(),
            remediation: None,
            duration_ms: 3,
        },
        DiagnosticCheck {
            id: "jtag.tck_sweep".into(),
            target: TargetKind::Jtag,
            category: "Signal".into(),
            name: "TCK frequency margin".into(),
            status: if mitigated {
                CheckSeverity::Pass
            } else {
                CheckSeverity::Warn
            },
            measured: format!("Max clean 1.0 MHz (active {} kHz)", config.jtag_tck_khz),
            expected: "Clean at active TCK".into(),
            detail: "Long 20 cm ribbon on Bay 2 limits clean clock to 1 MHz.".into(),
            remediation: if mitigated {
                None
            } else {
                Some("Keep TCK <= 1 MHz on Bay 2 or shorten ribbon cable.".into())
            },
            duration_ms: 11,
        },
    ];

    let alias = config
        .device_aliases
        .get(&device_id)
        .cloned()
        .or_else(|| Some("Bay-2 FTDI 1.8V".into()));

    TargetSnapshot {
        device_id: device_id.clone(),
        slot_index: 1,
        alias,
        kind: TargetKind::Jtag,
        title: "JTAG / SWD #2".into(),
        subtitle: "Secondary JTAG channel — 1.8 V low-voltage TAP chain".into(),
        state: if mitigated {
            ConnectionState::Connected
        } else {
            ConnectionState::Degraded
        },
        adapter_name: "FTDI FT2232H Dual MPSSE (0403:6010)".into(),
        usb_device: Some(usb),
        metrics: SignalMetrics {
            signal_strength_pct: sig,
            vtarget_mv: vtref_mv,
            max_stable_khz: Some(1000),
            bit_error_rate: Some(if mitigated { 0.002 } else { 0.14 }),
            latency_ms: Some(5.4),
            usb_speed_mbps: Some(480),
            usb_power_ma: Some(150),
            disconnect_flaps: 0,
            uptime_secs: tick * 2 + 88,
            clock_sweep: sweep,
        },
        pins: jtag_pins_for_layout(config.jtag_header, vtref_mv, PinLogicLevel::High),
        checks,
        jtag_taps: vec![decode_idcode(0x5ba0_0477, 0, 4)],
        uart: None,
        cheetah_driver_loaded: None,
        cheetah_flash: None,
        cheetah_flash_jedec: None,
        loopback: None,
        renesas_family_hint: None,
        history_signal: push_hist_u8(hist_sig, &device_id, sig),
        history_voltage_mv: push_hist_u32(hist_mv, &device_id, vtref_raw),
        last_updated: Utc::now(),
    }
}

fn sim_cheetah_primary(
    profile: FaultProfile,
    config: &ProbeConfig,
    tick: u64,
    jitter: i32,
    hist_sig: &HashMap<String, Vec<u8>>,
    hist_mv: &HashMap<String, Vec<u32>>,
) -> TargetSnapshot {
    let device_id = "cheetah:1679:2001:1363-882410".to_string();
    let miso_stuck = profile == FaultProfile::SimCheetahMisoStuck;
    let flaky_usb = profile == FaultProfile::SimIntermittentUsb;
    let usb_dropped_now = flaky_usb && (tick % 5 == 3);

    let usb = if usb_dropped_now {
        None
    } else {
        Some(UsbDeviceInfo {
            sysfs_name: "1-2.2".into(),
            bus_num: 1,
            dev_num: 14,
            dev_node: "/dev/bus/usb/001/014".into(),
            vid: 0x1679,
            pid: 0x2001,
            manufacturer: "Total Phase".into(),
            product: "Cheetah SPI Host Adapter".into(),
            serial: "1363-882410".into(),
            speed_mbps: Some(if flaky_usb { 12 } else { 480 }),
            max_power_ma: Some(200),
            driver: Some("usbfs".into()),
            readable: true,
            writable: true,
            is_root_hub: false,
            matched_target: Some(TargetKind::Cheetah),
            probe_label: "Total Phase Cheetah SPI Host Adapter".into(),
            tty_nodes: Vec::new(),
        })
    };

    let base_sig: i32 = if usb_dropped_now {
        0
    } else if miso_stuck {
        26
    } else if flaky_usb {
        60
    } else {
        98
    };
    let sig = (base_sig + jitter).clamp(0, 100) as u8;
    let vtarget_mv = if usb_dropped_now {
        None
    } else {
        Some((4990 + jitter * 5) as u32)
    };

    let sweep_freqs: Vec<u32> = [1000, 5000, 10000, 20000, 40000]
        .into_iter()
        .filter(|&f| f <= config.cheetah_max_khz.max(1000))
        .collect();

    let sweep: Vec<ClockSweepPoint> = sweep_freqs
        .iter()
        .map(|&f| {
            if usb_dropped_now || miso_stuck {
                ClockSweepPoint {
                    freq_khz: f,
                    pass_rate_pct: 0.0,
                    ber: 1.0,
                    jitter_ns: 22.0,
                    ok: false,
                }
            } else {
                ClockSweepPoint {
                    freq_khz: f,
                    pass_rate_pct: if f >= 40000 { 99.8 } else { 100.0 },
                    ber: if f >= 40000 { 0.002 } else { 0.0 },
                    jitter_ns: 0.7 + (f64::from(f) / 18000.0),
                    ok: true,
                }
            }
        })
        .collect();

    let max_clean = if usb_dropped_now || miso_stuck {
        0
    } else {
        sweep_freqs.last().copied().unwrap_or(1000)
    };

    let flash_info = if usb_dropped_now || miso_stuck {
        None
    } else {
        Some(decode_spi_flash_info(
            [0xef, 0x40, 0x18],
            Some(0x00),
            Some(0x02),
        ))
    };
    let flash_jedec = flash_info.as_ref().map(|f| f.summary());

    let miso_level = if usb_dropped_now {
        PinLogicLevel::Unavailable
    } else if miso_stuck {
        PinLogicLevel::Shorted
    } else {
        PinLogicLevel::High
    };

    let checks = vec![
        DiagnosticCheck {
            id: "cheetah.usb_hs".into(),
            target: TargetKind::Cheetah,
            category: "Connection".into(),
            name: "USB 2.0 High-Speed negotiation".into(),
            status: if usb_dropped_now {
                CheckSeverity::Fail
            } else if flaky_usb {
                CheckSeverity::Warn
            } else {
                CheckSeverity::Pass
            },
            measured: if usb_dropped_now {
                "Disconnected".into()
            } else if flaky_usb {
                "12 Mbps Full-Speed".into()
            } else {
                "480 Mbps High-Speed (1679:2001)".into()
            },
            expected: "480 Mbps".into(),
            detail: format!(
                "SPI Mode {} · {} · SS{} · Target +5V {}",
                config.cheetah_spi_mode,
                config.cheetah_bit_order.label(),
                config.cheetah_ss_line,
                if config.cheetah_target_power {
                    "ON"
                } else {
                    "OFF"
                }
            ),
            remediation: if flaky_usb {
                Some("Connect directly to a High-Speed USB port without hubs.".into())
            } else {
                None
            },
            duration_ms: 1,
        },
        DiagnosticCheck {
            id: "cheetah.spi_jedec".into(),
            target: TargetKind::Cheetah,
            category: "Signal".into(),
            name: "SPI JEDEC ID (0x9F) & SR1/SR2".into(),
            status: if usb_dropped_now || miso_stuck {
                CheckSeverity::Fail
            } else {
                CheckSeverity::Pass
            },
            measured: if miso_stuck {
                "00 00 00 (MISO stuck LOW)".into()
            } else if usb_dropped_now {
                "Unavailable".into()
            } else {
                flash_jedec.clone().unwrap_or_default()
            },
            expected: "Valid SPI Flash JEDEC ID".into(),
            detail: if miso_stuck {
                "MISO stays at 0.0 V across all clock steps — bus contention or short to GND."
                    .into()
            } else {
                format!(
                    "Winbond W25Q128 (SR1=0x00, SR2=0x02 QE=1) clean up to {:.1} MHz.",
                    f64::from(max_clean) / 1000.0
                )
            },
            remediation: if miso_stuck {
                Some("Hold target SoC in reset (nSRST low) to tri-state shared SPI pins and check Pin 5/Pin 9.".into())
            } else {
                None
            },
            duration_ms: 6,
        },
        DiagnosticCheck {
            id: "cheetah.clock_sweep".into(),
            target: TargetKind::Cheetah,
            category: "Signal".into(),
            name: "SPI bitrate sweep".into(),
            status: if usb_dropped_now || miso_stuck {
                CheckSeverity::Fail
            } else {
                CheckSeverity::Pass
            },
            measured: if usb_dropped_now || miso_stuck {
                "0 MHz stable".into()
            } else {
                format!("{:.1} MHz stable", f64::from(max_clean) / 1000.0)
            },
            expected: format!(
                "Up to {:.1} MHz",
                f64::from(config.cheetah_max_khz) / 1000.0
            ),
            detail: format!("Tested {} discrete SPI clock steps.", sweep.len()),
            remediation: None,
            duration_ms: 9,
        },
    ];

    let state = if usb_dropped_now {
        ConnectionState::Disconnected
    } else if miso_stuck || flaky_usb {
        ConnectionState::Degraded
    } else {
        ConnectionState::Connected
    };

    let alias = config.device_aliases.get(&device_id).cloned();
    TargetSnapshot {
        device_id: device_id.clone(),
        slot_index: 0,
        alias,
        kind: TargetKind::Cheetah,
        title: "Cheetah SPI".into(),
        subtitle: "Total Phase 40 MHz USB-to-SPI link, bitrate sweep, and flash probe".into(),
        state,
        adapter_name: if usb_dropped_now {
            "Total Phase Cheetah (dropped)".into()
        } else {
            "Total Phase Cheetah SPI (1679:2001)".into()
        },
        usb_device: usb,
        metrics: SignalMetrics {
            signal_strength_pct: sig,
            vtarget_mv,
            max_stable_khz: Some(max_clean),
            bit_error_rate: Some(if miso_stuck { 1.0 } else { 0.0002 }),
            latency_ms: Some(1.6),
            usb_speed_mbps: Some(if flaky_usb { 12 } else { 480 }),
            usb_power_ma: Some(200),
            disconnect_flaps: if flaky_usb {
                ((tick / 5) + 1) as u32
            } else {
                0
            },
            uptime_secs: if flaky_usb { tick % 5 } else { tick * 2 + 120 },
            clock_sweep: sweep,
        },
        pins: default_cheetah_pins(if usb_dropped_now { None } else { Some(3300) }, miso_level),
        checks,
        jtag_taps: Vec::new(),
        uart: None,
        cheetah_driver_loaded: Some(true),
        cheetah_flash: flash_info,
        cheetah_flash_jedec: flash_jedec,
        loopback: None,
        renesas_family_hint: None,
        history_signal: push_hist_u8(hist_sig, &device_id, sig),
        history_voltage_mv: push_hist_u32(hist_mv, &device_id, vtarget_mv.unwrap_or(0)),
        last_updated: Utc::now(),
    }
}

fn sim_cheetah_secondary(
    config: &ProbeConfig,
    tick: u64,
    jitter: i32,
    hist_sig: &HashMap<String, Vec<u8>>,
    hist_mv: &HashMap<String, Vec<u32>>,
) -> TargetSnapshot {
    let device_id = "cheetah:1679:2001:1363-994120".to_string();
    let sig = (91 + jitter).clamp(0, 100) as u8;
    let vtarget_raw = (4965 + jitter * 4) as u32;
    let vtarget_mv = Some(vtarget_raw);
    let flash_info = decode_spi_flash_info([0xc2, 0x20, 0x19], Some(0x00), Some(0x00));
    let flash_jedec = flash_info.summary();

    let usb = UsbDeviceInfo {
        sysfs_name: "1-2.5".into(),
        bus_num: 1,
        dev_num: 19,
        dev_node: "/dev/bus/usb/001/019".into(),
        vid: 0x1679,
        pid: 0x2001,
        manufacturer: "Total Phase".into(),
        product: "Cheetah SPI Host Adapter (Fixture B)".into(),
        serial: "1363-994120".into(),
        speed_mbps: Some(480),
        max_power_ma: Some(200),
        driver: Some("usbfs".into()),
        readable: true,
        writable: true,
        is_root_hub: false,
        matched_target: Some(TargetKind::Cheetah),
        probe_label: "Total Phase Cheetah SPI #2".into(),
        tty_nodes: Vec::new(),
    };

    let sweep = vec![
        ClockSweepPoint {
            freq_khz: 1000,
            pass_rate_pct: 100.0,
            ber: 0.0,
            jitter_ns: 0.9,
            ok: true,
        },
        ClockSweepPoint {
            freq_khz: 5000,
            pass_rate_pct: 100.0,
            ber: 0.0,
            jitter_ns: 1.3,
            ok: true,
        },
        ClockSweepPoint {
            freq_khz: 10000,
            pass_rate_pct: 100.0,
            ber: 0.0,
            jitter_ns: 1.9,
            ok: true,
        },
        ClockSweepPoint {
            freq_khz: 20000,
            pass_rate_pct: 100.0,
            ber: 0.0,
            jitter_ns: 2.8,
            ok: true,
        },
        ClockSweepPoint {
            freq_khz: 40000,
            pass_rate_pct: 82.0,
            ber: 0.18,
            jitter_ns: 8.6,
            ok: false,
        },
    ];

    let checks = vec![
        DiagnosticCheck {
            id: "cheetah.usb_hs".into(),
            target: TargetKind::Cheetah,
            category: "Connection".into(),
            name: "USB 2.0 High-Speed negotiation".into(),
            status: CheckSeverity::Pass,
            measured: "480 Mbps High-Speed (Serial 1363-994120)".into(),
            expected: "480 Mbps".into(),
            detail: "Dedicated root port — zero packet retries.".into(),
            remediation: None,
            duration_ms: 1,
        },
        DiagnosticCheck {
            id: "cheetah.spi_jedec".into(),
            target: TargetKind::Cheetah,
            category: "Protocol".into(),
            name: "SPI JEDEC ID (0x9F) & SR1/SR2".into(),
            status: CheckSeverity::Pass,
            measured: flash_jedec.clone(),
            expected: "Valid SPI Flash JEDEC ID".into(),
            detail: "Macronix 32 MB QSPI boot flash clean through 20 MHz.".into(),
            remediation: None,
            duration_ms: 5,
        },
    ];

    let alias = config
        .device_aliases
        .get(&device_id)
        .cloned()
        .or_else(|| Some("Fixture-B NOR Flash".into()));

    TargetSnapshot {
        device_id: device_id.clone(),
        slot_index: 1,
        alias,
        kind: TargetKind::Cheetah,
        title: "Cheetah SPI #2".into(),
        subtitle: "Secondary Total Phase Cheetah — Macronix 32 MB QSPI Fixture".into(),
        state: ConnectionState::Connected,
        adapter_name: "Total Phase Cheetah #2 (1679:2001)".into(),
        usb_device: Some(usb),
        metrics: SignalMetrics {
            signal_strength_pct: sig,
            vtarget_mv,
            max_stable_khz: Some(20_000),
            bit_error_rate: Some(0.001),
            latency_ms: Some(1.9),
            usb_speed_mbps: Some(480),
            usb_power_ma: Some(200),
            disconnect_flaps: 0,
            uptime_secs: tick * 2 + 210,
            clock_sweep: sweep,
        },
        pins: default_cheetah_pins(Some(3300), PinLogicLevel::High),
        checks,
        jtag_taps: Vec::new(),
        uart: None,
        cheetah_driver_loaded: Some(true),
        cheetah_flash: Some(flash_info),
        cheetah_flash_jedec: Some(flash_jedec),
        loopback: None,
        renesas_family_hint: None,
        history_signal: push_hist_u8(hist_sig, &device_id, sig),
        history_voltage_mv: push_hist_u32(hist_mv, &device_id, vtarget_raw),
        last_updated: Utc::now(),
    }
}

fn sim_renesas_primary(
    profile: FaultProfile,
    config: &ProbeConfig,
    tick: u64,
    jitter: i32,
    hist_sig: &HashMap<String, Vec<u8>>,
    hist_mv: &HashMap<String, Vec<u32>>,
) -> TargetSnapshot {
    let device_id = "renesas:045b:0232:RN-2026-4401".to_string();
    let uart_fault = profile == FaultProfile::SimRenesasUartErrors;
    let usb = UsbDeviceInfo {
        sysfs_name: "1-2.3".into(),
        bus_num: 1,
        dev_num: 16,
        dev_node: "/dev/bus/usb/001/016".into(),
        vid: 0x045b,
        pid: 0x0232,
        manufacturer: "Renesas Electronics".into(),
        product: "R-Car / E2 Lite Debug & SCIF Console".into(),
        serial: "RN-2026-4401".into(),
        speed_mbps: Some(480),
        max_power_ma: Some(250),
        driver: Some("cp210x".into()),
        readable: true,
        writable: true,
        is_root_hub: false,
        matched_target: Some(TargetKind::Renesas),
        probe_label: "Renesas E2 Lite / R-Car Console".into(),
        tty_nodes: vec!["/dev/ttyUSB0".into()],
    };

    let board_baud = 115_200;
    let baud_mismatch = config.renesas_baud != board_baud;
    let active_fault = uart_fault || baud_mismatch;

    let framing_err = if active_fault {
        14 + (tick as u32 % 9) * 3
    } else {
        0
    };
    let overrun_err = if uart_fault { 4 + (tick as u32 % 4) } else { 0 };

    let uart = UartTelemetry {
        port: "/dev/ttyUSB0".into(),
        baud_rate: if uart_fault { 921_600 } else { board_baud },
        accessible: true,
        modem_supported: true,
        icount_supported: true,
        cts: !uart_fault,
        dsr: true,
        dcd: true,
        ri: false,
        rts: true,
        dtr: true,
        framing_errors: framing_err,
        parity_errors: if active_fault { 2 } else { 0 },
        overrun_errors: overrun_err,
        break_count: if uart_fault { 3 } else { 0 },
        rx_bytes: 18_420 + tick * 64,
        tx_bytes: 2_048 + tick * 8,
        banner_preview: Some(if active_fault {
            "R-C?r#IPL??corrupt-frame...".into()
        } else {
            "NOTICE: BL2: R-Car Gen4 IPL (SCIF0 115200 8N1) OK".into()
        }),
    };

    let base_sig: i32 = if active_fault { 44 } else { 95 };
    let sig = (base_sig + jitter).clamp(0, 100) as u8;
    let v_mv = (config.renesas_family.expected_vdd_mv() as i32 + jitter * 3).max(1200) as u32;

    let checks = vec![
        DiagnosticCheck {
            id: "renesas.presence".into(),
            target: TargetKind::Renesas,
            category: "Connection".into(),
            name: "Board & emulator link".into(),
            status: CheckSeverity::Pass,
            measured: "Renesas E2 Lite + /dev/ttyUSB0 (045b:0232)".into(),
            expected: "Connected board".into(),
            detail: format!(
                "USB 480 Mbps · Preset: {} ({})",
                config.renesas_family.label(),
                config.renesas_family.debug_protocol()
            ),
            remediation: None,
            duration_ms: 1,
        },
        DiagnosticCheck {
            id: "renesas.uart_signal".into(),
            target: TargetKind::Renesas,
            category: "Signal".into(),
            name: "UART framing / parity / overrun".into(),
            status: if active_fault {
                CheckSeverity::Fail
            } else {
                CheckSeverity::Pass
            },
            measured: format!(
                "{} @ {} | F:{} P:{} O:{} BRK:{}",
                uart.port,
                uart.baud_rate,
                uart.framing_errors,
                uart.parity_errors,
                uart.overrun_errors,
                uart.break_count
            ),
            expected: format!("0 errors @ {} baud", config.renesas_baud),
            detail: if baud_mismatch {
                format!(
                    "Expected {} baud does not match target SCIF ({} baud).",
                    config.renesas_baud, board_baud
                )
            } else if uart_fault {
                "Hardware framing and overrun errors on SCIF0 — baud mismatch or level-shift noise."
                    .into()
            } else {
                "TIOCGICOUNT clean; CTS/DSR active.".into()
            },
            remediation: if active_fault {
                Some(
                    "Run Auto-Baud Scan or match 115200 8N1 and verify 1.8V/3.3V level jumper."
                        .into(),
                )
            } else {
                None
            },
            duration_ms: 2,
        },
        DiagnosticCheck {
            id: "renesas.power_reset".into(),
            target: TargetKind::Renesas,
            category: "Power".into(),
            name: "Board VDD_IO rail & reset".into(),
            status: CheckSeverity::Pass,
            measured: format!("{:.2} V | nRESET High", f64::from(v_mv) / 1000.0),
            expected: format!(
                "{:.2} V ±5% | nRESET high",
                f64::from(config.renesas_family.expected_vdd_mv()) / 1000.0
            ),
            detail: "Rail stable; no watchdog reset loops.".into(),
            remediation: None,
            duration_ms: 1,
        },
    ];

    let alias = config.device_aliases.get(&device_id).cloned();
    TargetSnapshot {
        device_id: device_id.clone(),
        slot_index: 0,
        alias,
        kind: TargetKind::Renesas,
        title: "Renesas Board".into(),
        subtitle: "E1/E2/E2 Lite emulator, SCIF UART console, and link stability".into(),
        state: if active_fault {
            ConnectionState::Degraded
        } else {
            ConnectionState::Connected
        },
        adapter_name: "Renesas R-Car / E2 Lite (045b:0232)".into(),
        usb_device: Some(usb),
        metrics: SignalMetrics {
            signal_strength_pct: sig,
            vtarget_mv: Some(v_mv),
            max_stable_khz: Some(if active_fault { 115 } else { 921 }),
            bit_error_rate: Some(if active_fault { 0.042 } else { 0.0 }),
            latency_ms: Some(if active_fault { 14.5 } else { 2.1 }),
            usb_speed_mbps: Some(480),
            usb_power_ma: Some(250),
            disconnect_flaps: 0,
            uptime_secs: tick * 2 + 180,
            clock_sweep: Vec::new(),
        },
        pins: default_renesas_pins(Some(&uart), Some(v_mv), !active_fault),
        checks,
        jtag_taps: Vec::new(),
        uart: Some(uart),
        cheetah_driver_loaded: None,
        cheetah_flash: None,
        cheetah_flash_jedec: None,
        loopback: None,
        renesas_family_hint: Some(format!(
            "Renesas {} · {}",
            config.renesas_family.label(),
            config.renesas_family.debug_protocol()
        )),
        history_signal: push_hist_u8(hist_sig, &device_id, sig),
        history_voltage_mv: push_hist_u32(hist_mv, &device_id, v_mv),
        last_updated: Utc::now(),
    }
}

fn sim_renesas_secondary_rh850(
    config: &ProbeConfig,
    tick: u64,
    jitter: i32,
    hist_sig: &HashMap<String, Vec<u8>>,
    hist_mv: &HashMap<String, Vec<u32>>,
) -> TargetSnapshot {
    let device_id = "renesas:045b:0233:RN-2026-7782".to_string();
    let sig = (93 + jitter).clamp(0, 100) as u8;
    let v_mv = (4995 + jitter * 4) as u32;

    let usb = UsbDeviceInfo {
        sysfs_name: "1-2.6".into(),
        bus_num: 1,
        dev_num: 20,
        dev_node: "/dev/bus/usb/001/020".into(),
        vid: 0x045b,
        pid: 0x0233,
        manufacturer: "Renesas Electronics".into(),
        product: "RH850 Automotive / E2 Emulator".into(),
        serial: "RN-2026-7782".into(),
        speed_mbps: Some(480),
        max_power_ma: Some(300),
        driver: Some("ftdi_sio".into()),
        readable: true,
        writable: true,
        is_root_hub: false,
        matched_target: Some(TargetKind::Renesas),
        probe_label: "Renesas E2 Emulator (RH850)".into(),
        tty_nodes: vec!["/dev/ttyUSB1".into()],
    };

    let uart = UartTelemetry {
        port: "/dev/ttyUSB1".into(),
        baud_rate: 115_200,
        accessible: true,
        modem_supported: true,
        icount_supported: true,
        cts: true,
        dsr: true,
        dcd: true,
        ri: false,
        rts: true,
        dtr: true,
        framing_errors: 0,
        parity_errors: 0,
        overrun_errors: 0,
        break_count: 0,
        rx_bytes: 9_120 + tick * 32,
        tx_bytes: 1_024 + tick * 4,
        banner_preview: Some("RH850/U2A Safety MCU | LPD4 Debug Ready | CAN-FD OK".into()),
    };

    let checks = vec![
        DiagnosticCheck {
            id: "renesas.presence".into(),
            target: TargetKind::Renesas,
            category: "Connection".into(),
            name: "E2 Emulator & Console".into(),
            status: CheckSeverity::Pass,
            measured: "Renesas E2 (045b:0233) + /dev/ttyUSB1".into(),
            expected: "Connected board".into(),
            detail: "RH850 Automotive 5.0 V target domain active.".into(),
            remediation: None,
            duration_ms: 1,
        },
        DiagnosticCheck {
            id: "renesas.uart_signal".into(),
            target: TargetKind::Renesas,
            category: "Signal".into(),
            name: "UART framing / parity / overrun".into(),
            status: CheckSeverity::Pass,
            measured: "/dev/ttyUSB1 @ 115200 | F:0 P:0 O:0 BRK:0".into(),
            expected: "0 hardware errors".into(),
            detail: "Clean serial frame counters across automotive bench bay.".into(),
            remediation: None,
            duration_ms: 1,
        },
    ];

    let alias = config
        .device_aliases
        .get(&device_id)
        .cloned()
        .or_else(|| Some("RH850 Auto Bench".into()));

    TargetSnapshot {
        device_id: device_id.clone(),
        slot_index: 1,
        alias,
        kind: TargetKind::Renesas,
        title: "Renesas Board #2".into(),
        subtitle: "RH850 Automotive target — E2 Emulator & SCIF console".into(),
        state: ConnectionState::Connected,
        adapter_name: "Renesas E2 Emulator (045b:0233)".into(),
        usb_device: Some(usb),
        metrics: SignalMetrics {
            signal_strength_pct: sig,
            vtarget_mv: Some(v_mv),
            max_stable_khz: Some(921),
            bit_error_rate: Some(0.0),
            latency_ms: Some(1.8),
            usb_speed_mbps: Some(480),
            usb_power_ma: Some(300),
            disconnect_flaps: 0,
            uptime_secs: tick * 2 + 305,
            clock_sweep: Vec::new(),
        },
        pins: default_renesas_pins(Some(&uart), Some(v_mv), true),
        checks,
        jtag_taps: Vec::new(),
        uart: Some(uart),
        cheetah_driver_loaded: None,
        cheetah_flash: None,
        cheetah_flash_jedec: None,
        loopback: None,
        renesas_family_hint: Some("RH850 Automotive · LPD4 / JTAG (5.00 V)".into()),
        history_signal: push_hist_u8(hist_sig, &device_id, sig),
        history_voltage_mv: push_hist_u32(hist_mv, &device_id, v_mv),
        last_updated: Utc::now(),
    }
}
