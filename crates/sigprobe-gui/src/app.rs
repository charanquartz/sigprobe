use sigprobe_core::BenchMonitor;
use sigprobe_core::cheetah::{run_spi_loopback_test, transceive_spi_raw};
use sigprobe_core::config::{load_default_config, save_default_config};
use sigprobe_core::flasher::{
    FlashJobConfig, FlashOpKind, FlashOpResult, VirtualFlashStore, execute_flash_operation,
};
use sigprobe_core::jtag::run_openocd_tcl_command;
use sigprobe_core::mcp::{
    McpServer, McpServerOptions, McpTaskSnapshot, prune_audit_log, resolve_audit_log_path,
};
use sigprobe_core::mcp_http::{McpHttpConfig, McpHttpHandle, spawn_mcp_http_server};
use sigprobe_core::model::{
    BenchSnapshot, CheckSeverity, CustomUsbRule, FaultProfile, ProbeConfig, TargetKind,
};
use sigprobe_core::renesas::{
    run_uart_loopback_test, scan_uart_autobaud, send_uart_break, set_uart_modem_lines,
    uart_send_receive,
};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum WorkerCommand {
    SetMode(FaultProfile),
    UpdateConfig(Box<ProbeConfig>),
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
    PruneLogs,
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
    RunAgentTool {
        name: String,
        args_json: String,
        allow_writes: bool,
    },
    RunAgentRpc {
        channel: String,
        request_json: String,
        allow_writes: bool,
    },
    StartMcpHttp {
        bind: String,
        allow_writes: bool,
    },
    StopMcpHttp,
    RefreshAgentTasks,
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
    AgentToolResult {
        tool: String,
        ok: bool,
        summary: String,
        payload_json: String,
    },
    AgentRpcResult {
        channel: String,
        ok: bool,
        summary: String,
        payload_json: String,
    },
    AgentTasksSnapshot(Vec<McpTaskSnapshot>),
    McpHttpStatus {
        running: bool,
        url: String,
        message: String,
    },
    MaintenanceNotice(String),
    ConfigSynced(Box<ProbeConfig>),
}

pub fn spawn_bench_worker() -> (Sender<WorkerCommand>, Receiver<WorkerEvent>, ProbeConfig) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
    let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();
    let initial_cfg = load_default_config();
    let cfg_for_thread = initial_cfg.clone();

    thread::Builder::new()
        .name("sigprobe-hw-worker".into())
        .spawn(move || {
            let mut monitor =
                BenchMonitor::with_config(cfg_for_thread.default_mode, cfg_for_thread.clone());
            let mut virtual_flash = VirtualFlashStore::default();
            let initial_audit_path = if cfg_for_thread.audit_log_enabled {
                Some(resolve_audit_log_path(&cfg_for_thread))
            } else {
                None
            };
            let agent_server = Arc::new(Mutex::new(McpServer::new(
                cfg_for_thread.default_mode,
                monitor.config().clone(),
                McpServerOptions {
                    allow_writes: cfg_for_thread.mcp_allow_writes_default,
                    audit_log_path: initial_audit_path,
                    source: "sandbox".into(),
                },
            )));
            let mut mcp_http: Option<McpHttpHandle> = None;
            let mut paused = cfg_for_thread.start_paused;
            let mut usb_fp = usb_fingerprint();

            let mut last_snap = monitor.sample(false);
            let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
            let mut last_poll = Instant::now();

            loop {
                let poll_interval =
                    Duration::from_millis(monitor.config().poll_interval_ms.clamp(250, 10_000));

                match cmd_rx.recv_timeout(Duration::from_millis(80)) {
                    Ok(WorkerCommand::SetMode(mode)) => {
                        monitor.set_mode(mode);
                        if let Ok(mut s) = agent_server.lock() {
                            s.set_mode(mode);
                        }
                        last_snap = monitor.sample(true);
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::UpdateConfig(cfg)) => {
                        let cfg = *cfg;
                        let _ = save_default_config(&cfg);
                        monitor.set_config(cfg.clone());
                        if let Ok(mut s) = agent_server.lock() {
                            s.set_config(cfg);
                        }
                        last_snap = monitor.sample(monitor.mode().is_simulated());
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::SetDeviceAlias { device_id, alias }) => {
                        monitor.set_device_alias(&device_id, alias);
                        let cfg = monitor.config().clone();
                        let _ = save_default_config(&cfg);
                        if let Ok(mut s) = agent_server.lock() {
                            s.set_config(cfg.clone());
                        }
                        last_snap = monitor.sample(false);
                        let _ = evt_tx.send(WorkerEvent::ConfigSynced(Box::new(cfg)));
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::AddCustomUsbRule(rule)) => {
                        monitor.add_custom_usb_rule(rule);
                        let cfg = monitor.config().clone();
                        let _ = save_default_config(&cfg);
                        if let Ok(mut s) = agent_server.lock() {
                            s.set_config(cfg.clone());
                        }
                        last_snap = monitor.sample(false);
                        let _ = evt_tx.send(WorkerEvent::ConfigSynced(Box::new(cfg)));
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        last_poll = Instant::now();
                    }
                    Ok(WorkerCommand::RemoveCustomUsbRule(idx)) => {
                        monitor.remove_custom_usb_rule(idx);
                        let cfg = monitor.config().clone();
                        let _ = save_default_config(&cfg);
                        if let Ok(mut s) = agent_server.lock() {
                            s.set_config(cfg.clone());
                        }
                        last_snap = monitor.sample(false);
                        let _ = evt_tx.send(WorkerEvent::ConfigSynced(Box::new(cfg)));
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
                    Ok(WorkerCommand::PruneLogs) => {
                        let s_removed = monitor.prune_logs();
                        let cfg = monitor.config().clone();
                        let ap = resolve_audit_log_path(&cfg);
                        let a_removed = prune_audit_log(
                            &ap,
                            cfg.audit_log_max_events,
                            cfg.audit_log_max_age_days,
                        )
                        .unwrap_or(0);
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::MaintenanceNotice(format!(
                            "Pruned {s_removed} session log(s) and {a_removed} audit event(s)"
                        )));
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
                    Ok(WorkerCommand::RunAgentTool {
                        name,
                        args_json,
                        allow_writes,
                    }) => {
                        let (ok, payload_json, summary, tasks) = match agent_server.lock() {
                            Ok(mut srv) => {
                                srv.set_mode(monitor.mode());
                                srv.set_config(monitor.config().clone());
                                srv.set_allow_writes(allow_writes);
                                let (ok, pretty, sum) = match serde_json::from_str::<
                                    serde_json::Value,
                                >(
                                    if args_json.trim().is_empty() {
                                        "{}"
                                    } else {
                                        &args_json
                                    },
                                ) {
                                    Ok(val) => {
                                        let (ok, payload, summary) = srv.call_tool(&name, &val);
                                        let pretty = serde_json::to_string_pretty(&payload)
                                            .unwrap_or_else(|_| summary.clone());
                                        (ok, pretty, summary)
                                    }
                                    Err(e) => (
                                        false,
                                        format!(
                                            "{{\n  \"error\": \"Invalid JSON arguments: {e}\"\n}}"
                                        ),
                                        format!("Invalid JSON args: {e}"),
                                    ),
                                };
                                (ok, pretty, sum, srv.list_tasks())
                            }
                            Err(_) => (
                                false,
                                "{\"error\":\"MCP server lock poisoned\"}".into(),
                                "Server lock poisoned".into(),
                                Vec::new(),
                            ),
                        };
                        monitor.push_log(
                            if ok {
                                CheckSeverity::Info
                            } else {
                                CheckSeverity::Warn
                            },
                            None,
                            None,
                            format!("Agent tool `{name}`: {summary}"),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::AgentTasksSnapshot(tasks));
                        let _ = evt_tx.send(WorkerEvent::AgentToolResult {
                            tool: name,
                            ok,
                            summary,
                            payload_json,
                        });
                    }
                    Ok(WorkerCommand::RunAgentRpc {
                        channel,
                        request_json,
                        allow_writes,
                    }) => {
                        let (ok, payload_json, summary, tasks) = match agent_server.lock() {
                            Ok(mut srv) => {
                                srv.set_mode(monitor.mode());
                                srv.set_config(monitor.config().clone());
                                srv.set_allow_writes(allow_writes);
                                let (resp_opt, notes) =
                                    srv.handle_json_rpc_with_notifications(&request_json);
                                let tasks = srv.list_tasks();
                                match resp_opt {
                                    Some(raw) => {
                                        let parsed =
                                            serde_json::from_str::<serde_json::Value>(&raw)
                                                .unwrap_or_else(
                                                    |_| serde_json::json!({ "raw": raw }),
                                                );
                                        let has_err = parsed.get("error").is_some();
                                        let is_err = parsed
                                            .get("result")
                                            .and_then(|r| r.get("isError"))
                                            .and_then(serde_json::Value::as_bool)
                                            .unwrap_or(false);
                                        let ok = !has_err && !is_err;
                                        let out_val = if notes.is_empty() {
                                            parsed
                                        } else {
                                            serde_json::json!({
                                                "notifications": notes,
                                                "response": parsed
                                            })
                                        };
                                        let pretty =
                                            serde_json::to_string_pretty(&out_val).unwrap_or(raw);
                                        let sum = if has_err {
                                            let code = out_val
                                                .get("error")
                                                .or_else(|| {
                                                    out_val
                                                        .get("response")
                                                        .and_then(|r| r.get("error"))
                                                })
                                                .and_then(|e| e.get("code"))
                                                .and_then(serde_json::Value::as_i64)
                                                .unwrap_or(0);
                                            format!("JSON-RPC error {code}")
                                        } else if notes.is_empty() {
                                            "JSON-RPC 200 OK".into()
                                        } else {
                                            format!("JSON-RPC OK ({} notification(s))", notes.len())
                                        };
                                        (ok, pretty, sum, tasks)
                                    }
                                    None => (
                                        true,
                                        "{\"notification\": \"processed (no reply frame)\"}".into(),
                                        "Notification delivered".into(),
                                        tasks,
                                    ),
                                }
                            }
                            Err(_) => (
                                false,
                                "{\"error\":\"MCP server lock poisoned\"}".into(),
                                "Server lock poisoned".into(),
                                Vec::new(),
                            ),
                        };
                        let _ = evt_tx.send(WorkerEvent::AgentTasksSnapshot(tasks));
                        let _ = evt_tx.send(WorkerEvent::AgentRpcResult {
                            channel,
                            ok,
                            summary,
                            payload_json,
                        });
                    }
                    Ok(WorkerCommand::StartMcpHttp { bind, allow_writes }) => {
                        if let Some(mut old) = mcp_http.take() {
                            old.stop();
                        }
                        if let Ok(mut s) = agent_server.lock() {
                            s.set_mode(monitor.mode());
                            s.set_config(monitor.config().clone());
                            s.set_allow_writes(allow_writes);
                        }
                        match spawn_mcp_http_server(
                            Arc::clone(&agent_server),
                            McpHttpConfig {
                                bind: bind.clone(),
                                allowed_origins: monitor.config().mcp_http_allowed_origins.clone(),
                                auth_token: monitor
                                    .config()
                                    .mcp_http_auth_token
                                    .clone()
                                    .filter(|s| !s.trim().is_empty()),
                            },
                        ) {
                            Ok(handle) => {
                                let url = handle.endpoint_url();
                                monitor.push_log(
                                    CheckSeverity::Pass,
                                    None,
                                    None,
                                    format!("MCP Streamable HTTP listening at {url}"),
                                );
                                mcp_http = Some(handle);
                                last_snap.logs = monitor.logs().to_vec();
                                let _ =
                                    evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                                let _ = evt_tx.send(WorkerEvent::McpHttpStatus {
                                    running: true,
                                    url: url.clone(),
                                    message: format!("Listening at {url}"),
                                });
                            }
                            Err(e) => {
                                let _ = evt_tx.send(WorkerEvent::McpHttpStatus {
                                    running: false,
                                    url: format!("http://{bind}/mcp"),
                                    message: format!("Bind failed: {e}"),
                                });
                            }
                        }
                    }
                    Ok(WorkerCommand::StopMcpHttp) => {
                        if let Some(mut h) = mcp_http.take() {
                            h.stop();
                        }
                        monitor.push_log(
                            CheckSeverity::Info,
                            None,
                            None,
                            "MCP Streamable HTTP server stopped".into(),
                        );
                        last_snap.logs = monitor.logs().to_vec();
                        let _ = evt_tx.send(WorkerEvent::Snapshot(Box::new(last_snap.clone())));
                        let _ = evt_tx.send(WorkerEvent::McpHttpStatus {
                            running: false,
                            url: String::new(),
                            message: "Stopped".into(),
                        });
                    }
                    Ok(WorkerCommand::RefreshAgentTasks) => {
                        let tasks = agent_server
                            .lock()
                            .map(|s| s.list_tasks())
                            .unwrap_or_default();
                        let _ = evt_tx.send(WorkerEvent::AgentTasksSnapshot(tasks));
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let effective_interval = if monitor.soak_running() {
                            poll_interval.min(Duration::from_millis(600))
                        } else {
                            poll_interval
                        };
                        // Hotplug: resample as soon as the USB device list changes
                        // instead of waiting for the next poll tick.
                        let hotplug = if monitor.config().usb_hotplug_enabled
                            && !monitor.mode().is_simulated()
                        {
                            let fp = usb_fingerprint();
                            let changed = fp != usb_fp;
                            usb_fp = fp;
                            changed
                        } else {
                            false
                        };
                        if (!paused || monitor.soak_running())
                            && (hotplug || last_poll.elapsed() >= effective_interval)
                        {
                            last_snap = monitor.sample(monitor.soak_running());
                            if mcp_http.is_some()
                                && let Ok(srv) = agent_server.lock()
                            {
                                let _ =
                                    evt_tx.send(WorkerEvent::AgentTasksSnapshot(srv.list_tasks()));
                            }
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
