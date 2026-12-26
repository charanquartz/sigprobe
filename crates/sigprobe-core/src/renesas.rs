use crate::jtag::trim_history;
use crate::model::{
    CheckSeverity, ConnectionState, DiagnosticCheck, PinLogicLevel, PinReading, ProbeConfig,
    SignalMetrics, TargetKind, TargetSnapshot, UartTelemetry, UsbDeviceInfo,
};
use crate::sysfs::{check_path_rw, scan_all_serial_nodes};
use chrono::Utc;
use std::ffi::CString;
use std::time::Instant;

#[repr(C)]
#[derive(Debug, Default)]
struct SerialIcounterStruct {
    cts: libc::c_int,
    dsr: libc::c_int,
    rng: libc::c_int,
    dcd: libc::c_int,
    rx: libc::c_int,
    tx: libc::c_int,
    frame: libc::c_int,
    overrun: libc::c_int,
    parity: libc::c_int,
    brk: libc::c_int,
    buf_overrun: libc::c_int,
    reserved: [libc::c_int; 9],
}

pub fn probe_linux_uart(port: &str) -> UartTelemetry {
    let mut telemetry = UartTelemetry {
        port: port.to_string(),
        baud_rate: 0,
        ..Default::default()
    };

    let (r, w) = check_path_rw(port);
    if !(r && w) {
        return telemetry;
    }

    let Ok(c_port) = CString::new(port) else {
        return telemetry;
    };

    // SAFETY: Non-blocking open with standard POSIX/Linux serial ioctls.
    unsafe {
        let fd = libc::open(
            c_port.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
        );
        if fd < 0 {
            return telemetry;
        }
        telemetry.accessible = true;

        let mut tio: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut tio) == 0 {
            telemetry.baud_rate = speed_t_to_baud(libc::cfgetispeed(&tio));
        }

        let mut status: libc::c_int = 0;
        if libc::ioctl(fd, libc::TIOCMGET, &mut status) == 0 {
            telemetry.modem_supported = true;
            telemetry.cts = (status & libc::TIOCM_CTS) != 0;
            telemetry.dsr = (status & libc::TIOCM_DSR) != 0;
            telemetry.dcd = (status & libc::TIOCM_CAR) != 0;
            telemetry.ri = (status & libc::TIOCM_RNG) != 0;
            telemetry.rts = (status & libc::TIOCM_RTS) != 0;
            telemetry.dtr = (status & libc::TIOCM_DTR) != 0;
        }

        let mut icount = SerialIcounterStruct::default();
        if libc::ioctl(fd, libc::TIOCGICOUNT, &mut icount) == 0 {
            telemetry.icount_supported = true;
            telemetry.framing_errors = icount.frame.max(0) as u32;
            telemetry.parity_errors = icount.parity.max(0) as u32;
            telemetry.overrun_errors = (icount.overrun + icount.buf_overrun).max(0) as u32;
            telemetry.break_count = icount.brk.max(0) as u32;
            telemetry.rx_bytes = icount.rx.max(0) as u64;
            telemetry.tx_bytes = icount.tx.max(0) as u64;
        }

        let mut buf = [0u8; 256];
        let n = libc::read(fd, buf.as_mut_ptr().cast(), buf.len());
        if n > 0 {
            let raw = String::from_utf8_lossy(&buf[..n as usize]);
            let clean: String = raw
                .chars()
                .filter(|c| c.is_ascii_graphic() || *c == ' ')
                .take(120)
                .collect();
            if !clean.trim().is_empty() {
                telemetry.banner_preview = Some(clean.trim().to_string());
            }
        }

        libc::close(fd);
    }

    telemetry
}

fn speed_t_to_baud(speed: libc::speed_t) -> u32 {
    match speed {
        libc::B9600 => 9_600,
        libc::B19200 => 19_200,
        libc::B38400 => 38_400,
        libc::B57600 => 57_600,
        libc::B115200 => 115_200,
        libc::B230400 => 230_400,
        libc::B460800 => 460_800,
        libc::B921600 => 921_600,
        _ => 0,
    }
}

fn infer_renesas_family(dev: &UsbDeviceInfo) -> String {
    if dev.vid == 0x045b {
        match dev.pid {
            0x0232 => "Renesas E2 Lite (RA / RX / RL78 / RH850)".into(),
            0x0233 => "Renesas E2 Emulator (RH850 / R-Car / RX)".into(),
            0x0205 => "Renesas E1 Emulator".into(),
            0x0212 => "Renesas E20 Trace Emulator".into(),
            _ => "Renesas USB Boot / Target".into(),
        }
    } else if dev.vid == 0x10c4 {
        "Renesas SCIF Console (CP210x Bridge)".into()
    } else {
        "Renesas Board UART Bridge".into()
    }
}

pub fn run_renesas_diagnostics(
    usb_devices: &[UsbDeviceInfo],
    config: &ProbeConfig,
    user_in_dialout: bool,
    disconnect_flaps: u32,
    uptime_secs: u64,
    prev_signal_history: &[u8],
    prev_voltage_history: &[u32],
) -> TargetSnapshot {
    let start = Instant::now();

    let board_usb = usb_devices
        .iter()
        .find(|d| d.vid == 0x045b)
        .or_else(|| {
            usb_devices
                .iter()
                .find(|d| d.matched_target == Some(TargetKind::Renesas))
        })
        .cloned();

    let mut serial_nodes = board_usb
        .as_ref()
        .map(|d| d.tty_nodes.clone())
        .unwrap_or_default();
    if serial_nodes.is_empty() {
        serial_nodes = scan_all_serial_nodes();
    }

    let mut checks = Vec::new();
    let mut metrics = SignalMetrics {
        disconnect_flaps,
        uptime_secs,
        ..Default::default()
    };

    checks.push(DiagnosticCheck {
        id: "renesas.dialout".into(),
        target: TargetKind::Renesas,
        category: "Permissions".into(),
        name: "Serial group (dialout)".into(),
        status: if user_in_dialout {
            CheckSeverity::Pass
        } else {
            CheckSeverity::Warn
        },
        measured: if user_in_dialout {
            "In dialout".into()
        } else {
            "Not in dialout".into()
        },
        expected: "dialout group or uaccess rule".into(),
        detail: if user_in_dialout {
            "Can access /dev/ttyUSB* and /dev/ttyACM*.".into()
        } else {
            "Opening SCIF UART ports may return EACCES without dialout or udev rules.".into()
        },
        remediation: if user_in_dialout {
            None
        } else {
            Some("Run `sudo usermod -aG dialout $USER` or apply assets/99-sigprobe.rules.".into())
        },
        duration_ms: 0,
    });

    if board_usb.is_none() && serial_nodes.is_empty() {
        checks.push(DiagnosticCheck {
            id: "renesas.presence".into(),
            target: TargetKind::Renesas,
            category: "Connection".into(),
            name: "Board / emulator enumeration".into(),
            status: CheckSeverity::Fail,
            measured: "Disconnected".into(),
            expected: "Renesas (045b:*) or /dev/ttyUSB*".into(),
            detail: "No Renesas USB debug interface or serial console detected.".into(),
            remediation: Some("Connect Renesas debug USB / SCIF UART cable and power the board.".into()),
            duration_ms: start.elapsed().as_millis() as u64,
        });

        let mut history_signal = prev_signal_history.to_vec();
        history_signal.push(0);
        trim_history(&mut history_signal, 60);
        let mut history_voltage = prev_voltage_history.to_vec();
        history_voltage.push(0);
        trim_history(&mut history_voltage, 60);

        return TargetSnapshot {
            kind: TargetKind::Renesas,
            title: "Renesas Board".into(),
            subtitle: "E1/E2/E2 Lite emulator, SCIF UART console, and link stability".into(),
            state: ConnectionState::Disconnected,
            adapter_name: "None attached".into(),
            usb_device: None,
            metrics,
            pins: default_renesas_pins(None, None, false),
            checks,
            jtag_taps: Vec::new(),
            uart: None,
            cheetah_driver_loaded: None,
            cheetah_flash_jedec: None,
            renesas_family_hint: None,
            history_signal,
            history_voltage_mv: history_voltage,
            last_updated: Utc::now(),
        };
    }

    let mut score: i32 = 100;
    let mut perm_denied = false;
    let mut family_hint = None;

    if let Some(dev) = &board_usb {
        metrics.usb_speed_mbps = dev.speed_mbps;
        metrics.usb_power_ma = dev.max_power_ma;
        family_hint = Some(infer_renesas_family(dev));

        checks.push(DiagnosticCheck {
            id: "renesas.presence".into(),
            target: TargetKind::Renesas,
            category: "Connection".into(),
            name: "USB interface enumeration".into(),
            status: CheckSeverity::Pass,
            measured: format!("{} ({})", dev.probe_label, dev.vid_pid()),
            expected: "Enumerated interface".into(),
            detail: format!(
                "Bus {:03} Dev {:03} | {} Mbps | Driver: {} | TTY: {}",
                dev.bus_num,
                dev.dev_num,
                dev.speed_mbps.unwrap_or(0),
                dev.driver.as_deref().unwrap_or("none"),
                if dev.tty_nodes.is_empty() {
                    "none".into()
                } else {
                    dev.tty_nodes.join(", ")
                }
            ),
            remediation: None,
            duration_ms: 0,
        });

        if !dev.accessible() && dev.vid == 0x045b {
            perm_denied = true;
            score -= 35;
        }
    }

    let uart = serial_nodes.first().map(|port| probe_linux_uart(port));
    if let Some(u) = &uart {
        if !u.accessible {
            perm_denied = true;
            score -= 35;
            checks.push(DiagnosticCheck {
                id: "renesas.uart_access".into(),
                target: TargetKind::Renesas,
                category: "Permissions".into(),
                name: "SCIF UART access".into(),
                status: CheckSeverity::Fail,
                measured: format!("{} (EACCES)", u.port),
                expected: "Readable & writable TTY".into(),
                detail: "TTY exists but cannot be opened by current user.".into(),
                remediation: Some(format!("Grant dialout / udev access to {}.", u.port)),
                duration_ms: 0,
            });
        } else {
            if u.baud_rate != 0 && u.baud_rate != config.renesas_baud {
                score -= 15;
                checks.push(DiagnosticCheck {
                    id: "renesas.uart_baud".into(),
                    target: TargetKind::Renesas,
                    category: "Protocol".into(),
                    name: "SCIF UART baud rate".into(),
                    status: CheckSeverity::Warn,
                    measured: format!("{} baud", u.baud_rate),
                    expected: format!("{} baud (configured)", config.renesas_baud),
                    detail: "Active termios baud rate differs from expected Renesas console speed."
                        .into(),
                    remediation: Some(format!(
                        "Set terminal baud to {} 8N1 or update expected baud in SigProbe.",
                        config.renesas_baud
                    )),
                    duration_ms: 0,
                });
            }

            if u.icount_supported {
                let total_errors = u.framing_errors + u.parity_errors + u.overrun_errors;
                let uart_clean = total_errors == 0;
                if !uart_clean {
                    score -= (total_errors as i32 * 5).min(45);
                }
                metrics.bit_error_rate = Some(if u.rx_bytes > 0 {
                    (f64::from(total_errors) / (u.rx_bytes as f64)).min(1.0)
                } else {
                    0.0
                });

                checks.push(DiagnosticCheck {
                    id: "renesas.uart_signal".into(),
                    target: TargetKind::Renesas,
                    category: "Signal".into(),
                    name: "UART framing / parity / overrun".into(),
                    status: if uart_clean {
                        CheckSeverity::Pass
                    } else {
                        CheckSeverity::Fail
                    },
                    measured: format!(
                        "{} @ {} | F:{} P:{} O:{} BRK:{}",
                        u.port,
                        u.baud_rate,
                        u.framing_errors,
                        u.parity_errors,
                        u.overrun_errors,
                        u.break_count
                    ),
                    expected: "0 hardware errors".into(),
                    detail: if uart_clean {
                        format!(
                            "TIOCGICOUNT clean (RX {} B / TX {} B).",
                            u.rx_bytes, u.tx_bytes
                        )
                    } else {
                        "Kernel UART driver reported framing/parity/overrun faults.".into()
                    },
                    remediation: if uart_clean {
                        None
                    } else {
                        Some("Verify baud rate, GND continuity, and 1.8V vs 3.3V UART level shift.".into())
                    },
                    duration_ms: 1,
                });
            } else {
                checks.push(DiagnosticCheck {
                    id: "renesas.uart_signal".into(),
                    target: TargetKind::Renesas,
                    category: "Signal".into(),
                    name: "UART error counters (TIOCGICOUNT)".into(),
                    status: CheckSeverity::Info,
                    measured: format!("{} (not exposed by driver)", u.port),
                    expected: "Driver supporting TIOCGICOUNT".into(),
                    detail: "Serial port opened successfully, but its kernel driver returned ENOTTY for TIOCGICOUNT.".into(),
                    remediation: None,
                    duration_ms: 1,
                });
            }
        }
    }

    checks.push(DiagnosticCheck {
        id: "renesas.stability".into(),
        target: TargetKind::Renesas,
        category: "Connection".into(),
        name: "Board link stability & flaps".into(),
        status: if disconnect_flaps == 0 {
            CheckSeverity::Pass
        } else {
            score -= (disconnect_flaps as i32 * 12).min(35);
            CheckSeverity::Warn
        },
        measured: format!("{disconnect_flaps} flap(s) | uptime {uptime_secs}s"),
        expected: "0 disconnects".into(),
        detail: "Monitors unexpected USB/UART drop-outs.".into(),
        remediation: if disconnect_flaps == 0 {
            None
        } else {
            Some("Check DC supply rail and board watchdog reset loops.".into())
        },
        duration_ms: 0,
    });

    let final_score = score.clamp(0, 100) as u8;
    metrics.signal_strength_pct = final_score;
    // Do not fabricate an unmeasured board rail voltage in live USB-only mode
    metrics.vtarget_mv = None;

    let state = if perm_denied {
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
    history_voltage.push(0);
    trim_history(&mut history_voltage, 60);

    let adapter_name = match (&board_usb, &uart) {
        (Some(dev), _) => format!("{} ({})", dev.probe_label, dev.vid_pid()),
        (None, Some(u)) => format!("Serial ({})", u.port),
        (None, None) => "Renesas Interface".into(),
    };

    let uart_healthy = uart
        .as_ref()
        .map(|u| u.accessible && (u.framing_errors + u.parity_errors + u.overrun_errors == 0))
        .unwrap_or(true);

    TargetSnapshot {
        kind: TargetKind::Renesas,
        title: "Renesas Board".into(),
        subtitle: "E1/E2/E2 Lite emulator, SCIF UART console, and link stability".into(),
        state,
        adapter_name,
        usb_device: board_usb,
        metrics,
        pins: default_renesas_pins(uart.as_ref(), None, uart_healthy),
        checks,
        jtag_taps: Vec::new(),
        uart,
        cheetah_driver_loaded: None,
        cheetah_flash_jedec: None,
        renesas_family_hint: family_hint,
        history_signal,
        history_voltage_mv: history_voltage,
        last_updated: Utc::now(),
    }
}

/// Physical 10-pin Renesas SCIF / Debug header layout (odd pins left, even pins right).
pub fn default_renesas_pins(
    uart: Option<&UartTelemetry>,
    vdd_io_mv: Option<u32>,
    uart_healthy: bool,
) -> Vec<PinReading> {
    let active = uart.is_some();
    let cts = uart.map(|u| u.cts).unwrap_or(false);
    let rts = uart.map(|u| u.rts).unwrap_or(false);
    let modem_ok = uart.map(|u| u.modem_supported).unwrap_or(false);

    vec![
        PinReading {
            pin_number: 1,
            name: "VDD_IO".into(),
            role: "Board I/O rail".into(),
            voltage_mv: vdd_io_mv,
            level: if vdd_io_mv.is_some() {
                PinLogicLevel::Power
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: if vdd_io_mv.is_some() {
                "SCIF domain".into()
            } else {
                "Not measured".into()
            },
        },
        PinReading {
            pin_number: 2,
            name: "GND".into(),
            role: "Common ground".into(),
            voltage_mv: Some(0),
            level: PinLogicLevel::Ground,
            healthy: true,
            note: "Reference 0 V".into(),
        },
        PinReading {
            pin_number: 3,
            name: "SCIF_TXD".into(),
            role: "Board to host UART".into(),
            voltage_mv: vdd_io_mv,
            level: if !active {
                PinLogicLevel::Unavailable
            } else if uart_healthy {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Floating
            },
            healthy: uart_healthy,
            note: if !active {
                "No TTY".into()
            } else if uart_healthy {
                "Clean framing".into()
            } else {
                "Framing/overrun fault".into()
            },
        },
        PinReading {
            pin_number: 4,
            name: "SCIF_RXD".into(),
            role: "Host to board UART".into(),
            voltage_mv: vdd_io_mv,
            level: if active {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Console RX".into(),
        },
        PinReading {
            pin_number: 5,
            name: "CTS#".into(),
            role: "Clear to send".into(),
            voltage_mv: None,
            level: if !modem_ok {
                PinLogicLevel::Unavailable
            } else if cts {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Low
            },
            healthy: true,
            note: if !modem_ok {
                "Not exposed".into()
            } else if cts {
                "Asserted".into()
            } else {
                "Deasserted".into()
            },
        },
        PinReading {
            pin_number: 6,
            name: "RTS#".into(),
            role: "Request to send".into(),
            voltage_mv: None,
            level: if !modem_ok {
                PinLogicLevel::Unavailable
            } else if rts {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Low
            },
            healthy: true,
            note: if !modem_ok {
                "Not exposed".into()
            } else if rts {
                "Asserted".into()
            } else {
                "Deasserted".into()
            },
        },
        PinReading {
            pin_number: 7,
            name: "MD0 / BOOT".into(),
            role: "Boot mode strap".into(),
            voltage_mv: vdd_io_mv,
            level: if vdd_io_mv.is_some() {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Normal flash boot".into(),
        },
        PinReading {
            pin_number: 8,
            name: "nRESET".into(),
            role: "System reset".into(),
            voltage_mv: vdd_io_mv,
            level: if vdd_io_mv.is_some() {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Released".into(),
        },
        PinReading {
            pin_number: 9,
            name: "TRST#".into(),
            role: "Debug reset".into(),
            voltage_mv: vdd_io_mv,
            level: if vdd_io_mv.is_some() {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Inactive".into(),
        },
        PinReading {
            pin_number: 10,
            name: "GND".into(),
            role: "Common ground".into(),
            voltage_mv: Some(0),
            level: PinLogicLevel::Ground,
            healthy: true,
            note: "Reference 0 V".into(),
        },
    ]
}
