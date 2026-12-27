use crate::jtag::openocd_interface_for;
use crate::model::{JtagTransport, ProbeConfig, RenesasFamily, UsbDeviceInfo};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const OPENOCD_FLASH_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirmwareFormat {
    RawBinary,
    IntelHex,
    MotorolaSrec,
    Elf,
    Uf2,
}

impl FirmwareFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::RawBinary => "RAW BINARY",
            Self::IntelHex => "INTEL HEX",
            Self::MotorolaSrec => "MOTOROLA S-REC",
            Self::Elf => "ELF EXECUTABLE",
            Self::Uf2 => "UF2 BOOTLOADER",
        }
    }

    pub fn openocd_format(self) -> &'static str {
        match self {
            Self::RawBinary | Self::Uf2 => "bin",
            Self::IntelHex => "ihex",
            Self::MotorolaSrec => "s19",
            Self::Elf => "elf",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirmwareImageInfo {
    pub path: String,
    pub format: FirmwareFormat,
    pub file_bytes: usize,
    pub payload_bytes: usize,
    pub base_address: u64,
    pub end_address: u64,
    pub entry_point: Option<u64>,
    pub record_count: usize,
    pub crc32: u32,
    pub sha256: String,
    pub notes: String,
    pub hex_preview: String,
}

#[derive(Debug, Clone)]
pub struct ParsedFirmware {
    pub info: FirmwareImageInfo,
    /// Flat contiguous payload starting at `info.base_address` (gaps filled with 0xFF for HEX/SREC).
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenesasFlashPreset {
    RaInternalFlash,
    RCarQspiHyperFlash,
    RCarGen2Qspi,
    RzG2QspiFlash,
    RzFiveFlash,
    RzA1Flash,
    SynergyS7G2,
    Rh850CodeFlash,
    RxCodeFlash,
    Rl78CodeFlash,
    Stm32F4,
    Stm32H7,
    Rp2040,
    Nrf52,
    Esp32S3,
    Custom,
}

impl RenesasFlashPreset {
    pub const ALL: &'static [RenesasFlashPreset] = &[
        Self::RaInternalFlash,
        Self::RCarQspiHyperFlash,
        Self::RCarGen2Qspi,
        Self::RzG2QspiFlash,
        Self::RzFiveFlash,
        Self::RzA1Flash,
        Self::SynergyS7G2,
        Self::Rh850CodeFlash,
        Self::RxCodeFlash,
        Self::Rl78CodeFlash,
        Self::Stm32F4,
        Self::Stm32H7,
        Self::Rp2040,
        Self::Nrf52,
        Self::Esp32S3,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::RaInternalFlash => "Renesas RA (Cortex-M Internal Flash)",
            Self::RCarQspiHyperFlash => "Renesas R-Car Gen3/Gen4 (QSPI / HyperFlash)",
            Self::RCarGen2Qspi => "Renesas R-Car Gen2 (QSPI Flash)",
            Self::RzG2QspiFlash => "Renesas RZ/G2 & RZ/V2 (SPI/xSPI Flash)",
            Self::RzFiveFlash => "Renesas RZ/Five (RISC-V)",
            Self::RzA1Flash => "Renesas RZ/A1 (R7S72100)",
            Self::SynergyS7G2 => "Renesas Synergy S7G2",
            Self::Rh850CodeFlash => "Renesas RH850 Automotive (Code Flash)",
            Self::RxCodeFlash => "Renesas RX Family (Code Flash)",
            Self::Rl78CodeFlash => "Renesas RL78 (Code Flash)",
            Self::Stm32F4 => "STM32F4xx (OpenOCD SWD)",
            Self::Stm32H7 => "STM32H7xx (OpenOCD SWD)",
            Self::Rp2040 => "Raspberry Pi RP2040 (OpenOCD SWD)",
            Self::Nrf52 => "Nordic nRF52 (OpenOCD SWD)",
            Self::Esp32S3 => "Espressif ESP32-S3 (USB-JTAG)",
            Self::Custom => "Custom Target Address & OpenOCD Config",
        }
    }

    pub fn default_base_addr(self) -> u64 {
        match self {
            Self::RaInternalFlash
            | Self::RCarQspiHyperFlash
            | Self::RCarGen2Qspi
            | Self::SynergyS7G2
            | Self::Rh850CodeFlash
            | Self::Rl78CodeFlash
            | Self::Nrf52
            | Self::Esp32S3
            | Self::Custom => 0x0000_0000,
            Self::RzG2QspiFlash | Self::RzFiveFlash => 0x2000_0000,
            Self::RzA1Flash => 0x1800_0000,
            Self::RxCodeFlash => 0xFFF0_0000,
            Self::Stm32F4 | Self::Stm32H7 => 0x0800_0000,
            Self::Rp2040 => 0x1000_0000,
        }
    }

    pub fn default_sector_size(self) -> u32 {
        match self {
            Self::RaInternalFlash
            | Self::SynergyS7G2
            | Self::Rh850CodeFlash
            | Self::RxCodeFlash => 32 * 1024,
            Self::RCarQspiHyperFlash | Self::RCarGen2Qspi => 256 * 1024,
            Self::RzG2QspiFlash | Self::RzFiveFlash | Self::RzA1Flash | Self::Custom => 64 * 1024,
            Self::Rl78CodeFlash => 1024,
            Self::Stm32F4 | Self::Stm32H7 => 128 * 1024,
            Self::Rp2040 | Self::Nrf52 | Self::Esp32S3 => 4 * 1024,
        }
    }

    pub fn default_target_cfg(self) -> Option<&'static str> {
        match self {
            Self::RaInternalFlash => Some("target/renesas_ra.cfg"),
            Self::RCarQspiHyperFlash => Some("target/renesas_rcar_gen3.cfg"),
            Self::RCarGen2Qspi => Some("target/renesas_rcar_gen2.cfg"),
            Self::RzG2QspiFlash => Some("target/renesas_rz_g2.cfg"),
            Self::RzFiveFlash => Some("target/renesas_rz_five.cfg"),
            Self::RzA1Flash => Some("target/renesas_r7s72100.cfg"),
            Self::SynergyS7G2 => Some("target/renesas_s7g2.cfg"),
            Self::Rh850CodeFlash => Some("target/renesas_rh850.cfg"),
            Self::RxCodeFlash => Some("target/renesas_rx.cfg"),
            Self::Rl78CodeFlash => Some("target/renesas_rl78.cfg"),
            Self::Stm32F4 => Some("target/stm32f4x.cfg"),
            Self::Stm32H7 => Some("target/stm32h7x.cfg"),
            Self::Rp2040 => Some("target/rp2040.cfg"),
            Self::Nrf52 => Some("target/nrf52.cfg"),
            Self::Esp32S3 => Some("target/esp32s3.cfg"),
            Self::Custom => None,
        }
    }

    pub fn recommended_transport(self) -> JtagTransport {
        match self {
            Self::RaInternalFlash
            | Self::SynergyS7G2
            | Self::Stm32F4
            | Self::Stm32H7
            | Self::Rp2040
            | Self::Nrf52 => JtagTransport::Swd,
            _ => JtagTransport::Jtag,
        }
    }

    pub fn from_family(family: RenesasFamily) -> Self {
        match family {
            RenesasFamily::RCarGen34 => Self::RCarQspiHyperFlash,
            RenesasFamily::RzG2V2 => Self::RzG2QspiFlash,
            RenesasFamily::RaCortexM => Self::RaInternalFlash,
            RenesasFamily::Rx => Self::RxCodeFlash,
            RenesasFamily::Rh850 => Self::Rh850CodeFlash,
            RenesasFamily::Rl78 => Self::Rl78CodeFlash,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashJobConfig {
    pub preset: RenesasFlashPreset,
    pub bank: u32,
    pub base_address: u64,
    pub length: usize,
    pub erase_before_write: bool,
    pub full_bank_erase: bool,
    pub verify_after_write: bool,
    pub reset_after_flash: bool,
    pub target_cfg_override: Option<String>,
}

impl Default for FlashJobConfig {
    fn default() -> Self {
        Self {
            preset: RenesasFlashPreset::RCarQspiHyperFlash,
            bank: 0,
            base_address: 0x0000_0000,
            length: 64 * 1024,
            erase_before_write: true,
            full_bank_erase: false,
            verify_after_write: true,
            reset_after_flash: true,
            target_cfg_override: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlashOpKind {
    Inspect,
    Erase,
    BlankCheck,
    Write,
    Verify,
    Readback,
}

impl FlashOpKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Inspect => "Inspect & Checksum",
            Self::Erase => "Erase Flash",
            Self::BlankCheck => "Blank Check (0xFF)",
            Self::Write => "Flash Write & Verify",
            Self::Verify => "Verify Image",
            Self::Readback => "Readback Dump",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashVerifyDiff {
    pub total_bytes: usize,
    pub matched_bytes: usize,
    pub mismatched_bytes: usize,
    pub first_mismatch_addr: Option<u64>,
    pub first_expected: Option<u8>,
    pub first_actual: Option<u8>,
    pub expected_crc32: u32,
    pub actual_crc32: u32,
    pub expected_sha256: String,
    pub actual_sha256: String,
    pub passed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashOpResult {
    pub op: FlashOpKind,
    pub ok: bool,
    pub simulated: bool,
    pub slot_index: usize,
    pub summary: String,
    pub bytes_processed: usize,
    pub duration_ms: u64,
    pub throughput_kbps: f64,
    pub base_address: u64,
    pub expected_crc32: Option<u32>,
    pub target_crc32: Option<u32>,
    pub expected_sha256: Option<String>,
    pub target_sha256: Option<String>,
    pub verify_diff: Option<FlashVerifyDiff>,
    pub image_info: Option<FirmwareImageInfo>,
    pub hex_preview: Option<String>,
    pub steps: Vec<String>,
    pub raw_log: String,
    pub completed_at: DateTime<Utc>,
}

/// Pure-Rust IEEE 802.3 CRC-32 checksum.
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest (lowercase 64 hex chars).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let off = i * 4;
            *word =
                u32::from_be_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        let _ = write!(out, "{word:08x}");
    }
    out
}

/// Formats up to `max_bytes` of data as a classic address + hex + ASCII dump.
pub fn format_hex_dump(data: &[u8], base_address: u64, max_bytes: usize) -> String {
    let slice = &data[..data.len().min(max_bytes)];
    if slice.is_empty() {
        return "(empty buffer)".into();
    }
    let mut out = String::new();
    for (row_idx, chunk) in slice.chunks(16).enumerate() {
        let addr = base_address + (row_idx as u64) * 16;
        let _ = write!(out, "0x{addr:08X}  ");
        for i in 0..16 {
            if i == 8 {
                out.push(' ');
            }
            if let Some(&b) = chunk.get(i) {
                let _ = write!(out, "{b:02X} ");
            } else {
                out.push_str("   ");
            }
        }
        out.push_str(" |");
        for &b in chunk {
            let ch = if (0x20..=0x7e).contains(&b) {
                b as char
            } else {
                '.'
            };
            out.push(ch);
        }
        out.push_str("|\n");
    }
    if data.len() > max_bytes {
        let _ = writeln!(out, "... ({} more bytes)", data.len() - max_bytes);
    }
    out.trim_end().to_string()
}

/// Parses hex or decimal address strings (e.g. `"0x08000000"`, `"20000000"`, `"65536"`).
pub fn parse_u64_addr(raw: &str) -> Result<u64, String> {
    let s = raw.trim().replace('_', "");
    if s.is_empty() {
        return Err("Address cannot be empty.".into());
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16)
            .map_err(|_| format!("Invalid hex address `{raw}` (example: 0x00000000)."))
    } else {
        s.parse::<u64>()
            .or_else(|_| u64::from_str_radix(&s, 16))
            .map_err(|_| format!("Invalid address `{raw}`."))
    }
}

/// Parses byte lengths with optional K/M suffixes (e.g. `"64K"`, `"256KB"`, `"1M"`, `"0x10000"`, `"4096"`).
pub fn parse_byte_length(raw: &str) -> Result<usize, String> {
    let s = raw.trim().replace('_', "").to_ascii_uppercase();
    if s.is_empty() {
        return Err("Length cannot be empty.".into());
    }
    if let Some(hex) = s.strip_prefix("0X") {
        return usize::from_str_radix(hex, 16).map_err(|_| format!("Invalid hex length `{raw}`."));
    }
    let (num_part, mult): (&str, usize) = if let Some(n) = s.strip_suffix("MIB") {
        (n, 1024 * 1024)
    } else if let Some(n) = s.strip_suffix("MB") {
        (n, 1024 * 1024)
    } else if let Some(n) = s.strip_suffix('M') {
        (n, 1024 * 1024)
    } else if let Some(n) = s.strip_suffix("KIB") {
        (n, 1024)
    } else if let Some(n) = s.strip_suffix("KB") {
        (n, 1024)
    } else if let Some(n) = s.strip_suffix('K') {
        (n, 1024)
    } else {
        (s.as_str(), 1)
    };
    let val = num_part
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("Invalid byte length `{raw}` (use e.g. 64K, 0x10000, or 65536)."))?;
    val.checked_mul(mult)
        .filter(|&v| v > 0)
        .ok_or_else(|| format!("Byte length `{raw}` is zero or out of range."))
}

/// Byte-for-byte + CRC-32 + SHA-256 verification between expected image and readback buffer.
pub fn verify_buffers(expected: &[u8], actual: &[u8], base_address: u64) -> FlashVerifyDiff {
    let total_bytes = expected.len();
    let common = expected.len().min(actual.len());
    let mut mismatched_bytes = 0usize;
    let mut first_mismatch_addr = None;
    let mut first_expected = None;
    let mut first_actual = None;

    for i in 0..common {
        if expected[i] != actual[i] {
            if first_mismatch_addr.is_none() {
                first_mismatch_addr = Some(base_address + i as u64);
                first_expected = Some(expected[i]);
                first_actual = Some(actual[i]);
            }
            mismatched_bytes += 1;
        }
    }
    if actual.len() < expected.len() {
        if first_mismatch_addr.is_none() {
            first_mismatch_addr = Some(base_address + actual.len() as u64);
            first_expected = Some(expected[actual.len()]);
            first_actual = None;
        }
        mismatched_bytes += expected.len() - actual.len();
    }

    let matched_bytes = total_bytes.saturating_sub(mismatched_bytes);
    let expected_crc32 = crc32_ieee(expected);
    let actual_crc32 = crc32_ieee(&actual[..common]);
    let expected_sha256 = sha256_hex(expected);
    let actual_sha256 = sha256_hex(&actual[..common]);
    let passed = mismatched_bytes == 0 && actual.len() >= expected.len();

    FlashVerifyDiff {
        total_bytes,
        matched_bytes,
        mismatched_bytes,
        first_mismatch_addr,
        first_expected,
        first_actual,
        expected_crc32,
        actual_crc32,
        expected_sha256,
        actual_sha256,
        passed,
    }
}

/// Detects firmware format from content/extension and validates all records + computes CRC-32 & SHA-256.
pub fn inspect_firmware_file(
    path: &Path,
    default_base_addr: u64,
) -> Result<ParsedFirmware, String> {
    let raw = fs::read(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    if raw.is_empty() {
        return Err(format!("Firmware file {} is empty.", path.display()));
    }
    parse_firmware_bytes(&path.display().to_string(), &raw, default_base_addr)
}

const UF2_MAGIC_START0: u32 = 0x0A32_4655; // "UF2\n"
const UF2_MAGIC_START1: u32 = 0x9E5D_5157;
const UF2_MAGIC_END: u32 = 0x0AB1_6F30;
const UF2_FLAG_FAMILY_ID_PRESENT: u32 = 0x0000_2000;
const UF2_FLAG_NOT_MAIN_FLASH: u32 = 0x0000_0001;

pub fn parse_firmware_bytes(
    path_label: &str,
    raw: &[u8],
    default_base_addr: u64,
) -> Result<ParsedFirmware, String> {
    if raw.len() >= 4 && &raw[0..4] == b"\x7fELF" {
        return parse_elf_summary(path_label, raw, default_base_addr);
    }

    let ext = Path::new(path_label)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "uf2"
        || (raw.len() >= 512
            && raw.len().is_multiple_of(512)
            && u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) == UF2_MAGIC_START0
            && u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) == UF2_MAGIC_START1)
    {
        return parse_uf2(path_label, raw);
    }

    if let Ok(text) = std::str::from_utf8(raw) {
        let first_non_empty = text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("");
        if ext == "hex" || ext == "ihex" || first_non_empty.starts_with(':') {
            return parse_intel_hex(path_label, raw.len(), text);
        }
        if matches!(ext.as_str(), "srec" | "mot" | "s19" | "s28" | "s37")
            || (first_non_empty.starts_with('S')
                && first_non_empty.len() >= 10
                && first_non_empty
                    .as_bytes()
                    .get(1)
                    .map(|b| b.is_ascii_digit())
                    .unwrap_or(false))
        {
            return parse_motorola_srec(path_label, raw.len(), text);
        }
    }

    // Raw binary image
    let crc32 = crc32_ieee(raw);
    let sha256 = sha256_hex(raw);
    let end_address = default_base_addr.saturating_add(raw.len().saturating_sub(1) as u64);
    Ok(ParsedFirmware {
        info: FirmwareImageInfo {
            path: path_label.to_string(),
            format: FirmwareFormat::RawBinary,
            file_bytes: raw.len(),
            payload_bytes: raw.len(),
            base_address: default_base_addr,
            end_address,
            entry_point: None,
            record_count: 1,
            crc32,
            sha256,
            notes: "Raw binary payload; base load address taken from flasher configuration.".into(),
            hex_preview: format_hex_dump(raw, default_base_addr, 256),
        },
        payload: raw.to_vec(),
    })
}

/// Parses a Microsoft UF2 (USB Flashing Format) file made of 512-byte blocks.
pub fn parse_uf2(path_label: &str, raw: &[u8]) -> Result<ParsedFirmware, String> {
    if raw.is_empty() || !raw.len().is_multiple_of(512) {
        return Err(format!(
            "Invalid UF2 size ({} B); UF2 files must be a non-empty multiple of 512 bytes.",
            raw.len()
        ));
    }
    let mut segments: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut family_id: Option<u32> = None;
    let mut block_count = 0usize;

    for (idx, block) in raw.as_chunks::<512>().0.iter().enumerate() {
        let le_u32 = |off: usize| -> u32 {
            u32::from_le_bytes([block[off], block[off + 1], block[off + 2], block[off + 3]])
        };
        let m0 = le_u32(0);
        let m1 = le_u32(4);
        let mend = le_u32(508);
        if m0 != UF2_MAGIC_START0 || m1 != UF2_MAGIC_START1 || mend != UF2_MAGIC_END {
            return Err(format!(
                "UF2 block {idx}: bad magic numbers (0x{m0:08X}, 0x{m1:08X}, 0x{mend:08X})."
            ));
        }
        let flags = le_u32(8);
        if (flags & UF2_FLAG_NOT_MAIN_FLASH) != 0 {
            continue;
        }
        let target_addr = u64::from(le_u32(12));
        let payload_size = le_u32(16) as usize;
        if payload_size > 476 {
            return Err(format!(
                "UF2 block {idx}: payload size {payload_size} exceeds 476-byte block limit."
            ));
        }
        if (flags & UF2_FLAG_FAMILY_ID_PRESENT) != 0 && family_id.is_none() {
            family_id = Some(le_u32(28));
        }
        segments.push((target_addr, block[32..32 + payload_size].to_vec()));
        block_count += 1;
    }

    let (base_address, end_address, payload) = flatten_segments(&segments)?;
    let crc32 = crc32_ieee(&payload);
    let sha256 = sha256_hex(&payload);
    let notes = match family_id {
        Some(fid) => {
            format!("UF2 blocks verified ({block_count} flash block(s), family ID 0x{fid:08X}).")
        }
        None => format!("UF2 blocks verified ({block_count} flash block(s))."),
    };
    Ok(ParsedFirmware {
        info: FirmwareImageInfo {
            path: path_label.to_string(),
            format: FirmwareFormat::Uf2,
            file_bytes: raw.len(),
            payload_bytes: payload.len(),
            base_address,
            end_address,
            entry_point: None,
            record_count: block_count,
            crc32,
            sha256,
            notes,
            hex_preview: format_hex_dump(&payload, base_address, 256),
        },
        payload,
    })
}

/// Validates expected golden CRC-32 and/or SHA-256 digests against a parsed firmware image.
pub fn check_expected_hashes(
    info: &FirmwareImageInfo,
    expect_crc32: Option<&str>,
    expect_sha256: Option<&str>,
) -> Result<(), String> {
    if let Some(raw_crc) = expect_crc32 {
        let clean = raw_crc
            .trim()
            .trim_start_matches("0x")
            .trim_start_matches("0X");
        let expected = u32::from_str_radix(clean, 16)
            .map_err(|_| format!("Invalid --expect-crc32 hex value `{raw_crc}`."))?;
        if info.crc32 != expected {
            return Err(format!(
                "CRC-32 mismatch: file has 0x{:08X}, expected 0x{expected:08X}.",
                info.crc32
            ));
        }
    }
    if let Some(raw_sha) = expect_sha256 {
        let expected = raw_sha.trim().to_ascii_lowercase();
        if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid --expect-sha256 value (must be 64 hex characters).".into());
        }
        if info.sha256 != expected {
            return Err(format!(
                "SHA-256 mismatch: file has {}, expected {expected}.",
                info.sha256
            ));
        }
    }
    Ok(())
}

/// Compares any two firmware images (including across formats, e.g. `.mot` vs readback `.bin`).
pub fn diff_firmware_files(
    path_a: &Path,
    path_b: &Path,
    default_base_addr: u64,
) -> Result<(FirmwareImageInfo, FirmwareImageInfo, FlashVerifyDiff), String> {
    let a = inspect_firmware_file(path_a, default_base_addr)?;
    let b = inspect_firmware_file(path_b, default_base_addr)?;
    let diff = verify_buffers(&a.payload, &b.payload, a.info.base_address);
    Ok((a.info, b.info, diff))
}

fn unique_runtime_temp_path(prefix: &str, ext: &str) -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    base.join(format!("{prefix}-{}-{nanos}.{ext}", std::process::id()))
}

fn parse_elf_summary(
    path_label: &str,
    raw: &[u8],
    default_base_addr: u64,
) -> Result<ParsedFirmware, String> {
    let class = match raw.get(4).copied() {
        Some(1) => "ELF32",
        Some(2) => "ELF64",
        _ => "ELF",
    };
    let endian = match raw.get(5).copied() {
        Some(1) => "LE",
        Some(2) => "BE",
        _ => "?",
    };
    let machine = if raw.len() >= 20 {
        let e_machine = if endian == "BE" {
            u16::from_be_bytes([raw[18], raw[19]])
        } else {
            u16::from_le_bytes([raw[18], raw[19]])
        };
        match e_machine {
            40 => "ARM (Cortex-M/R/A)",
            183 => "AArch64 (R-Car / RZ)",
            173 => "Renesas RX",
            87 => "Renesas V850/RH850",
            197 => "Renesas RL78",
            243 => "RISC-V",
            other => {
                return Ok(build_elf_result(
                    path_label,
                    raw,
                    default_base_addr,
                    class,
                    endian,
                    &format!("Machine {other}"),
                ));
            }
        }
    } else {
        "Unknown"
    };
    Ok(build_elf_result(
        path_label,
        raw,
        default_base_addr,
        class,
        endian,
        machine,
    ))
}

fn build_elf_result(
    path_label: &str,
    raw: &[u8],
    default_base_addr: u64,
    class: &str,
    endian: &str,
    machine: &str,
) -> ParsedFirmware {
    let entry_point = if class == "ELF32" && raw.len() >= 28 {
        Some(u64::from(if endian == "BE" {
            u32::from_be_bytes([raw[24], raw[25], raw[26], raw[27]])
        } else {
            u32::from_le_bytes([raw[24], raw[25], raw[26], raw[27]])
        }))
    } else if class == "ELF64" && raw.len() >= 32 {
        Some(if endian == "BE" {
            u64::from_be_bytes([
                raw[24], raw[25], raw[26], raw[27], raw[28], raw[29], raw[30], raw[31],
            ])
        } else {
            u64::from_le_bytes([
                raw[24], raw[25], raw[26], raw[27], raw[28], raw[29], raw[30], raw[31],
            ])
        })
    } else {
        None
    };

    let crc32 = crc32_ieee(raw);
    let sha256 = sha256_hex(raw);
    let end_address = default_base_addr.saturating_add(raw.len().saturating_sub(1) as u64);
    ParsedFirmware {
        info: FirmwareImageInfo {
            path: path_label.to_string(),
            format: FirmwareFormat::Elf,
            file_bytes: raw.len(),
            payload_bytes: raw.len(),
            base_address: default_base_addr,
            end_address,
            entry_point,
            record_count: 1,
            crc32,
            sha256,
            notes: format!(
                "{class} {endian} · {machine} · OpenOCD decodes ELF program segments natively."
            ),
            hex_preview: format_hex_dump(raw, default_base_addr, 256),
        },
        payload: raw.to_vec(),
    }
}

fn decode_hex_pair(s: &str) -> Result<u8, String> {
    u8::from_str_radix(s, 16).map_err(|_| format!("Invalid hex byte `{s}`"))
}

fn flatten_segments(segments: &[(u64, Vec<u8>)]) -> Result<(u64, u64, Vec<u8>), String> {
    if segments.is_empty() {
        return Err("Image contains zero data records.".into());
    }
    let min_addr = segments.iter().map(|(a, _)| *a).min().unwrap_or(0);
    let max_end = segments
        .iter()
        .map(|(a, d)| a.saturating_add(d.len() as u64))
        .max()
        .unwrap_or(min_addr);
    let span = max_end.saturating_sub(min_addr);
    if span > 32 * 1024 * 1024 {
        return Err(format!(
            "Address span ({span} B from 0x{min_addr:08X} to 0x{max_end:08X}) exceeds 32 MiB contiguous buffer limit."
        ));
    }
    let mut flat = vec![0xFFu8; span as usize];
    for (addr, data) in segments {
        let offset = (*addr - min_addr) as usize;
        flat[offset..offset + data.len()].copy_from_slice(data);
    }
    Ok((min_addr, max_end.saturating_sub(1), flat))
}

/// Parses & checksum-verifies an Intel HEX image (`.hex` / `.ihex`).
pub fn parse_intel_hex(
    path_label: &str,
    file_bytes: usize,
    text: &str,
) -> Result<ParsedFirmware, String> {
    let mut upper_base: u64 = 0;
    let mut entry_point: Option<u64> = None;
    let mut segments: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut record_count = 0usize;
    let mut saw_eof = false;

    for (line_idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let body = line
            .strip_prefix(':')
            .ok_or_else(|| format!("Intel HEX line {}: missing leading `:`", line_idx + 1))?;
        if body.len() < 10 || !body.len().is_multiple_of(2) {
            return Err(format!(
                "Intel HEX line {}: invalid record length",
                line_idx + 1
            ));
        }

        let mut bytes = Vec::with_capacity(body.len() / 2);
        for i in (0..body.len()).step_by(2) {
            bytes.push(
                decode_hex_pair(&body[i..i + 2])
                    .map_err(|e| format!("Intel HEX line {}: {e}", line_idx + 1))?,
            );
        }

        let byte_count = usize::from(bytes[0]);
        if bytes.len() != byte_count + 5 {
            return Err(format!(
                "Intel HEX line {}: byte count mismatch (header={}, actual={})",
                line_idx + 1,
                byte_count,
                bytes.len().saturating_sub(5)
            ));
        }

        let sum = bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        if sum != 0 {
            return Err(format!(
                "Intel HEX line {}: record checksum failed (sum=0x{sum:02X}, expected 0x00)",
                line_idx + 1
            ));
        }

        let offset = u64::from(u16::from_be_bytes([bytes[1], bytes[2]]));
        let rec_type = bytes[3];
        let data = &bytes[4..4 + byte_count];
        record_count += 1;

        match rec_type {
            0x00 => segments.push((upper_base + offset, data.to_vec())),
            0x01 => {
                saw_eof = true;
                break;
            }
            0x02 if data.len() == 2 => {
                upper_base = u64::from(u16::from_be_bytes([data[0], data[1]])) << 4;
            }
            0x04 if data.len() == 2 => {
                upper_base = u64::from(u16::from_be_bytes([data[0], data[1]])) << 16;
            }
            0x05 if data.len() == 4 => {
                entry_point = Some(u64::from(u32::from_be_bytes([
                    data[0], data[1], data[2], data[3],
                ])));
            }
            0x03 => {}
            other => {
                return Err(format!(
                    "Intel HEX line {}: unsupported record type 0x{other:02X}",
                    line_idx + 1
                ));
            }
        }
    }

    let (base_address, end_address, payload) = flatten_segments(&segments)?;
    let crc32 = crc32_ieee(&payload);
    let sha256 = sha256_hex(&payload);
    let notes = format!(
        "Verified {record_count} Intel HEX records (EOF={saw_eof}); all 2's-complement checksums valid."
    );
    Ok(ParsedFirmware {
        info: FirmwareImageInfo {
            path: path_label.to_string(),
            format: FirmwareFormat::IntelHex,
            file_bytes,
            payload_bytes: payload.len(),
            base_address,
            end_address,
            entry_point,
            record_count,
            crc32,
            sha256,
            notes,
            hex_preview: format_hex_dump(&payload, base_address, 256),
        },
        payload,
    })
}

/// Parses & checksum-verifies a Motorola S-Record image (`.srec`, `.mot`, `.s19`, `.s28`, `.s37`).
pub fn parse_motorola_srec(
    path_label: &str,
    file_bytes: usize,
    text: &str,
) -> Result<ParsedFirmware, String> {
    let mut segments: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut entry_point: Option<u64> = None;
    let mut header_text: Option<String> = None;
    let mut record_count = 0usize;

    for (line_idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with('S') || line.len() < 10 || !line.len().is_multiple_of(2) {
            return Err(format!("S-Record line {}: invalid format", line_idx + 1));
        }
        let rec_type = line.as_bytes()[1];
        let hex_body = &line[2..];
        let mut bytes = Vec::with_capacity(hex_body.len() / 2);
        for i in (0..hex_body.len()).step_by(2) {
            bytes.push(
                decode_hex_pair(&hex_body[i..i + 2])
                    .map_err(|e| format!("S-Record line {}: {e}", line_idx + 1))?,
            );
        }

        let count = usize::from(bytes[0]);
        if bytes.len() != count + 1 || count < 3 {
            return Err(format!(
                "S-Record line {}: byte count mismatch (header={count}, actual={})",
                line_idx + 1,
                bytes.len().saturating_sub(1)
            ));
        }

        // S-Record checksum: 1's complement of sum(count + addr + data) => sum(all bytes) == 0xFF
        let sum = bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        if sum != 0xFF {
            return Err(format!(
                "S-Record line {}: record checksum failed (sum=0x{sum:02X}, expected 0xFF)",
                line_idx + 1
            ));
        }

        let payload_end = bytes.len() - 1;
        record_count += 1;

        match rec_type {
            b'0' => {
                if payload_end > 3 {
                    let s = String::from_utf8_lossy(&bytes[3..payload_end])
                        .trim_matches('\0')
                        .trim()
                        .to_string();
                    if !s.is_empty() {
                        header_text = Some(s);
                    }
                }
            }
            b'1' => {
                let addr = u64::from(u16::from_be_bytes([bytes[1], bytes[2]]));
                segments.push((addr, bytes[3..payload_end].to_vec()));
            }
            b'2' => {
                if payload_end < 4 {
                    return Err(format!(
                        "S-Record line {}: truncated S2 address",
                        line_idx + 1
                    ));
                }
                let addr = u64::from(u32::from_be_bytes([0, bytes[1], bytes[2], bytes[3]]));
                segments.push((addr, bytes[4..payload_end].to_vec()));
            }
            b'3' => {
                if payload_end < 5 {
                    return Err(format!(
                        "S-Record line {}: truncated S3 address",
                        line_idx + 1
                    ));
                }
                let addr = u64::from(u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]));
                segments.push((addr, bytes[5..payload_end].to_vec()));
            }
            b'5' | b'6' => {}
            b'7' if payload_end >= 5 => {
                entry_point = Some(u64::from(u32::from_be_bytes([
                    bytes[1], bytes[2], bytes[3], bytes[4],
                ])));
            }
            b'8' if payload_end >= 4 => {
                entry_point = Some(u64::from(u32::from_be_bytes([
                    0, bytes[1], bytes[2], bytes[3],
                ])));
            }
            b'9' if payload_end >= 3 => {
                entry_point = Some(u64::from(u16::from_be_bytes([bytes[1], bytes[2]])));
            }
            other => {
                return Err(format!(
                    "S-Record line {}: unsupported type S{}",
                    line_idx + 1,
                    other as char
                ));
            }
        }
    }

    let (base_address, end_address, payload) = flatten_segments(&segments)?;
    let crc32 = crc32_ieee(&payload);
    let sha256 = sha256_hex(&payload);
    let hdr_note = header_text
        .map(|h| format!(" Header `{h}`."))
        .unwrap_or_default();
    Ok(ParsedFirmware {
        info: FirmwareImageInfo {
            path: path_label.to_string(),
            format: FirmwareFormat::MotorolaSrec,
            file_bytes,
            payload_bytes: payload.len(),
            base_address,
            end_address,
            entry_point,
            record_count,
            crc32,
            sha256,
            notes: format!(
                "Verified {record_count} Motorola S-Records; all 1's-complement checksums valid.{hdr_note}"
            ),
            hex_preview: format_hex_dump(&payload, base_address, 256),
        },
        payload,
    })
}

/// Generates a valid Motorola S-Record (`.mot`/`.srec`) sample firmware image for testing the flasher.
pub fn generate_sample_srec(base_address: u64, size_bytes: usize, header: &str) -> String {
    let mut out = String::new();
    // S0 header
    let hdr_bytes = header.as_bytes();
    out.push_str(&encode_srec_line('0', 2, 0, hdr_bytes));

    let payload: Vec<u8> = (0..size_bytes)
        .map(|i| {
            let b = ((i.wrapping_mul(73)).wrapping_add(0x42)) & 0xFF;
            b as u8
        })
        .collect();

    for (chunk_idx, chunk) in payload.chunks(16).enumerate() {
        let addr = base_address + (chunk_idx as u64) * 16;
        out.push_str(&encode_srec_line('3', 4, addr, chunk));
    }
    // S7 termination with entry point = base_address
    out.push_str(&encode_srec_line('7', 4, base_address, &[]));
    out
}

fn encode_srec_line(rec_type: char, addr_len: usize, addr: u64, data: &[u8]) -> String {
    let count = (addr_len + data.len() + 1) as u8;
    let mut bytes = Vec::with_capacity(1 + addr_len + data.len());
    bytes.push(count);
    for shift in (0..addr_len).rev() {
        bytes.push(((addr >> (shift * 8)) & 0xFF) as u8);
    }
    bytes.extend_from_slice(data);
    let sum = bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    let cksum = !sum;

    let mut line = format!("S{rec_type}");
    for b in bytes {
        let _ = write!(line, "{b:02X}");
    }
    let _ = writeln!(line, "{cksum:02X}");
    line
}

/// In-memory virtual Renesas Flash bank used in Simulator mode so erase, write, verify,
/// blank-check, and readback behave identically to physical hardware.
#[derive(Default)]
pub struct VirtualFlashStore {
    banks: HashMap<(usize, u32), Vec<u8>>,
}

impl VirtualFlashStore {
    const DEFAULT_SIZE: usize = 2 * 1024 * 1024; // 2 MiB virtual NOR/code flash

    fn bank_mut(&mut self, slot: usize, bank: u32, min_end: usize) -> &mut Vec<u8> {
        let entry = self
            .banks
            .entry((slot, bank))
            .or_insert_with(|| vec![0xFFu8; Self::DEFAULT_SIZE]);
        if min_end > entry.len() {
            entry.resize(min_end, 0xFF);
        }
        entry
    }

    pub fn erase_range(&mut self, slot: usize, bank: u32, offset: usize, len: usize) {
        let buf = self.bank_mut(slot, bank, offset + len);
        for b in &mut buf[offset..offset + len] {
            *b = 0xFF;
        }
    }

    pub fn erase_full(&mut self, slot: usize, bank: u32) {
        let buf = self.bank_mut(slot, bank, Self::DEFAULT_SIZE);
        buf.fill(0xFF);
    }

    pub fn write(&mut self, slot: usize, bank: u32, offset: usize, data: &[u8]) {
        let buf = self.bank_mut(slot, bank, offset + data.len());
        buf[offset..offset + data.len()].copy_from_slice(data);
    }

    pub fn read(&mut self, slot: usize, bank: u32, offset: usize, len: usize) -> Vec<u8> {
        let buf = self.bank_mut(slot, bank, offset + len);
        buf[offset..offset + len].to_vec()
    }

    pub fn is_blank(
        &mut self,
        slot: usize,
        bank: u32,
        offset: usize,
        len: usize,
    ) -> (bool, Option<usize>) {
        let buf = self.bank_mut(slot, bank, offset + len);
        for (i, &b) in buf[offset..offset + len].iter().enumerate() {
            if b != 0xFF {
                return (false, Some(offset + i));
            }
        }
        (true, None)
    }
}

fn build_openocd_flash_args(
    dev: &UsbDeviceInfo,
    probe_cfg: &ProbeConfig,
    job: &FlashJobConfig,
    cmds: &[String],
) -> Result<Vec<String>, String> {
    let iface = probe_cfg
        .jtag_custom_cfg
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| openocd_interface_for(dev))
        .ok_or_else(|| {
            format!(
                "No OpenOCD interface config mapped for {} ({}). Set a custom interface cfg.",
                dev.probe_label,
                dev.vid_pid()
            )
        })?;

    let target_cfg = job
        .target_cfg_override
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            probe_cfg
                .jtag_target_cfg
                .as_deref()
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| job.preset.default_target_cfg());

    let mut args = vec!["-f".into(), iface.into()];
    if !dev.serial.trim().is_empty() {
        args.push("-c".into());
        args.push(format!("adapter serial {}", dev.serial.trim()));
    }
    args.push("-c".into());
    args.push(format!(
        "transport select {}",
        probe_cfg.jtag_transport.openocd_name()
    ));
    if let Some(tcfg) = target_cfg {
        args.push("-f".into());
        args.push(tcfg.into());
    }
    args.push("-c".into());
    args.push(format!("adapter speed {}", probe_cfg.jtag_tck_khz));
    for c in cmds {
        args.push("-c".into());
        args.push(c.clone());
    }
    Ok(args)
}

/// Base `min_secs` (default 60 s) plus one second per 16 KiB, capped at `max_secs` (default 30 min).
fn flash_timeout(bytes: usize, config: &ProbeConfig) -> Duration {
    let min_secs = config.flash_timeout_min_secs.clamp(10, 1_800);
    let max_secs = config.flash_timeout_max_secs.max(min_secs).min(3_600);
    let extra = (bytes / (16 * 1024)) as u64;
    let base = if min_secs > 0 {
        Duration::from_secs(min_secs)
    } else {
        OPENOCD_FLASH_TIMEOUT
    };
    (base + Duration::from_secs(extra)).min(Duration::from_secs(max_secs))
}

fn run_openocd_flash_process(args: &[String], timeout: Duration) -> (bool, bool, String, u64) {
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
            "Failed to spawn openocd. Install with `sudo apt install openocd`.".into(),
            start.elapsed().as_millis() as u64,
        );
    };

    // Drain both pipes concurrently: a chatty OpenOCD fills the 64 KiB pipe buffer
    // and blocks forever if nobody reads until exit, which looked like a timeout.
    let out_reader = child.stdout.take().map(|mut s| {
        thread::spawn(move || {
            let mut buf = String::new();
            let _ = s.read_to_string(&mut buf);
            buf
        })
    });
    let err_reader = child.stderr.take().map(|mut s| {
        thread::spawn(move || {
            let mut buf = String::new();
            let _ = s.read_to_string(&mut buf);
            buf
        })
    });

    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(30));
            }
            Err(_) => break None,
        }
    };

    let out = out_reader.and_then(|h| h.join().ok()).unwrap_or_default();
    let err = err_reader.and_then(|h| h.join().ok()).unwrap_or_default();
    let duration_ms = start.elapsed().as_millis() as u64;
    let combined = format!("{out}\n{err}").trim().to_string();
    (
        !timed_out && status.map(|s| s.success()).unwrap_or(false),
        timed_out,
        combined,
        duration_ms,
    )
}

/// A verify only counts as passed when OpenOCD prints "verified N bytes" and no
/// binary-compare `diff N address ...` lines. "checksum mismatch - attempting binary
/// compare" alone is NOT a failure: OpenOCD falls back to a byte compare on targets
/// without a working on-chip CRC algorithm.
fn openocd_log_confirms_verify(log: &str) -> bool {
    let l = log.to_ascii_lowercase();
    let has_diff_line = l.lines().any(|line| {
        let t = line.trim_start();
        t.starts_with("diff ") && t[5..].starts_with(|c: char| c.is_ascii_digit())
    });
    l.contains("verified ") && !has_diff_line && !l.contains("checksum failed")
}

fn virtual_offset(base_address: u64, preset: RenesasFlashPreset) -> usize {
    let preset_base = preset.default_base_addr();
    let rel = base_address.saturating_sub(preset_base);
    (rel as usize).min(16 * 1024 * 1024)
}

fn throughput(bytes: usize, duration_ms: u64) -> f64 {
    if bytes == 0 {
        return 0.0;
    }
    let secs = (duration_ms.max(1) as f64) / 1000.0;
    (bytes as f64 / 1024.0) / secs
}

fn escape_tcl_path(path: &Path) -> String {
    path.display()
        .to_string()
        .replace('\\', "\\\\")
        .replace(' ', "\\ ")
}

/// Executes a Renesas JTAG/SWD flash operation (Erase, Blank Check, Write+Verify, Verify, Readback)
/// either via live OpenOCD against the selected JTAG probe slot or via the VirtualFlashStore simulator.
#[allow(clippy::too_many_arguments)]
pub fn execute_flash_operation(
    op: FlashOpKind,
    slot_index: usize,
    usb_dev: Option<&UsbDeviceInfo>,
    probe_cfg: &ProbeConfig,
    job: &FlashJobConfig,
    image_path: Option<&Path>,
    output_path: Option<&Path>,
    simulated: bool,
    virtual_flash: &mut VirtualFlashStore,
) -> FlashOpResult {
    let start = Instant::now();
    let mut steps = Vec::new();

    if op == FlashOpKind::Inspect {
        let Some(p) = image_path else {
            return err_result(
                op,
                simulated,
                slot_index,
                job.base_address,
                "Select a firmware image file first.",
                steps,
            );
        };
        return match inspect_firmware_file(p, job.base_address) {
            Ok(parsed) => {
                steps.push(format!("Detected format: {}", parsed.info.format.label()));
                steps.push(format!(
                    "Range: 0x{:08X} – 0x{:08X} ({} bytes)",
                    parsed.info.base_address, parsed.info.end_address, parsed.info.payload_bytes
                ));
                steps.push(format!("CRC-32:  0x{:08X}", parsed.info.crc32));
                steps.push(format!("SHA-256: {}", parsed.info.sha256));
                let ms = start.elapsed().as_millis().max(1) as u64;
                FlashOpResult {
                    op,
                    ok: true,
                    simulated,
                    slot_index,
                    summary: format!(
                        "Valid {} ({} B) | CRC32 0x{:08X}",
                        parsed.info.format.label(),
                        parsed.info.payload_bytes,
                        parsed.info.crc32
                    ),
                    bytes_processed: parsed.info.payload_bytes,
                    duration_ms: ms,
                    throughput_kbps: throughput(parsed.info.payload_bytes, ms),
                    base_address: parsed.info.base_address,
                    expected_crc32: Some(parsed.info.crc32),
                    target_crc32: None,
                    expected_sha256: Some(parsed.info.sha256.clone()),
                    target_sha256: None,
                    verify_diff: None,
                    hex_preview: Some(parsed.info.hex_preview.clone()),
                    image_info: Some(parsed.info),
                    steps,
                    raw_log: "Image parsed and checksummed locally.".into(),
                    completed_at: Utc::now(),
                }
            }
            Err(e) => err_result(op, simulated, slot_index, job.base_address, &e, steps),
        };
    }

    if simulated {
        return execute_simulated_flash(
            op,
            slot_index,
            probe_cfg,
            job,
            image_path,
            output_path,
            virtual_flash,
        );
    }

    // === LIVE HARDWARE EXECUTION VIA OPENOCD ===
    let Some(dev) = usb_dev else {
        return err_result(
            op,
            false,
            slot_index,
            job.base_address,
            "No physical JTAG/SWD probe attached on this slot. Connect hardware or switch to a Simulator mode to test flashing.",
            steps,
        );
    };

    match op {
        FlashOpKind::Erase => {
            let erase_cmd = if job.full_bank_erase {
                format!("flash erase_sector {} 0 last", job.bank)
            } else {
                format!(
                    "flash erase_address pad 0x{:08x} {}",
                    job.base_address, job.length
                )
            };
            steps.push(format!("Probe: {} ({})", dev.probe_label, dev.vid_pid()));
            steps.push(format!("OpenOCD command: {erase_cmd}"));
            let cmds = vec![
                "init".into(),
                "reset halt".into(),
                format!("flash probe {}", job.bank),
                erase_cmd,
                format!("flash erase_check {}", job.bank),
                "shutdown".into(),
            ];
            let args = match build_openocd_flash_args(dev, probe_cfg, job, &cmds) {
                Ok(a) => a,
                Err(e) => return err_result(op, false, slot_index, job.base_address, &e, steps),
            };
            let (ok, timed_out, combined, ms) = run_openocd_flash_process(
                &args,
                flash_timeout(
                    if job.full_bank_erase {
                        16 * 1024 * 1024
                    } else {
                        job.length
                    },
                    probe_cfg,
                ),
            );
            let summary = if timed_out {
                format!("OpenOCD erase timed out after {ms} ms")
            } else if ok {
                format!(
                    "Erased {} on bank {} ({ms} ms)",
                    if job.full_bank_erase {
                        "full bank".into()
                    } else {
                        format!("{} B @ 0x{:08X}", job.length, job.base_address)
                    },
                    job.bank
                )
            } else {
                "OpenOCD flash erase failed — inspect log below".into()
            };
            FlashOpResult {
                op,
                ok,
                simulated: false,
                slot_index,
                summary,
                bytes_processed: if job.full_bank_erase { 0 } else { job.length },
                duration_ms: ms,
                throughput_kbps: throughput(job.length, ms),
                base_address: job.base_address,
                expected_crc32: None,
                target_crc32: None,
                expected_sha256: None,
                target_sha256: None,
                verify_diff: None,
                image_info: None,
                hex_preview: None,
                steps,
                raw_log: combined,
                completed_at: Utc::now(),
            }
        }
        FlashOpKind::BlankCheck => {
            steps.push(format!("Running flash erase_check on bank {}", job.bank));
            let cmds = vec![
                "init".into(),
                "reset halt".into(),
                format!("flash probe {}", job.bank),
                format!("flash erase_check {}", job.bank),
                "shutdown".into(),
            ];
            let args = match build_openocd_flash_args(dev, probe_cfg, job, &cmds) {
                Ok(a) => a,
                Err(e) => return err_result(op, false, slot_index, job.base_address, &e, steps),
            };
            let (ok, timed_out, combined, ms) =
                run_openocd_flash_process(&args, flash_timeout(job.length, probe_cfg));
            let all_erased = ok && !combined.to_ascii_lowercase().contains("not erased");
            FlashOpResult {
                op,
                ok: all_erased,
                simulated: false,
                slot_index,
                summary: if timed_out {
                    "Blank check timed out".into()
                } else if all_erased {
                    format!("Bank {} blank check PASSED (all sectors 0xFF)", job.bank)
                } else {
                    format!("Bank {} contains programmed sectors (not blank)", job.bank)
                },
                bytes_processed: job.length,
                duration_ms: ms,
                throughput_kbps: throughput(job.length, ms),
                base_address: job.base_address,
                expected_crc32: None,
                target_crc32: None,
                expected_sha256: None,
                target_sha256: None,
                verify_diff: None,
                image_info: None,
                hex_preview: None,
                steps,
                raw_log: combined,
                completed_at: Utc::now(),
            }
        }
        FlashOpKind::Write | FlashOpKind::Verify => {
            let Some(p) = image_path else {
                return err_result(
                    op,
                    false,
                    slot_index,
                    job.base_address,
                    "Select a firmware image file first.",
                    steps,
                );
            };
            let parsed = match inspect_firmware_file(p, job.base_address) {
                Ok(i) => i,
                Err(e) => return err_result(op, false, slot_index, job.base_address, &e, steps),
            };
            let fmt = parsed.info.format.openocd_format();
            // OpenOCD has no native UF2 reader, so stage the flattened payload in a private temp .bin.
            let staged_bin = if parsed.info.format == FirmwareFormat::Uf2 {
                let tmp = unique_runtime_temp_path("sigprobe-uf2", "bin");
                if let Err(e) = fs::write(&tmp, &parsed.payload) {
                    return err_result(
                        op,
                        false,
                        slot_index,
                        parsed.info.base_address,
                        &format!("Failed to stage UF2 payload as temp binary: {e}"),
                        steps,
                    );
                }
                Some(tmp)
            } else {
                None
            };
            let target_path = staged_bin.as_deref().unwrap_or(p);
            let esc_path = escape_tcl_path(target_path);
            let offset_arg = if matches!(
                parsed.info.format,
                FirmwareFormat::RawBinary | FirmwareFormat::Uf2
            ) {
                format!(" 0x{:08x}", parsed.info.base_address)
            } else {
                String::new()
            };

            let mut cmds = vec![
                "init".into(),
                "reset halt".into(),
                format!("flash probe {}", job.bank),
            ];
            steps.push(format!(
                "Image: {} ({} B, CRC32 0x{:08X})",
                parsed.info.format.label(),
                parsed.info.payload_bytes,
                parsed.info.crc32
            ));

            if op == FlashOpKind::Write {
                if job.full_bank_erase {
                    cmds.push(format!("flash erase_sector {} 0 last", job.bank));
                    steps.push(format!("Full bank {} erase scheduled", job.bank));
                }
                let erase_kw = if job.erase_before_write && !job.full_bank_erase {
                    "erase "
                } else {
                    ""
                };
                cmds.push(format!(
                    "flash write_image {erase_kw}{esc_path}{offset_arg} {fmt}"
                ));
                steps.push(format!(
                    "Programming image @ 0x{:08X}",
                    parsed.info.base_address
                ));
            }
            if op == FlashOpKind::Verify || job.verify_after_write {
                cmds.push(format!(
                    "verify_image_checksum {esc_path}{offset_arg} {fmt}"
                ));
                cmds.push(format!("verify_image {esc_path}{offset_arg} {fmt}"));
                steps.push("Hardware CRC checksum + byte-by-byte verification scheduled".into());
            }
            if op == FlashOpKind::Write && job.reset_after_flash {
                cmds.push("reset run".into());
                steps.push("Target reset & run scheduled".into());
            }
            cmds.push("shutdown".into());

            let args = match build_openocd_flash_args(dev, probe_cfg, job, &cmds) {
                Ok(a) => a,
                Err(e) => {
                    if let Some(tmp) = staged_bin {
                        let _ = fs::remove_file(tmp);
                    }
                    return err_result(op, false, slot_index, parsed.info.base_address, &e, steps);
                }
            };
            let (proc_ok, timed_out, combined, ms) = run_openocd_flash_process(
                &args,
                flash_timeout(parsed.info.payload_bytes, probe_cfg),
            );
            if let Some(tmp) = staged_bin {
                let _ = fs::remove_file(tmp);
            }
            let wants_verify = op == FlashOpKind::Verify || job.verify_after_write;
            let ok = proc_ok && (!wants_verify || openocd_log_confirms_verify(&combined));
            let summary = if timed_out {
                format!("OpenOCD operation timed out after {ms} ms")
            } else if ok {
                format!(
                    "{} PASSED ({} B @ 0x{:08X}, CRC32 0x{:08X}, {:.1} KB/s)",
                    op.label(),
                    parsed.info.payload_bytes,
                    parsed.info.base_address,
                    parsed.info.crc32,
                    throughput(parsed.info.payload_bytes, ms)
                )
            } else {
                format!("{} FAILED — see OpenOCD transcript", op.label())
            };
            FlashOpResult {
                op,
                ok,
                simulated: false,
                slot_index,
                summary,
                bytes_processed: parsed.info.payload_bytes,
                duration_ms: ms,
                throughput_kbps: throughput(parsed.info.payload_bytes, ms),
                base_address: parsed.info.base_address,
                expected_crc32: Some(parsed.info.crc32),
                target_crc32: if ok && wants_verify {
                    Some(parsed.info.crc32)
                } else {
                    None
                },
                expected_sha256: Some(parsed.info.sha256.clone()),
                target_sha256: if ok && wants_verify {
                    Some(parsed.info.sha256.clone())
                } else {
                    None
                },
                verify_diff: None,
                hex_preview: Some(parsed.info.hex_preview.clone()),
                image_info: Some(parsed.info),
                steps,
                raw_log: combined,
                completed_at: Utc::now(),
            }
        }
        FlashOpKind::Readback => {
            let out_file: PathBuf = output_path.map(Path::to_path_buf).unwrap_or_else(|| {
                unique_runtime_temp_path(
                    &format!("sigprobe-dump-0x{:08x}", job.base_address),
                    "bin",
                )
            });
            let esc_out = escape_tcl_path(&out_file);
            steps.push(format!(
                "Dumping {} B from 0x{:08X} -> {}",
                job.length,
                job.base_address,
                out_file.display()
            ));
            let cmds = vec![
                "init".into(),
                "reset halt".into(),
                format!(
                    "dump_image {esc_out} 0x{:08x} {}",
                    job.base_address, job.length
                ),
                "shutdown".into(),
            ];
            let args = match build_openocd_flash_args(dev, probe_cfg, job, &cmds) {
                Ok(a) => a,
                Err(e) => return err_result(op, false, slot_index, job.base_address, &e, steps),
            };
            let (ok, timed_out, combined, ms) =
                run_openocd_flash_process(&args, flash_timeout(job.length, probe_cfg));
            let read_bytes = if ok { fs::read(&out_file).ok() } else { None };
            let (target_crc, target_sha, preview, count) = match read_bytes {
                Some(ref data) => (
                    Some(crc32_ieee(data)),
                    Some(sha256_hex(data)),
                    Some(format_hex_dump(data, job.base_address, 256)),
                    data.len(),
                ),
                None => (None, None, None, 0),
            };
            FlashOpResult {
                op,
                ok: ok && target_crc.is_some(),
                simulated: false,
                slot_index,
                summary: if timed_out {
                    "Flash readback timed out".into()
                } else if let Some(crc) = target_crc {
                    format!(
                        "Readback {count} B @ 0x{:08X} -> {} | CRC32 0x{crc:08X}",
                        job.base_address,
                        out_file.display()
                    )
                } else {
                    "OpenOCD dump_image failed".into()
                },
                bytes_processed: count,
                duration_ms: ms,
                throughput_kbps: throughput(count, ms),
                base_address: job.base_address,
                expected_crc32: None,
                target_crc32: target_crc,
                expected_sha256: None,
                target_sha256: target_sha,
                verify_diff: None,
                image_info: None,
                hex_preview: preview,
                steps,
                raw_log: combined,
                completed_at: Utc::now(),
            }
        }
        FlashOpKind::Inspect => unreachable!(),
    }
}

fn execute_simulated_flash(
    op: FlashOpKind,
    slot_index: usize,
    probe_cfg: &ProbeConfig,
    job: &FlashJobConfig,
    image_path: Option<&Path>,
    output_path: Option<&Path>,
    vflash: &mut VirtualFlashStore,
) -> FlashOpResult {
    let start = Instant::now();
    let mut steps = Vec::new();
    let mut log = String::new();
    let _ = writeln!(
        log,
        "[sim openocd] Slot #{} | {} | {} @ {} kHz | Bank {}",
        slot_index + 1,
        job.preset.label(),
        probe_cfg.jtag_transport.label(),
        probe_cfg.jtag_tck_khz,
        job.bank
    );

    match op {
        FlashOpKind::Erase => {
            let off = virtual_offset(job.base_address, job.preset);
            let bytes = if job.full_bank_erase {
                vflash.erase_full(slot_index, job.bank);
                VirtualFlashStore::DEFAULT_SIZE
            } else {
                vflash.erase_range(slot_index, job.bank, off, job.length);
                job.length
            };
            steps.push("1. Halted Renesas target CPU (`reset halt`)".into());
            steps.push(format!(
                "2. Erased {} (filled with 0xFF) on flash bank {}",
                if job.full_bank_erase {
                    "entire 2 MiB bank".into()
                } else {
                    format!("{bytes} bytes @ 0x{:08X}", job.base_address)
                },
                job.bank
            ));
            steps.push("3. Hardware blank check confirmed all erased cells = 0xFF".into());
            let _ = writeln!(
                log,
                "erased {bytes} bytes in virtual Renesas flash bank {}",
                job.bank
            );
            let ms = start.elapsed().as_millis().max(12) as u64;
            FlashOpResult {
                op,
                ok: true,
                simulated: true,
                slot_index,
                summary: format!(
                    "Erased {} on bank {} (all cells 0xFF) [sim]",
                    if job.full_bank_erase {
                        "full 2 MiB bank".into()
                    } else {
                        format!("{bytes} B @ 0x{:08X}", job.base_address)
                    },
                    job.bank
                ),
                bytes_processed: bytes,
                duration_ms: ms,
                throughput_kbps: throughput(bytes, ms),
                base_address: job.base_address,
                expected_crc32: None,
                target_crc32: None,
                expected_sha256: None,
                target_sha256: None,
                verify_diff: None,
                image_info: None,
                hex_preview: Some(format_hex_dump(
                    &vec![0xFFu8; bytes.min(128)],
                    job.base_address,
                    128,
                )),
                steps,
                raw_log: log,
                completed_at: Utc::now(),
            }
        }
        FlashOpKind::BlankCheck => {
            let off = virtual_offset(job.base_address, job.preset);
            let (blank, first_non_ff) = vflash.is_blank(slot_index, job.bank, off, job.length);
            steps.push(format!(
                "Scanned {} bytes @ 0x{:08X} on bank {}",
                job.length, job.base_address, job.bank
            ));
            if blank {
                steps.push("Result: 100% blank (all bytes == 0xFF)".into());
                let _ = writeln!(
                    log,
                    "flash erase_check {}: all sectors erased (0xFF)",
                    job.bank
                );
            } else if let Some(pos) = first_non_ff {
                let addr = job.preset.default_base_addr() + pos as u64;
                steps.push(format!(
                    "Result: NOT BLANK — first programmed byte at 0x{addr:08X}"
                ));
                let _ = writeln!(log, "sector NOT erased at 0x{addr:08X}");
            }
            let ms = start.elapsed().as_millis().max(6) as u64;
            FlashOpResult {
                op,
                ok: blank,
                simulated: true,
                slot_index,
                summary: if blank {
                    format!(
                        "Blank check PASSED: {} B @ 0x{:08X} is 100% 0xFF [sim]",
                        job.length, job.base_address
                    )
                } else {
                    format!(
                        "Blank check FAILED: non-0xFF data found at 0x{:08X} [sim]",
                        job.preset.default_base_addr() + first_non_ff.unwrap_or(0) as u64
                    )
                },
                bytes_processed: job.length,
                duration_ms: ms,
                throughput_kbps: throughput(job.length, ms),
                base_address: job.base_address,
                expected_crc32: None,
                target_crc32: None,
                expected_sha256: None,
                target_sha256: None,
                verify_diff: None,
                image_info: None,
                hex_preview: Some(format_hex_dump(
                    &vflash.read(slot_index, job.bank, off, job.length.min(128)),
                    job.base_address,
                    128,
                )),
                steps,
                raw_log: log,
                completed_at: Utc::now(),
            }
        }
        FlashOpKind::Write => {
            let Some(p) = image_path else {
                return err_result(
                    op,
                    true,
                    slot_index,
                    job.base_address,
                    "Select or generate a firmware image file first.",
                    steps,
                );
            };
            let parsed = match inspect_firmware_file(p, job.base_address) {
                Ok(i) => i,
                Err(e) => return err_result(op, true, slot_index, job.base_address, &e, steps),
            };
            let off = virtual_offset(parsed.info.base_address, job.preset);

            steps.push(format!(
                "1. Parsed {} ({} B, CRC32 0x{:08X})",
                parsed.info.format.label(),
                parsed.info.payload_bytes,
                parsed.info.crc32
            ));
            if job.full_bank_erase {
                vflash.erase_full(slot_index, job.bank);
                steps.push(format!("2. Full erase on bank {} complete", job.bank));
            } else if job.erase_before_write {
                let sector = job.preset.default_sector_size() as usize;
                let aligned = parsed.payload.len().div_ceil(sector) * sector;
                vflash.erase_range(slot_index, job.bank, off, aligned);
                steps.push(format!(
                    "2. Sector-aligned erase ({aligned} B @ 0x{:08X}) complete",
                    parsed.info.base_address
                ));
            }

            vflash.write(slot_index, job.bank, off, &parsed.payload);
            steps.push(format!(
                "3. Programmed {} B to 0x{:08X} – 0x{:08X}",
                parsed.payload.len(),
                parsed.info.base_address,
                parsed.info.end_address
            ));

            let mut verify_diff = None;
            let mut ok = true;
            if job.verify_after_write {
                let rb = vflash.read(slot_index, job.bank, off, parsed.payload.len());
                let diff = verify_buffers(&parsed.payload, &rb, parsed.info.base_address);
                ok = diff.passed;
                steps.push(format!(
                    "4. Readback Verify {}: CRC32 0x{:08X} | SHA-256 {}",
                    if diff.passed { "PASSED" } else { "FAILED" },
                    diff.actual_crc32,
                    diff.actual_sha256
                ));
                verify_diff = Some(diff);
            }
            if job.reset_after_flash {
                steps.push("5. Target reset & run (`reset run`)".into());
            }

            let ms = start.elapsed().as_millis().max(18) as u64;
            let kbps = throughput(parsed.payload.len(), ms);
            if job.verify_after_write {
                let _ = writeln!(
                    log,
                    "wrote {} bytes from {} at 0x{:08x} ({:.1} KiB/s)\nverified CRC32=0x{:08X} SHA256={}",
                    parsed.payload.len(),
                    p.display(),
                    parsed.info.base_address,
                    kbps,
                    parsed.info.crc32,
                    parsed.info.sha256
                );
            } else {
                let _ = writeln!(
                    log,
                    "wrote {} bytes from {} at 0x{:08x} ({:.1} KiB/s)",
                    parsed.payload.len(),
                    p.display(),
                    parsed.info.base_address,
                    kbps
                );
            }

            let verb = if job.verify_after_write {
                "Flashed & verified"
            } else {
                "Flashed"
            };
            FlashOpResult {
                op,
                ok,
                simulated: true,
                slot_index,
                summary: format!(
                    "{verb} {} B @ 0x{:08X} | CRC32 0x{:08X} ({kbps:.1} KB/s) [sim]",
                    parsed.payload.len(),
                    parsed.info.base_address,
                    parsed.info.crc32
                ),
                bytes_processed: parsed.payload.len(),
                duration_ms: ms,
                throughput_kbps: kbps,
                base_address: parsed.info.base_address,
                expected_crc32: Some(parsed.info.crc32),
                target_crc32: verify_diff.as_ref().map(|d| d.actual_crc32),
                expected_sha256: Some(parsed.info.sha256.clone()),
                target_sha256: verify_diff.as_ref().map(|d| d.actual_sha256.clone()),
                verify_diff,
                hex_preview: Some(parsed.info.hex_preview.clone()),
                image_info: Some(parsed.info),
                steps,
                raw_log: log,
                completed_at: Utc::now(),
            }
        }
        FlashOpKind::Verify => {
            let Some(p) = image_path else {
                return err_result(
                    op,
                    true,
                    slot_index,
                    job.base_address,
                    "Select a firmware image file to verify against target flash.",
                    steps,
                );
            };
            let parsed = match inspect_firmware_file(p, job.base_address) {
                Ok(i) => i,
                Err(e) => return err_result(op, true, slot_index, job.base_address, &e, steps),
            };
            let off = virtual_offset(parsed.info.base_address, job.preset);
            let rb = vflash.read(slot_index, job.bank, off, parsed.payload.len());
            let diff = verify_buffers(&parsed.payload, &rb, parsed.info.base_address);
            let ms = start.elapsed().as_millis().max(10) as u64;

            steps.push(format!(
                "Expected CRC32 0x{:08X} vs Target CRC32 0x{:08X}",
                diff.expected_crc32, diff.actual_crc32
            ));
            if diff.passed {
                steps.push(format!("All {} bytes matched 100%", diff.total_bytes));
            } else {
                steps.push(format!(
                    "{} mismatched byte(s); first mismatch @ 0x{:08X} (exp 0x{:02X}, got {})",
                    diff.mismatched_bytes,
                    diff.first_mismatch_addr.unwrap_or(parsed.info.base_address),
                    diff.first_expected.unwrap_or(0),
                    diff.first_actual
                        .map(|b| format!("0x{b:02X}"))
                        .unwrap_or_else(|| "EOF".into())
                ));
            }

            let _ = writeln!(
                log,
                "verify_image {} @ 0x{:08x}: {} (matched {}/{})",
                p.display(),
                parsed.info.base_address,
                if diff.passed { "PASSED" } else { "MISMATCH" },
                diff.matched_bytes,
                diff.total_bytes
            );

            let ok = diff.passed;
            let summary = if ok {
                format!(
                    "Verify PASSED: {}/{} B match | CRC32 0x{:08X} [sim]",
                    diff.matched_bytes, diff.total_bytes, diff.actual_crc32
                )
            } else {
                format!(
                    "Verify FAILED: {} mismatch(es), first @ 0x{:08X} (exp 0x{:02X} != target 0x{:02X}) [sim]",
                    diff.mismatched_bytes,
                    diff.first_mismatch_addr.unwrap_or(parsed.info.base_address),
                    diff.first_expected.unwrap_or(0),
                    diff.first_actual.unwrap_or(0xFF)
                )
            };

            FlashOpResult {
                op,
                ok,
                simulated: true,
                slot_index,
                summary,
                bytes_processed: diff.total_bytes,
                duration_ms: ms,
                throughput_kbps: throughput(diff.total_bytes, ms),
                base_address: parsed.info.base_address,
                expected_crc32: Some(diff.expected_crc32),
                target_crc32: Some(diff.actual_crc32),
                expected_sha256: Some(diff.expected_sha256.clone()),
                target_sha256: Some(diff.actual_sha256.clone()),
                verify_diff: Some(diff),
                hex_preview: Some(format_hex_dump(&rb, parsed.info.base_address, 256)),
                image_info: Some(parsed.info),
                steps,
                raw_log: log,
                completed_at: Utc::now(),
            }
        }
        FlashOpKind::Readback => {
            let off = virtual_offset(job.base_address, job.preset);
            let data = vflash.read(slot_index, job.bank, off, job.length);
            if let Some(out_p) = output_path
                && let Err(e) = fs::write(out_p, &data)
            {
                return err_result(
                    op,
                    true,
                    slot_index,
                    job.base_address,
                    &format!("Failed to write dump to {}: {e}", out_p.display()),
                    steps,
                );
            }
            let crc = crc32_ieee(&data);
            let sha = sha256_hex(&data);
            let ms = start.elapsed().as_millis().max(9) as u64;
            steps.push(format!(
                "Read {} B from bank {} @ 0x{:08X}",
                data.len(),
                job.bank,
                job.base_address
            ));
            steps.push(format!(
                "Readback CRC-32: 0x{crc:08X} | SHA-256: {}…",
                &sha[..16]
            ));
            if let Some(out_p) = output_path {
                steps.push(format!("Saved binary dump -> {}", out_p.display()));
            }
            let _ = writeln!(
                log,
                "dump_image {} bytes CRC32=0x{crc:08X} SHA256={sha}",
                data.len()
            );
            FlashOpResult {
                op,
                ok: true,
                simulated: true,
                slot_index,
                summary: format!(
                    "Readback {} B @ 0x{:08X} | CRC32 0x{crc:08X} [sim]",
                    data.len(),
                    job.base_address
                ),
                bytes_processed: data.len(),
                duration_ms: ms,
                throughput_kbps: throughput(data.len(), ms),
                base_address: job.base_address,
                expected_crc32: None,
                target_crc32: Some(crc),
                expected_sha256: None,
                target_sha256: Some(sha),
                verify_diff: None,
                image_info: None,
                hex_preview: Some(format_hex_dump(&data, job.base_address, 256)),
                steps,
                raw_log: log,
                completed_at: Utc::now(),
            }
        }
        FlashOpKind::Inspect => unreachable!(),
    }
}

fn err_result(
    op: FlashOpKind,
    simulated: bool,
    slot_index: usize,
    base_address: u64,
    msg: &str,
    steps: Vec<String>,
) -> FlashOpResult {
    FlashOpResult {
        op,
        ok: false,
        simulated,
        slot_index,
        summary: msg.to_string(),
        bytes_processed: 0,
        duration_ms: 0,
        throughput_kbps: 0.0,
        base_address,
        expected_crc32: None,
        target_crc32: None,
        expected_sha256: None,
        target_sha256: None,
        verify_diff: None,
        image_info: None,
        hex_preview: None,
        steps,
        raw_log: msg.to_string(),
        completed_at: Utc::now(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_and_sha256_match_standard_test_vectors() {
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn parses_valid_intel_hex_with_extended_linear_address() {
        // Extended linear address 0x0800 -> 0x08000000, then 4 bytes [0xDE, 0xAD, 0xBE, 0xEF] at 0x0010, then EOF
        let ihex = "\
:020000040800F2
:04001000DEADBEEFB4
:00000001FF
";
        let parsed = parse_intel_hex("fw.hex", ihex.len(), ihex).expect("valid ihex");
        assert_eq!(parsed.info.format, FirmwareFormat::IntelHex);
        assert_eq!(parsed.info.base_address, 0x0800_0010);
        assert_eq!(parsed.payload, vec![0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(parsed.info.crc32, crc32_ieee(&[0xDE, 0xAD, 0xBE, 0xEF]));
    }

    #[test]
    fn rejects_corrupt_intel_hex_checksum() {
        let bad = ":04001000DEADBEEF00\n:00000001FF\n";
        let err = parse_intel_hex("bad.hex", bad.len(), bad).unwrap_err();
        assert!(err.contains("checksum"));
    }

    #[test]
    fn generates_and_parses_motorola_srec_round_trip() {
        let srec = generate_sample_srec(0x2000_0000, 128, "RENESAS-IPL");
        let parsed = parse_motorola_srec("ipl.mot", srec.len(), &srec).expect("valid srec");
        assert_eq!(parsed.info.format, FirmwareFormat::MotorolaSrec);
        assert_eq!(parsed.info.base_address, 0x2000_0000);
        assert_eq!(parsed.info.end_address, 0x2000_007F);
        assert_eq!(parsed.info.entry_point, Some(0x2000_0000));
        assert_eq!(parsed.payload.len(), 128);
        assert!(parsed.info.notes.contains("RENESAS-IPL"));

        // Corrupt a data byte in an S3 record
        let corrupt = srec.replacen("42", "43", 1);
        assert!(parse_motorola_srec("bad.mot", corrupt.len(), &corrupt).is_err());
    }

    #[test]
    fn parses_elf_header_metadata() {
        let mut elf = vec![0u8; 64];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2; // ELF64
        elf[5] = 1; // LE
        elf[18..20].copy_from_slice(&183u16.to_le_bytes()); // AArch64
        elf[24..32].copy_from_slice(&0xE630_0000u64.to_le_bytes());
        let parsed = parse_firmware_bytes("bl2.elf", &elf, 0).expect("elf");
        assert_eq!(parsed.info.format, FirmwareFormat::Elf);
        assert_eq!(parsed.info.entry_point, Some(0xE630_0000));
        assert!(parsed.info.notes.contains("AArch64"));
    }

    #[test]
    fn address_and_length_parsers_handle_suffixes_and_hex() {
        assert_eq!(parse_u64_addr("0xE630_0000").unwrap(), 0xE630_0000);
        assert_eq!(parse_u64_addr("0").unwrap(), 0);
        assert_eq!(parse_byte_length("64K").unwrap(), 65_536);
        assert_eq!(parse_byte_length("1MB").unwrap(), 1_048_576);
        assert_eq!(parse_byte_length("0x4000").unwrap(), 16_384);
        assert!(parse_byte_length("0").is_err());
    }

    #[test]
    fn verify_requires_explicit_openocd_confirmation() {
        assert!(openocd_log_confirms_verify(
            "verified 4096 bytes in 0.4s (10 KiB/s)"
        ));
        assert!(!openocd_log_confirms_verify("shutdown command invoked"));
        // CRC fallback to binary compare that then succeeds is a pass.
        assert!(openocd_log_confirms_verify(
            "checksum mismatch - attempting binary compare\nverified 8 bytes in 0.1s"
        ));
        assert!(!openocd_log_confirms_verify(
            "checksum mismatch - attempting binary compare\ndiff 0 address 0x00000010. Was 0xff instead of 0xde\nverified 8 bytes"
        ));
    }

    #[test]
    fn uf2_parse_and_cross_format_diff_and_hash_gates() {
        let mut block = [0u8; 512];
        block[0..4].copy_from_slice(&UF2_MAGIC_START0.to_le_bytes());
        block[4..8].copy_from_slice(&UF2_MAGIC_START1.to_le_bytes());
        block[8..12].copy_from_slice(&UF2_FLAG_FAMILY_ID_PRESENT.to_le_bytes());
        block[12..16].copy_from_slice(&0x1000_0000u32.to_le_bytes());
        block[16..20].copy_from_slice(&4u32.to_le_bytes());
        block[20..24].copy_from_slice(&0u32.to_le_bytes());
        block[24..28].copy_from_slice(&1u32.to_le_bytes());
        block[28..32].copy_from_slice(&0xE48B_FF56u32.to_le_bytes());
        block[32..36].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        block[508..512].copy_from_slice(&UF2_MAGIC_END.to_le_bytes());

        let parsed = parse_firmware_bytes("app.uf2", &block, 0).expect("valid uf2");
        assert_eq!(parsed.info.format, FirmwareFormat::Uf2);
        assert_eq!(parsed.info.base_address, 0x1000_0000);
        assert_eq!(parsed.payload, vec![0xDE, 0xAD, 0xBE, 0xEF]);
        assert!(parsed.info.notes.contains("0xE48BFF56"));
        assert!(
            check_expected_hashes(
                &parsed.info,
                Some(&format!("{:08X}", parsed.info.crc32)),
                Some(&parsed.info.sha256)
            )
            .is_ok()
        );
        assert!(check_expected_hashes(&parsed.info, Some("00000000"), None).is_err());

        // Bad magic must be rejected
        let mut bad = block;
        bad[508] ^= 0xFF;
        assert!(parse_uf2("bad.uf2", &bad).is_err());

        // Cross-format diff against matching vs altered raw binary
        let dir = std::env::temp_dir().join(format!("sigprobe-uf2-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let p_uf2 = dir.join("fw.uf2");
        let p_ok = dir.join("ok.bin");
        let p_bad = dir.join("bad.bin");
        fs::write(&p_uf2, block).unwrap();
        fs::write(&p_ok, [0xDE, 0xAD, 0xBE, 0xEF]).unwrap();
        fs::write(&p_bad, [0xDE, 0xAD, 0x00, 0xEF]).unwrap();
        assert!(diff_firmware_files(&p_uf2, &p_ok, 0).unwrap().2.passed);
        assert_eq!(
            diff_firmware_files(&p_uf2, &p_bad, 0)
                .unwrap()
                .2
                .mismatched_bytes,
            1
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn simulated_flash_full_lifecycle_blank_write_verify_readback_erase() {
        let dir = std::env::temp_dir().join(format!("sigprobe-flash-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let fw_path = dir.join("renesas_sample.mot");
        let dump_path = dir.join("readback.bin");
        fs::write(
            &fw_path,
            generate_sample_srec(0x0000_0000, 4096, "RCAR-TEST"),
        )
        .expect("write fw");

        let mut vflash = VirtualFlashStore::default();
        let probe_cfg = ProbeConfig::default();
        let job = FlashJobConfig {
            preset: RenesasFlashPreset::RCarQspiHyperFlash,
            bank: 0,
            base_address: 0x0000_0000,
            length: 4096,
            erase_before_write: true,
            full_bank_erase: false,
            verify_after_write: true,
            reset_after_flash: true,
            target_cfg_override: None,
        };

        // 1. Blank check passes on fresh virtual flash
        let r_blank = execute_flash_operation(
            FlashOpKind::BlankCheck,
            0,
            None,
            &probe_cfg,
            &job,
            None,
            None,
            true,
            &mut vflash,
        );
        assert!(r_blank.ok);

        // 2. Write + verify succeeds with matching CRC32 & SHA256
        let r_write = execute_flash_operation(
            FlashOpKind::Write,
            0,
            None,
            &probe_cfg,
            &job,
            Some(&fw_path),
            None,
            true,
            &mut vflash,
        );
        assert!(r_write.ok);
        assert_eq!(r_write.expected_crc32, r_write.target_crc32);
        assert_eq!(r_write.expected_sha256, r_write.target_sha256);

        // 3. Blank check now fails (flash contains firmware)
        let r_not_blank = execute_flash_operation(
            FlashOpKind::BlankCheck,
            0,
            None,
            &probe_cfg,
            &job,
            None,
            None,
            true,
            &mut vflash,
        );
        assert!(!r_not_blank.ok);

        // 4. Standalone Verify passes 100%
        let r_ver = execute_flash_operation(
            FlashOpKind::Verify,
            0,
            None,
            &probe_cfg,
            &job,
            Some(&fw_path),
            None,
            true,
            &mut vflash,
        );
        assert!(r_ver.ok);
        assert_eq!(r_ver.verify_diff.as_ref().unwrap().mismatched_bytes, 0);

        // 5. Readback dumps exact matching binary
        let r_read = execute_flash_operation(
            FlashOpKind::Readback,
            0,
            None,
            &probe_cfg,
            &job,
            None,
            Some(&dump_path),
            true,
            &mut vflash,
        );
        assert!(r_read.ok);
        assert_eq!(r_read.target_crc32, r_write.expected_crc32);
        assert_eq!(fs::read(&dump_path).unwrap().len(), 4096);

        // 6. Erase wipes range back to 0xFF -> Verify fails & Blank check passes again!
        let r_erase = execute_flash_operation(
            FlashOpKind::Erase,
            0,
            None,
            &probe_cfg,
            &job,
            None,
            None,
            true,
            &mut vflash,
        );
        assert!(r_erase.ok);

        let r_ver_after_erase = execute_flash_operation(
            FlashOpKind::Verify,
            0,
            None,
            &probe_cfg,
            &job,
            Some(&fw_path),
            None,
            true,
            &mut vflash,
        );
        assert!(!r_ver_after_erase.ok);
        assert!(r_ver_after_erase.verify_diff.unwrap().mismatched_bytes > 0);

        let r_blank2 = execute_flash_operation(
            FlashOpKind::BlankCheck,
            0,
            None,
            &probe_cfg,
            &job,
            None,
            None,
            true,
            &mut vflash,
        );
        assert!(r_blank2.ok);

        let _ = fs::remove_dir_all(&dir);
    }
}
