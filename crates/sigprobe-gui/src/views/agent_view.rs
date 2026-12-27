use crate::app::WorkerCommand;
use crate::views::{
    clear_listbox, make_badge, make_metric_strip, make_plain_row, make_section_header,
    make_stacked_field, set_badge_style, set_value_tone,
};
use gtk4::gdk;
use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::{Value, json};
use sigprobe_core::mcp::{
    AgentAuditEvent, MCP_EXT_TASKS, MCP_META_CLIENT_CAPABILITIES, MCP_META_PROTOCOL_VERSION,
    MCP_PROTOCOL_VERSION, McpTaskSnapshot, McpToolSpec, clear_audit_log,
    generate_mcp_client_config_with_transport, load_audit_events, mcp_prompts,
    mcp_resource_templates, mcp_resources, mcp_tools, resolve_audit_log_path,
};
use sigprobe_core::model::{BenchSnapshot, ProbeConfig};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;

const CLIENTS: &[(&str, &str)] = &[
    ("antigravity", "Antigravity / Gemini"),
    ("claude", "Claude Code / Desktop"),
    ("codex", "Codex CLI (TOML)"),
    ("cursor", "Cursor"),
    ("generic", "Generic MCP"),
];

const TRANSPORTS: &[(&str, &str)] = &[
    ("stdio", "stdio (subprocess)"),
    ("http", "Streamable HTTP (POST /mcp)"),
];

const AGENT_MODES: &[(&str, &str)] = &[
    ("live", "Live Hardware"),
    ("sim-fleet", "Sim: 6-Board Lab Fleet"),
    ("sim-nominal", "Sim: Nominal Bench"),
    ("sim-weak-jtag", "Sim: Weak JTAG Clock"),
    ("sim-floating-vtref", "Sim: Floating VTref"),
    ("sim-cheetah-miso", "Sim: Cheetah MISO Stuck"),
    ("sim-renesas-uart", "Sim: Renesas UART Fault"),
];

const TOOL_CATEGORIES: &[&str] = &[
    "All",
    "Diagnostics",
    "JTAG / SWD",
    "SPI / Cheetah",
    "Renesas UART",
    "Flasher",
    "Lab / System",
    "Config",
];

#[derive(Clone)]
pub struct AgentPage {
    root: gtk4::ScrolledWindow,
    inner_stack: gtk4::Stack,
    policy_badge: gtk4::Label,
    metric_policy: gtk4::Label,
    metric_events: gtk4::Label,
    metric_http: gtk4::Label,
    cli_row: adw::ActionRow,
    cli_badge: gtk4::Label,
    openocd_row: adw::ActionRow,
    openocd_badge: gtk4::Label,
    groups_row: adw::ActionRow,
    groups_badge: gtk4::Label,
    http_badge: gtk4::Label,
    http_btn: gtk4::Button,
    http_running: Rc<Cell<bool>>,
    http_status_lbl: gtk4::Label,
    allow_writes: Rc<Cell<bool>>,
    syncing: Rc<Cell<bool>>,
    bind_entry: gtk4::Entry,
    write_sw: gtk4::Switch,
    regen_cfg: Rc<dyn Fn()>,
    resp_badge: gtk4::Label,
    resp_summary_lbl: gtk4::Label,
    resp_buffer: gtk4::TextBuffer,
    run_btn: gtk4::Button,
    diagnose_btn: gtk4::Button,
    res_badge: gtk4::Label,
    res_summary_lbl: gtk4::Label,
    res_buffer: gtk4::TextBuffer,
    proto_badge: gtk4::Label,
    proto_summary_lbl: gtk4::Label,
    proto_buffer: gtk4::TextBuffer,
    tasks_list: gtk4::ListBox,
    cmd_tx: Sender<WorkerCommand>,
    audit_path: Rc<RefCell<PathBuf>>,
    audit_row: adw::ActionRow,
    audit_list: gtk4::ListBox,
    audit_filter: Rc<Cell<u8>>,
    audit_search: Rc<RefCell<String>>,
    last_audit_fp: Rc<RefCell<String>>,
    config_text: Rc<RefCell<String>>,
}

impl AgentPage {
    pub fn new(
        window: &adw::ApplicationWindow,
        cmd_tx: Sender<WorkerCommand>,
        config_state: Rc<RefCell<ProbeConfig>>,
        on_toast: Rc<dyn Fn(&str)>,
    ) -> Self {
        let init_cfg = config_state.borrow().clone();
        let tools = Rc::new(mcp_tools());
        let audit_path = Rc::new(RefCell::new(resolve_audit_log_path(&init_cfg)));
        let allow_writes = Rc::new(Cell::new(init_cfg.mcp_allow_writes_default));
        let syncing = Rc::new(Cell::new(false));
        let http_running = Rc::new(Cell::new(false));
        let default_idx = tools
            .iter()
            .position(|t| t.name == "sigprobe_diagnose")
            .unwrap_or(0);
        let selected_tool: Rc<RefCell<McpToolSpec>> =
            Rc::new(RefCell::new(tools[default_idx].clone()));
        let config_text = Rc::new(RefCell::new(String::new()));
        let cli_bin = detect_cli_binary();

        let content = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .margin_top(14)
            .margin_bottom(20)
            .margin_start(18)
            .margin_end(18)
            .build();

        let inner_stack = gtk4::Stack::builder()
            .transition_type(gtk4::StackTransitionType::Crossfade)
            .transition_duration(90)
            .vexpand(true)
            .build();

        // === Header Row ===
        let hdr_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();

        let swatch = gtk4::Box::builder()
            .width_request(8)
            .height_request(8)
            .valign(gtk4::Align::Center)
            .build();
        swatch.add_css_class("proto-swatch");
        swatch.add_css_class("swatch-jtag");

        let title_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        let title_lbl = gtk4::Label::builder()
            .label("Agent Hub")
            .xalign(0.0)
            .build();
        title_lbl.add_css_class("title-2");
        let sub_lbl = gtk4::Label::builder()
            .label("MCP 2026-07-28 server, tools, resources, tasks & audit log")
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        sub_lbl.add_css_class("caption");
        sub_lbl.add_css_class("dim-label");
        title_col.append(&title_lbl);
        title_col.append(&sub_lbl);

        let policy_badge = make_badge("READ-ONLY", "badge-ok");
        policy_badge.set_valign(gtk4::Align::Center);

        let tab_switcher = gtk4::StackSwitcher::builder()
            .stack(&inner_stack)
            .valign(gtk4::Align::Center)
            .build();
        tab_switcher.add_css_class("sigprobe-tabs");

        hdr_row.append(&swatch);
        hdr_row.append(&title_col);
        hdr_row.append(&policy_badge);
        hdr_row.append(&tab_switcher);

        // === Hairline Metric Strip ===
        let tool_count_str = tools.len().to_string();
        let (metric_strip, metrics) = make_metric_strip(&[
            ("PROTOCOL", &format!("MCP {MCP_PROTOCOL_VERSION}")),
            ("TOOLS / EXT", &format!("{tool_count_str} · tasks")),
            ("WRITE POLICY", "Read-only"),
            ("HTTP SERVER", "Stopped"),
            ("AUDIT EVENTS", "0"),
        ]);
        let metric_policy = metrics[2].clone();
        let metric_http = metrics[3].clone();
        let metric_events = metrics[4].clone();
        set_value_tone(&metrics[0], "val-cyan");
        set_value_tone(&metrics[1], "val-violet");
        set_value_tone(&metric_policy, "val-ok");

        // =====================================================================
        // TAB 1: Setup (stdio + Streamable HTTP)
        // =====================================================================
        let setup_cols = gtk4::Paned::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .position(396)
            .resize_start_child(false)
            .resize_end_child(true)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .build();
        setup_cols.add_css_class("sigprobe-split");

        let setup_left = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .margin_end(10)
            .width_request(330)
            .build();

        let cfg_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(9)
            .build();
        cfg_panel.add_css_class("panel-surface");
        cfg_panel.append(&make_section_header(
            "MCP CLIENT & TRANSPORT",
            None::<&gtk4::Widget>,
        ));

        let tx_labels: Vec<&str> = TRANSPORTS.iter().map(|(_, l)| *l).collect();
        let tx_dd = gtk4::DropDown::from_strings(&tx_labels);
        tx_dd.set_hexpand(true);
        cfg_panel.append(&make_stacked_field("TRANSPORT", &tx_dd));

        let client_labels: Vec<&str> = CLIENTS.iter().map(|(_, l)| *l).collect();
        let client_dd = gtk4::DropDown::from_strings(&client_labels);
        client_dd.set_hexpand(true);
        cfg_panel.append(&make_stacked_field("AI CLIENT FORMAT", &client_dd));

        let mode_labels: Vec<&str> = AGENT_MODES.iter().map(|(_, l)| *l).collect();
        let mode_dd = gtk4::DropDown::from_strings(&mode_labels);
        mode_dd.set_hexpand(true);
        cfg_panel.append(&make_stacked_field("DEFAULT SERVER MODE", &mode_dd));

        let http_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(6)
            .build();
        let bind_entry = gtk4::Entry::builder()
            .text(&init_cfg.mcp_http_bind)
            .hexpand(true)
            .build();
        bind_entry.add_css_class("monospace");
        let http_btn = gtk4::Button::builder()
            .label("Start HTTP")
            .valign(gtk4::Align::Center)
            .build();
        http_btn.add_css_class("suggested-action");
        let http_badge = make_badge("OFF", "badge-neutral");
        http_badge.set_valign(gtk4::Align::Center);
        http_row.append(&bind_entry);
        http_row.append(&http_btn);
        http_row.append(&http_badge);
        cfg_panel.append(&make_stacked_field(
            "EMBEDDED STREAMABLE HTTP (POST /mcp)",
            &http_row,
        ));
        let http_status_lbl = gtk4::Label::builder()
            .label("Localhost-only · Origin 403 guard · stateless 2026-07-28")
            .xalign(0.0)
            .width_chars(10)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        http_status_lbl.add_css_class("caption");
        http_status_lbl.add_css_class("dim-label");
        cfg_panel.append(&http_status_lbl);

        let write_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();
        write_row.add_css_class("compact-switch-row");
        let write_lbl = gtk4::Label::builder()
            .label("Arm flash write & erase tools")
            .xalign(0.0)
            .hexpand(true)
            .valign(gtk4::Align::Center)
            .build();
        let write_sw = gtk4::Switch::builder()
            .active(init_cfg.mcp_allow_writes_default)
            .valign(gtk4::Align::Center)
            .build();
        write_row.append(&write_lbl);
        write_row.append(&write_sw);
        cfg_panel.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
        cfg_panel.append(&write_row);

        let ready_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(6)
            .build();
        ready_panel.append(&make_section_header(
            "AGENT READINESS",
            None::<&gtk4::Widget>,
        ));

        let ready_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .valign(gtk4::Align::Start)
            .build();
        ready_list.add_css_class("boxed-list");

        let cli_row = make_plain_row("sigprobe-cli Binary", &cli_bin);
        cli_row.set_subtitle_lines(1);
        let cli_exists = PathBuf::from(&cli_bin).exists() || which_exists(&cli_bin);
        let cli_badge = make_badge(
            if cli_exists { "READY" } else { "BUILD" },
            if cli_exists { "badge-ok" } else { "badge-warn" },
        );
        cli_badge.set_valign(gtk4::Align::Center);
        cli_row.add_suffix(&cli_badge);

        let openocd_row = make_plain_row("OpenOCD Backend", "Checking…");
        let openocd_badge = make_badge("CHECK", "badge-neutral");
        openocd_badge.set_valign(gtk4::Align::Center);
        openocd_row.add_suffix(&openocd_badge);

        let groups_row = make_plain_row("Device Access Groups", "Checking…");
        let groups_badge = make_badge("CHECK", "badge-neutral");
        groups_badge.set_valign(gtk4::Align::Center);
        groups_row.add_suffix(&groups_badge);

        let audit_row = make_plain_row(
            "Shared Audit Stream",
            &audit_path.borrow().display().to_string(),
        );
        audit_row.set_subtitle_lines(1);
        let audit_badge = make_badge("JSONL", "badge-info");
        audit_badge.set_valign(gtk4::Align::Center);
        audit_row.add_suffix(&audit_badge);

        ready_list.append(&cli_row);
        ready_list.append(&openocd_row);
        ready_list.append(&groups_row);
        ready_list.append(&audit_row);
        ready_panel.append(&ready_list);

        setup_left.append(&cfg_panel);
        setup_left.append(&ready_panel);

        // Right column
        let setup_right = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .hexpand(true)
            .build();

        let cfg_frame = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(0)
            .build();
        cfg_frame.add_css_class("terminal-frame");

        let cfg_hdr = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        cfg_hdr.add_css_class("terminal-header");
        let cfg_hdr_lbl = gtk4::Label::builder()
            .label("GENERATED MCP 2026-07-28 CONFIG")
            .xalign(0.0)
            .hexpand(true)
            .valign(gtk4::Align::Center)
            .build();
        cfg_hdr_lbl.add_css_class("section-kicker");
        let copy_cfg_btn = gtk4::Button::builder()
            .label("Copy Config")
            .valign(gtk4::Align::Center)
            .build();
        copy_cfg_btn.add_css_class("btn-probe");
        let save_cfg_btn = gtk4::Button::builder()
            .label("Save…")
            .valign(gtk4::Align::Center)
            .build();
        cfg_hdr.append(&cfg_hdr_lbl);
        cfg_hdr.append(&copy_cfg_btn);
        cfg_hdr.append(&save_cfg_btn);

        let cfg_view = gtk4::TextView::builder()
            .editable(false)
            .monospace(true)
            .wrap_mode(gtk4::WrapMode::None)
            .top_margin(10)
            .bottom_margin(10)
            .left_margin(12)
            .right_margin(12)
            .build();
        cfg_view.add_css_class("console-view");
        let cfg_buffer = cfg_view.buffer();
        let cfg_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .height_request(205)
            .propagate_natural_height(false)
            .propagate_natural_width(false)
            .child(&cfg_view)
            .build();
        cfg_frame.append(&cfg_hdr);
        cfg_frame.append(&cfg_scroll);

        let cli_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .build();
        cli_panel.add_css_class("panel-surface");
        cli_panel.append(&make_section_header(
            "SHELL / HEADLESS AGENT COMMANDS",
            None::<&gtk4::Widget>,
        ));

        let cmd_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .valign(gtk4::Align::Start)
            .build();
        cmd_list.add_css_class("boxed-list");

        let shell_cmds = [
            (
                "MCP Streamable HTTP server (2026-07-28)",
                format!("{cli_bin} --mode live mcp-http --bind 127.0.0.1:8787"),
            ),
            (
                "MCP stdio server (read-only + back-compat)",
                format!("{cli_bin} --mode live mcp"),
            ),
            (
                "Root-cause JSON diagnosis",
                format!("{cli_bin} --mode sim-fleet diagnose --json"),
            ),
            (
                "Capabilities, extensions & probe catalog",
                format!("{cli_bin} capabilities"),
            ),
        ];
        for (label, cmd) in shell_cmds {
            let r = make_plain_row(label, &cmd);
            r.set_subtitle_lines(1);
            let copy_b = gtk4::Button::builder()
                .icon_name("edit-copy-symbolic")
                .tooltip_text("Copy command")
                .valign(gtk4::Align::Center)
                .build();
            copy_b.add_css_class("flat");
            let c_str = cmd.clone();
            let toast_c = Rc::clone(&on_toast);
            copy_b.connect_clicked(move |_| {
                if let Some(d) = gdk::Display::default() {
                    d.clipboard().set_text(&c_str);
                    toast_c("Copied command");
                }
            });
            r.add_suffix(&copy_b);
            cmd_list.append(&r);
        }
        cli_panel.append(&cmd_list);

        setup_right.set_margin_start(10);
        setup_right.append(&cfg_frame);
        setup_right.append(&cli_panel);
        setup_cols.set_start_child(Some(&setup_left));
        setup_cols.set_end_child(Some(&setup_right));

        let regen_cfg: Rc<dyn Fn()> = {
            let tdd = tx_dd.clone();
            let cdd = client_dd.clone();
            let mdd = mode_dd.clone();
            let sw = write_sw.clone();
            let be = bind_entry.clone();
            let buf = cfg_buffer.clone();
            let txt_store = Rc::clone(&config_text);
            let bin = cli_bin.clone();
            Rc::new(move || {
                let transport = TRANSPORTS
                    .get(tdd.selected() as usize)
                    .map(|(k, _)| *k)
                    .unwrap_or("stdio");
                let client = CLIENTS
                    .get(cdd.selected() as usize)
                    .map(|(k, _)| *k)
                    .unwrap_or("antigravity");
                let mode = AGENT_MODES
                    .get(mdd.selected() as usize)
                    .map(|(k, _)| *k)
                    .unwrap_or("live");
                let bind = be.text().trim().to_string();
                let url = format!(
                    "http://{}/mcp",
                    if bind.is_empty() {
                        "127.0.0.1:8787"
                    } else {
                        &bind
                    }
                );
                let rendered = generate_mcp_client_config_with_transport(
                    client,
                    &bin,
                    mode,
                    sw.is_active(),
                    transport,
                    &url,
                );
                buf.set_text(&rendered);
                *txt_store.borrow_mut() = rendered;
            })
        };
        regen_cfg();
        for dd in [&tx_dd, &client_dd, &mode_dd] {
            let rc = Rc::clone(&regen_cfg);
            dd.connect_selected_notify(move |_| rc());
        }
        let rc_be = Rc::clone(&regen_cfg);
        bind_entry.connect_changed(move |_| rc_be());

        let tx_http = cmd_tx.clone();
        let hr_click = Rc::clone(&http_running);
        let be_click = bind_entry.clone();
        let aw_http = Rc::clone(&allow_writes);
        http_btn.connect_clicked(move |_| {
            if hr_click.get() {
                let _ = tx_http.send(WorkerCommand::StopMcpHttp);
            } else {
                let bind = be_click.text().trim().to_string();
                let _ = tx_http.send(WorkerCommand::StartMcpHttp {
                    bind: if bind.is_empty() {
                        "127.0.0.1:8787".into()
                    } else {
                        bind
                    },
                    allow_writes: aw_http.get(),
                });
            }
        });

        let ct_copy = Rc::clone(&config_text);
        let toast_cfg = Rc::clone(&on_toast);
        copy_cfg_btn.connect_clicked(move |_| {
            if let Some(d) = gdk::Display::default() {
                d.clipboard().set_text(&ct_copy.borrow());
                toast_cfg("Copied MCP 2026-07-28 config");
            }
        });

        let ct_save = Rc::clone(&config_text);
        let cdd_save = client_dd.clone();
        let win_save = window.clone();
        let toast_save = Rc::clone(&on_toast);
        save_cfg_btn.connect_clicked(move |_| {
            let is_codex =
                CLIENTS.get(cdd_save.selected() as usize).map(|(k, _)| *k) == Some("codex");
            let dialog = gtk4::FileDialog::builder()
                .title("Save SigProbe MCP Configuration")
                .initial_name(if is_codex {
                    "sigprobe-mcp.toml"
                } else {
                    "sigprobe-mcp.json"
                })
                .build();
            let payload = ct_save.borrow().clone();
            let toast = Rc::clone(&toast_save);
            dialog.save(Some(&win_save), gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res
                    && let Some(path) = file.path()
                {
                    match fs::write(&path, &payload) {
                        Ok(()) => toast("Saved MCP config file"),
                        Err(e) => toast(&format!("Save failed: {e}")),
                    }
                }
            });
        });

        // =====================================================================
        // TAB 2: Tools & Sandbox (all 34 tools + Schema toggle)
        // =====================================================================
        let sandbox_cols = gtk4::Paned::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .position(386)
            .resize_start_child(false)
            .resize_end_child(true)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .vexpand(true)
            .build();
        sandbox_cols.add_css_class("sigprobe-split");

        let tools_left = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .margin_end(10)
            .width_request(320)
            .build();

        let tool_search = gtk4::SearchEntry::builder()
            .placeholder_text(format!("Filter {} MCP tools…", tools.len()))
            .hexpand(true)
            .build();
        let cat_dd = gtk4::DropDown::from_strings(TOOL_CATEGORIES);
        let tools_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::Single)
            .valign(gtk4::Align::Start)
            .build();
        tools_list.add_css_class("boxed-list");

        let mut tool_rows: Vec<(usize, String, &'static str, gtk4::ListBoxRow)> = Vec::new();
        for (idx, t) in tools.iter().enumerate() {
            let row = make_plain_row(t.name, t.category);
            let suf = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(4)
                .valign(gtk4::Align::Center)
                .build();
            if t.supports_task {
                suf.append(&make_badge("TASK", "badge-violet"));
            }
            let badge = make_badge(
                if t.destructive {
                    "WRITE"
                } else if t.read_only {
                    "RO"
                } else {
                    "CFG"
                },
                if t.destructive {
                    "badge-warn"
                } else if t.read_only {
                    "badge-info"
                } else {
                    "badge-neutral"
                },
            );
            suf.append(&badge);
            row.add_suffix(&suf);
            tools_list.append(&row);
            tool_rows.push((
                idx,
                format!("{} {} {} {}", t.name, t.title, t.category, t.description)
                    .to_ascii_lowercase(),
                t.category,
                row.upcast::<gtk4::ListBoxRow>(),
            ));
        }

        let tools_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .min_content_height(390)
            .vexpand(true)
            .child(&tools_list)
            .build();

        tools_left.append(&tool_search);
        tools_left.append(&cat_dd);
        tools_left.append(&tools_scroll);

        let sandbox_right = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .hexpand(true)
            .build();

        let runner_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(9)
            .build();
        runner_panel.add_css_class("panel-surface");

        let runner_hdr = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(6)
            .build();
        let tool_title_lbl = gtk4::Label::builder()
            .label(tools[default_idx].name)
            .xalign(0.0)
            .hexpand(true)
            .build();
        tool_title_lbl.add_css_class("heading");
        tool_title_lbl.add_css_class("monospace");

        let tool_access_badge = make_badge("READ-ONLY", "badge-info");
        tool_access_badge.set_valign(gtk4::Align::Center);
        let example_btn = gtk4::Button::builder()
            .label("Example")
            .valign(gtk4::Align::Center)
            .build();
        let schema_btn = gtk4::Button::builder()
            .label("Schema")
            .valign(gtk4::Align::Center)
            .build();
        let diagnose_btn = gtk4::Button::builder()
            .label("Diagnose")
            .valign(gtk4::Align::Center)
            .build();
        diagnose_btn.add_css_class("btn-probe");
        let run_btn = gtk4::Button::builder()
            .label("Run Tool")
            .valign(gtk4::Align::Center)
            .build();
        run_btn.add_css_class("suggested-action");

        runner_hdr.append(&tool_title_lbl);
        runner_hdr.append(&tool_access_badge);
        runner_hdr.append(&example_btn);
        runner_hdr.append(&schema_btn);
        runner_hdr.append(&diagnose_btn);
        runner_hdr.append(&run_btn);

        let tool_desc_lbl = gtk4::Label::builder()
            .label(tools[default_idx].description)
            .xalign(0.0)
            .wrap(true)
            .build();
        tool_desc_lbl.add_css_class("caption");
        tool_desc_lbl.add_css_class("dim-label");

        let args_view = gtk4::TextView::builder()
            .editable(true)
            .monospace(true)
            .wrap_mode(gtk4::WrapMode::None)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(10)
            .right_margin(10)
            .build();
        args_view.add_css_class("console-view");
        let args_buffer = args_view.buffer();
        args_buffer.set_text(tools[default_idx].example_args_json);
        let args_scroll = gtk4::ScrolledWindow::builder()
            .min_content_height(76)
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .child(&args_view)
            .build();
        args_scroll.add_css_class("code-well");

        runner_panel.append(&runner_hdr);
        runner_panel.append(&tool_desc_lbl);
        runner_panel.append(&make_stacked_field("ARGUMENTS (JSON)", &args_scroll));

        let resp_frame = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(0)
            .vexpand(true)
            .build();
        resp_frame.add_css_class("terminal-frame");

        let resp_hdr = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        resp_hdr.add_css_class("terminal-header");
        let resp_summary_lbl = gtk4::Label::builder()
            .label("Select a tool and click Run Tool (or Schema to inspect input/output schemas)")
            .xalign(0.0)
            .hexpand(true)
            .width_chars(10)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        resp_summary_lbl.add_css_class("caption");
        resp_summary_lbl.add_css_class("monospace");
        let resp_badge = make_badge("IDLE", "badge-neutral");
        resp_badge.set_valign(gtk4::Align::Center);
        let copy_resp_btn = gtk4::Button::builder().label("Copy JSON").build();
        copy_resp_btn.add_css_class("flat");
        resp_hdr.append(&resp_summary_lbl);
        resp_hdr.append(&resp_badge);
        resp_hdr.append(&copy_resp_btn);

        let resp_view = gtk4::TextView::builder()
            .editable(false)
            .monospace(true)
            .wrap_mode(gtk4::WrapMode::None)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(14)
            .right_margin(14)
            .build();
        resp_view.add_css_class("console-view");
        let resp_buffer = resp_view.buffer();
        resp_buffer.set_text("{\n  \"status\": \"ready\",\n  \"protocol\": \"2026-07-28\"\n}\n");
        let resp_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .min_content_height(260)
            .vexpand(true)
            .child(&resp_view)
            .build();
        resp_frame.append(&resp_hdr);
        resp_frame.append(&resp_scroll);

        sandbox_right.set_margin_start(10);
        sandbox_right.append(&runner_panel);
        sandbox_right.append(&resp_frame);
        sandbox_cols.set_start_child(Some(&tools_left));
        sandbox_cols.set_end_child(Some(&sandbox_right));

        let tr_rc = Rc::new(tool_rows);
        let apply_tool_filter: Rc<dyn Fn()> = {
            let tr = Rc::clone(&tr_rc);
            let se = tool_search.clone();
            let cd = cat_dd.clone();
            Rc::new(move || {
                let q = se.text().trim().to_ascii_lowercase();
                let cat = TOOL_CATEGORIES
                    .get(cd.selected() as usize)
                    .copied()
                    .unwrap_or("All");
                for (_, hay, tcat, row) in tr.iter() {
                    let ok_cat = cat == "All" || *tcat == cat;
                    let ok_q = q.is_empty() || hay.contains(&q);
                    row.set_visible(ok_cat && ok_q);
                }
            })
        };
        let af1 = Rc::clone(&apply_tool_filter);
        tool_search.connect_search_changed(move |_| af1());
        let af2 = Rc::clone(&apply_tool_filter);
        cat_dd.connect_selected_notify(move |_| af2());

        let tools_sel = Rc::clone(&tools);
        let sel_ref = Rc::clone(&selected_tool);
        let ttl_ref = tool_title_lbl.clone();
        let desc_ref = tool_desc_lbl.clone();
        let acc_ref = tool_access_badge.clone();
        let ab_ref = args_buffer.clone();
        tools_list.connect_row_selected(move |_, row_opt| {
            if let Some(row) = row_opt
                && let Some(spec) = tools_sel.get(row.index() as usize)
            {
                *sel_ref.borrow_mut() = spec.clone();
                ttl_ref.set_label(spec.name);
                desc_ref.set_label(spec.description);
                set_badge_style(
                    &acc_ref,
                    if spec.destructive {
                        "DESTRUCTIVE"
                    } else if spec.read_only {
                        "READ-ONLY"
                    } else {
                        "CONFIG"
                    },
                    if spec.destructive {
                        "badge-warn"
                    } else if spec.read_only {
                        "badge-info"
                    } else {
                        "badge-neutral"
                    },
                );
                ab_ref.set_text(spec.example_args_json);
            }
        });
        if let Some((_, _, _, default_row)) = tr_rc.get(default_idx) {
            tools_list.select_row(Some(default_row));
        }

        let sel_ex = Rc::clone(&selected_tool);
        let ab_ex = args_buffer.clone();
        example_btn.connect_clicked(move |_| {
            ab_ex.set_text(sel_ex.borrow().example_args_json);
        });

        let sel_sch = Rc::clone(&selected_tool);
        let rb_sch = resp_badge.clone();
        let rs_sch = resp_summary_lbl.clone();
        let rbuf_sch = resp_buffer.clone();
        schema_btn.connect_clicked(move |_| {
            let s = sel_sch.borrow();
            let doc = json!({
                "name": s.name,
                "title": s.title,
                "readOnlyHint": s.read_only,
                "destructiveHint": s.destructive,
                "idempotentHint": s.idempotent,
                "supportsTask": s.supports_task,
                "inputSchema": s.input_schema,
                "outputSchema": s.output_schema
            });
            set_badge_style(&rb_sch, "SCHEMA", "badge-violet");
            rs_sch.set_label(&format!("{} — inputSchema & outputSchema", s.name));
            rbuf_sch.set_text(&serde_json::to_string_pretty(&doc).unwrap_or_default());
        });

        let tx_run = cmd_tx.clone();
        let sel_run = Rc::clone(&selected_tool);
        let ab_run = args_buffer.clone();
        let aw_run = Rc::clone(&allow_writes);
        let rb_run = resp_badge.clone();
        let rs_run = resp_summary_lbl.clone();
        let run_btn_dis = run_btn.clone();
        run_btn.connect_clicked(move |_| {
            let tool_name = sel_run.borrow().name.to_string();
            let args_json = ab_run
                .text(&ab_run.start_iter(), &ab_run.end_iter(), false)
                .to_string();
            set_badge_style(&rb_run, "RUNNING", "badge-info");
            rs_run.set_label(&format!("Executing {tool_name}…"));
            run_btn_dis.set_sensitive(false);
            let _ = tx_run.send(WorkerCommand::RunAgentTool {
                name: tool_name,
                args_json,
                allow_writes: aw_run.get(),
            });
        });

        let tx_diag = cmd_tx.clone();
        let rb_diag = resp_badge.clone();
        let rs_diag = resp_summary_lbl.clone();
        diagnose_btn.connect_clicked(move |_| {
            set_badge_style(&rb_diag, "RUNNING", "badge-info");
            rs_diag.set_label("Executing sigprobe_diagnose…");
            let _ = tx_diag.send(WorkerCommand::RunAgentTool {
                name: "sigprobe_diagnose".into(),
                args_json: "{\"active_probe\":true}".into(),
                allow_writes: false,
            });
        });

        let resp_copy_buf = resp_buffer.clone();
        let toast_resp = Rc::clone(&on_toast);
        copy_resp_btn.connect_clicked(move |_| {
            let text = resp_copy_buf
                .text(
                    &resp_copy_buf.start_iter(),
                    &resp_copy_buf.end_iter(),
                    false,
                )
                .to_string();
            if let Some(d) = gdk::Display::default() {
                d.clipboard().set_text(&text);
                toast_resp("Copied JSON response");
            }
        });

        // =====================================================================
        // TAB 3: Resources, Templates & Prompts
        // =====================================================================
        let res_cols = gtk4::Paned::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .position(440)
            .resize_start_child(false)
            .resize_end_child(true)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .vexpand(true)
            .build();
        res_cols.add_css_class("sigprobe-split");

        let res_left = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(10)
            .margin_end(10)
            .width_request(360)
            .build();

        let res_left_inner = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(10)
            .build();

        let uri_entry = gtk4::Entry::builder()
            .text("sigprobe://system/probes")
            .hexpand(true)
            .build();
        uri_entry.add_css_class("monospace");

        // Static resources
        res_left_inner.append(&make_section_header(
            "STATIC RESOURCES (5)",
            None::<&gtk4::Widget>,
        ));
        let static_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .valign(gtk4::Align::Start)
            .build();
        static_list.add_css_class("boxed-list");
        for item in mcp_resources().as_array().cloned().unwrap_or_default() {
            let uri = item["uri"].as_str().unwrap_or("").to_string();
            let name = item["name"].as_str().unwrap_or(&uri);
            let r = make_plain_row(name, &uri);
            r.set_subtitle_lines(1);
            let b = gtk4::Button::builder()
                .label("Read")
                .valign(gtk4::Align::Center)
                .build();
            b.add_css_class("btn-compact");
            let tx = cmd_tx.clone();
            let ue = uri_entry.clone();
            let u = uri.clone();
            b.connect_clicked(move |_| {
                ue.set_text(&u);
                let req = json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "resources/read",
                    "params": {
                        "_meta": { MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION },
                        "uri": u
                    }
                });
                let _ = tx.send(WorkerCommand::RunAgentRpc {
                    channel: "resource".into(),
                    request_json: req.to_string(),
                    allow_writes: false,
                });
            });
            r.add_suffix(&b);
            static_list.append(&r);
        }
        res_left_inner.append(&static_list);

        // Resource templates
        res_left_inner.append(&make_section_header(
            "RESOURCE TEMPLATES (4 · RFC 6570)",
            None::<&gtk4::Widget>,
        ));
        let tmpl_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .valign(gtk4::Align::Start)
            .build();
        tmpl_list.add_css_class("boxed-list");
        for item in mcp_resource_templates()
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let tmpl = item["uriTemplate"].as_str().unwrap_or("").to_string();
            let name = item["name"].as_str().unwrap_or(&tmpl);
            let sample = tmpl
                .replace("{kind}", "jtag")
                .replace("{slot}", "0")
                .replace("{family}", "rcar")
                .replace("{limit}", "10");
            let r = make_plain_row(name, &tmpl);
            r.set_subtitle_lines(1);
            let b = gtk4::Button::builder()
                .label("Try")
                .valign(gtk4::Align::Center)
                .build();
            b.add_css_class("btn-compact");
            let tx = cmd_tx.clone();
            let ue = uri_entry.clone();
            b.connect_clicked(move |_| {
                ue.set_text(&sample);
                let req = json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "resources/read",
                    "params": {
                        "_meta": { MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION },
                        "uri": sample
                    }
                });
                let _ = tx.send(WorkerCommand::RunAgentRpc {
                    channel: "resource".into(),
                    request_json: req.to_string(),
                    allow_writes: false,
                });
            });
            r.add_suffix(&b);
            tmpl_list.append(&r);
        }
        res_left_inner.append(&tmpl_list);

        // Prompts
        res_left_inner.append(&make_section_header(
            "GUIDED PROMPTS (5)",
            None::<&gtk4::Widget>,
        ));
        let prompt_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .valign(gtk4::Align::Start)
            .build();
        prompt_list.add_css_class("boxed-list");
        for item in mcp_prompts().as_array().cloned().unwrap_or_default() {
            let pname = item["name"].as_str().unwrap_or("").to_string();
            let desc = item["description"].as_str().unwrap_or("");
            let r = make_plain_row(&pname, desc);
            r.set_subtitle_lines(1);
            let b = gtk4::Button::builder()
                .label("Get")
                .valign(gtk4::Align::Center)
                .build();
            b.add_css_class("btn-compact");
            let tx = cmd_tx.clone();
            let pn = pname.clone();
            b.connect_clicked(move |_| {
                let args = match pn.as_str() {
                    "verify_firmware_release" => {
                        json!({ "file": "/tmp/sigprobe-renesas-sample.mot" })
                    }
                    "regression_check" => json!({ "baseline_path": "/tmp/sigprobe-golden.json" }),
                    "inspect_boot_failure" => json!({ "addr": "0x00000000", "slot": "0" }),
                    _ => json!({}),
                };
                let req = json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "prompts/get",
                    "params": {
                        "_meta": { MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION },
                        "name": pn,
                        "arguments": args
                    }
                });
                let _ = tx.send(WorkerCommand::RunAgentRpc {
                    channel: "resource".into(),
                    request_json: req.to_string(),
                    allow_writes: false,
                });
            });
            r.add_suffix(&b);
            prompt_list.append(&r);
        }
        res_left_inner.append(&prompt_list);

        let res_left_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vexpand(true)
            .min_content_height(420)
            .child(&res_left_inner)
            .build();
        res_left.append(&res_left_scroll);

        let res_right = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(10)
            .hexpand(true)
            .build();

        let uri_bar = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        let read_uri_btn = gtk4::Button::builder()
            .label("Read URI")
            .valign(gtk4::Align::Center)
            .build();
        read_uri_btn.add_css_class("suggested-action");
        let complete_btn = gtk4::Button::builder()
            .label("Complete")
            .valign(gtk4::Align::Center)
            .build();
        uri_bar.append(&uri_entry);
        uri_bar.append(&complete_btn);
        uri_bar.append(&read_uri_btn);

        let res_frame = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(0)
            .vexpand(true)
            .build();
        res_frame.add_css_class("terminal-frame");
        let res_hdr = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        res_hdr.add_css_class("terminal-header");
        let res_summary_lbl = gtk4::Label::builder()
            .label("Click Read / Try / Get on any resource, template, or prompt")
            .xalign(0.0)
            .hexpand(true)
            .width_chars(10)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        res_summary_lbl.add_css_class("caption");
        res_summary_lbl.add_css_class("monospace");
        let res_badge = make_badge("IDLE", "badge-neutral");
        res_badge.set_valign(gtk4::Align::Center);
        let res_copy_btn = gtk4::Button::builder().label("Copy").build();
        res_copy_btn.add_css_class("flat");
        res_hdr.append(&res_summary_lbl);
        res_hdr.append(&res_badge);
        res_hdr.append(&res_copy_btn);

        let res_view = gtk4::TextView::builder()
            .editable(false)
            .monospace(true)
            .wrap_mode(gtk4::WrapMode::WordChar)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(14)
            .right_margin(14)
            .build();
        res_view.add_css_class("console-view");
        let res_buffer = res_view.buffer();
        res_buffer.set_text("{\n  \"hint\": \"Browse static resources, dynamic RFC-6570 templates, and guided prompts on the left.\"\n}\n");
        let res_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .propagate_natural_width(false)
            .propagate_natural_height(false)
            .vexpand(true)
            .min_content_height(320)
            .child(&res_view)
            .build();
        res_frame.append(&res_hdr);
        res_frame.append(&res_scroll);

        res_right.set_margin_start(10);
        res_right.append(&uri_bar);
        res_right.append(&res_frame);
        res_cols.set_start_child(Some(&res_left));
        res_cols.set_end_child(Some(&res_right));

        let tx_ru = cmd_tx.clone();
        let ue_ru = uri_entry.clone();
        read_uri_btn.connect_clicked(move |_| {
            let u = ue_ru.text().trim().to_string();
            let req = json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "resources/read",
                "params": {
                    "_meta": { MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION },
                    "uri": u
                }
            });
            let _ = tx_ru.send(WorkerCommand::RunAgentRpc {
                channel: "resource".into(),
                request_json: req.to_string(),
                allow_writes: false,
            });
        });

        let tx_cmp = cmd_tx.clone();
        complete_btn.connect_clicked(move |_| {
            let req = json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "completion/complete",
                "params": {
                    "_meta": { MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION },
                    "ref": { "type": "ref/resource", "uri": "sigprobe://flash/preset/{family}" },
                    "argument": { "name": "family", "value": "r" }
                }
            });
            let _ = tx_cmp.send(WorkerCommand::RunAgentRpc {
                channel: "resource".into(),
                request_json: req.to_string(),
                allow_writes: false,
            });
        });

        let rcb = res_buffer.clone();
        let toast_rcb = Rc::clone(&on_toast);
        res_copy_btn.connect_clicked(move |_| {
            let text = rcb
                .text(&rcb.start_iter(), &rcb.end_iter(), false)
                .to_string();
            if let Some(d) = gdk::Display::default() {
                d.clipboard().set_text(&text);
                toast_rcb("Copied resource output");
            }
        });

        // =====================================================================
        // TAB 4: Tasks & Protocol (MCP 2026-07-28 tester + live task handles)
        // =====================================================================
        let proto_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .vexpand(true)
            .build();

        let proto_top = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(true)
            .spacing(14)
            .build();

        let rpc_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .hexpand(true)
            .build();
        rpc_panel.add_css_class("panel-surface");
        rpc_panel.append(&make_section_header(
            "MCP 2026-07-28 JSON-RPC TESTER",
            None::<&gtk4::Widget>,
        ));

        let preset_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(6)
            .build();
        let rpc_view = gtk4::TextView::builder()
            .editable(true)
            .monospace(true)
            .wrap_mode(gtk4::WrapMode::None)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(10)
            .right_margin(10)
            .build();
        rpc_view.add_css_class("console-view");
        let rpc_buffer = rpc_view.buffer();
        let default_discover = serde_json::to_string_pretty(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "server/discover",
            "params": {
                "_meta": {
                    MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION,
                    MCP_META_CLIENT_CAPABILITIES: { "extensions": { MCP_EXT_TASKS: {} } }
                }
            }
        }))
        .unwrap_or_default();
        rpc_buffer.set_text(&default_discover);

        let presets: Vec<(&str, Value)> = vec![
            (
                "Discover",
                json!({
                    "jsonrpc": "2.0", "id": 1, "method": "server/discover",
                    "params": { "_meta": { MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION } }
                }),
            ),
            (
                "Templates",
                json!({
                    "jsonrpc": "2.0", "id": 2, "method": "resources/templates/list",
                    "params": { "_meta": { MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION } }
                }),
            ),
            (
                "Async Soak",
                json!({
                    "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                    "params": {
                        "_meta": {
                            MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION,
                            MCP_META_CLIENT_CAPABILITIES: { "extensions": { MCP_EXT_TASKS: {} } }
                        },
                        "name": "sigprobe_soak",
                        "arguments": { "cycles": 4, "interval_ms": 200, "as_task": true }
                    }
                }),
            ),
            (
                "Bad Ver (-32022)",
                json!({
                    "jsonrpc": "2.0", "id": 4, "method": "tools/list",
                    "params": { "_meta": { MCP_META_PROTOCOL_VERSION: "1999-01-01" } }
                }),
            ),
        ];
        for (lbl, payload) in presets {
            let b = gtk4::Button::builder().label(lbl).build();
            b.add_css_class("cmd-chip");
            let rb = rpc_buffer.clone();
            let pretty = serde_json::to_string_pretty(&payload).unwrap_or_default();
            b.connect_clicked(move |_| rb.set_text(&pretty));
            preset_row.append(&b);
        }
        let send_rpc_btn = gtk4::Button::builder()
            .label("Send RPC")
            .valign(gtk4::Align::Center)
            .build();
        send_rpc_btn.add_css_class("suggested-action");
        send_rpc_btn.set_hexpand(false);
        preset_row.append(&send_rpc_btn);

        let rpc_scroll = gtk4::ScrolledWindow::builder()
            .height_request(145)
            .propagate_natural_height(false)
            .propagate_natural_width(false)
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .child(&rpc_view)
            .build();
        rpc_scroll.add_css_class("code-well");

        rpc_panel.append(&preset_row);
        rpc_panel.append(&rpc_scroll);

        // Right top: Live Tasks panel
        let tasks_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .build();
        tasks_panel.add_css_class("panel-surface");
        let tasks_refresh_btn = gtk4::Button::builder()
            .label("Refresh")
            .valign(gtk4::Align::Center)
            .build();
        tasks_refresh_btn.add_css_class("btn-compact");
        tasks_panel.append(&make_section_header(
            "DURABLE TASKS (io.modelcontextprotocol/tasks)",
            Some(&tasks_refresh_btn),
        ));
        let tasks_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .valign(gtk4::Align::Start)
            .build();
        tasks_list.add_css_class("boxed-list");
        let tasks_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .height_request(145)
            .propagate_natural_height(false)
            .child(&tasks_list)
            .build();
        tasks_panel.append(&tasks_scroll);

        proto_top.append(&rpc_panel);
        proto_top.append(&tasks_panel);

        let proto_frame = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(0)
            .vexpand(true)
            .build();
        proto_frame.add_css_class("terminal-frame");
        let proto_hdr = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        proto_hdr.add_css_class("terminal-header");
        let proto_summary_lbl = gtk4::Label::builder()
            .label("Send any MCP 2026-07-28 request above (including tasks/get, tasks/update, tasks/cancel)")
            .xalign(0.0)
            .hexpand(true)
            .width_chars(10)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        proto_summary_lbl.add_css_class("caption");
        proto_summary_lbl.add_css_class("monospace");
        let proto_badge = make_badge("READY", "badge-neutral");
        proto_badge.set_valign(gtk4::Align::Center);
        proto_hdr.append(&proto_summary_lbl);
        proto_hdr.append(&proto_badge);

        let proto_view = gtk4::TextView::builder()
            .editable(false)
            .monospace(true)
            .wrap_mode(gtk4::WrapMode::None)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(14)
            .right_margin(14)
            .build();
        proto_view.add_css_class("console-view");
        let proto_buffer = proto_view.buffer();
        proto_buffer.set_text("{\n  \"supportedVersions\": [\"2026-07-28\", \"2025-11-25\", \"2025-06-18\", \"2025-03-26\", \"2024-11-05\"],\n  \"extensions\": [\"io.modelcontextprotocol/tasks\"]\n}\n");
        let proto_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .vexpand(true)
            .min_content_height(240)
            .child(&proto_view)
            .build();
        proto_frame.append(&proto_hdr);
        proto_frame.append(&proto_scroll);

        proto_box.append(&proto_top);
        proto_box.append(&proto_frame);

        let tx_rpc = cmd_tx.clone();
        let rb_rpc = rpc_buffer.clone();
        let aw_rpc = Rc::clone(&allow_writes);
        send_rpc_btn.connect_clicked(move |_| {
            let text = rb_rpc
                .text(&rb_rpc.start_iter(), &rb_rpc.end_iter(), false)
                .to_string();
            let _ = tx_rpc.send(WorkerCommand::RunAgentRpc {
                channel: "protocol".into(),
                request_json: text,
                allow_writes: aw_rpc.get(),
            });
        });

        let tx_tref = cmd_tx.clone();
        tasks_refresh_btn.connect_clicked(move |_| {
            let _ = tx_tref.send(WorkerCommand::RefreshAgentTasks);
        });

        // =====================================================================
        // TAB 5: Activity Log
        // =====================================================================
        let audit_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .vexpand(true)
            .build();

        let audit_bar = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        let audit_search_entry = gtk4::SearchEntry::builder()
            .placeholder_text("Filter tool, mode, summary…")
            .hexpand(true)
            .build();
        let audit_filter_dd = gtk4::DropDown::from_strings(&["All", "Errors", "Denied", "Writes"]);
        let audit_refresh_btn = gtk4::Button::builder().label("Refresh").build();
        let audit_copy_btn = gtk4::Button::builder().label("Copy JSONL").build();
        let audit_clear_btn = gtk4::Button::builder().label("Clear Log").build();

        audit_bar.append(&audit_search_entry);
        audit_bar.append(&audit_filter_dd);
        audit_bar.append(&audit_refresh_btn);
        audit_bar.append(&audit_copy_btn);
        audit_bar.append(&audit_clear_btn);

        let audit_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .valign(gtk4::Align::Start)
            .build();
        audit_list.add_css_class("boxed-list");

        let audit_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .min_content_height(360)
            .vexpand(true)
            .child(&audit_list)
            .build();

        audit_box.append(&audit_bar);
        audit_box.append(&audit_scroll);

        inner_stack.add_titled(&setup_cols, Some("setup"), "Setup");
        inner_stack.add_titled(&sandbox_cols, Some("sandbox"), "Tools");
        inner_stack.add_titled(&res_cols, Some("resources"), "Resources");
        inner_stack.add_titled(&proto_box, Some("protocol"), "Tasks & RPC");
        inner_stack.add_titled(&audit_box, Some("activity"), "Activity");

        content.append(&hdr_row);
        content.append(&metric_strip);
        content.append(&inner_stack);

        let clamp = adw::Clamp::builder()
            .maximum_size(1560)
            .tightening_threshold(1200)
            .child(&content)
            .build();

        let root = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&clamp)
            .build();

        let page = Self {
            root,
            inner_stack,
            policy_badge,
            metric_policy,
            metric_events,
            metric_http,
            cli_row,
            cli_badge,
            openocd_row,
            openocd_badge,
            groups_row,
            groups_badge,
            http_badge,
            http_btn,
            http_running,
            http_status_lbl,
            allow_writes,
            syncing,
            bind_entry,
            write_sw,
            regen_cfg: Rc::clone(&regen_cfg),
            resp_badge,
            resp_summary_lbl,
            resp_buffer,
            run_btn,
            diagnose_btn,
            res_badge,
            res_summary_lbl,
            res_buffer,
            proto_badge,
            proto_summary_lbl,
            proto_buffer,
            tasks_list,
            cmd_tx,
            audit_path,
            audit_row,
            audit_list,
            audit_filter: Rc::new(Cell::new(0u8)),
            audit_search: Rc::new(RefCell::new(String::new())),
            last_audit_fp: Rc::new(RefCell::new("__init__".to_string())),
            config_text,
        };

        let p_sw = page.clone();
        let rc_sw = Rc::clone(&regen_cfg);
        page.write_sw.connect_active_notify(move |sw| {
            let armed = sw.is_active();
            p_sw.allow_writes.set(armed);
            if armed {
                set_badge_style(&p_sw.policy_badge, "WRITES ARMED", "badge-warn");
                p_sw.metric_policy.set_label("Armed");
                set_value_tone(&p_sw.metric_policy, "val-warn");
            } else {
                set_badge_style(&p_sw.policy_badge, "READ-ONLY", "badge-ok");
                p_sw.metric_policy.set_label("Read-only");
                set_value_tone(&p_sw.metric_policy, "val-ok");
            }
            if !p_sw.syncing.get() {
                rc_sw();
            }
        });

        let p_af = page.clone();
        audit_filter_dd.connect_selected_notify(move |dd| {
            p_af.audit_filter.set(dd.selected() as u8);
            p_af.last_audit_fp.borrow_mut().clear();
            p_af.refresh_audit_log();
        });
        let p_as = page.clone();
        audit_search_entry.connect_search_changed(move |e| {
            *p_as.audit_search.borrow_mut() = e.text().trim().to_ascii_lowercase();
            p_as.last_audit_fp.borrow_mut().clear();
            p_as.refresh_audit_log();
        });
        let p_ar = page.clone();
        audit_refresh_btn.connect_clicked(move |_| {
            p_ar.last_audit_fp.borrow_mut().clear();
            p_ar.refresh_audit_log();
        });
        let ap_copy = Rc::clone(&page.audit_path);
        let toast_ac = Rc::clone(&on_toast);
        audit_copy_btn.connect_clicked(move |_| {
            let raw = fs::read_to_string(&*ap_copy.borrow()).unwrap_or_default();
            if let Some(d) = gdk::Display::default() {
                d.clipboard().set_text(&raw);
                toast_ac("Copied agent audit JSONL");
            }
        });
        let p_aclr = page.clone();
        let toast_clr = Rc::clone(&on_toast);
        audit_clear_btn.connect_clicked(move |_| {
            let _ = clear_audit_log(&p_aclr.audit_path.borrow());
            p_aclr.last_audit_fp.borrow_mut().clear();
            p_aclr.refresh_audit_log();
            toast_clr("Cleared agent audit log");
        });

        page.update_tasks(&[]);
        page.refresh_audit_log();
        page
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    pub fn sync_from_config(&self, cfg: &ProbeConfig) {
        self.syncing.set(true);
        if self.bind_entry.text().as_str() != cfg.mcp_http_bind {
            self.bind_entry.set_text(&cfg.mcp_http_bind);
        }
        self.write_sw.set_active(cfg.mcp_allow_writes_default);
        let next_ap = resolve_audit_log_path(cfg);
        if *self.audit_path.borrow() != next_ap {
            self.audit_row.set_subtitle(&next_ap.display().to_string());
            *self.audit_path.borrow_mut() = next_ap;
            self.last_audit_fp.borrow_mut().clear();
        }
        self.syncing.set(false);
        (self.regen_cfg)();
        self.refresh_audit_log();
    }

    pub fn set_tab(&self, name: &str) {
        self.inner_stack.set_visible_child_name(name);
    }

    pub fn trigger_demo_diagnose(&self) {
        self.inner_stack.set_visible_child_name("sandbox");
        self.diagnose_btn.emit_clicked();
    }

    pub fn trigger_demo_resource_read(&self) {
        self.inner_stack.set_visible_child_name("resources");
        let req = json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "resources/read",
            "params": {
                "_meta": { MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION },
                "uri": "sigprobe://config/current"
            }
        });
        let _ = self.cmd_tx.send(WorkerCommand::RunAgentRpc {
            channel: "resource".into(),
            request_json: req.to_string(),
            allow_writes: false,
        });
    }

    pub fn trigger_demo_discover(&self) {
        self.inner_stack.set_visible_child_name("protocol");
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "server/discover",
            "params": {
                "_meta": {
                    MCP_META_PROTOCOL_VERSION: MCP_PROTOCOL_VERSION,
                    MCP_META_CLIENT_CAPABILITIES: { "extensions": { MCP_EXT_TASKS: {} } }
                }
            }
        });
        let _ = self.cmd_tx.send(WorkerCommand::RunAgentRpc {
            channel: "protocol".into(),
            request_json: req.to_string(),
            allow_writes: self.allow_writes.get(),
        });
    }

    pub fn copy_config_to_clipboard(&self) -> String {
        let text = self.config_text.borrow().clone();
        if let Some(d) = gdk::Display::default() {
            d.clipboard().set_text(&text);
        }
        text
    }

    pub fn update_snapshot(&self, snap: &BenchSnapshot) {
        if let Some(ver) = snap.openocd_version.as_deref() {
            self.openocd_row.set_subtitle(ver);
            set_badge_style(&self.openocd_badge, "READY", "badge-ok");
        } else {
            self.openocd_row.set_subtitle("Not installed");
            set_badge_style(&self.openocd_badge, "MISSING", "badge-warn");
        }
        self.groups_row.set_subtitle(&format!(
            "plugdev: {} · dialout: {}",
            if snap.user_in_plugdev {
                "member"
            } else {
                "not a member"
            },
            if snap.user_in_dialout {
                "member"
            } else {
                "not a member"
            }
        ));
        if snap.user_in_plugdev && snap.user_in_dialout {
            set_badge_style(&self.groups_badge, "READY", "badge-ok");
        } else {
            set_badge_style(&self.groups_badge, "GROUPS", "badge-warn");
        }
        let next_ap = resolve_audit_log_path(&snap.config);
        if *self.audit_path.borrow() != next_ap {
            self.audit_row.set_subtitle(&next_ap.display().to_string());
            *self.audit_path.borrow_mut() = next_ap;
            self.last_audit_fp.borrow_mut().clear();
        }
        let _ = (&self.cli_row, &self.cli_badge);
        self.refresh_audit_log();
    }

    pub fn update_http_status(&self, running: bool, url: &str, message: &str) {
        self.http_running.set(running);
        if running {
            self.http_btn.set_label("Stop HTTP");
            self.http_btn.remove_css_class("suggested-action");
            self.http_btn.add_css_class("destructive-action");
            set_badge_style(&self.http_badge, "LIVE", "badge-ok");
            self.metric_http.set_label("Live");
            set_value_tone(&self.metric_http, "val-ok");
            self.http_status_lbl.set_label(&format!("Listening: {url}"));
        } else {
            self.http_btn.set_label("Start HTTP");
            self.http_btn.remove_css_class("destructive-action");
            self.http_btn.add_css_class("suggested-action");
            set_badge_style(&self.http_badge, "OFF", "badge-neutral");
            self.metric_http.set_label("Stopped");
            set_value_tone(&self.metric_http, "val-muted");
            self.http_status_lbl.set_label(message);
        }
    }

    pub fn apply_tool_result(&self, tool: &str, ok: bool, summary: &str, payload_json: &str) {
        self.run_btn.set_sensitive(true);
        let denied = payload_json.contains("Refused:");
        let parsed = serde_json::from_str::<Value>(payload_json).ok();
        let has_findings = ok
            && parsed
                .as_ref()
                .and_then(|v| v.get("ok").and_then(Value::as_bool))
                == Some(false);
        let (lbl, cls) = if denied {
            ("DENIED", "badge-warn")
        } else if !ok {
            ("ERROR", "badge-err")
        } else if has_findings {
            ("FINDINGS", "badge-warn")
        } else {
            ("OK", "badge-ok")
        };
        set_badge_style(&self.resp_badge, lbl, cls);
        self.resp_summary_lbl
            .set_label(&format!("{tool} — {summary}"));
        self.resp_buffer.set_text(payload_json);
        self.last_audit_fp.borrow_mut().clear();
        self.refresh_audit_log();
    }

    pub fn apply_rpc_result(&self, channel: &str, ok: bool, summary: &str, payload_json: &str) {
        let (lbl, cls) = if payload_json.contains("\"input_required\"") {
            ("INPUT_REQ", "badge-warn")
        } else if payload_json.contains("\"resultType\": \"task\"") {
            ("TASK", "badge-violet")
        } else if ok {
            ("OK", "badge-ok")
        } else {
            ("ERR", "badge-err")
        };
        if channel == "resource" {
            let (display_hdr, display_body) = format_resource_output(summary, payload_json);
            set_badge_style(&self.res_badge, lbl, cls);
            self.res_summary_lbl.set_label(&display_hdr);
            self.res_buffer.set_text(&display_body);
        } else {
            set_badge_style(&self.proto_badge, lbl, cls);
            self.proto_summary_lbl.set_label(summary);
            self.proto_buffer.set_text(payload_json);
        }
    }

    pub fn update_tasks(&self, tasks: &[McpTaskSnapshot]) {
        clear_listbox(&self.tasks_list);
        if tasks.is_empty() {
            let empty = make_plain_row(
                "No active or recent tasks",
                "Run 'Async Soak' on the left or call sigprobe_soak with as_task=true.",
            );
            self.tasks_list.append(&empty);
            return;
        }
        for t in tasks.iter().take(6) {
            let title = format!("{} ({}/{})", t.tool, t.progress, t.total);
            let sub = format!("{} · {}", t.task_id, t.message);
            let row = make_plain_row(&title, &sub);
            row.set_subtitle_lines(1);
            let suf = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(4)
                .valign(gtk4::Align::Center)
                .build();
            let cls = match t.status.as_str() {
                "completed" => "badge-ok",
                "working" => "badge-info",
                "input_required" => "badge-warn",
                "cancelled" | "failed" => "badge-err",
                _ => "badge-neutral",
            };
            suf.append(&make_badge(&t.status.to_ascii_uppercase(), cls));
            if t.status == "input_required" {
                let b = gtk4::Button::builder()
                    .label("Approve")
                    .valign(gtk4::Align::Center)
                    .build();
                b.add_css_class("suggested-action");
                b.add_css_class("btn-compact");
                let tx = self.cmd_tx.clone();
                let tid = t.task_id.clone();
                let aw = self.allow_writes.get();
                b.connect_clicked(move |_| {
                    let req = json!({
                        "jsonrpc": "2.0", "id": 99, "method": "tasks/update",
                        "params": {
                            "taskId": tid,
                            "responses": { "confirm_flash": { "action": "accept", "content": { "approve": true } } }
                        }
                    });
                    let _ = tx.send(WorkerCommand::RunAgentRpc {
                        channel: "protocol".into(),
                        request_json: req.to_string(),
                        allow_writes: aw,
                    });
                });
                suf.append(&b);
            }
            if matches!(t.status.as_str(), "working" | "input_required") {
                let b = gtk4::Button::builder()
                    .label("Cancel")
                    .valign(gtk4::Align::Center)
                    .build();
                b.add_css_class("btn-compact");
                let tx = self.cmd_tx.clone();
                let tid = t.task_id.clone();
                b.connect_clicked(move |_| {
                    let req = json!({
                        "jsonrpc": "2.0", "id": 100, "method": "tasks/cancel",
                        "params": { "taskId": tid }
                    });
                    let _ = tx.send(WorkerCommand::RunAgentRpc {
                        channel: "protocol".into(),
                        request_json: req.to_string(),
                        allow_writes: false,
                    });
                });
                suf.append(&b);
            }
            row.add_suffix(&suf);
            self.tasks_list.append(&row);
        }
    }

    pub fn refresh_audit_log(&self) {
        let events: Vec<AgentAuditEvent> = load_audit_events(&self.audit_path.borrow(), 120);
        let mode = self.audit_filter.get();
        let query = self.audit_search.borrow().clone();

        let filtered: Vec<&AgentAuditEvent> = events
            .iter()
            .filter(|e| match mode {
                1 => !e.ok && !e.denied,
                2 => e.denied,
                3 => matches!(
                    e.tool.as_str(),
                    "sigprobe_flash_write" | "sigprobe_flash_erase"
                ),
                _ => true,
            })
            .filter(|e| {
                query.is_empty()
                    || e.tool.to_ascii_lowercase().contains(&query)
                    || e.mode.to_ascii_lowercase().contains(&query)
                    || e.summary.to_ascii_lowercase().contains(&query)
            })
            .collect();

        let fp = format!(
            "tot={}|f={mode}|q={query}|head={}",
            events.len(),
            filtered
                .first()
                .map(|e| format!("{}:{}:{}", e.timestamp.timestamp_millis(), e.tool, e.ok))
                .unwrap_or_default()
        );
        if *self.last_audit_fp.borrow() == fp {
            return;
        }
        *self.last_audit_fp.borrow_mut() = fp;
        self.metric_events.set_label(&events.len().to_string());

        clear_listbox(&self.audit_list);
        if filtered.is_empty() {
            let empty = make_plain_row(
                "No agent tool calls recorded yet",
                "Connect an AI client via Setup (stdio/HTTP) or run any tool in Tools.",
            );
            self.audit_list.append(&empty);
            return;
        }

        for ev in filtered {
            let title = format!("{}  ·  {} ({} ms)", ev.tool, ev.mode, ev.duration_ms);
            let sub = format!(
                "{}  ·  {}\nargs: {}",
                ev.timestamp.format("%H:%M:%S UTC"),
                ev.summary,
                ev.args_preview
            );
            let row = make_plain_row(&title, &sub);
            row.set_subtitle_lines(2);
            row.add_css_class(if ev.denied {
                "sev-row-warn"
            } else if ev.ok {
                "sev-row-pass"
            } else {
                "sev-row-fail"
            });

            let (src_lbl, src_cls) = match ev.source.as_str() {
                "sandbox" => ("SANDBOX", "badge-neutral"),
                "http" => ("HTTP", "badge-info"),
                _ => ("MCP", "badge-violet"),
            };
            let suf = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(6)
                .valign(gtk4::Align::Center)
                .build();
            suf.append(&make_badge(src_lbl, src_cls));
            suf.append(&make_badge(
                if ev.denied {
                    "DENIED"
                } else if ev.ok {
                    "PASS"
                } else {
                    "ERR"
                },
                if ev.denied {
                    "badge-warn"
                } else if ev.ok {
                    "badge-ok"
                } else {
                    "badge-err"
                },
            ));
            row.add_suffix(&suf);
            self.audit_list.append(&row);
        }
    }
}

fn format_resource_output(fallback_summary: &str, raw_json: &str) -> (String, String) {
    let Ok(val) = serde_json::from_str::<Value>(raw_json) else {
        return (fallback_summary.to_string(), raw_json.to_string());
    };
    if let Some(item) = val
        .get("result")
        .and_then(|r| r.get("contents"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
    {
        let uri = item
            .get("uri")
            .and_then(Value::as_str)
            .unwrap_or("resource");
        let mime = item
            .get("mimeType")
            .and_then(Value::as_str)
            .unwrap_or("text/plain");
        let ttl = val
            .get("result")
            .and_then(|r| r.get("ttlMs"))
            .and_then(Value::as_u64)
            .map(|ms| format!(" · ttl {}s", ms / 1000))
            .unwrap_or_default();
        let text = item.get("text").and_then(Value::as_str).unwrap_or("");
        let body = if mime == "application/json" {
            serde_json::from_str::<Value>(text)
                .ok()
                .and_then(|inner| serde_json::to_string_pretty(&inner).ok())
                .unwrap_or_else(|| text.to_string())
        } else {
            text.to_string()
        };
        return (format!("{uri} · {mime}{ttl}"), body);
    }
    if let Some(msg) = val
        .get("result")
        .and_then(|r| r.get("messages"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|m| m.get("content"))
        .and_then(|c| c.get("text"))
        .and_then(Value::as_str)
    {
        let desc = val
            .get("result")
            .and_then(|r| r.get("description"))
            .and_then(Value::as_str)
            .unwrap_or(fallback_summary);
        return (desc.to_string(), msg.to_string());
    }
    (fallback_summary.to_string(), raw_json.to_string())
}

fn detect_cli_binary() -> String {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("sigprobe-cli");
        if sibling.exists() {
            return sibling.display().to_string();
        }
    }
    "sigprobe-cli".into()
}

fn which_exists(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(bin).exists()))
        .unwrap_or(false)
}
