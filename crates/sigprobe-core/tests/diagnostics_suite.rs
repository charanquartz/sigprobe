use sigprobe_core::BenchMonitor;
use sigprobe_core::baseline::{DiffVerdict, GoldenBaseline, compare_against_baseline};
use sigprobe_core::cheetah::{
    decode_spi_flash_info, default_cheetah_pins, evaluate_loopback, format_hex_bytes,
    parse_hex_bytes, run_all_cheetah_diagnostics, run_spi_loopback_test, transceive_spi_raw,
};
use sigprobe_core::config::{load_config_from, save_config_to};
use sigprobe_core::jtag::{
    decode_idcode, jtag_pins_for_layout, openocd_interface_for, parse_openocd_output,
    run_all_jtag_diagnostics, run_openocd_tcl_command, trim_history,
};
use sigprobe_core::model::{
    ConnectionState, CustomUsbRule, FaultProfile, JtagHeaderLayout, JtagTransport, PinLogicLevel,
    ProbeConfig, RenesasFamily, SpiBitOrder, TargetKind, UsbDeviceInfo,
};
use sigprobe_core::renesas::{
    baud_to_speed_t, default_renesas_pins, run_all_renesas_diagnostics, run_uart_loopback_test,
    sanitize_ascii_preview, scan_uart_autobaud, score_uart_sample, send_uart_break,
    set_uart_modem_lines, speed_t_to_baud, uart_send_receive,
};
use sigprobe_core::report::{
    UDEV_RULES_TEMPLATE, export_baseline_diff_markdown, export_csv, export_json, export_markdown,
};
use sigprobe_core::soak::{SoakRunner, percentile_95};
use sigprobe_core::sysfs::{classify_usb, classify_usb_with_rules};
use std::collections::HashMap;

#[allow(clippy::too_many_arguments)]
fn fake_usb(
    sysfs_name: &str,
    vid: u16,
    pid: u16,
    serial: &str,
    target: TargetKind,
    label: &str,
    speed: u32,
    rw: bool,
) -> UsbDeviceInfo {
    UsbDeviceInfo {
        sysfs_name: sysfs_name.into(),
        bus_num: 1,
        dev_num: 10,
        dev_node: format!("/dev/bus/usb/001/{sysfs_name}"),
        vid,
        pid,
        manufacturer: "TestVendor".into(),
        product: label.into(),
        serial: serial.into(),
        speed_mbps: Some(speed),
        max_power_ma: Some(150),
        driver: Some("usbfs".into()),
        readable: rw,
        writable: rw,
        is_root_hub: false,
        matched_target: Some(target),
        probe_label: label.into(),
        tty_nodes: Vec::new(),
    }
}

#[test]
fn handles_eight_simultaneous_jtag_cheetah_and_renesas_usb_devices() {
    let devices = vec![
        fake_usb(
            "1-1",
            0x1366,
            0x0101,
            "J1",
            TargetKind::Jtag,
            "J-Link #1",
            480,
            true,
        ),
        fake_usb(
            "1-2",
            0x0483,
            0x374e,
            "J2",
            TargetKind::Jtag,
            "ST-LINK/V3 #2",
            480,
            true,
        ),
        fake_usb(
            "1-3",
            0x0d28,
            0x0204,
            "J3",
            TargetKind::Jtag,
            "CMSIS-DAP #3",
            12,
            true,
        ),
        fake_usb(
            "1-4",
            0x1679,
            0x2001,
            "C1",
            TargetKind::Cheetah,
            "Cheetah #1",
            480,
            true,
        ),
        fake_usb(
            "1-5",
            0x1679,
            0x2001,
            "C2",
            TargetKind::Cheetah,
            "Cheetah #2",
            480,
            true,
        ),
        fake_usb(
            "1-6",
            0x1679,
            0x2001,
            "C3",
            TargetKind::Cheetah,
            "Cheetah #3",
            12,
            false,
        ),
        fake_usb(
            "1-7",
            0x045b,
            0x0232,
            "R1",
            TargetKind::Renesas,
            "E2 Lite #1",
            480,
            true,
        ),
        fake_usb(
            "1-8",
            0x045b,
            0x0233,
            "R2",
            TargetKind::Renesas,
            "E2 Emulator #2",
            480,
            true,
        ),
    ];

    let cfg = ProbeConfig::default();
    let flaps = HashMap::new();
    let up = HashMap::new();
    let hs = HashMap::new();
    let hm = HashMap::new();

    let jtags = run_all_jtag_diagnostics(
        &devices,
        Some("OpenOCD 0.12.0"),
        &cfg,
        false,
        &flaps,
        &up,
        &hs,
        &hm,
    );
    let cheetahs = run_all_cheetah_diagnostics(&devices, &cfg, false, &flaps, &up, &hs, &hm);
    let renesas = run_all_renesas_diagnostics(&devices, &cfg, true, &flaps, &up, &hs, &hm);

    assert_eq!(jtags.len(), 3);
    assert_eq!(cheetahs.len(), 3);
    assert_eq!(renesas.len(), 2);

    // Distinct stable IDs & slot indices
    assert_ne!(jtags[0].device_id, jtags[1].device_id);
    assert_eq!(jtags[2].slot_index, 2);
    assert_eq!(cheetahs[2].state, ConnectionState::PermissionDenied);
    assert_eq!(cheetahs[0].state, ConnectionState::Connected);
}

#[test]
fn empty_usb_bus_returns_clean_disconnected_slots_without_pin_false_faults() {
    let cfg = ProbeConfig::default();
    let empty_u = HashMap::new();
    let empty_s = HashMap::new();
    let empty_m = HashMap::new();

    let j = run_all_jtag_diagnostics(
        &[],
        None,
        &cfg,
        false,
        &empty_u,
        &HashMap::new(),
        &empty_s,
        &empty_m,
    );
    let c = run_all_cheetah_diagnostics(
        &[],
        &cfg,
        false,
        &empty_u,
        &HashMap::new(),
        &empty_s,
        &empty_m,
    );
    let r = run_all_renesas_diagnostics(
        &[],
        &cfg,
        false,
        &empty_u,
        &HashMap::new(),
        &empty_s,
        &empty_m,
    );

    assert_eq!(j[0].state, ConnectionState::Disconnected);
    assert_eq!(c[0].state, ConnectionState::Disconnected);
    assert_eq!(r[0].state, ConnectionState::Disconnected);
    assert!(j[0].pins.iter().all(|p| p.healthy));
    assert!(c[0].pins.iter().all(|p| p.healthy));
    assert!(r[0].pins.iter().all(|p| p.healthy));
}

#[test]
fn usb_stable_id_falls_back_to_sysfs_path_when_serial_missing() {
    let d1 = fake_usb(
        "1-4.2",
        0x0403,
        0x6010,
        "",
        TargetKind::Jtag,
        "FTDI",
        480,
        true,
    );
    let d2 = fake_usb(
        "1-4.3",
        0x0403,
        0x6010,
        "",
        TargetKind::Jtag,
        "FTDI",
        480,
        true,
    );
    assert_ne!(d1.stable_id("jtag"), d2.stable_id("jtag"));
    assert!(d1.stable_id("jtag").ends_with("1-4.2"));
}

#[test]
fn openocd_interface_mapper_covers_all_common_debug_probes() {
    assert_eq!(
        openocd_interface_for(&fake_usb(
            "1-1",
            0x1366,
            0x0101,
            "a",
            TargetKind::Jtag,
            "",
            480,
            true
        )),
        Some("interface/jlink.cfg")
    );
    assert_eq!(
        openocd_interface_for(&fake_usb(
            "1-2",
            0x0483,
            0x374e,
            "b",
            TargetKind::Jtag,
            "",
            480,
            true
        )),
        Some("interface/stlink.cfg")
    );
    assert_eq!(
        openocd_interface_for(&fake_usb(
            "1-3",
            0x2e8a,
            0x000c,
            "c",
            TargetKind::Jtag,
            "",
            12,
            true
        )),
        Some("interface/cmsis-dap.cfg")
    );
    assert_eq!(
        openocd_interface_for(&fake_usb(
            "1-4",
            0x15ba,
            0x002a,
            "d",
            TargetKind::Jtag,
            "",
            480,
            true
        )),
        Some("interface/ftdi/olimex-arm-usb-tiny-h.cfg")
    );
    assert_eq!(
        openocd_interface_for(&fake_usb(
            "1-5",
            0x9999,
            0x0001,
            "e",
            TargetKind::Jtag,
            "",
            480,
            true
        )),
        None
    );
}

#[test]
fn idcode_decoder_recognizes_major_silicon_vendors() {
    let cases = [
        (0x4ba0_0477u32, "ARM"),
        (0x1044_0047u32, "Renesas"),
        (0x1363_1093u32, "AMD / Xilinx"),
        (0x020f_10ddu32, "Intel / Altera"),
        (0x0641_3041u32, "STMicroelectronics"),
        (0x2000_0913u32, "SiFive"),
    ];
    for (id, expected_vendor) in cases {
        let tap = decode_idcode(id, 0, 4);
        assert!(
            tap.manufacturer.contains(expected_vendor),
            "expected {expected_vendor} in {}, got {}",
            tap.manufacturer,
            id
        );
        assert_eq!(tap.status, "Valid TAP");
    }
}

#[test]
fn openocd_parser_detects_all_zeros_and_voltage_formats() {
    let out =
        "Warn : target voltage 1.81V\nError: JTAG scan chain interrogation failed: all zeroes\n";
    let res = parse_openocd_output(out, false, 77);
    assert_eq!(res.vtref_mv, Some(1810));
    assert!(res.all_zeros_error);
    assert!(!res.all_ones_error);
    assert!(res.raw_excerpt.contains("all zeroes"));
}

#[test]
fn trim_history_keeps_most_recent_elements() {
    let mut v: Vec<u8> = (0..100).collect();
    trim_history(&mut v, 60);
    assert_eq!(v.len(), 60);
    assert_eq!(v[0], 40);
    assert_eq!(v[59], 99);
}

#[test]
fn jtag_20pin_header_flags_undervoltage_and_shorted_tdo() {
    let pins = jtag_pins_for_layout(
        JtagHeaderLayout::Arm20Pin,
        Some(400),
        PinLogicLevel::Shorted,
    );
    assert_eq!(pins.len(), 20);
    assert!(!pins[0].healthy); // Pin 1 VTref under-voltage
    assert!(!pins[12].healthy); // Pin 13 TDO shorted
    assert_eq!(pins[12].level, PinLogicLevel::Shorted);
}

#[test]
fn spi_flash_decoder_maps_all_densities_and_vendors() {
    assert!(
        decode_spi_flash_info([0x20, 0xba, 0x1a], None, None)
            .capacity_label
            .contains("64 MB")
    );
    assert!(
        decode_spi_flash_info([0xc8, 0x40, 0x17], None, None)
            .vendor
            .contains("GigaDevice")
    );
    assert!(
        decode_spi_flash_info([0x01, 0x20, 0x1b], None, None)
            .capacity_label
            .contains("128 MB")
    );
    assert!(
        decode_spi_flash_info([0x9d, 0x60, 0x16], None, None)
            .vendor
            .contains("ISSI")
    );
    assert!(
        decode_spi_flash_info([0xbf, 0x26, 0x15], None, None)
            .vendor
            .contains("Microchip")
    );
    assert!(
        decode_spi_flash_info([0x1f, 0x86, 0x14], None, None)
            .vendor
            .contains("Renesas")
    );
}

#[test]
fn spi_hex_transceiver_supports_sr1_sr2_and_rejects_bad_input() {
    let cfg = ProbeConfig {
        cheetah_spi_mode: 3,
        cheetah_bit_order: SpiBitOrder::LsbFirst,
        cheetah_ss_line: 1,
        ..ProbeConfig::default()
    };
    let sr2 = transceive_spi_raw(0, &cfg, "35 00", true).expect("sr2");
    assert!(sr2.contains("00 02"));
    assert!(sr2.contains("Mode 3"));
    assert!(sr2.contains("LSB First"));
    assert!(sr2.contains("SS1"));

    let slot1 = transceive_spi_raw(1, &cfg, "9F 00 00 00", true).expect("slot1 jedec");
    assert!(slot1.contains("Macronix"));

    assert!(parse_hex_bytes("0x100").is_err());
    assert_eq!(format_hex_bytes(&[0x01, 0xab, 0xff]), "01 AB FF");
}

#[test]
fn spi_loopback_detects_missing_jumper_and_short_response() {
    let ok = run_spi_loopback_test(0, &ProbeConfig::default(), true, false).expect("ok");
    assert!(ok.passed);
    assert_eq!(ok.bytes_sent, 64);

    let fail = run_spi_loopback_test(0, &ProbeConfig::default(), true, true).expect("fail");
    assert!(!fail.passed);
    assert!(fail.bit_errors > 0);

    let short = evaluate_loopback(&[0xff, 0xff], &[0xff], 1.0);
    assert!(!short.passed);
    assert_eq!(short.bit_errors, 8);

    let empty_rx = evaluate_loopback(&[0x55], &[], 1.0);
    assert!(!empty_rx.passed);
    assert!(empty_rx.summary.contains("0 bytes returned"));
}

#[test]
fn renesas_family_presets_cover_all_six_architectures() {
    assert_eq!(RenesasFamily::ALL.len(), 6);
    assert_eq!(RenesasFamily::RCarGen34.expected_vdd_mv(), 1800);
    assert_eq!(RenesasFamily::RaCortexM.expected_vdd_mv(), 3300);
    assert_eq!(RenesasFamily::Rh850.expected_vdd_mv(), 5000);
    assert!(RenesasFamily::Rl78.debug_protocol().contains("TOOL0"));
    assert!(RenesasFamily::Rx.debug_protocol().contains("FINE"));
}

#[test]
fn uart_helpers_cover_sanitization_scoring_and_all_sim_commands() {
    assert_eq!(sanitize_ascii_preview(b"OK\x00\xffhi", 10), "OK..hi");
    assert_eq!(score_uart_sample(&[]), (0, 0));
    assert!(speed_t_to_baud(baud_to_speed_t(460_800).unwrap()) == 460_800);

    for cmd in [
        "help",
        "version",
        "bdinfo",
        "env",
        "gpio",
        "reset",
        "custom_cmd",
    ] {
        let out = uart_send_receive(None, 115_200, cmd, true).expect("sim uart");
        assert!(out.contains(cmd));
    }
    assert!(uart_send_receive(None, 115_200, "  ", true).is_err());
    assert!(scan_uart_autobaud(None, true).is_ok());
    assert!(
        run_uart_loopback_test(None, 115_200, true, false)
            .unwrap()
            .passed
    );
    assert!(
        set_uart_modem_lines(None, false, true, true)
            .unwrap()
            .contains("DTR=HIGH")
    );
    assert!(send_uart_break(None, true).is_ok());
}

#[test]
fn openocd_tcl_sim_supports_all_commands() {
    let cfg = ProbeConfig {
        jtag_transport: JtagTransport::Swd,
        jtag_tck_khz: 4000,
        ..ProbeConfig::default()
    };
    assert!(
        run_openocd_tcl_command(None, &cfg, "version", true)
            .unwrap()
            .contains("0.12.0")
    );
    assert!(
        run_openocd_tcl_command(None, &cfg, "targets", true)
            .unwrap()
            .contains("rcar.ca76")
    );
    assert!(
        run_openocd_tcl_command(None, &cfg, "reset halt", true)
            .unwrap()
            .contains("halted")
    );
    assert!(
        run_openocd_tcl_command(None, &cfg, "adapter speed", true)
            .unwrap()
            .contains("4000 kHz")
    );
}

#[test]
fn baseline_diff_detects_missing_added_and_improved_devices() {
    let mut m_fleet = BenchMonitor::new(FaultProfile::SimMultiBoardFleet);
    let snap_6 = m_fleet.sample(true);
    let base_6 = GoldenBaseline::capture("6-Board Fleet", &snap_6);

    let mut m_nom = BenchMonitor::new(FaultProfile::SimNominal);
    let snap_3 = m_nom.sample(true);

    // 3 secondary boards are missing compared to the 6-board baseline
    let diff = compare_against_baseline(&base_6, &snap_3);
    assert!(diff.has_regressions());
    let missing = diff
        .entries
        .iter()
        .filter(|e| e.verdict == DiffVerdict::Missing)
        .count();
    assert_eq!(missing, 3);

    // Reverse: comparing 6 boards against a 3-board baseline shows 3 NEW devices and 0 regressions
    let base_3 = GoldenBaseline::capture("3-Board Nominal", &snap_3);
    let diff_add = compare_against_baseline(&base_3, &snap_6);
    let added = diff_add
        .entries
        .iter()
        .filter(|e| e.verdict == DiffVerdict::Added)
        .count();
    assert_eq!(added, 3);
    assert!(!diff_add.has_regressions());

    let md = export_baseline_diff_markdown(&diff_add);
    assert!(md.contains("NEW"));
    assert!(md.contains("Regression Detected:** **NO**"));
}

#[test]
fn intermittent_usb_simulator_triggers_disconnect_flaps_and_logs() {
    let mut monitor = BenchMonitor::new(FaultProfile::SimIntermittentUsb);
    let mut saw_drop = false;
    for _ in 0..8 {
        let snap = monitor.sample(false);
        if snap.jtag.state == ConnectionState::Disconnected
            || snap.cheetah.state == ConnectionState::Disconnected
        {
            saw_drop = true;
        }
    }
    assert!(saw_drop);
    let final_snap = monitor.sample(false);
    assert!(final_snap.total_flaps() > 0);
    assert!(final_snap.logs.len() >= 3);

    monitor.reset_flaps();
    monitor.clear_logs();
    let after = monitor.sample(false);
    assert!(!after.logs.is_empty()); // new log or tracker event
}

#[test]
fn soak_runner_continuous_mode_and_manual_stop() {
    let mut monitor = BenchMonitor::new(FaultProfile::SimMultiBoardFleet);
    let mut soak = SoakRunner::default();
    soak.start(0); // continuous
    for _ in 0..3 {
        let s = monitor.sample(false);
        soak.record_cycle(&s.devices);
    }
    assert!(soak.is_running());
    assert_eq!(soak.status().completed_cycles, 3);
    soak.stop();
    assert!(!soak.is_running());
    assert!(percentile_95(&[1.0, 2.0, 3.0, 100.0]) >= 3.0);
}

#[test]
fn usb_classifier_handles_custom_wildcard_pid_and_string_heuristics() {
    let rules = vec![CustomUsbRule {
        vid: 0x1209,
        pid: None,
        target: TargetKind::Jtag,
        label: "Open Hardware Debug Adapter".into(),
    }];
    let (t, lbl) = classify_usb_with_rules(0x1209, 0xabcd, "Generic", "Widget", &rules);
    assert_eq!(t, Some(TargetKind::Jtag));
    assert_eq!(lbl, "Open Hardware Debug Adapter");

    assert_eq!(
        classify_usb(0x9999, 0x0001, "Renesas", "EK-RA6M5").0,
        Some(TargetKind::Renesas)
    );
    assert_eq!(
        classify_usb(0x9999, 0x0002, "Total Phase", "Cheetah").0,
        Some(TargetKind::Cheetah)
    );
    assert_eq!(
        classify_usb(0x9999, 0x0003, "Vendor", "Unknown Mouse").0,
        None
    );
}

#[test]
fn config_persistence_survives_special_characters_and_udev_template_nonempty() {
    let dir = std::env::temp_dir().join(format!("sigprobe-int-cfg-{}", std::process::id()));
    let file = dir.join("nested/config.json");
    let mut cfg = ProbeConfig::default();
    cfg.device_aliases.insert(
        "cheetah:1679:2001:1".into(),
        "Bay #1 (Main \"QSPI\")".into(),
    );
    save_config_to(&file, &cfg).expect("save");
    let loaded = load_config_from(&file);
    assert_eq!(loaded, cfg);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(UDEV_RULES_TEMPLATE.contains("1679"));
    assert!(UDEV_RULES_TEMPLATE.contains("045b"));
    assert!(UDEV_RULES_TEMPLATE.contains("1366"));
}

#[test]
fn cheetah_and_renesas_pin_headers_report_exact_fault_states() {
    let c_pins = default_cheetah_pins(Some(3300), PinLogicLevel::Shorted);
    assert!(!c_pins[4].healthy); // Pin 5 MISO
    assert_eq!(c_pins[4].level, PinLogicLevel::Shorted);

    let r_pins = default_renesas_pins(
        Some(&sigprobe_core::model::UartTelemetry {
            port: "/dev/ttyUSB0".into(),
            baud_rate: 115200,
            accessible: true,
            modem_supported: true,
            icount_supported: true,
            cts: true,
            rts: true,
            framing_errors: 12,
            ..Default::default()
        }),
        Some(3300),
        false,
    );
    assert!(!r_pins[2].healthy); // Pin 3 SCIF_TXD
    assert_eq!(r_pins[4].level, PinLogicLevel::High); // Pin 5 CTS#
}

#[test]
fn report_exports_escape_commas_and_include_soak_table() {
    let mut monitor = BenchMonitor::new(FaultProfile::SimMultiBoardFleet);
    monitor.set_device_alias("jtag:1366:0101:000801945210", Some("Bay 1, Primary".into()));
    monitor.start_soak(2);
    let _ = monitor.sample(true);
    let snap = monitor.sample(true);

    let csv = export_csv(&snap);
    assert!(csv.contains("\"Bay 1, Primary\""));

    let md = export_markdown(&snap);
    assert!(md.contains("Soak / Stress Test Summary"));
    assert!(md.contains("SPI Flash Register Snapshot"));

    let json = export_json(&snap).expect("json");
    let roundtrip: sigprobe_core::model::BenchSnapshot =
        serde_json::from_str(&json).expect("deser");
    assert_eq!(roundtrip.devices.len(), 6);
}

#[test]
fn flasher_isolates_multiple_jtag_slots_and_detects_single_byte_corruption() {
    use sigprobe_core::flasher::{
        FlashJobConfig, FlashOpKind, RenesasFlashPreset, VirtualFlashStore, crc32_ieee,
        execute_flash_operation, format_hex_dump, generate_sample_srec, verify_buffers,
    };

    let dir = std::env::temp_dir().join(format!("sigprobe-multi-flash-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let img_a = dir.join("board_a.mot");
    let img_b = dir.join("board_b.bin");

    std::fs::write(
        &img_a,
        generate_sample_srec(0x2000_0000, 1024, "RZ-BOARD-A"),
    )
    .unwrap();
    std::fs::write(&img_b, vec![0x5Au8; 512]).unwrap();

    let mut vflash = VirtualFlashStore::default();
    let cfg = ProbeConfig::default();
    let job_a = FlashJobConfig {
        preset: RenesasFlashPreset::RzG2QspiFlash,
        base_address: 0x2000_0000,
        length: 1024,
        ..FlashJobConfig::default()
    };
    let job_b = FlashJobConfig {
        preset: RenesasFlashPreset::RaInternalFlash,
        base_address: 0x0000_0000,
        length: 512,
        ..FlashJobConfig::default()
    };

    // Program Slot 0 with RZ image, Slot 1 with RA binary
    let w0 = execute_flash_operation(
        FlashOpKind::Write,
        0,
        None,
        &cfg,
        &job_a,
        Some(&img_a),
        None,
        true,
        &mut vflash,
    );
    let w1 = execute_flash_operation(
        FlashOpKind::Write,
        1,
        None,
        &cfg,
        &job_b,
        Some(&img_b),
        None,
        true,
        &mut vflash,
    );
    assert!(w0.ok && w1.ok);
    assert_ne!(w0.expected_crc32, w1.expected_crc32);

    // Cross-verifying Slot 0 against img_b must fail with exact mismatch details
    let cross = execute_flash_operation(
        FlashOpKind::Verify,
        0,
        None,
        &cfg,
        &job_b,
        Some(&img_b),
        None,
        true,
        &mut vflash,
    );
    assert!(!cross.ok);

    // Direct buffer verifier catches a single flipped byte at exact address
    let exp = [0x10u8, 0x20, 0x30, 0x40];
    let got = [0x10u8, 0x20, 0x31, 0x40];
    let diff = verify_buffers(&exp, &got, 0x0800_0000);
    assert!(!diff.passed);
    assert_eq!(diff.mismatched_bytes, 1);
    assert_eq!(diff.first_mismatch_addr, Some(0x0800_0002));
    assert_eq!(diff.first_expected, Some(0x30));
    assert_eq!(diff.first_actual, Some(0x31));
    assert_ne!(diff.expected_crc32, diff.actual_crc32);
    assert_eq!(crc32_ieee(&exp), diff.expected_crc32);

    let dump = format_hex_dump(&exp, 0x0800_0000, 16);
    assert!(dump.contains("0x08000000"));
    assert!(dump.contains("10 20 30 40"));

    let _ = std::fs::remove_dir_all(&dir);
}
