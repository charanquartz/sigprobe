use sigprobe_core::BenchMonitor;
use sigprobe_core::cheetah::{run_spi_loopback_test, transceive_spi_raw};
use sigprobe_core::config::{load_default_config, save_default_config};
use sigprobe_core::flasher::{
    FlashJobConfig, FlashOpKind, FlashOpResult, VirtualFlashStore, execute_flash_operation,
};
use sigprobe_core::jtag::run_openocd_tcl_command;
use sigprobe_core::model::{
    BenchSnapshot, CheckSeverity, CustomUsbRule, FaultProfile, ProbeConfig, TargetKind,
};
use sigprobe_core::renesas::{
    run_uart_loopback_test, scan_uart_autobaud, send_uart_break, set_uart_modem_lines,
    uart_send_receive,
};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum WorkerCommand {
    SetMode(FaultProfile),
    UpdateConfig(ProbeConfig),
    SetDeviceAlias {
        device_id: String,
        alias: Option<String>,
    },
    AddCustomUsbRule(CustomUsbRule),
    RemoveCustomUsbRule(usize),
    RunActiveProbe,
    SetPaused(bool),
    ResetFlaps,
    ClearLogs,
    StartSoak(u32),
    StopSoak,
    RunOpenOcdCmd {
        slot: usize,
        cmd: String,
    },
    RunSpiXfer {
        slot: usize,
        hex: String,
    },
    RunSpiLoopback {
        slot: usize,
    },
    RunUartCmd {
        slot: usize,
        cmd: String,
    },
    RunUartAutobaud {
        slot: usize,
    },
    RunUartLoopback {
        slot: usize,
    },
    SetUartModem {
        slot: usize,
        rts: bool,
        dtr: bool,
    },
    SendUartBreak {
        slot: usize,
    },
    RunFlashOp {
        op: FlashOpKind,
        slot: usize,
        job: FlashJobConfig,
        image_path: Option<PathBuf>,
        output_path: Option<PathBuf>,
    },
}

#[derive(Debug, Clone)]
pub enum WorkerEvent {
    Snapshot(Box<BenchSnapshot>),
    ToolOutput {
        target: TargetKind,
        heading: String,
        output: String,
        ok: bool,
    },
    FlashResult(Box<FlashOpResult>),
}

pub fn spawn_bench_worker() -> (Sender<WorkerCommand>, Receiver<WorkerEvent>, ProbeConfig) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
    let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();
    let initial_cfg = load_default_config();
    let cfg_for_thread = initial_cfg.clone();

    thread::Builder::new()
        .name("sigprobe-hw-worker".into())
        .spawn(move || {
            let mut monitor = BenchMonitor::with_config(FaultProfile::LiveHardware, cfg_for_thread);
            let mut virtual_flash = VirtualFlashStore::default();
            let mut paused = false;
            let mut usb_fp = usb_fingerprint();

            let mut last_snap = monitor.sample(false);
            let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
            let mut last_poll = Instant::now();

            loop {
                let poll_interval =
                    Duration::from_millis(monitor.config().poll_interval_ms.clamp(400, 10_000));

                match cmd_rx.recv_timeout(Duration::from_millis(80)) {
                    Ok(WorkerCommand::SetMode(mode)) => {
                        monitor.set_mode(mode);
                        last_snap = monitor.sample(true);
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::UpdateConfig(cfg)) => {
                        let _ = save_default_config(&cfg);
                        monitor.set_config(cfg);
                        last_snap = monitor.sample(monitor.mode().is_simulated());
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::SetDeviceAlias { device_id, alias }) => {
                        monitor.set_device_alias(&device_id, alias);
                        let _ = save_default_config(monitor.config());
                        last_snap = monitor.sample(false);
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::AddCustomUsbRule(rule)) => {
                        monitor.add_custom_usb_rule(rule);
                        let _ = save_default_config(monitor.config());
                        last_snap = monitor.sample(false);
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::RemoveCustomUsbRule(idx)) => {
                        monitor.remove_custom_usb_rule(idx);
                        let _ = save_default_config(monitor.config());
                        last_snap = monitor.sample(false);
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::RunActiveProbe) => {
                        last_snap = monitor.sample(true);
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::SetPaused(p)) => {
                        paused = p;
                    }
                    Ok(WorkerCommand::ResetFlaps) => {
                        monitor.reset_flaps();
                        last_snap = monitor.sample(false);
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::ClearLogs) => {
                        monitor.clear_logs();
                        last_snap = monitor.sample(false);
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::StartSoak(cycles)) => {
                        monitor.start_soak(cycles);
                        last_snap = monitor.sample(true);
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::StopSoak) => {
                        monitor.stop_soak();
                        last_snap = monitor.sample(false);
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::RunOpenOcdCmd { slot, cmd }) => {
                        let sim = monitor.mode().is_simulated();
                        let devs = last_snap.devices_of(TargetKind::Jtag);
                        let usb = devs.get(slot).and_then(|d| d.usb_device.as_ref());
                        let (ok, output) =
                            match run_openocd_tcl_command(usb, monitor.config(), &cmd, sim) {
                                Ok(o) => (true, o),
                                Err(e) => (false, e),
                            };
                        monitor.push_log(
                            if ok {
                                CheckSeverity::Info
                            } else {
                                CheckSeverity::Warn
                            },
                            Some(TargetKind::Jtag),
                            None,
                            format!("OpenOCD TCL `{cmd}` -> {}", if ok { "OK" } else { "ERR" }),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::ToolOutput {
                            target: TargetKind::Jtag,
                            heading: format!("OpenOCD: {cmd}"),
                            output,
                            ok,
                        });
                    }
                    Ok(WorkerCommand::RunSpiXfer { slot, hex }) => {
                        let sim = monitor.mode().is_simulated();
                        let (ok, output) =
                            match transceive_spi_raw(slot, monitor.config(), &hex, sim) {
                                Ok(o) => (true, o),
                                Err(e) => (false, e),
                            };
                        monitor.push_log(
                            if ok {
                                CheckSeverity::Info
                            } else {
                                CheckSeverity::Warn
                            },
                            Some(TargetKind::Cheetah),
                            None,
                            format!("SPI Xfer `{hex}` -> {}", if ok { "OK" } else { "ERR" }),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::ToolOutput {
                            target: TargetKind::Cheetah,
                            heading: format!("SPI Transfer (Slot #{})", slot + 1),
                            output,
                            ok,
                        });
                    }
                    Ok(WorkerCommand::RunSpiLoopback { slot }) => {
                        let sim = monitor.mode().is_simulated();
                        let sim_fault = monitor.mode() == FaultProfile::SimCheetahMisoStuck;
                        let (ok, output) =
                            match run_spi_loopback_test(slot, monitor.config(), sim, sim_fault) {
                                Ok(r) => (r.passed, r.summary),
                                Err(e) => (false, e),
                            };
                        monitor.push_log(
                            if ok {
                                CheckSeverity::Pass
                            } else {
                                CheckSeverity::Fail
                            },
                            Some(TargetKind::Cheetah),
                            None,
                            format!("SPI Loopback: {output}"),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::ToolOutput {
                            target: TargetKind::Cheetah,
                            heading: "SPI MOSI↔MISO Loopback (64 B PRBS)".into(),
                            output,
                            ok,
                        });
                    }
                    Ok(WorkerCommand::RunUartCmd { slot, cmd }) => {
                        let sim = monitor.mode().is_simulated();
                        let devs = last_snap.devices_of(TargetKind::Renesas);
                        let port = devs
                            .get(slot)
                            .and_then(|d| d.uart.as_ref())
                            .map(|u| u.port.as_str());
                        let (ok, output) =
                            match uart_send_receive(port, monitor.config().renesas_baud, &cmd, sim)
                            {
                                Ok(o) => (true, o),
                                Err(e) => (false, e),
                            };
                        monitor.push_log(
                            if ok {
                                CheckSeverity::Info
                            } else {
                                CheckSeverity::Warn
                            },
                            Some(TargetKind::Renesas),
                            None,
                            format!("SCIF `{cmd}` -> {}", if ok { "OK" } else { "ERR" }),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::ToolOutput {
                            target: TargetKind::Renesas,
                            heading: format!("SCIF Console: {cmd}"),
                            output,
                            ok,
                        });
                    }
                    Ok(WorkerCommand::RunUartAutobaud { slot }) => {
                        let sim = monitor.mode().is_simulated();
                        let devs = last_snap.devices_of(TargetKind::Renesas);
                        let port = devs
                            .get(slot)
                            .and_then(|d| d.uart.as_ref())
                            .map(|u| u.port.as_str());
                        let (ok, output) = match scan_uart_autobaud(port, sim) {
                            Ok((best, list)) => {
                                let mut lines =
                                    vec![format!("Best detected baud rate: {best} 8N1")];
                                for c in list.into_iter().take(4) {
                                    lines.push(format!(
                                        "  {:>7} baud | {:>3}% printable | {}",
                                        c.baud, c.score_pct, c.preview
                                    ));
                                }
                                (true, lines.join("\n"))
                            }
                            Err(e) => (false, e),
                        };
                        monitor.push_log(
                            if ok {
                                CheckSeverity::Info
                            } else {
                                CheckSeverity::Warn
                            },
                            Some(TargetKind::Renesas),
                            None,
                            format!(
                                "SCIF Auto-Baud -> {}",
                                if ok { "detected" } else { "failed" }
                            ),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::ToolOutput {
                            target: TargetKind::Renesas,
                            heading: "SCIF Auto-Baud Scan".into(),
                            output,
                            ok,
                        });
                    }
                    Ok(WorkerCommand::RunUartLoopback { slot }) => {
                        let sim = monitor.mode().is_simulated();
                        let sim_fault = monitor.mode() == FaultProfile::SimRenesasUartErrors;
                        let devs = last_snap.devices_of(TargetKind::Renesas);
                        let port = devs
                            .get(slot)
                            .and_then(|d| d.uart.as_ref())
                            .map(|u| u.port.as_str());
                        let (ok, output) = match run_uart_loopback_test(
                            port,
                            monitor.config().renesas_baud,
                            sim,
                            sim_fault,
                        ) {
                            Ok(r) => (r.passed, r.summary),
                            Err(e) => (false, e),
                        };
                        monitor.push_log(
                            if ok {
                                CheckSeverity::Pass
                            } else {
                                CheckSeverity::Fail
                            },
                            Some(TargetKind::Renesas),
                            None,
                            format!("SCIF Loopback: {output}"),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::ToolOutput {
                            target: TargetKind::Renesas,
                            heading: "SCIF TX↔RX Loopback (64 B)".into(),
                            output,
                            ok,
                        });
                    }
                    Ok(WorkerCommand::SetUartModem { slot, rts, dtr }) => {
                        let sim = monitor.mode().is_simulated();
                        let devs = last_snap.devices_of(TargetKind::Renesas);
                        let port = devs
                            .get(slot)
                            .and_then(|d| d.uart.as_ref())
                            .map(|u| u.port.as_str());
                        let (ok, output) = match set_uart_modem_lines(port, rts, dtr, sim) {
                            Ok(o) => (true, o),
                            Err(e) => (false, e),
                        };
                        monitor.push_log(
                            if ok {
                                CheckSeverity::Info
                            } else {
                                CheckSeverity::Warn
                            },
                            Some(TargetKind::Renesas),
                            None,
                            format!("SCIF Modem RTS={} DTR={}", u8::from(rts), u8::from(dtr)),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::ToolOutput {
                            target: TargetKind::Renesas,
                            heading: "Modem Control (RTS/DTR)".into(),
                            output,
                            ok,
                        });
                    }
                    Ok(WorkerCommand::SendUartBreak { slot }) => {
                        let sim = monitor.mode().is_simulated();
                        let devs = last_snap.devices_of(TargetKind::Renesas);
                        let port = devs
                            .get(slot)
                            .and_then(|d| d.uart.as_ref())
                            .map(|u| u.port.as_str());
                        let (ok, output) = match send_uart_break(port, sim) {
                            Ok(o) => (true, o),
                            Err(e) => (false, e),
                        };
                        monitor.push_log(
                            if ok {
                                CheckSeverity::Info
                            } else {
                                CheckSeverity::Warn
                            },
                            Some(TargetKind::Renesas),
                            None,
                            format!("SCIF BREAK -> {}", if ok { "sent" } else { "failed" }),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::ToolOutput {
                            target: TargetKind::Renesas,
                            heading: "SCIF BREAK Pulse".into(),
                            output,
                            ok,
                        });
                    }
                    Ok(WorkerCommand::RunFlashOp {
                        op,
                        slot,
                        job,
                        image_path,
                        output_path,
                    }) => {
                        let sim = monitor.mode().is_simulated();
                        let devs = last_snap.devices_of(TargetKind::Jtag);
                        let usb = devs.get(slot).and_then(|d| d.usb_device.as_ref());
                        let result = execute_flash_operation(
                            op,
                            slot,
                            usb,
                            monitor.config(),
                            &job,
                            image_path.as_deref(),
                            output_path.as_deref(),
                            sim,
                            &mut virtual_flash,
                        );
                        monitor.push_log(
                            if result.ok {
                                CheckSeverity::Pass
                            } else {
                                CheckSeverity::Fail
                            },
                            Some(TargetKind::Renesas),
                            devs.get(slot).map(|d| d.device_id.clone()),
                            format!("Flash {}: {}", op.label(), result.summary),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::FlashResult(Box::new(result)));
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let effective_interval = if monitor.soak_running() {
                            poll_interval.min(Duration::from_millis(600))
                        } else {
                            poll_interval
                        };
                        // Hotplug: resample as soon as the USB device list changes
                        // instead of waiting for the next poll tick.
                        let fp = usb_fingerprint();
                        let hotplug = fp != usb_fp && !monitor.mode().is_simulated();
                        usb_fp = fp;
                        if (!paused || monitor.soak_running())
                            && (hotplug || last_poll.elapsed() >= effective_interval)
                        {
                            last_snap = monitor.sample(monitor.soak_running());
                            if evt_tx
                                .send(WorkerEvent::Snapshot(Box::new(last_snap.clone())))
                                .is_err()
                            {
                                break;
                            }
                            last_poll = Instant::now();
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .expect("spawn sigprobe background worker thread");

    (cmd_tx, evt_rx, initial_cfg)
}

/// Cheap change detector for the USB bus: sorted sysfs device names (no device I/O).
fn usb_fingerprint() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir("/sys/bus/usb/devices")
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}
