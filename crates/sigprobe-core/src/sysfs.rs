use crate::model::{CustomUsbRule, TargetKind, UsbDeviceInfo};
use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy)]
pub struct HardwareSignature {
    pub vid: u16,
    pub pid: Option<u16>,
    pub target: TargetKind,
    pub label: &'static str,
}

pub const HARDWARE_SIGNATURES: &[HardwareSignature] = &[
    // --- Total Phase (SPI / I2C / Protocol Analyzers) ---
    HardwareSignature {
        vid: 0x1679,
        pid: Some(0x2002),
        target: TargetKind::Cheetah,
        label: "Total Phase Cheetah SPI Host Adapter",
    },
    HardwareSignature {
        vid: 0x1679,
        pid: Some(0x2001),
        target: TargetKind::Cheetah,
        label: "Total Phase Beagle / Protocol Analyzer",
    },
    HardwareSignature {
        vid: 0x1679,
        pid: None,
        target: TargetKind::Cheetah,
        label: "Total Phase USB Adapter",
    },
    HardwareSignature {
        vid: 0x0403,
        pid: Some(0xe0d0),
        target: TargetKind::Cheetah,
        label: "Total Phase Aardvark / Legacy Adapter",
    },
    // --- Renesas Electronics (E1/E2/E2 Lite/E20/EZ-CUBE/Boot) ---
    HardwareSignature {
        vid: 0x045b,
        pid: Some(0x0232),
        target: TargetKind::Renesas,
        label: "Renesas E2 Lite",
    },
    HardwareSignature {
        vid: 0x045b,
        pid: Some(0x0233),
        target: TargetKind::Renesas,
        label: "Renesas E2 Emulator",
    },
    HardwareSignature {
        vid: 0x045b,
        pid: Some(0x0205),
        target: TargetKind::Renesas,
        label: "Renesas E1 Emulator",
    },
    HardwareSignature {
        vid: 0x045b,
        pid: Some(0x0212),
        target: TargetKind::Renesas,
        label: "Renesas E20 Emulator",
    },
    HardwareSignature {
        vid: 0x045b,
        pid: Some(0x0254),
        target: TargetKind::Renesas,
        label: "Renesas E2 / E2 Lite Emulator",
    },
    HardwareSignature {
        vid: 0x045b,
        pid: Some(0x82a0),
        target: TargetKind::Renesas,
        label: "Renesas EZ-CUBE / E1 Emulator",
    },
    HardwareSignature {
        vid: 0x045b,
        pid: Some(0x82a1),
        target: TargetKind::Renesas,
        label: "Renesas EZ-CUBE Emulator",
    },
    HardwareSignature {
        vid: 0x045b,
        pid: None,
        target: TargetKind::Renesas,
        label: "Renesas USB Target",
    },
    // --- SEGGER J-Link ---
    HardwareSignature {
        vid: 0x1366,
        pid: Some(0x0101),
        target: TargetKind::Jtag,
        label: "SEGGER J-Link Base / PLUS",
    },
    HardwareSignature {
        vid: 0x1366,
        pid: Some(0x1015),
        target: TargetKind::Jtag,
        label: "SEGGER J-Link OB / EDU",
    },
    HardwareSignature {
        vid: 0x1366,
        pid: Some(0x1020),
        target: TargetKind::Jtag,
        label: "SEGGER J-Link PRO / V11",
    },
    HardwareSignature {
        vid: 0x1366,
        pid: None,
        target: TargetKind::Jtag,
        label: "SEGGER J-Link",
    },
    // --- STMicroelectronics ST-LINK (V1 / V2 / V2-1 / V3) ---
    HardwareSignature {
        vid: 0x0483,
        pid: Some(0x3744),
        target: TargetKind::Jtag,
        label: "ST-LINK/V1",
    },
    HardwareSignature {
        vid: 0x0483,
        pid: Some(0x3748),
        target: TargetKind::Jtag,
        label: "ST-LINK/V2",
    },
    HardwareSignature {
        vid: 0x0483,
        pid: Some(0x374b),
        target: TargetKind::Jtag,
        label: "ST-LINK/V2-1",
    },
    HardwareSignature {
        vid: 0x0483,
        pid: Some(0x374d),
        target: TargetKind::Jtag,
        label: "ST-LINK/V3 Loader",
    },
    HardwareSignature {
        vid: 0x0483,
        pid: Some(0x374e),
        target: TargetKind::Jtag,
        label: "ST-LINK/V3",
    },
    HardwareSignature {
        vid: 0x0483,
        pid: Some(0x374f),
        target: TargetKind::Jtag,
        label: "ST-LINK/V3 Bridge",
    },
    HardwareSignature {
        vid: 0x0483,
        pid: Some(0x3752),
        target: TargetKind::Jtag,
        label: "ST-LINK/V2-1 (Alt)",
    },
    HardwareSignature {
        vid: 0x0483,
        pid: Some(0x3753),
        target: TargetKind::Jtag,
        label: "ST-LINK/V3SET",
    },
    HardwareSignature {
        vid: 0x0483,
        pid: Some(0x3754),
        target: TargetKind::Jtag,
        label: "ST-LINK/V3MINIE",
    },
    HardwareSignature {
        vid: 0x0483,
        pid: Some(0x3757),
        target: TargetKind::Jtag,
        label: "ST-LINK/V3PWR",
    },
    // --- ARM CMSIS-DAP / NXP / Raspberry Pi ---
    HardwareSignature {
        vid: 0x0d28,
        pid: Some(0x0204),
        target: TargetKind::Jtag,
        label: "ARM CMSIS-DAP / DAPLink",
    },
    HardwareSignature {
        vid: 0x1fc9,
        pid: Some(0x0143),
        target: TargetKind::Jtag,
        label: "NXP MCU-Link / Pro (CMSIS-DAP)",
    },
    HardwareSignature {
        vid: 0x1fc9,
        pid: Some(0x0090),
        target: TargetKind::Jtag,
        label: "NXP LPC-Link2",
    },
    HardwareSignature {
        vid: 0x2e8a,
        pid: Some(0x000c),
        target: TargetKind::Jtag,
        label: "Raspberry Pi Debug Probe",
    },
    // --- Texas Instruments ---
    HardwareSignature {
        vid: 0x0451,
        pid: Some(0xbef3),
        target: TargetKind::Jtag,
        label: "TI XDS110 Debug Probe",
    },
    HardwareSignature {
        vid: 0x1cbe,
        pid: Some(0x00fd),
        target: TargetKind::Jtag,
        label: "TI Stellaris / Tiva ICDI",
    },
    // --- Espressif / WCH / Microchip / Atmel ---
    HardwareSignature {
        vid: 0x303a,
        pid: Some(0x1001),
        target: TargetKind::Jtag,
        label: "Espressif USB-JTAG / Serial Debug",
    },
    HardwareSignature {
        vid: 0x1a86,
        pid: Some(0x8010),
        target: TargetKind::Jtag,
        label: "WCH-LinkE (RISC-V)",
    },
    HardwareSignature {
        vid: 0x1a86,
        pid: Some(0x8012),
        target: TargetKind::Jtag,
        label: "WCH-LinkE (ARM / DAP)",
    },
    HardwareSignature {
        vid: 0x03eb,
        pid: Some(0x2111),
        target: TargetKind::Jtag,
        label: "Microchip / Atmel EDBG (CMSIS-DAP)",
    },
    HardwareSignature {
        vid: 0x03eb,
        pid: Some(0x2141),
        target: TargetKind::Jtag,
        label: "Microchip / Atmel-ICE",
    },
    HardwareSignature {
        vid: 0x03eb,
        pid: Some(0x2145),
        target: TargetKind::Jtag,
        label: "Microchip / Atmel SAM Debug",
    },
    HardwareSignature {
        vid: 0x04d8,
        pid: Some(0x9012),
        target: TargetKind::Jtag,
        label: "Microchip MPLAB PICkit 4",
    },
    HardwareSignature {
        vid: 0x04d8,
        pid: Some(0x9018),
        target: TargetKind::Jtag,
        label: "Microchip MPLAB Snap",
    },
    HardwareSignature {
        vid: 0x04d8,
        pid: Some(0x9036),
        target: TargetKind::Jtag,
        label: "Microchip MPLAB PICkit 5",
    },
    // --- FPGA Cables & Open-Source Debug Multi-Tools ---
    HardwareSignature {
        vid: 0x15ba,
        pid: None,
        target: TargetKind::Jtag,
        label: "Olimex ARM-USB JTAG",
    },
    HardwareSignature {
        vid: 0x03fd,
        pid: None,
        target: TargetKind::Jtag,
        label: "AMD/Xilinx Platform Cable",
    },
    HardwareSignature {
        vid: 0x09fb,
        pid: Some(0x6001),
        target: TargetKind::Jtag,
        label: "Intel / Altera USB-Blaster",
    },
    HardwareSignature {
        vid: 0x09fb,
        pid: Some(0x6010),
        target: TargetKind::Jtag,
        label: "Intel / Altera USB-Blaster (Rev B)",
    },
    HardwareSignature {
        vid: 0x09fb,
        pid: Some(0x6810),
        target: TargetKind::Jtag,
        label: "Intel / Altera USB-Blaster II",
    },
    HardwareSignature {
        vid: 0x1d50,
        pid: Some(0x6018),
        target: TargetKind::Jtag,
        label: "Black Magic Probe",
    },
    HardwareSignature {
        vid: 0x1209,
        pid: Some(0x7331),
        target: TargetKind::Jtag,
        label: "Bus Pirate 5 / 6",
    },
    HardwareSignature {
        vid: 0x20b7,
        pid: Some(0x9db1),
        target: TargetKind::Jtag,
        label: "Glasgow Interface Explorer",
    },
    // --- FTDI MPSSE JTAG Probes (also covers Tigard) ---
    HardwareSignature {
        vid: 0x0403,
        pid: Some(0x6010),
        target: TargetKind::Jtag,
        label: "FTDI FT2232H Dual MPSSE / Tigard",
    },
    HardwareSignature {
        vid: 0x0403,
        pid: Some(0x6011),
        target: TargetKind::Jtag,
        label: "FTDI FT4232H Quad MPSSE",
    },
    HardwareSignature {
        vid: 0x0403,
        pid: Some(0x6014),
        target: TargetKind::Jtag,
        label: "FTDI FT232H Single MPSSE",
    },
    // --- USB-to-UART Bridges (Renesas SCIF / Debug Consoles) ---
    HardwareSignature {
        vid: 0x10c4,
        pid: Some(0xea60),
        target: TargetKind::Renesas,
        label: "CP210x UART Bridge",
    },
    HardwareSignature {
        vid: 0x10c4,
        pid: Some(0xea70),
        target: TargetKind::Renesas,
        label: "CP2105 Dual UART Bridge",
    },
    HardwareSignature {
        vid: 0x10c4,
        pid: Some(0xea71),
        target: TargetKind::Renesas,
        label: "CP2108 Quad UART Bridge",
    },
    HardwareSignature {
        vid: 0x0403,
        pid: Some(0x6001),
        target: TargetKind::Renesas,
        label: "FTDI FT232R UART Bridge",
    },
    HardwareSignature {
        vid: 0x0403,
        pid: Some(0x6015),
        target: TargetKind::Renesas,
        label: "FTDI FT-X UART Bridge",
    },
    HardwareSignature {
        vid: 0x1a86,
        pid: Some(0x7523),
        target: TargetKind::Renesas,
        label: "WCH CH340/CH341 UART Bridge",
    },
    HardwareSignature {
        vid: 0x1a86,
        pid: Some(0x55d3),
        target: TargetKind::Renesas,
        label: "WCH CH343 High-Speed UART",
    },
    HardwareSignature {
        vid: 0x1a86,
        pid: Some(0x55d4),
        target: TargetKind::Renesas,
        label: "WCH CH9102 UART Bridge",
    },
    HardwareSignature {
        vid: 0x067b,
        pid: Some(0x2303),
        target: TargetKind::Renesas,
        label: "Prolific PL2303 UART Bridge",
    },
];

pub fn classify_usb_with_rules(
    vid: u16,
    pid: u16,
    manufacturer: &str,
    product: &str,
    custom_rules: &[CustomUsbRule],
) -> (Option<TargetKind>, String) {
    // User-configured custom VID:PID rules take highest precedence
    for rule in custom_rules {
        if rule.vid == vid && (rule.pid.is_none() || rule.pid == Some(pid)) {
            return (Some(rule.target), rule.label.clone());
        }
    }

    let lower_mfg = manufacturer.to_ascii_lowercase();
    let lower_prod = product.to_ascii_lowercase();

    if lower_prod.contains("cheetah")
        || lower_prod.contains("aardvark")
        || lower_prod.contains("promira")
        || lower_prod.contains("beagle")
        || lower_mfg.contains("total phase")
    {
        return (
            Some(TargetKind::Cheetah),
            non_empty(product, "Total Phase Adapter").to_string(),
        );
    }
    if lower_prod.contains("renesas")
        || lower_mfg.contains("renesas")
        || lower_prod.contains("r-car")
        || lower_prod.contains("ek-ra")
        || lower_prod.contains("rz/")
        || lower_prod.contains("ez-cube")
    {
        return (
            Some(TargetKind::Renesas),
            non_empty(product, "Renesas Board Interface").to_string(),
        );
    }
    if lower_prod.contains("jtag")
        || lower_prod.contains("cmsis-dap")
        || lower_prod.contains("daplink")
        || lower_prod.contains("mcu-link")
        || lower_prod.contains("j-link")
        || lower_prod.contains("st-link")
        || lower_prod.contains("xds110")
        || lower_prod.contains("usb-blaster")
        || lower_prod.contains("wch-link")
        || lower_prod.contains("bus pirate")
        || lower_prod.contains("glasgow")
        || lower_prod.contains("tigard")
    {
        return (
            Some(TargetKind::Jtag),
            non_empty(product, "JTAG Debug Probe").to_string(),
        );
    }

    for sig in HARDWARE_SIGNATURES {
        if sig.vid == vid && (sig.pid.is_none() || sig.pid == Some(pid)) {
            return (Some(sig.target), sig.label.to_string());
        }
    }

    (None, non_empty(product, "USB Device").to_string())
}

pub fn classify_usb(
    vid: u16,
    pid: u16,
    manufacturer: &str,
    product: &str,
) -> (Option<TargetKind>, String) {
    classify_usb_with_rules(vid, pid, manufacturer, product, &[])
}

fn non_empty<'a>(s: &'a str, fallback: &'a str) -> &'a str {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        fallback
    } else {
        trimmed
    }
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn parse_hex_u16(s: &str) -> Option<u16> {
    u16::from_str_radix(s.trim(), 16).ok()
}

fn parse_power_ma(s: &str) -> Option<u32> {
    s.trim()
        .strip_suffix("mA")
        .unwrap_or(s.trim())
        .trim()
        .parse::<u32>()
        .ok()
}

fn parse_speed_mbps(s: &str) -> Option<u32> {
    s.trim().parse::<f64>().ok().map(|v| v.round() as u32)
}

pub fn check_path_rw(path: &str) -> (bool, bool) {
    if !Path::new(path).exists() {
        return (false, false);
    }
    let Ok(c_path) = CString::new(path) else {
        return (false, false);
    };
    // SAFETY: c_path is a valid NUL-terminated C string.
    unsafe {
        let r = libc::access(c_path.as_ptr(), libc::R_OK) == 0;
        let w = libc::access(c_path.as_ptr(), libc::W_OK) == 0;
        (r, w)
    }
}

pub fn scan_usb_tty_map() -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    let tty_root = Path::new("/sys/class/tty");
    let Ok(entries) = fs::read_dir(tty_root) else {
        return map;
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with("ttyUSB") || name.starts_with("ttyACM")) {
            continue;
        }
        let dev_link = entry.path().join("device");
        let Ok(canon) = fs::canonicalize(&dev_link) else {
            continue;
        };

        let mut cursor: Option<&Path> = Some(canon.as_path());
        while let Some(dir) = cursor {
            if dir.join("idVendor").exists() {
                if let Some(usb_name) = dir.file_name().map(|n| n.to_string_lossy().to_string()) {
                    map.entry(usb_name)
                        .or_default()
                        .push(format!("/dev/{name}"));
                }
                break;
            }
            cursor = dir.parent();
        }
    }

    for list in map.values_mut() {
        list.sort();
    }
    map
}

pub fn scan_all_serial_nodes() -> Vec<String> {
    let mut nodes = Vec::new();
    if let Ok(entries) = fs::read_dir("/dev") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("ttyUSB") || name.starts_with("ttyACM") {
                nodes.push(format!("/dev/{name}"));
            }
        }
    }
    nodes.sort();
    nodes
}

pub fn scan_usb_devices(custom_rules: &[CustomUsbRule]) -> Vec<UsbDeviceInfo> {
    let usb_root = Path::new("/sys/bus/usb/devices");
    let Ok(entries) = fs::read_dir(usb_root) else {
        return Vec::new();
    };

    let tty_map = scan_usb_tty_map();
    let mut devices = Vec::new();

    for entry in entries.flatten() {
        let path: PathBuf = entry.path();
        let sysfs_name = entry.file_name().to_string_lossy().to_string();

        if sysfs_name.contains(':') {
            continue;
        }
        let Some(vid_str) = read_trimmed(&path.join("idVendor")) else {
            continue;
        };
        let Some(pid_str) = read_trimmed(&path.join("idProduct")) else {
            continue;
        };
        let (Some(vid), Some(pid)) = (parse_hex_u16(&vid_str), parse_hex_u16(&pid_str)) else {
            continue;
        };

        let bus_num = read_trimmed(&path.join("busnum"))
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(0);
        let dev_num = read_trimmed(&path.join("devnum"))
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(0);

        let dev_node = format!("/dev/bus/usb/{bus_num:03}/{dev_num:03}");
        let (readable, writable) = check_path_rw(&dev_node);

        let manufacturer = read_trimmed(&path.join("manufacturer")).unwrap_or_default();
        let product = read_trimmed(&path.join("product")).unwrap_or_default();
        let serial = read_trimmed(&path.join("serial")).unwrap_or_default();
        let speed_mbps = read_trimmed(&path.join("speed")).and_then(|s| parse_speed_mbps(&s));
        let max_power_ma = read_trimmed(&path.join("bMaxPower")).and_then(|s| parse_power_ma(&s));

        let iface0_driver = path.join(format!("{sysfs_name}:1.0/driver"));
        let driver = fs::read_link(&iface0_driver)
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));

        let is_root_hub = vid == 0x1d6b;
        let (matched_target, probe_label) =
            classify_usb_with_rules(vid, pid, &manufacturer, &product, custom_rules);
        let tty_nodes = tty_map.get(&sysfs_name).cloned().unwrap_or_default();

        devices.push(UsbDeviceInfo {
            sysfs_name,
            bus_num,
            dev_num,
            dev_node,
            vid,
            pid,
            manufacturer,
            product,
            serial,
            speed_mbps,
            max_power_ma,
            driver,
            readable,
            writable,
            is_root_hub,
            matched_target,
            probe_label,
            tty_nodes,
        });
    }

    devices.sort_by_key(|d| (d.bus_num, d.dev_num));
    devices
}

pub fn user_in_group(group_name: &str) -> bool {
    let Ok(group_file) = fs::read_to_string("/etc/group") else {
        return false;
    };
    let username = std::env::var("USER").unwrap_or_default();
    let target_gid = group_file.lines().find_map(|line| {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() >= 4 && parts[0] == group_name {
            let listed = parts[3].split(',').any(|m| m == username);
            let gid = parts[2].parse::<u32>().ok();
            Some((gid, listed))
        } else {
            None
        }
    });

    if let Some((gid_opt, listed)) = target_gid {
        if listed {
            return true;
        }
        if let (Some(gid), Ok(status)) = (gid_opt, fs::read_to_string("/proc/self/status")) {
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("Groups:")
                    && rest
                        .split_whitespace()
                        .filter_map(|v| v.parse::<u32>().ok())
                        .any(|g| g == gid)
                {
                    return true;
                }
            }
        }
    }
    false
}

pub fn host_summary() -> (String, String) {
    let hostname = fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "linux-host".to_string());
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    (hostname, kernel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_total_phase_cheetah() {
        let (target, label) =
            classify_usb(0x1679, 0x2001, "Total Phase", "Cheetah SPI Host Adapter");
        assert_eq!(target, Some(TargetKind::Cheetah));
        assert!(label.contains("Cheetah"));
    }

    #[test]
    fn classifies_renesas_e2_lite() {
        let (target, label) = classify_usb(0x045b, 0x0232, "Renesas", "E2 Lite");
        assert_eq!(target, Some(TargetKind::Renesas));
        assert!(label.contains("E2 Lite"));
    }

    #[test]
    fn classifies_jtag_probes() {
        assert_eq!(
            classify_usb(0x1366, 0x0101, "SEGGER", "J-Link").0,
            Some(TargetKind::Jtag)
        );
        assert_eq!(
            classify_usb(0x0d28, 0x0204, "ARM", "DAPLink CMSIS-DAP").0,
            Some(TargetKind::Jtag)
        );
        assert_eq!(
            classify_usb(0x0403, 0x6010, "FTDI", "Dual RS232-HS").0,
            Some(TargetKind::Jtag)
        );
    }

    #[test]
    fn custom_usb_rule_overrides_builtin_signature() {
        let rules = vec![CustomUsbRule {
            vid: 0x0403,
            pid: Some(0x6010),
            target: TargetKind::Renesas,
            label: "Custom Renesas Dual FTDI".into(),
        }];
        let (target, label) = classify_usb_with_rules(0x0403, 0x6010, "FTDI", "Dual", &rules);
        assert_eq!(target, Some(TargetKind::Renesas));
        assert_eq!(label, "Custom Renesas Dual FTDI");
    }

    #[test]
    fn classifies_broad_hardware_ecosystem() {
        // Total Phase PID distinction: 1679:2002 Cheetah vs 1679:2001 Beagle
        assert!(classify_usb(0x1679, 0x2002, "", "").1.contains("Cheetah"));
        assert!(classify_usb(0x1679, 0x2001, "", "").1.contains("Beagle"));
        assert_eq!(
            classify_usb(0x1679, 0x2004, "", "").0,
            Some(TargetKind::Cheetah)
        );
        // Renesas EZ-CUBE / E2 alt PID
        assert_eq!(
            classify_usb(0x045b, 0x82a0, "", "").0,
            Some(TargetKind::Renesas)
        );
        assert_eq!(
            classify_usb(0x045b, 0x0254, "", "").0,
            Some(TargetKind::Renesas)
        );
        // Major debug probes
        for (vid, pid) in [
            (0x0483, 0x3754), // ST-LINK/V3MINIE
            (0x1fc9, 0x0143), // NXP MCU-Link
            (0x0451, 0xbef3), // TI XDS110
            (0x1cbe, 0x00fd), // TI ICDI
            (0x303a, 0x1001), // Espressif USB-JTAG
            (0x1a86, 0x8010), // WCH-LinkE RISC-V
            (0x03eb, 0x2111), // Atmel EDBG
            (0x04d8, 0x9036), // PICkit 5
            (0x09fb, 0x6810), // Altera USB-Blaster II
            (0x1209, 0x7331), // Bus Pirate 5/6
            (0x20b7, 0x9db1), // Glasgow
        ] {
            assert_eq!(
                classify_usb(vid, pid, "", "").0,
                Some(TargetKind::Jtag),
                "expected Jtag for {vid:04x}:{pid:04x}"
            );
        }
        // Extra UART bridges
        for (vid, pid) in [
            (0x067b, 0x2303), // PL2303
            (0x10c4, 0xea71), // CP2108
            (0x1a86, 0x55d3), // CH343
            (0x1a86, 0x55d4), // CH9102
        ] {
            assert_eq!(
                classify_usb(vid, pid, "", "").0,
                Some(TargetKind::Renesas),
                "expected Renesas/UART for {vid:04x}:{pid:04x}"
            );
        }
    }

    #[test]
    fn power_and_speed_parsers_handle_sysfs_formats() {
        assert_eq!(parse_power_ma("500mA"), Some(500));
        assert_eq!(parse_power_ma(" 100 mA "), Some(100));
        assert_eq!(parse_speed_mbps("480"), Some(480));
        assert_eq!(parse_speed_mbps("5000"), Some(5000));
        assert_eq!(parse_speed_mbps("1.5"), Some(2));
    }
}
