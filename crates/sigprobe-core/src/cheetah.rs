use crate::jtag::trim_history;
use crate::model::{
    CheckSeverity, ClockSweepPoint, ConnectionState, DiagnosticCheck, PinLogicLevel, PinReading,
    ProbeConfig, SignalMetrics, TargetKind, TargetSnapshot, UsbDeviceInfo,
};
use chrono::Utc;
use libloading::Library;
use std::ffi::{c_int, c_uchar, c_uint, c_ushort};
use std::path::PathBuf;
use std::time::Instant;

struct CheetahRuntimeLib {
    _lib: Library,
    find_devices_ext: unsafe extern "C" fn(c_int, *mut c_ushort, c_int, *mut c_uint) -> c_int,
    open: unsafe extern "C" fn(c_int) -> c_int,
    close: unsafe extern "C" fn(c_int) -> c_int,
    host_ifce_speed: unsafe extern "C" fn(c_int) -> c_int,
    spi_bitrate: unsafe extern "C" fn(c_int, c_int) -> c_int,
    spi_configure: unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_uchar) -> c_int,
    spi_queue_clear: unsafe extern "C" fn(c_int) -> c_int,
    spi_queue_oe: unsafe extern "C" fn(c_int, c_uchar) -> c_int,
    spi_queue_ss: unsafe extern "C" fn(c_int, c_uchar) -> c_int,
    spi_queue_array: unsafe extern "C" fn(c_int, c_int, *const c_uchar) -> c_int,
    spi_batch_shift: unsafe extern "C" fn(c_int, c_int, *mut c_uchar) -> c_int,
}

impl CheetahRuntimeLib {
    fn try_load() -> Option<(Self, PathBuf)> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(env_path) = std::env::var("CHEETAH_LIB_PATH") {
            candidates.push(PathBuf::from(env_path));
        }
        candidates.extend([
            PathBuf::from("./cheetah.so"),
            PathBuf::from("/usr/local/lib/cheetah.so"),
            PathBuf::from("/usr/local/lib/libcheetah.so"),
            PathBuf::from("/usr/lib/cheetah.so"),
            PathBuf::from("/usr/lib/libcheetah.so"),
        ]);

        for path in candidates {
            if !path.exists() {
                continue;
            }
            // SAFETY: Loading user-provided Total Phase shared library and looking up documented symbols.
            unsafe {
                let Ok(lib) = Library::new(&path) else {
                    continue;
                };
                let (
                    find_devices_ext,
                    open,
                    close,
                    host_ifce_speed,
                    spi_bitrate,
                    spi_configure,
                    spi_queue_clear,
                    spi_queue_oe,
                    spi_queue_ss,
                    spi_queue_array,
                    spi_batch_shift,
                ) = {
                    let Ok(find_devices_ext) = lib.get::<unsafe extern "C" fn(
                        c_int,
                        *mut c_ushort,
                        c_int,
                        *mut c_uint,
                    ) -> c_int>(b"c_ch_find_devices_ext\0") else {
                        continue;
                    };
                    let Ok(open) = lib.get::<unsafe extern "C" fn(c_int) -> c_int>(b"c_ch_open\0")
                    else {
                        continue;
                    };
                    let Ok(close) = lib.get::<unsafe extern "C" fn(c_int) -> c_int>(b"c_ch_close\0")
                    else {
                        continue;
                    };
                    let Ok(host_ifce_speed) =
                        lib.get::<unsafe extern "C" fn(c_int) -> c_int>(b"c_ch_host_ifce_speed\0")
                    else {
                        continue;
                    };
                    let Ok(spi_bitrate) = lib
                        .get::<unsafe extern "C" fn(c_int, c_int) -> c_int>(b"c_ch_spi_bitrate\0")
                    else {
                        continue;
                    };
                    let Ok(spi_configure) = lib.get::<unsafe extern "C" fn(
                        c_int,
                        c_int,
                        c_int,
                        c_int,
                        c_uchar,
                    ) -> c_int>(b"c_ch_spi_configure\0") else {
                        continue;
                    };
                    let Ok(spi_queue_clear) =
                        lib.get::<unsafe extern "C" fn(c_int) -> c_int>(b"c_ch_spi_queue_clear\0")
                    else {
                        continue;
                    };
                    let Ok(spi_queue_oe) = lib
                        .get::<unsafe extern "C" fn(c_int, c_uchar) -> c_int>(b"c_ch_spi_queue_oe\0")
                    else {
                        continue;
                    };
                    let Ok(spi_queue_ss) = lib
                        .get::<unsafe extern "C" fn(c_int, c_uchar) -> c_int>(b"c_ch_spi_queue_ss\0")
                    else {
                        continue;
                    };
                    let Ok(spi_queue_array) = lib.get::<unsafe extern "C" fn(
                        c_int,
                        c_int,
                        *const c_uchar,
                    ) -> c_int>(b"c_ch_spi_queue_array\0") else {
                        continue;
                    };
                    let Ok(spi_batch_shift) = lib.get::<unsafe extern "C" fn(
                        c_int,
                        c_int,
                        *mut c_uchar,
                    ) -> c_int>(b"c_ch_spi_batch_shift\0") else {
                        continue;
                    };
                    (
                        *find_devices_ext,
                        *open,
                        *close,
                        *host_ifce_speed,
                        *spi_bitrate,
                        *spi_configure,
                        *spi_queue_clear,
                        *spi_queue_oe,
                        *spi_queue_ss,
                        *spi_queue_array,
                        *spi_batch_shift,
                    )
                };

                return Some((
                    Self {
                        find_devices_ext,
                        open,
                        close,
                        host_ifce_speed,
                        spi_bitrate,
                        spi_configure,
                        spi_queue_clear,
                        spi_queue_oe,
                        spi_queue_ss,
                        spi_queue_array,
                        spi_batch_shift,
                        _lib: lib,
                    },
                    path,
                ));
            }
        }
        None
    }

    fn probe_spi_flash_and_sweep(&self, max_khz: u32) -> Option<CheetahActiveProbe> {
        let start = Instant::now();
        let mut ports = [0u16; 8];
        let mut ids = [0u32; 8];
        // SAFETY: Valid buffers and lengths passed to Total Phase C API.
        unsafe {
            let count = (self.find_devices_ext)(8, ports.as_mut_ptr(), 8, ids.as_mut_ptr());
            if count <= 0 {
                return None;
            }
            let port = (ports[0] & 0x7fff) as c_int;
            let handle = (self.open)(port);
            if handle <= 0 {
                return None;
            }

            let high_speed = (self.host_ifce_speed)(handle) == 1;
            let _ = (self.spi_configure)(handle, 0, 0, 0, 0);

            let test_freqs: Vec<u32> = [1000, 5000, 10000, 20000, 30000, 40000]
                .into_iter()
                .filter(|&f| f <= max_khz.max(1000))
                .collect();

            let mut sweep = Vec::new();
            let mut baseline_jedec: Option<[u8; 3]> = None;
            let mut max_stable_khz = 0u32;
            let mut miso_stuck_low = false;
            let mut miso_floating = false;

            for (idx, &khz) in test_freqs.iter().enumerate() {
                let actual = (self.spi_bitrate)(handle, khz as c_int);
                let _ = (self.spi_queue_clear)(handle);
                let _ = (self.spi_queue_oe)(handle, 1);
                let _ = (self.spi_queue_ss)(handle, 0x1);
                let tx = [0x9fu8, 0x00, 0x00, 0x00];
                let mut rx = [0u8; 4];
                let _ = (self.spi_queue_array)(handle, 4, tx.as_ptr());
                let _ = (self.spi_queue_ss)(handle, 0x0);
                let shifted = (self.spi_batch_shift)(handle, 4, rx.as_mut_ptr());

                let id = [rx[1], rx[2], rx[3]];
                if idx == 0 {
                    if id == [0x00, 0x00, 0x00] {
                        miso_stuck_low = true;
                    } else if id == [0xff, 0xff, 0xff] {
                        miso_floating = true;
                    } else {
                        baseline_jedec = Some(id);
                    }
                }

                let ok = shifted == 4
                    && baseline_jedec.map(|b| b == id).unwrap_or(false)
                    && actual > 0;
                if ok {
                    max_stable_khz = actual as u32;
                }
                sweep.push(ClockSweepPoint {
                    freq_khz: if actual > 0 { actual as u32 } else { khz },
                    pass_rate_pct: if ok { 100.0 } else { 0.0 },
                    ber: if ok { 0.0 } else { 1.0 },
                    jitter_ns: 0.0,
                    ok,
                });
            }

            let _ = (self.close)(handle);

            Some(CheetahActiveProbe {
                high_speed,
                max_stable_khz,
                jedec_bytes: baseline_jedec,
                miso_stuck_low,
                miso_floating,
                sweep,
                duration_ms: start.elapsed().as_millis() as u64,
            })
        }
    }
}

struct CheetahActiveProbe {
    high_speed: bool,
    max_stable_khz: u32,
    jedec_bytes: Option<[u8; 3]>,
    miso_stuck_low: bool,
    miso_floating: bool,
    sweep: Vec<ClockSweepPoint>,
    duration_ms: u64,
}

pub fn decode_spi_flash_jedec(bytes: [u8; 3]) -> String {
    let vendor = match bytes[0] {
        0xef => "Winbond",
        0xc2 => "Macronix",
        0x20 => "Micron / ST",
        0x01 => "Infineon / Spansion",
        0xc8 => "GigaDevice",
        0x9d => "ISSI",
        0x1f => "Renesas / Adesto",
        0xbf => "Microchip / SST",
        _ => "Unknown SPI Flash",
    };
    format!("{vendor} ({:02X} {:02X} {:02X})", bytes[0], bytes[1], bytes[2])
}

pub fn run_cheetah_diagnostics(
    usb_devices: &[UsbDeviceInfo],
    config: &ProbeConfig,
    run_active_probe: bool,
    disconnect_flaps: u32,
    uptime_secs: u64,
    prev_signal_history: &[u8],
    prev_voltage_history: &[u32],
) -> TargetSnapshot {
    let adapter = usb_devices
        .iter()
        .find(|d| d.matched_target == Some(TargetKind::Cheetah))
        .cloned();

    let runtime_lib = CheetahRuntimeLib::try_load();
    let driver_loaded = runtime_lib.is_some();

    let mut checks = Vec::new();
    let mut metrics = SignalMetrics {
        disconnect_flaps,
        uptime_secs,
        ..Default::default()
    };

    checks.push(match &runtime_lib {
        Some((_, path)) => DiagnosticCheck {
            id: "cheetah.sdk".into(),
            target: TargetKind::Cheetah,
            category: "Backend".into(),
            name: "Total Phase cheetah.so library".into(),
            status: CheckSeverity::Pass,
            measured: path.display().to_string(),
            expected: "cheetah.so / libcheetah.so".into(),
            detail: format!("Loaded for SPI sweep up to {} kHz.", config.cheetah_max_khz),
            remediation: None,
            duration_ms: 0,
        },
        None => DiagnosticCheck {
            id: "cheetah.sdk".into(),
            target: TargetKind::Cheetah,
            category: "Backend".into(),
            name: "Total Phase cheetah.so library".into(),
            status: CheckSeverity::Info,
            measured: "Not installed (sysfs-only)".into(),
            expected: "Optional cheetah.so in /usr/local/lib".into(),
            detail: "USB bus speed, power, permissions, and disconnect tracking run via sysfs."
                .into(),
            remediation: Some(
                "Place cheetah.so in /usr/local/lib/ or set CHEETAH_LIB_PATH for active SPI sweeps."
                    .into(),
            ),
            duration_ms: 0,
        },
    });

    let Some(dev) = adapter else {
        checks.push(DiagnosticCheck {
            id: "cheetah.usb_presence".into(),
            target: TargetKind::Cheetah,
            category: "Connection".into(),
            name: "USB adapter enumeration".into(),
            status: CheckSeverity::Fail,
            measured: "Disconnected".into(),
            expected: "Total Phase Cheetah (1679:2001)".into(),
            detail: "No Cheetah SPI Host Adapter found in /sys/bus/usb/devices.".into(),
            remediation: Some("Connect adapter over USB 2.0 High-Speed and check `lsusb -d 1679:2001`.".into()),
            duration_ms: 0,
        });

        let mut history_signal = prev_signal_history.to_vec();
        history_signal.push(0);
        trim_history(&mut history_signal, 60);
        let mut history_voltage = prev_voltage_history.to_vec();
        history_voltage.push(0);
        trim_history(&mut history_voltage, 60);

        return TargetSnapshot {
            kind: TargetKind::Cheetah,
            title: "Cheetah SPI".into(),
            subtitle: "Total Phase 40 MHz USB-to-SPI link, bitrate sweep, and flash probe".into(),
            state: ConnectionState::Disconnected,
            adapter_name: "None attached".into(),
            usb_device: None,
            metrics,
            pins: default_cheetah_pins(None, PinLogicLevel::Unavailable),
            checks,
            jtag_taps: Vec::new(),
            uart: None,
            cheetah_driver_loaded: Some(driver_loaded),
            cheetah_flash_jedec: None,
            renesas_family_hint: None,
            history_signal,
            history_voltage_mv: history_voltage,
            last_updated: Utc::now(),
        };
    };

    let mut score: i32 = 100;
    metrics.usb_speed_mbps = dev.speed_mbps;
    metrics.usb_power_ma = dev.max_power_ma;
    // Do not fabricate target rail voltage when operating in sysfs-only mode
    metrics.vtarget_mv = None;

    checks.push(DiagnosticCheck {
        id: "cheetah.usb_presence".into(),
        target: TargetKind::Cheetah,
        category: "Connection".into(),
        name: "USB adapter enumeration".into(),
        status: CheckSeverity::Pass,
        measured: format!("{} ({})", dev.probe_label, dev.vid_pid()),
        expected: "1679:2001".into(),
        detail: format!(
            "Bus {:03} Dev {:03} ({}) | Serial: {}",
            dev.bus_num,
            dev.dev_num,
            dev.dev_node,
            if dev.serial.is_empty() { "N/A" } else { &dev.serial }
        ),
        remediation: None,
        duration_ms: 0,
    });

    let usb_hs = dev.speed_mbps.unwrap_or(0) >= 480;
    checks.push(DiagnosticCheck {
        id: "cheetah.usb_hs".into(),
        target: TargetKind::Cheetah,
        category: "Signal".into(),
        name: "USB 2.0 High-Speed negotiation".into(),
        status: if usb_hs {
            CheckSeverity::Pass
        } else {
            score -= 25;
            CheckSeverity::Warn
        },
        measured: format!("{} Mbps", dev.speed_mbps.unwrap_or(0)),
        expected: "480 Mbps".into(),
        detail: if usb_hs {
            "High-Speed bus active.".into()
        } else {
            "Downgraded below 480 Mbps — SPI batch latency will increase.".into()
        },
        remediation: if usb_hs {
            None
        } else {
            Some("Connect directly to a High-Speed USB host port without passive hubs.".into())
        },
        duration_ms: 0,
    });

    let perm_ok = dev.accessible();
    checks.push(DiagnosticCheck {
        id: "cheetah.permissions".into(),
        target: TargetKind::Cheetah,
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
            "Non-root USB access confirmed.".into()
        } else {
            "Missing udev rule for 1679:2001.".into()
        },
        remediation: if perm_ok {
            None
        } else {
            Some("Install assets/99-sigprobe.rules into /etc/udev/rules.d/ and replug.".into())
        },
        duration_ms: 0,
    });

    let mut flash_jedec = None;
    let mut miso_level = PinLogicLevel::Unavailable;

    if run_active_probe
        && perm_ok
        && let Some((lib, _)) = &runtime_lib
        && let Some(res) = lib.probe_spi_flash_and_sweep(config.cheetah_max_khz)
    {
        metrics.clock_sweep = res.sweep;
        metrics.max_stable_khz = Some(res.max_stable_khz);
        metrics.latency_ms = Some(res.duration_ms as f64);

        if !res.high_speed {
            score -= 15;
        }
        if res.miso_stuck_low {
            miso_level = PinLogicLevel::Shorted;
            score -= 45;
        } else if res.miso_floating {
            miso_level = PinLogicLevel::Floating;
            score -= 40;
        } else {
            miso_level = PinLogicLevel::High;
        }

        if let Some(bytes) = res.jedec_bytes {
            let decoded = decode_spi_flash_jedec(bytes);
            flash_jedec = Some(decoded.clone());
            checks.push(DiagnosticCheck {
                id: "cheetah.spi_jedec".into(),
                target: TargetKind::Cheetah,
                category: "Protocol".into(),
                name: "SPI JEDEC ID (0x9F) & MISO check".into(),
                status: CheckSeverity::Pass,
                measured: decoded,
                expected: "Valid non-0x00/0xFF ID".into(),
                detail: format!(
                    "Clean SPI read up to {:.1} MHz.",
                    f64::from(res.max_stable_khz) / 1000.0
                ),
                remediation: None,
                duration_ms: res.duration_ms,
            });
        } else {
            checks.push(DiagnosticCheck {
                id: "cheetah.spi_jedec".into(),
                target: TargetKind::Cheetah,
                category: "Signal".into(),
                name: "SPI JEDEC ID (0x9F) & MISO check".into(),
                status: CheckSeverity::Fail,
                measured: if res.miso_stuck_low {
                    "00 00 00 (MISO stuck LOW)".into()
                } else if res.miso_floating {
                    "FF FF FF (MISO floating HIGH)".into()
                } else {
                    "No consistent response".into()
                },
                expected: "Valid SPI device response".into(),
                detail: "Target did not return a valid JEDEC ID on MISO.".into(),
                remediation: Some(
                    "Verify Pin 5 (MISO), Pin 7 (SCLK), Pin 8 (MOSI), Pin 9 (SS0#), and hold host SoC in reset if sharing the SPI bus.".into(),
                ),
                duration_ms: res.duration_ms,
            });
        }
    }

    checks.push(DiagnosticCheck {
        id: "cheetah.stability".into(),
        target: TargetKind::Cheetah,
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
        detail: "Session disconnect counter from sysfs enumeration.".into(),
        remediation: if disconnect_flaps == 0 {
            None
        } else {
            Some("Verify target 5V current draw (< 200 mA) and USB cable continuity.".into())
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
    history_voltage.push(metrics.vtarget_mv.unwrap_or(0));
    trim_history(&mut history_voltage, 60);

    TargetSnapshot {
        kind: TargetKind::Cheetah,
        title: "Cheetah SPI".into(),
        subtitle: "Total Phase 40 MHz USB-to-SPI link, bitrate sweep, and flash probe".into(),
        state,
        adapter_name: format!("{} ({})", dev.probe_label, dev.vid_pid()),
        usb_device: Some(dev),
        metrics,
        pins: default_cheetah_pins(None, miso_level),
        checks,
        jtag_taps: Vec::new(),
        uart: None,
        cheetah_driver_loaded: Some(driver_loaded),
        cheetah_flash_jedec: flash_jedec,
        renesas_family_hint: None,
        history_signal,
        history_voltage_mv: history_voltage,
        last_updated: Utc::now(),
    }
}

/// Physical 10-pin Total Phase Cheetah SPI ribbon header (odd pins left, even pins right).
pub fn default_cheetah_pins(vio_mv: Option<u32>, miso_level: PinLogicLevel) -> Vec<PinReading> {
    let active = vio_mv.is_some();
    let mv = vio_mv.unwrap_or(0);
    vec![
        PinReading {
            pin_number: 1,
            name: "NC".into(),
            role: "Not connected".into(),
            voltage_mv: None,
            level: PinLogicLevel::NotConnected,
            healthy: true,
            note: "Reserved".into(),
        },
        PinReading {
            pin_number: 2,
            name: "GND".into(),
            role: "Common ground".into(),
            voltage_mv: Some(0),
            level: PinLogicLevel::Ground,
            healthy: true,
            note: "SPI return".into(),
        },
        PinReading {
            pin_number: 3,
            name: "NC".into(),
            role: "Not connected".into(),
            voltage_mv: None,
            level: PinLogicLevel::NotConnected,
            healthy: true,
            note: "Reserved".into(),
        },
        PinReading {
            pin_number: 4,
            name: "+5V".into(),
            role: "Target power out".into(),
            voltage_mv: if active { Some(5000) } else { None },
            level: if active {
                PinLogicLevel::Power
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Switchable rail".into(),
        },
        PinReading {
            pin_number: 5,
            name: "MISO".into(),
            role: "Target to host data".into(),
            voltage_mv: match miso_level {
                PinLogicLevel::High if active => Some(mv),
                PinLogicLevel::Shorted => Some(0),
                _ => None,
            },
            level: miso_level,
            healthy: !matches!(miso_level, PinLogicLevel::Shorted | PinLogicLevel::Floating),
            note: match miso_level {
                PinLogicLevel::Shorted => "Stuck low / contention".into(),
                PinLogicLevel::Floating => "Floating high".into(),
                PinLogicLevel::High => "Valid SPI input".into(),
                _ => "Not probed".into(),
            },
        },
        PinReading {
            pin_number: 6,
            name: "+5V".into(),
            role: "Target power out".into(),
            voltage_mv: if active { Some(5000) } else { None },
            level: if active {
                PinLogicLevel::Power
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Tied to Pin 4".into(),
        },
        PinReading {
            pin_number: 7,
            name: "SCLK".into(),
            role: "SPI clock (<= 40 MHz)".into(),
            voltage_mv: if active { Some(mv / 2) } else { None },
            level: if active {
                PinLogicLevel::Clocking
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Host driven".into(),
        },
        PinReading {
            pin_number: 8,
            name: "MOSI".into(),
            role: "Host to target data".into(),
            voltage_mv: if active { Some(mv) } else { None },
            level: if active {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Command output".into(),
        },
        PinReading {
            pin_number: 9,
            name: "SS0#".into(),
            role: "Slave select 0".into(),
            voltage_mv: if active { Some(mv) } else { None },
            level: if active {
                PinLogicLevel::High
            } else {
                PinLogicLevel::Unavailable
            },
            healthy: true,
            note: "Active low".into(),
        },
        PinReading {
            pin_number: 10,
            name: "GND".into(),
            role: "Common ground".into(),
            voltage_mv: Some(0),
            level: PinLogicLevel::Ground,
            healthy: true,
            note: "SPI return".into(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_common_jedec_flash_ids() {
        assert!(decode_spi_flash_jedec([0xef, 0x40, 0x18]).contains("Winbond"));
        assert!(decode_spi_flash_jedec([0xc2, 0x20, 0x19]).contains("Macronix"));
        assert!(decode_spi_flash_jedec([0x1f, 0x86, 0x01]).contains("Renesas"));
    }

    #[test]
    fn cheetah_pin_header_has_all_10_pins_in_order() {
        let pins = default_cheetah_pins(Some(3300), PinLogicLevel::High);
        assert_eq!(pins.len(), 10);
        for (idx, pin) in pins.iter().enumerate() {
            assert_eq!(pin.pin_number as usize, idx + 1);
        }
    }
}
