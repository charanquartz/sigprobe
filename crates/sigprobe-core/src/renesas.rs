use crate::cheetah::evaluate_loopback;
use crate::jtag::trim_history;
use crate::model::{
    CheckSeverity, ConnectionState, DiagnosticCheck, LoopbackResult, PinLogicLevel, PinReading,
    ProbeConfig, SignalMetrics, TargetKind, TargetSnapshot, UartTelemetry, UsbDeviceInfo,
};
use crate::sysfs::{check_path_rw, scan_all_serial_nodes};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::thread;
use std::time::{Duration, Instant};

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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AutoBaudCandidate {
    pub baud: u32,
    pub score_pct: u8,
    pub printable_bytes: usize,
    pub total_bytes: usize,
    pub preview: String,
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
            let clean = sanitize_ascii_preview(&buf[..n as usize], 120);
            if !clean.is_empty() {
                telemetry.banner_preview = Some(clean);
            }
        }

        libc::close(fd);
    }

    telemetry
}

pub fn speed_t_to_baud(speed: libc::speed_t) -> u32 {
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

pub fn baud_to_speed_t(baud: u32) -> Option<libc::speed_t> {
    match baud {
        9_600 => Some(libc::B9600),
        19_200 => Some(libc::B19200),
        38_400 => Some(libc::B38400),
        57_600 => Some(libc::B57600),
        115_200 => Some(libc::B115200),
        230_400 => Some(libc::B230400),
        460_800 => Some(libc::B460800),
        921_600 => Some(libc::B921600),
        _ => None,
    }
}

pub fn sanitize_ascii_preview(bytes: &[u8], max_chars: usize) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '.'
            }
        })
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Scores how likely a received UART sample is valid framed ASCII text (0..=100).
pub fn score_uart_sample(bytes: &[u8]) -> (u8, usize) {
    if bytes.is_empty() {
        return (0, 0);
    }
    let printable = bytes
        .iter()
        .filter(|&&b| (0x20..=0x7e).contains(&b) || b == b'\r' || b == b'\n' || b == b'\t')
        .count();
    let pct = ((printable * 100) / bytes.len()).min(100) as u8;
    (pct, printable)
}

unsafe fn configure_raw_uart(fd: libc::c_int, baud: u32) -> Result<(), String> {
    let speed = baud_to_speed_t(baud).ok_or_else(|| format!("Unsupported baud rate: {baud}"))?;
    unsafe {
        let mut tio: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut tio) != 0 {
            return Err("tcgetattr failed on UART port".into());
        }
        libc::cfmakeraw(&mut tio);
        libc::cfsetispeed(&mut tio, speed);
        libc::cfsetospeed(&mut tio, speed);
        tio.c_cflag |= libc::CLOCAL | libc::CREAD;
        tio.c_cflag &= !(libc::PARENB | libc::CSTOPB | libc::CSIZE);
        tio.c_cflag |= libc::CS8;
        if libc::tcsetattr(fd, libc::TCSANOW, &tio) != 0 {
            return Err(format!("tcsetattr({baud} 8N1) failed on UART port"));
        }
    }
    Ok(())
}

/// Sets RTS and DTR modem control lines on a Linux serial port (or returns a simulated status).
pub fn set_uart_modem_lines(
    port: Option<&str>,
    rts: bool,
    dtr: bool,
    simulated: bool,
) -> Result<String, String> {
    if simulated {
        return Ok(format!(
            "Modem lines updated [sim]: RTS={} DTR={}",
            if rts { "HIGH (asserted)" } else { "LOW" },
            if dtr { "HIGH (asserted)" } else { "LOW" }
        ));
    }
    let port = port.ok_or_else(|| "No active serial port attached.".to_string())?;
    let c_port = CString::new(port).map_err(|_| "Invalid port path".to_string())?;
    // SAFETY: Standard Linux TIOCMGET / TIOCMSET ioctls on an opened serial fd.
    unsafe {
        let fd = libc::open(
            c_port.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
        );
        if fd < 0 {
            return Err(format!(
                "Cannot open {port} (check dialout/udev permissions)."
            ));
        }
        let mut status: libc::c_int = 0;
        if libc::ioctl(fd, libc::TIOCMGET, &mut status) != 0 {
            libc::close(fd);
            return Err(format!("{port} driver does not support TIOCMGET."));
        }
        if rts {
            status |= libc::TIOCM_RTS;
        } else {
            status &= !libc::TIOCM_RTS;
        }
        if dtr {
            status |= libc::TIOCM_DTR;
        } else {
            status &= !libc::TIOCM_DTR;
        }
        let rc = libc::ioctl(fd, libc::TIOCMSET, &status);
        libc::close(fd);
        if rc != 0 {
            return Err(format!("TIOCMSET failed on {port}."));
        }
    }
    Ok(format!(
        "{port}: RTS={} DTR={}",
        if rts { "1" } else { "0" },
        if dtr { "1" } else { "0" }
    ))
}

/// Sends a standard RS-232/SCIF BREAK pulse (`tcsendbreak`) to trigger bootloader or SysRq.
pub fn send_uart_break(port: Option<&str>, simulated: bool) -> Result<String, String> {
    if simulated {
        return Ok(
            "Sent 250 ms SCIF BREAK pulse [sim] — bootloader / SysRq attention signaled.".into(),
        );
    }
    let port = port.ok_or_else(|| "No active serial port attached.".to_string())?;
    let c_port = CString::new(port).map_err(|_| "Invalid port path".to_string())?;
    // SAFETY: Standard POSIX tcsendbreak on opened serial fd.
    unsafe {
        let fd = libc::open(
            c_port.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
        );
        if fd < 0 {
            return Err(format!("Cannot open {port} to send BREAK."));
        }
        let rc = libc::tcsendbreak(fd, 0);
        libc::close(fd);
        if rc != 0 {
            return Err(format!("tcsendbreak failed on {port}."));
        }
    }
    Ok(format!("Sent SCIF BREAK pulse on {port}."))
}

/// Scans standard Renesas SCIF baud rates to find the cleanest framed rate.
pub fn scan_uart_autobaud(
    port: Option<&str>,
    simulated: bool,
) -> Result<(u32, Vec<AutoBaudCandidate>), String> {
    const RATES: &[u32] = &[
        9_600, 19_200, 38_400, 57_600, 115_200, 230_400, 460_800, 921_600,
    ];
    if simulated {
        let candidates = vec![
            AutoBaudCandidate {
                baud: 115_200,
                score_pct: 100,
                printable_bytes: 48,
                total_bytes: 48,
                preview: "NOTICE: BL2: R-Car Gen4 IPL (SCIF0 115200 8N1) =>".into(),
            },
            AutoBaudCandidate {
                baud: 230_400,
                score_pct: 34,
                printable_bytes: 11,
                total_bytes: 32,
                preview: ".x..#R..?.8..".into(),
            },
            AutoBaudCandidate {
                baud: 57_600,
                score_pct: 22,
                printable_bytes: 6,
                total_bytes: 27,
                preview: "....?...%..".into(),
            },
        ];
        return Ok((115_200, candidates));
    }

    let port =
        port.ok_or_else(|| "No active serial port attached for auto-baud scan.".to_string())?;
    let c_port = CString::new(port).map_err(|_| "Invalid port path".to_string())?;

    let mut results = Vec::new();
    // SAFETY: Non-blocking POSIX serial configuration and short read windows.
    unsafe {
        let fd = libc::open(
            c_port.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
        );
        if fd < 0 {
            return Err(format!("Cannot open {port} for auto-baud scan."));
        }

        for &baud in RATES {
            if configure_raw_uart(fd, baud).is_err() {
                continue;
            }
            let _ = libc::tcflush(fd, libc::TCIOFLUSH);
            let probe = b"\r\n";
            let _ = libc::write(fd, probe.as_ptr().cast(), probe.len());
            thread::sleep(Duration::from_millis(65));

            let mut buf = [0u8; 256];
            let n = libc::read(fd, buf.as_mut_ptr().cast(), buf.len());
            if n > 0 {
                let slice = &buf[..n as usize];
                let (score_pct, printable_bytes) = score_uart_sample(slice);
                results.push(AutoBaudCandidate {
                    baud,
                    score_pct,
                    printable_bytes,
                    total_bytes: slice.len(),
                    preview: sanitize_ascii_preview(slice, 64),
                });
            }
        }
        libc::close(fd);
    }

    results.sort_by(|a, b| {
        b.score_pct
            .cmp(&a.score_pct)
            .then_with(|| b.total_bytes.cmp(&a.total_bytes))
    });
    if let Some(best) = results.first() {
        Ok((best.baud, results))
    } else {
        Err(format!(
            "No RX bytes received on {port} across 9600–921600 baud (ensure board console is powered/active)."
        ))
    }
}

/// Runs a 64-byte TX↔RX UART loopback test to verify cable/bridge integrity.
pub fn run_uart_loopback_test(
    port: Option<&str>,
    baud: u32,
    simulated: bool,
    simulate_fault: bool,
) -> Result<LoopbackResult, String> {
    let pattern: Vec<u8> = (0u8..64).map(|i| b'A' + (i % 26)).collect();
    if simulated {
        let mut rx = pattern.clone();
        if simulate_fault {
            for b in rx.iter_mut().step_by(7) {
                *b ^= 0x15;
            }
        }
        return Ok(evaluate_loopback(&pattern, &rx, 6.4));
    }

    let port =
        port.ok_or_else(|| "No active serial port attached for UART loopback.".to_string())?;
    let c_port = CString::new(port).map_err(|_| "Invalid port path".to_string())?;
    let start = Instant::now();

    // SAFETY: Standard Linux termios raw write + read loopback.
    let rx = unsafe {
        let fd = libc::open(
            c_port.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
        );
        if fd < 0 {
            return Err(format!("Cannot open {port} for loopback test."));
        }
        if let Err(e) = configure_raw_uart(fd, baud) {
            libc::close(fd);
            return Err(e);
        }
        let _ = libc::tcflush(fd, libc::TCIOFLUSH);
        let _ = libc::write(fd, pattern.as_ptr().cast(), pattern.len());
        let _ = libc::tcdrain(fd);

        let mut rx_buf = Vec::new();
        let deadline = Instant::now() + Duration::from_millis(250);
        let mut chunk = [0u8; 128];
        while rx_buf.len() < pattern.len() && Instant::now() < deadline {
            let n = libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len());
            if n > 0 {
                rx_buf.extend_from_slice(&chunk[..n as usize]);
            } else {
                thread::sleep(Duration::from_millis(10));
            }
        }
        libc::close(fd);
        rx_buf
    };

    Ok(evaluate_loopback(
        &pattern,
        &rx,
        start.elapsed().as_secs_f64() * 1000.0,
    ))
}

/// Sends a line over the SCIF serial console and reads back any immediate response.
pub fn uart_send_receive(
    port: Option<&str>,
    baud: u32,
    command: &str,
    simulated: bool,
) -> Result<String, String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("Enter a SCIF console command (e.g. `version`, `bdinfo`, `help`).".into());
    }
    if simulated {
        let lower = trimmed.to_ascii_lowercase();
        let out = match lower.as_str() {
            "version" => "U-Boot 2026.04-renesas-rcar (SCIF0 115200 8N1)\narm-none-eabi-gcc 15.2.0",
            "bdinfo" => {
                "arch_number = 0x00000000\nboot_params = 0x48000000\nDRAM bank   = 0x0000000048000000 (4 GiB)\nbaudrate    = 115200 bps\nVDD_IO      = 3.30 V (nominal)"
            }
            "help" => "Available sim SCIF commands: version, bdinfo, env, gpio, reset",
            "env" => "bootcmd=run distro_bootcmd\nconsole=ttySC0,115200n8\nboard=spider-s4",
            "gpio" => "GP0_00..07: HIGH | nRESET: HIGH | MD0_BOOT: QSPI_FLASH",
            "reset" => {
                "resetting ...\nNOTICE: BL2: R-Car Gen4 IPL v2.10\nNOTICE: Booting Trusted Firmware -> U-Boot OK"
            }
            _ => {
                return Ok(format!(
                    "=> {trimmed}\n[sim SCIF0 @ {baud}] OK (0 framing errors)"
                ));
            }
        };
        return Ok(format!("=> {trimmed}\n{out}"));
    }

    let port = port.ok_or_else(|| "No active serial port attached.".to_string())?;
    let c_port = CString::new(port).map_err(|_| "Invalid port path".to_string())?;
    let payload = format!("{trimmed}\r\n");

    // SAFETY: Standard non-blocking serial write + timed read.
    let rx = unsafe {
        let fd = libc::open(
            c_port.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
        );
        if fd < 0 {
            return Err(format!("Cannot open {port}."));
        }
        if let Err(e) = configure_raw_uart(fd, baud) {
            libc::close(fd);
            return Err(e);
        }
        let _ = libc::write(fd, payload.as_ptr().cast(), payload.len());
        let _ = libc::tcdrain(fd);

        let mut rx_buf = Vec::new();
        let deadline = Instant::now() + Duration::from_millis(260);
        let mut chunk = [0u8; 512];
        while Instant::now() < deadline {
            let n = libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len());
            if n > 0 {
                rx_buf.extend_from_slice(&chunk[..n as usize]);
                if rx_buf.len() >= 2048 {
                    break;
                }
            } else {
                thread::sleep(Duration::from_millis(15));
            }
        }
        libc::close(fd);
        rx_buf
    };

    if rx.is_empty() {
        Ok(format!(
            "=> {trimmed}\n(no reply within 260 ms on {port} @ {baud} baud)"
        ))
    } else {
        Ok(format!(
            "=> {trimmed}\n{}",
            String::from_utf8_lossy(&rx).trim()
        ))
    }
}

fn infer_renesas_family(dev: &UsbDeviceInfo, config: &ProbeConfig) -> String {
    let base = if dev.vid == 0x045b {
        match dev.pid {
            0x0232 => "Renesas E2 Lite (RA / RX / RL78 / RH850)",
            0x0233 => "Renesas E2 Emulator (RH850 / R-Car / RX)",
            0x0205 => "Renesas E1 Emulator",
            0x0212 => "Renesas E20 Trace Emulator",
            _ => "Renesas USB Boot / Target",
        }
    } else if dev.vid == 0x10c4 {
        "Renesas SCIF Console (CP210x Bridge)"
    } else {
        "Renesas Board UART Bridge"
    };
    format!(
        "{base} · Preset: {} ({})",
        config.renesas_family.label(),
        config.renesas_family.debug_protocol()
    )
}

/// Runs diagnostics across ALL attached Renesas boards, emulators, and SCIF UART consoles.
#[allow(clippy::too_many_arguments)]
pub fn run_all_renesas_diagnostics(
    usb_devices: &[UsbDeviceInfo],
    config: &ProbeConfig,
    user_in_dialout: bool,
    flaps_map: &HashMap<String, u32>,
    uptime_map: &HashMap<String, u64>,
    hist_sig_map: &HashMap<String, Vec<u8>>,
    hist_mv_map: &HashMap<String, Vec<u32>>,
) -> Vec<TargetSnapshot> {
    let mut matched_usb: Vec<UsbDeviceInfo> = usb_devices
        .iter()
        .filter(|d| d.matched_target == Some(TargetKind::Renesas))
        .cloned()
        .collect();
    // Prioritize official Renesas 045b:* emulators first
    matched_usb.sort_by_key(|d| (if d.vid == 0x045b { 0 } else { 1 }, d.bus_num, d.dev_num));

    let mut claimed_ttys: HashSet<String> = HashSet::new();
    for dev in &matched_usb {
        for tty in &dev.tty_nodes {
            claimed_ttys.insert(tty.clone());
        }
    }

    let orphan_ttys: Vec<String> = scan_all_serial_nodes()
        .into_iter()
        .filter(|t| !claimed_ttys.contains(t))
        .collect();

    if matched_usb.is_empty() && orphan_ttys.is_empty() {
        let dev_id = "renesas:none".to_string();
        let prev_sig = hist_sig_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
        let prev_mv = hist_mv_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
        return vec![disconnected_renesas_snapshot(
            dev_id,
            config,
            user_in_dialout,
            *flaps_map.get("renesas:none").unwrap_or(&0),
            prev_sig,
            prev_mv,
        )];
    }

    let mut snapshots = Vec::new();
    let mut slot = 0usize;

    for dev in matched_usb {
        let dev_id = dev.stable_id("renesas");
        let port = dev.tty_nodes.first().cloned();
        let flaps = *flaps_map.get(&dev_id).unwrap_or(&0);
        let uptime = *uptime_map.get(&dev_id).unwrap_or(&0);
        let prev_sig = hist_sig_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
        let prev_mv = hist_mv_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
        snapshots.push(probe_single_renesas(
            dev_id,
            slot,
            Some(dev),
            port,
            config,
            user_in_dialout,
            flaps,
            uptime,
            prev_sig,
            prev_mv,
        ));
        slot += 1;
    }

    for tty in orphan_ttys {
        let dev_id = format!("renesas:tty:{tty}");
        let flaps = *flaps_map.get(&dev_id).unwrap_or(&0);
        let uptime = *uptime_map.get(&dev_id).unwrap_or(&0);
        let prev_sig = hist_sig_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
        let prev_mv = hist_mv_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
        snapshots.push(probe_single_renesas(
            dev_id,
            slot,
            None,
            Some(tty),
            config,
            user_in_dialout,
            flaps,
            uptime,
            prev_sig,
            prev_mv,
        ));
        slot += 1;
    }

    snapshots
}

fn dialout_check(user_in_dialout: bool, config: &ProbeConfig) -> DiagnosticCheck {
    DiagnosticCheck {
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
        detail: format!(
            "Target preset: {} (expected VDD_IO {:.2} V, {}).",
            config.renesas_family.label(),
            f64::from(config.renesas_family.expected_vdd_mv()) / 1000.0,
            config.renesas_family.debug_protocol()
        ),
        remediation: if user_in_dialout {
            None
        } else {
            Some("Run `sudo usermod -aG dialout $USER` or apply assets/99-sigprobe.rules.".into())
        },
        duration_ms: 0,
    }
}

fn disconnected_renesas_snapshot(
    device_id: String,
    config: &ProbeConfig,
    user_in_dialout: bool,
    disconnect_flaps: u32,
    prev_signal_history: &[u8],
    prev_voltage_history: &[u32],
) -> TargetSnapshot {
    let checks = vec![
        dialout_check(user_in_dialout, config),
        DiagnosticCheck {
            id: "renesas.presence".into(),
            target: TargetKind::Renesas,
            category: "Connection".into(),
            name: "Board / emulator enumeration".into(),
            status: CheckSeverity::Fail,
            measured: "Disconnected".into(),
            expected: "Renesas (045b:*) or /dev/ttyUSB*".into(),
            detail: "No Renesas USB debug interface or serial console detected.".into(),
            remediation: Some(
                "Connect Renesas debug USB / SCIF UART cable and power the board.".into(),
            ),
            duration_ms: 0,
        },
    ];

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
        kind: TargetKind::Renesas,
        title: "Renesas Board".into(),
        subtitle: "E1/E2/E2 Lite emulator, SCIF UART console, and link stability".into(),
        state: ConnectionState::Disconnected,
        adapter_name: "None attached".into(),
        usb_device: None,
        metrics: SignalMetrics {
            disconnect_flaps,
            ..Default::default()
        },
        // Pass uart_healthy=true when disconnected so inactive pins stay neutral instead of glowing red
        pins: default_renesas_pins(None, None, true),
        checks,
        jtag_taps: Vec::new(),
        uart: None,
        cheetah_driver_loaded: None,
        cheetah_flash: None,
        cheetah_flash_jedec: None,
        loopback: None,
        renesas_family_hint: Some(format!(
            "{} · {}",
            config.renesas_family.label(),
            config.renesas_family.debug_protocol()
        )),
        history_signal,
        history_voltage_mv: history_voltage,
        last_updated: Utc::now(),
    }
}

#[allow(clippy::too_many_arguments)]
fn probe_single_renesas(
    device_id: String,
    slot_index: usize,
    board_usb: Option<UsbDeviceInfo>,
    serial_port: Option<String>,
    config: &ProbeConfig,
    user_in_dialout: bool,
    disconnect_flaps: u32,
    uptime_secs: u64,
    prev_signal_history: &[u8],
    prev_voltage_history: &[u32],
) -> TargetSnapshot {
    let mut checks = vec![dialout_check(user_in_dialout, config)];
    let mut metrics = SignalMetrics {
        disconnect_flaps,
        uptime_secs,
        ..Default::default()
    };

    let mut score: i32 = 100;
    let mut perm_denied = false;
    let mut family_hint = Some(format!(
        "{} · {}",
        config.renesas_family.label(),
        config.renesas_family.debug_protocol()
    ));

    if let Some(dev) = &board_usb {
        metrics.usb_speed_mbps = dev.speed_mbps;
        metrics.usb_power_ma = dev.max_power_ma;
        family_hint = Some(infer_renesas_family(dev, config));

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

    let uart = serial_port.map(|port| probe_linux_uart(&port));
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
                        "Run Auto-Baud Scan or set terminal to {} 8N1.",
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
                        Some(
                            "Verify baud rate, GND continuity, and 1.8V vs 3.3V UART level shift."
                                .into(),
                        )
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

    let alias = config.device_aliases.get(&device_id).cloned();
    TargetSnapshot {
        device_id,
        slot_index,
        alias,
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
        cheetah_flash: None,
        cheetah_flash_jedec: None,
        loopback: None,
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
            // Only flag a pin fault when a UART is actually active and reporting errors
            healthy: !active || uart_healthy,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnected_renesas_pins_never_flag_false_faults() {
        let pins = default_renesas_pins(None, None, false);
        assert_eq!(pins.len(), 10);
        assert!(pins.iter().all(|p| p.healthy));
    }

    #[test]
    fn baud_conversion_round_trips_standard_rates() {
        for &rate in &[
            9_600u32, 19_200, 38_400, 57_600, 115_200, 230_400, 460_800, 921_600,
        ] {
            let speed = baud_to_speed_t(rate).expect("supported baud");
            assert_eq!(speed_t_to_baud(speed), rate);
        }
        assert!(baud_to_speed_t(12_345).is_none());
    }

    #[test]
    fn uart_sample_scorer_distinguishes_clean_ascii_from_framing_garbage() {
        let (clean_pct, clean_cnt) = score_uart_sample(b"R-Car IPL SCIF0 OK\r\n");
        assert_eq!(clean_pct, 100);
        assert_eq!(clean_cnt, 20);

        let (bad_pct, _) = score_uart_sample(&[0xfe, 0x80, 0x00, 0xff, 0x91, b'A']);
        assert!(bad_pct < 25);
    }

    #[test]
    fn simulated_uart_tools_succeed() {
        let (baud, list) = scan_uart_autobaud(None, true).expect("sim autobaud");
        assert_eq!(baud, 115_200);
        assert!(!list.is_empty());

        let lb = run_uart_loopback_test(None, 115_200, true, false).expect("sim loopback");
        assert!(lb.passed);
        assert_eq!(lb.bit_errors, 0);

        let lb_bad = run_uart_loopback_test(None, 115_200, true, true).expect("sim loopback fault");
        assert!(!lb_bad.passed);
        assert!(lb_bad.bit_errors > 0);

        let out = uart_send_receive(None, 115_200, "bdinfo", true).expect("sim console");
        assert!(out.contains("DRAM bank"));

        let modem = set_uart_modem_lines(None, true, false, true).expect("sim modem");
        assert!(modem.contains("RTS=HIGH"));

        let brk = send_uart_break(None, true).expect("sim break");
        assert!(brk.contains("BREAK"));
    }
}
