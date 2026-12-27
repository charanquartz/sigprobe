use crate::jtag::trim_history;
use crate::model::{
    CheckSeverity, ClockSweepPoint, ConnectionState, DiagnosticCheck, LoopbackResult,
    PinLogicLevel, PinReading, ProbeConfig, SignalMetrics, SpiBitOrder, SpiFlashInfo, TargetKind,
    TargetSnapshot, UsbDeviceInfo,
};
use chrono::Utc;
use libloading::Library;
use std::collections::HashMap;
use std::ffi::{c_int, c_uchar, c_uint, c_ushort};
use std::path::PathBuf;
use std::time::Instant;

struct CheetahRuntimeLib {
    _lib: Library,
    find_devices_ext: unsafe extern "C" fn(c_int, *mut c_ushort, c_int, *mut c_uint) -> c_int,
    open: unsafe extern "C" fn(c_int) -> c_int,
    close: unsafe extern "C" fn(c_int) -> c_int,
    host_ifce_speed: unsafe extern "C" fn(c_int) -> c_int,
    target_power: Option<unsafe extern "C" fn(c_int, c_uchar) -> c_int>,
    spi_bitrate: unsafe extern "C" fn(c_int, c_int) -> c_int,
    spi_configure: unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_uchar) -> c_int,
    spi_queue_clear: unsafe extern "C" fn(c_int) -> c_int,
    spi_queue_oe: unsafe extern "C" fn(c_int, c_uchar) -> c_int,
    spi_queue_ss: unsafe extern "C" fn(c_int, c_uchar) -> c_int,
    spi_queue_array: unsafe extern "C" fn(c_int, c_int, *const c_uchar) -> c_int,
    spi_batch_shift: unsafe extern "C" fn(c_int, c_int, *mut c_uchar) -> c_int,
}

impl CheetahRuntimeLib {
    fn try_load(custom_path: Option<&str>) -> Option<(Self, PathBuf)> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(p) = custom_path.filter(|s| !s.trim().is_empty()) {
            candidates.push(PathBuf::from(p));
        }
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
                    target_power,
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
                    )
                        -> c_int>(
                        b"c_ch_find_devices_ext\0"
                    ) else {
                        continue;
                    };
                    let Ok(open) = lib.get::<unsafe extern "C" fn(c_int) -> c_int>(b"c_ch_open\0")
                    else {
                        continue;
                    };
                    let Ok(close) =
                        lib.get::<unsafe extern "C" fn(c_int) -> c_int>(b"c_ch_close\0")
                    else {
                        continue;
                    };
                    let Ok(host_ifce_speed) =
                        lib.get::<unsafe extern "C" fn(c_int) -> c_int>(b"c_ch_host_ifce_speed\0")
                    else {
                        continue;
                    };
                    let target_power = lib
                        .get::<unsafe extern "C" fn(c_int, c_uchar) -> c_int>(
                            b"c_ch_target_power\0",
                        )
                        .ok()
                        .map(|f| *f);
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
                    ) -> c_int>(
                        b"c_ch_spi_configure\0"
                    ) else {
                        continue;
                    };
                    let Ok(spi_queue_clear) =
                        lib.get::<unsafe extern "C" fn(c_int) -> c_int>(b"c_ch_spi_queue_clear\0")
                    else {
                        continue;
                    };
                    let Ok(spi_queue_oe) = lib
                        .get::<unsafe extern "C" fn(c_int, c_uchar) -> c_int>(
                            b"c_ch_spi_queue_oe\0",
                        )
                    else {
                        continue;
                    };
                    let Ok(spi_queue_ss) = lib
                        .get::<unsafe extern "C" fn(c_int, c_uchar) -> c_int>(
                            b"c_ch_spi_queue_ss\0",
                        )
                    else {
                        continue;
                    };
                    let Ok(spi_queue_array) =
                        lib.get::<unsafe extern "C" fn(c_int, c_int, *const c_uchar) -> c_int>(
                            b"c_ch_spi_queue_array\0",
                        )
                    else {
                        continue;
                    };
                    let Ok(spi_batch_shift) =
                        lib.get::<unsafe extern "C" fn(c_int, c_int, *mut c_uchar) -> c_int>(
                            b"c_ch_spi_batch_shift\0",
                        )
                    else {
                        continue;
                    };
                    (
                        *find_devices_ext,
                        *open,
                        *close,
                        *host_ifce_speed,
                        target_power,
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
                        target_power,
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

    unsafe fn configure_handle(&self, handle: c_int, config: &ProbeConfig) {
        let polarity = ((config.cheetah_spi_mode >> 1) & 1) as c_int;
        let phase = (config.cheetah_spi_mode & 1) as c_int;
        let bitorder = match config.cheetah_bit_order {
            SpiBitOrder::MsbFirst => 0,
            SpiBitOrder::LsbFirst => 1,
        };
        let ss_pol = 0u8; // active low
        unsafe {
            let _ = (self.spi_configure)(handle, polarity, phase, bitorder, ss_pol);
            if let Some(tp) = self.target_power {
                let _ = tp(handle, if config.cheetah_target_power { 1 } else { 0 });
            }
        }
    }

    unsafe fn shift_once(&self, handle: c_int, ss_line: u8, tx: &[u8]) -> Vec<u8> {
        let ss_mask: u8 = 1u8 << (ss_line.min(2));
        let mut rx = vec![0u8; tx.len()];
        unsafe {
            let _ = (self.spi_queue_clear)(handle);
            let _ = (self.spi_queue_oe)(handle, 1);
            let _ = (self.spi_queue_ss)(handle, ss_mask);
            let _ = (self.spi_queue_array)(handle, tx.len() as c_int, tx.as_ptr());
            let _ = (self.spi_queue_ss)(handle, 0x0);
            let shifted = (self.spi_batch_shift)(handle, rx.len() as c_int, rx.as_mut_ptr());
            if shifted < 0 {
                rx.clear();
            } else {
                rx.truncate(shifted as usize);
            }
        }
        rx
    }

    fn find_port_for_slot(&self, slot_index: usize) -> Option<c_int> {
        let mut ports = [0u16; 16];
        let mut ids = [0u32; 16];
        // SAFETY: Valid buffers passed to Total Phase C API.
        unsafe {
            let count = (self.find_devices_ext)(16, ports.as_mut_ptr(), 16, ids.as_mut_ptr());
            if count <= 0 {
                return None;
            }
            let idx = slot_index.min((count as usize).saturating_sub(1));
            Some((ports[idx] & 0x7fff) as c_int)
        }
    }

    fn probe_spi_flash_and_sweep(
        &self,
        slot_index: usize,
        config: &ProbeConfig,
    ) -> Option<CheetahActiveProbe> {
        let start = Instant::now();
        let port = self.find_port_for_slot(slot_index)?;
        // SAFETY: Valid port handle obtained from find_devices_ext.
        unsafe {
            let handle = (self.open)(port);
            if handle <= 0 {
                return None;
            }

            let high_speed = (self.host_ifce_speed)(handle) == 1;
            self.configure_handle(handle, config);

            let test_freqs: Vec<u32> = [1000, 5000, 10000, 20000, 30000, 40000]
                .into_iter()
                .filter(|&f| f <= config.cheetah_max_khz.max(1000))
                .collect();

            let mut sweep = Vec::new();
            let mut baseline_jedec: Option<[u8; 3]> = None;
            let mut max_stable_khz = 0u32;
            let mut miso_stuck_low = false;
            let mut miso_floating = false;

            for (idx, &khz) in test_freqs.iter().enumerate() {
                let actual = (self.spi_bitrate)(handle, khz as c_int);
                let rx = self.shift_once(handle, config.cheetah_ss_line, &[0x9f, 0x00, 0x00, 0x00]);
                let id = if rx.len() == 4 {
                    [rx[1], rx[2], rx[3]]
                } else {
                    [0, 0, 0]
                };
                if idx == 0 {
                    if id == [0x00, 0x00, 0x00] {
                        miso_stuck_low = true;
                    } else if id == [0xff, 0xff, 0xff] {
                        miso_floating = true;
                    } else {
                        baseline_jedec = Some(id);
                    }
                }

                let ok =
                    rx.len() == 4 && baseline_jedec.map(|b| b == id).unwrap_or(false) && actual > 0;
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

            // Read NOR Flash Status Registers SR1 (0x05) & SR2 (0x35) if JEDEC succeeded
            let (sr1, sr2) = if baseline_jedec.is_some() {
                let _ = (self.spi_bitrate)(handle, 5000);
                let r1 = self.shift_once(handle, config.cheetah_ss_line, &[0x05, 0x00]);
                let r2 = self.shift_once(handle, config.cheetah_ss_line, &[0x35, 0x00]);
                (r1.get(1).copied(), r2.get(1).copied())
            } else {
                (None, None)
            };

            let _ = (self.close)(handle);

            Some(CheetahActiveProbe {
                high_speed,
                max_stable_khz,
                jedec_bytes: baseline_jedec,
                sr1,
                sr2,
                miso_stuck_low,
                miso_floating,
                sweep,
                duration_ms: start.elapsed().as_millis() as u64,
            })
        }
    }

    fn transceive_raw(
        &self,
        slot_index: usize,
        config: &ProbeConfig,
        tx: &[u8],
    ) -> Result<(Vec<u8>, f64), String> {
        let start = Instant::now();
        let port = self
            .find_port_for_slot(slot_index)
            .ok_or_else(|| "No Total Phase Cheetah port found by cheetah.so.".to_string())?;
        // SAFETY: Valid handle opened from Total Phase library.
        unsafe {
            let handle = (self.open)(port);
            if handle <= 0 {
                return Err(format!("Failed to open Cheetah port {port} (rc={handle})."));
            }
            self.configure_handle(handle, config);
            let _ = (self.spi_bitrate)(handle, config.cheetah_max_khz.clamp(1000, 40_000) as c_int);
            let rx = self.shift_once(handle, config.cheetah_ss_line, tx);
            let _ = (self.close)(handle);
            Ok((rx, start.elapsed().as_secs_f64() * 1000.0))
        }
    }
}

struct CheetahActiveProbe {
    high_speed: bool,
    max_stable_khz: u32,
    jedec_bytes: Option<[u8; 3]>,
    sr1: Option<u8>,
    sr2: Option<u8>,
    miso_stuck_low: bool,
    miso_floating: bool,
    sweep: Vec<ClockSweepPoint>,
    duration_ms: u64,
}

/// Evaluates bit-level errors between transmitted and received loopback payloads.
pub fn evaluate_loopback(tx: &[u8], rx: &[u8], rtt_ms: f64) -> LoopbackResult {
    let bytes_sent = tx.len();
    if bytes_sent == 0 {
        return LoopbackResult {
            bytes_sent: 0,
            bit_errors: 0,
            ber: 0.0,
            rtt_ms,
            passed: false,
            summary: "Empty loopback payload".into(),
        };
    }

    let common = tx.len().min(rx.len());
    let mut bit_errors = 0usize;
    for i in 0..common {
        bit_errors += (tx[i] ^ rx[i]).count_ones() as usize;
    }
    if rx.len() < tx.len() {
        bit_errors += (tx.len() - rx.len()) * 8;
    }

    let total_bits = (bytes_sent * 8) as f64;
    let ber = (bit_errors as f64) / total_bits;
    let passed = bit_errors == 0 && rx.len() == tx.len();
    let summary = if passed {
        format!("PASS: {bytes_sent} B matched (0 bit errors, {rtt_ms:.2} ms)")
    } else if rx.is_empty() {
        "FAIL: 0 bytes returned (connect MOSI↔MISO or TX↔RX jumper)".into()
    } else {
        format!(
            "FAIL: {bit_errors} bit errors across {bytes_sent} B (BER {:.2e}, {rtt_ms:.2} ms)",
            ber
        )
    };

    LoopbackResult {
        bytes_sent,
        bit_errors,
        ber,
        rtt_ms,
        passed,
        summary,
    }
}

/// Parses space/comma/colon-separated hex byte strings (e.g. `"9F 00 00 00"`, `"0x05, 0x00"`).
pub fn parse_hex_bytes(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for raw in input.split(|c: char| c.is_whitespace() || c == ',' || c == ':' || c == ';') {
        let tok = raw.trim();
        if tok.is_empty() {
            continue;
        }
        let hex = tok
            .strip_prefix("0x")
            .or_else(|| tok.strip_prefix("0X"))
            .unwrap_or(tok);
        let b = u8::from_str_radix(hex, 16)
            .map_err(|_| format!("Invalid hex byte `{tok}` (use e.g. `9F 00 00 00`)."))?;
        out.push(b);
    }
    if out.is_empty() {
        return Err("Provide at least one hex byte (e.g. `9F 00 00 00`).".into());
    }
    Ok(out)
}

pub fn format_hex_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Decodes SPI NOR Flash JEDEC ID (0x9F) + optional SR1 (0x05) & SR2 (0x35).
pub fn decode_spi_flash_info(bytes: [u8; 3], sr1: Option<u8>, sr2: Option<u8>) -> SpiFlashInfo {
    let vendor = match bytes[0] {
        0xef => "Winbond",
        0xc2 => "Macronix",
        0x20 => "Micron / Numonyx / ST",
        0x01 => "Infineon / Spansion",
        0xc8 => "GigaDevice",
        0x9d => "ISSI",
        0x1f => "Renesas / Adesto",
        0xbf => "Microchip / SST",
        0x85 => "Puya Semiconductor",
        0x1c => "EON Silicon Solution",
        0x0b => "XTX Technology",
        0xba => "Zbit Semiconductor",
        _ => "Unknown SPI Flash",
    };

    let capacity_label = match bytes[2] {
        0x14 => "1 MB (8 Mb)".into(),
        0x15 => "2 MB (16 Mb)".into(),
        0x16 => "4 MB (32 Mb)".into(),
        0x17 => "8 MB (64 Mb)".into(),
        0x18 => "16 MB (128 Mb)".into(),
        0x19 => "32 MB (256 Mb)".into(),
        0x1a | 0x20 => "64 MB (512 Mb)".into(),
        0x1b | 0x21 => "128 MB (1 Gb)".into(),
        code => format!("Code 0x{code:02X}"),
    };

    let s1 = sr1.unwrap_or(0);
    let s2 = sr2.unwrap_or(0);
    SpiFlashInfo {
        jedec_bytes: bytes,
        vendor: vendor.into(),
        capacity_label,
        sr1,
        sr2,
        busy: (s1 & 0x01) != 0,
        write_enabled: (s1 & 0x02) != 0,
        block_protect_bits: (s1 >> 2) & 0x07,
        quad_enabled: (s2 & 0x02) != 0,
    }
}

pub fn decode_spi_flash_jedec(bytes: [u8; 3]) -> String {
    decode_spi_flash_info(bytes, None, None).summary()
}

/// Runs a raw hex SPI transfer on the selected Cheetah slot (live via cheetah.so or simulated).
pub fn transceive_spi_raw(
    slot_index: usize,
    config: &ProbeConfig,
    hex_tx: &str,
    simulated: bool,
) -> Result<String, String> {
    let tx = parse_hex_bytes(hex_tx)?;
    if simulated {
        let mut rx = vec![0x00u8; tx.len()];
        match tx[0] {
            0x9f if tx.len() >= 4 => {
                if slot_index.is_multiple_of(2) {
                    rx[1..4].copy_from_slice(&[0xef, 0x40, 0x18]);
                } else {
                    rx[1..4].copy_from_slice(&[0xc2, 0x20, 0x19]);
                }
            }
            0x05 if tx.len() >= 2 => rx[1] = 0x00, // Ready, WEL=0, BP=0
            0x35 if tx.len() >= 2 => rx[1] = 0x02, // QE=1
            0xab if tx.len() >= 5 => rx[4] = 0x17, // Release Power-Down / Device ID
            _ => {
                // Simulate clean echo/register readout
                for (i, &b) in tx.iter().enumerate() {
                    rx[i] = b ^ 0x5a;
                }
            }
        }
        let extra = if tx[0] == 0x9f && rx.len() >= 4 {
            format!(
                "\nDecoded JEDEC: {}",
                decode_spi_flash_jedec([rx[1], rx[2], rx[3]])
            )
        } else {
            String::new()
        };
        return Ok(format!(
            "TX: {}\nRX: {} (Mode {}, {}, SS{}, {:.1} MHz, 0.42 ms [sim]){extra}",
            format_hex_bytes(&tx),
            format_hex_bytes(&rx),
            config.cheetah_spi_mode,
            config.cheetah_bit_order.label(),
            config.cheetah_ss_line,
            f64::from(config.cheetah_max_khz) / 1000.0
        ));
    }

    let (lib, _) = CheetahRuntimeLib::try_load(config.cheetah_lib_path.as_deref()).ok_or_else(
        || "Total Phase cheetah.so not loaded. Set CHEETAH_LIB_PATH or place it in /usr/local/lib/cheetah.so.".to_string(),
    )?;
    let (rx, rtt) = lib.transceive_raw(slot_index, config, &tx)?;
    Ok(format!(
        "TX: {}\nRX: {} (Mode {}, {}, SS{}, {:.2} ms)",
        format_hex_bytes(&tx),
        format_hex_bytes(&rx),
        config.cheetah_spi_mode,
        config.cheetah_bit_order.label(),
        config.cheetah_ss_line,
        rtt
    ))
}

/// Runs an MOSI↔MISO 64-byte PRBS loopback integrity test on the Cheetah adapter.
pub fn run_spi_loopback_test(
    slot_index: usize,
    config: &ProbeConfig,
    simulated: bool,
    simulate_fault: bool,
) -> Result<LoopbackResult, String> {
    let pattern: Vec<u8> = (0u8..64)
        .map(|i| i.wrapping_mul(37).wrapping_add(0xa5))
        .collect();
    if simulated {
        let mut rx = pattern.clone();
        if simulate_fault {
            rx.fill(0x00);
        }
        return Ok(evaluate_loopback(&pattern, &rx, 1.15));
    }

    let (lib, _) = CheetahRuntimeLib::try_load(config.cheetah_lib_path.as_deref())
        .ok_or_else(|| "Active SPI loopback requires Total Phase cheetah.so.".to_string())?;
    let (rx, rtt) = lib.transceive_raw(slot_index, config, &pattern)?;
    Ok(evaluate_loopback(&pattern, &rx, rtt))
}

/// Runs diagnostics across ALL attached Total Phase Cheetah SPI adapters.
#[allow(clippy::too_many_arguments)]
pub fn run_all_cheetah_diagnostics(
    usb_devices: &[UsbDeviceInfo],
    config: &ProbeConfig,
    run_active_probe: bool,
    flaps_map: &HashMap<String, u32>,
    uptime_map: &HashMap<String, u64>,
    hist_sig_map: &HashMap<String, Vec<u8>>,
    hist_mv_map: &HashMap<String, Vec<u32>>,
) -> Vec<TargetSnapshot> {
    let adapters: Vec<UsbDeviceInfo> = usb_devices
        .iter()
        .filter(|d| d.matched_target == Some(TargetKind::Cheetah))
        .cloned()
        .collect();

    let runtime_lib = CheetahRuntimeLib::try_load(config.cheetah_lib_path.as_deref());

    if adapters.is_empty() {
        let dev_id = "cheetah:none".to_string();
        let prev_sig = hist_sig_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
        let prev_mv = hist_mv_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
        return vec![disconnected_cheetah_snapshot(
            dev_id,
            runtime_lib.as_ref().map(|(_, p)| p.as_path()),
            config,
            *flaps_map.get("cheetah:none").unwrap_or(&0),
            prev_sig,
            prev_mv,
        )];
    }

    adapters
        .into_iter()
        .enumerate()
        .map(|(slot_idx, dev)| {
            let dev_id = dev.stable_id("cheetah");
            let flaps = *flaps_map.get(&dev_id).unwrap_or(&0);
            let uptime = *uptime_map.get(&dev_id).unwrap_or(&0);
            let prev_sig = hist_sig_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
            let prev_mv = hist_mv_map.get(&dev_id).map(Vec::as_slice).unwrap_or(&[]);
            probe_single_cheetah(
                dev_id,
                slot_idx,
                dev,
                runtime_lib.as_ref(),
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

fn cheetah_sdk_check(lib_path: Option<&std::path::Path>, config: &ProbeConfig) -> DiagnosticCheck {
    match lib_path {
        Some(path) => DiagnosticCheck {
            id: "cheetah.sdk".into(),
            target: TargetKind::Cheetah,
            category: "Backend".into(),
            name: "Total Phase cheetah.so library".into(),
            status: CheckSeverity::Pass,
            measured: path.display().to_string(),
            expected: "cheetah.so / libcheetah.so".into(),
            detail: format!(
                "Loaded | Mode {} | {} | SS{} | Max {} kHz",
                config.cheetah_spi_mode,
                config.cheetah_bit_order.label(),
                config.cheetah_ss_line,
                config.cheetah_max_khz
            ),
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
    }
}

fn disconnected_cheetah_snapshot(
    device_id: String,
    lib_path: Option<&std::path::Path>,
    config: &ProbeConfig,
    disconnect_flaps: u32,
    prev_signal_history: &[u8],
    prev_voltage_history: &[u32],
) -> TargetSnapshot {
    let checks = vec![
        cheetah_sdk_check(lib_path, config),
        DiagnosticCheck {
            id: "cheetah.usb_presence".into(),
            target: TargetKind::Cheetah,
            category: "Connection".into(),
            name: "USB adapter enumeration".into(),
            status: CheckSeverity::Fail,
            measured: "Disconnected".into(),
            expected: "Total Phase Cheetah (1679:2001)".into(),
            detail: "No Cheetah SPI Host Adapter found in /sys/bus/usb/devices.".into(),
            remediation: Some(
                "Connect adapter over USB 2.0 High-Speed and check `lsusb -d 1679:2001`.".into(),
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
        kind: TargetKind::Cheetah,
        title: "Cheetah SPI".into(),
        subtitle: "Total Phase 40 MHz USB-to-SPI link, bitrate sweep, and flash probe".into(),
        state: ConnectionState::Disconnected,
        adapter_name: "None attached".into(),
        usb_device: None,
        metrics: SignalMetrics {
            disconnect_flaps,
            ..Default::default()
        },
        pins: default_cheetah_pins(None, PinLogicLevel::Unavailable),
        checks,
        jtag_taps: Vec::new(),
        uart: None,
        cheetah_driver_loaded: Some(lib_path.is_some()),
        cheetah_flash: None,
        cheetah_flash_jedec: None,
        loopback: None,
        renesas_family_hint: None,
        history_signal,
        history_voltage_mv: history_voltage,
        last_updated: Utc::now(),
    }
}

#[allow(clippy::too_many_arguments)]
fn probe_single_cheetah(
    device_id: String,
    slot_index: usize,
    dev: UsbDeviceInfo,
    runtime_lib: Option<&(CheetahRuntimeLib, PathBuf)>,
    config: &ProbeConfig,
    run_active_probe: bool,
    disconnect_flaps: u32,
    uptime_secs: u64,
    prev_signal_history: &[u8],
    prev_voltage_history: &[u32],
) -> TargetSnapshot {
    let mut checks = vec![cheetah_sdk_check(
        runtime_lib.map(|(_, p)| p.as_path()),
        config,
    )];
    let mut metrics = SignalMetrics {
        disconnect_flaps,
        uptime_secs,
        usb_speed_mbps: dev.speed_mbps,
        usb_power_ma: dev.max_power_ma,
        ..Default::default()
    };
    let mut score: i32 = 100;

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
            if dev.serial.is_empty() {
                "N/A"
            } else {
                &dev.serial
            }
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

    let mut flash_info = None;
    let mut flash_jedec = None;
    let mut miso_level = PinLogicLevel::Unavailable;

    if run_active_probe
        && perm_ok
        && let Some((lib, _)) = runtime_lib
        && let Some(res) = lib.probe_spi_flash_and_sweep(slot_index, config)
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
            let info = decode_spi_flash_info(bytes, res.sr1, res.sr2);
            let decoded = info.summary();
            flash_jedec = Some(decoded.clone());
            flash_info = Some(info);
            checks.push(DiagnosticCheck {
                id: "cheetah.spi_jedec".into(),
                target: TargetKind::Cheetah,
                category: "Protocol".into(),
                name: "SPI JEDEC ID (0x9F) & SR1/SR2".into(),
                status: CheckSeverity::Pass,
                measured: decoded,
                expected: "Valid non-0x00/0xFF ID".into(),
                detail: format!(
                    "Clean SPI Mode {} read up to {:.1} MHz (SS{}).",
                    config.cheetah_spi_mode,
                    f64::from(res.max_stable_khz) / 1000.0,
                    config.cheetah_ss_line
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

    let alias = config.device_aliases.get(&device_id).cloned();
    TargetSnapshot {
        device_id,
        slot_index,
        alias,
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
        cheetah_driver_loaded: Some(runtime_lib.is_some()),
        cheetah_flash: flash_info,
        cheetah_flash_jedec: flash_jedec,
        loopback: None,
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
    fn decodes_jedec_vendor_density_and_status_registers() {
        let info = decode_spi_flash_info([0xef, 0x40, 0x18], Some(0x02), Some(0x02));
        assert_eq!(info.vendor, "Winbond");
        assert!(info.capacity_label.contains("16 MB"));
        assert!(!info.busy);
        assert!(info.write_enabled);
        assert!(info.quad_enabled);
        assert_eq!(info.block_protect_bits, 0);

        let mx = decode_spi_flash_info([0xc2, 0x20, 0x19], Some(0x1d), Some(0x00));
        assert_eq!(mx.vendor, "Macronix");
        assert!(mx.capacity_label.contains("32 MB"));
        assert!(mx.busy);
        assert_eq!(mx.block_protect_bits, 7);
    }

    #[test]
    fn hex_parser_and_formatter_round_trip() {
        let parsed = parse_hex_bytes("9F, 0x00:05; ff").expect("parse hex");
        assert_eq!(parsed, vec![0x9f, 0x00, 0x05, 0xff]);
        assert_eq!(format_hex_bytes(&parsed), "9F 00 05 FF");
        assert!(parse_hex_bytes("ZZ").is_err());
        assert!(parse_hex_bytes("   ").is_err());
    }

    #[test]
    fn loopback_evaluator_counts_exact_bit_errors() {
        let tx = [0xaa, 0x55, 0x0f, 0xf0];
        let ok = evaluate_loopback(&tx, &tx, 0.9);
        assert!(ok.passed);
        assert_eq!(ok.bit_errors, 0);
        assert_eq!(ok.ber, 0.0);

        // Flip 2 bits
        let bad = [0xab, 0x54, 0x0f, 0xf0];
        let res = evaluate_loopback(&tx, &bad, 1.2);
        assert!(!res.passed);
        assert_eq!(res.bit_errors, 2);
        assert!((res.ber - (2.0 / 32.0)).abs() < 1e-9);
    }

    #[test]
    fn simulated_raw_spi_transfer_returns_jedec_id() {
        let cfg = ProbeConfig::default();
        let out = transceive_spi_raw(0, &cfg, "9F 00 00 00", true).expect("sim spi");
        assert!(out.contains("EF 40 18"));
        assert!(out.contains("Winbond"));
    }

    #[test]
    fn cheetah_pin_header_disconnected_is_healthy_and_ordered() {
        let pins = default_cheetah_pins(None, PinLogicLevel::Unavailable);
        assert_eq!(pins.len(), 10);
        assert!(pins.iter().all(|p| p.healthy));
        for (idx, pin) in pins.iter().enumerate() {
            assert_eq!(pin.pin_number as usize, idx + 1);
        }
    }
}
