use crate::app::WorkerCommand;
use crate::views::{
    clear_listbox, make_badge, make_plain_row, make_section_header, make_stacked_field,
    severity_css, severity_row_css,
};
use gtk4::gdk;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::model::{BenchSnapshot, CheckSeverity, CustomUsbRule, ProbeConfig, TargetKind};
use sigprobe_core::report::UDEV_RULES_TEMPLATE;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::Sender;

const POLL_INTERVALS_MS: &[u64] = &[250, 500, 1_000, 1_500, 3_000, 5_000, 10_000];

const UDEV_INSTALL_CMD: &str = "sudo cp assets/99-sigprobe.rules /etc/udev/rules.d/ && sudo udevadm control --reload-rules && sudo udevadm trigger && sudo usermod -aG plugdev,dialout \"$USER\"";

#[derive(Clone)]
pub struct LogsPage {
    root: gtk4::ScrolledWindow,
    poll_dd: gtk4::DropDown,
    syncing: Rc<Cell<bool>>,
    log_list: gtk4::ListBox,
    rules_list: gtk4::ListBox,
    log_filter_mode: Rc<Cell<u8>>,
    log_search: Rc<RefCell<String>>,
    last_log_fp: Rc<RefCell<String>>,
    last_rules_fp: Rc<RefCell<String>>,
    last_snap: Rc<RefCell<Option<BenchSnapshot>>>,
    cmd_tx: Sender<WorkerCommand>,
    on_toast: Rc<dyn Fn(&str)>,
}

impl LogsPage {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cmd_tx: Sender<WorkerCommand>,
        config_state: Rc<RefCell<ProbeConfig>>,
        on_config_changed: Rc<dyn Fn(ProbeConfig)>,
        on_export_json: Rc<dyn Fn()>,
        on_export_md: Rc<dyn Fn()>,
        on_export_csv: Rc<dyn Fn()>,
        on_reset_flaps: Rc<dyn Fn()>,
        on_toast: Rc<dyn Fn(&str)>,
    ) -> Self {
        let content = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .margin_top(16)
            .margin_bottom(24)
            .margin_start(20)
            .margin_end(20)
            .build();

        // === TOP 2-COLUMN SECTION: Session & Reports (left) + Custom USB Rules (right) ===
        let top_cols = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(true)
            .spacing(16)
            .build();

        // Left: Session Settings & Exports
        let session_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .build();
        session_panel.add_css_class("panel-surface");
        session_panel.append(&make_section_header(
            "SESSION & REPORTS",
            None::<&gtk4::Widget>,
        ));

        let syncing = Rc::new(Cell::new(false));
        let init_poll_idx = closest_poll_index(config_state.borrow().poll_interval_ms);
        let poll_dd = gtk4::DropDown::from_strings(&[
            "250 ms", "500 ms", "1.0 s", "1.5 s", "3.0 s", "5.0 s", "10.0 s",
        ]);
        poll_dd.set_selected(init_poll_idx);
        poll_dd.set_hexpand(true);
        let cfg_poll = Rc::clone(&config_state);
        let cb_poll = Rc::clone(&on_config_changed);
        let sync_poll = Rc::clone(&syncing);
        poll_dd.connect_selected_notify(move |dd| {
            if sync_poll.get() {
                return;
            }
            if let Some(&ms) = POLL_INTERVALS_MS.get(dd.selected() as usize) {
                let mut cfg = cfg_poll.borrow_mut();
                cfg.poll_interval_ms = ms;
                cb_poll(cfg.clone());
            }
        });
        session_panel.append(&make_stacked_field(
            "HARDWARE POLL INTERVAL (SYSFS & UART)",
            &poll_dd,
        ));

        let export_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();
        let export_lbl = gtk4::Label::builder()
            .label("Export Telemetry Report")
            .xalign(0.0)
            .hexpand(true)
            .valign(gtk4::Align::Center)
            .build();
        let export_linked = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .valign(gtk4::Align::Center)
            .build();
        export_linked.add_css_class("linked");
        let md_btn = gtk4::Button::builder().label("Markdown").build();
        md_btn.connect_clicked(move |_| on_export_md());
        let json_btn = gtk4::Button::builder().label("JSON").build();
        json_btn.connect_clicked(move |_| on_export_json());
        let csv_btn = gtk4::Button::builder().label("CSV").build();
        csv_btn.connect_clicked(move |_| on_export_csv());
        export_linked.append(&md_btn);
        export_linked.append(&json_btn);
        export_linked.append(&csv_btn);
        export_row.append(&export_lbl);
        export_row.append(&export_linked);

        let reset_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();
        let reset_lbl = gtk4::Label::builder()
            .label("Session Counters & Log")
            .xalign(0.0)
            .hexpand(true)
            .valign(gtk4::Align::Center)
            .build();
        let reset_linked = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .valign(gtk4::Align::Center)
            .build();
        reset_linked.add_css_class("linked");
        let reset_btn = gtk4::Button::builder().label("Reset Flaps").build();
        reset_btn.connect_clicked(move |_| on_reset_flaps());
        let clear_btn = gtk4::Button::builder().label("Clear Log").build();
        let tx_clear = cmd_tx.clone();
        clear_btn.connect_clicked(move |_| {
            let _ = tx_clear.send(WorkerCommand::ClearLogs);
        });
        reset_linked.append(&reset_btn);
        reset_linked.append(&clear_btn);
        reset_row.append(&reset_lbl);
        reset_row.append(&reset_linked);

        session_panel.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
        session_panel.append(&export_row);
        session_panel.append(&reset_row);

        // Right: Custom USB VID:PID Rules
        let rules_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .build();
        rules_panel.add_css_class("panel-surface");

        let add_rule_btn = gtk4::Button::builder()
            .label("Add Rule")
            .valign(gtk4::Align::Center)
            .build();
        add_rule_btn.add_css_class("btn-probe");
        rules_panel.append(&make_section_header(
            "CUSTOM USB VID:PID RULES",
            Some(&add_rule_btn),
        ));

        let vid_pid_entry = gtk4::Entry::builder()
            .placeholder_text("045b:0232 or 1209:*")
            .hexpand(true)
            .build();
        vid_pid_entry.add_css_class("monospace");

        let target_dd = gtk4::DropDown::from_strings(&["JTAG / SWD", "Cheetah SPI", "Renesas"]);
        target_dd.set_selected(2);
        target_dd.set_hexpand(true);

        let top_rule_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(true)
            .spacing(10)
            .build();
        top_rule_row.append(&make_stacked_field("VID:PID HEX", &vid_pid_entry));
        top_rule_row.append(&make_stacked_field("CLASSIFY AS", &target_dd));

        let label_entry = gtk4::Entry::builder()
            .placeholder_text("Optional bench fixture name (e.g. Lab-B R-Car)")
            .hexpand(true)
            .build();

        rules_panel.append(&top_rule_row);
        rules_panel.append(&make_stacked_field("FIXTURE LABEL", &label_entry));

        let tx_rule = cmd_tx.clone();
        let toast_rule = Rc::clone(&on_toast);
        let vp_ref = vid_pid_entry.clone();
        let tr_ref = target_dd.clone();
        let lr_ref = label_entry.clone();
        add_rule_btn.connect_clicked(move |_| {
            let raw = vp_ref.text().trim().to_string();
            let mut parts = raw.split(':');
            let Some(vid_s) = parts.next() else {
                toast_rule("Enter VID:PID hex (e.g. 045b:0232 or 1209:*)");
                return;
            };
            let vid_clean = vid_s
                .trim()
                .trim_start_matches("0x")
                .trim_start_matches("0X");
            let Ok(vid) = u16::from_str_radix(vid_clean, 16) else {
                toast_rule("Invalid VID hex — use format 045b:0232 or 1209:*");
                return;
            };
            let pid = match parts.next().map(str::trim) {
                None | Some("") | Some("*") => None,
                Some(p) => {
                    let pc = p.trim_start_matches("0x").trim_start_matches("0X");
                    match u16::from_str_radix(pc, 16) {
                        Ok(val) => Some(val),
                        Err(_) => {
                            toast_rule("Invalid PID hex — use 4 hex digits or *");
                            return;
                        }
                    }
                }
            };
            let target = match tr_ref.selected() {
                0 => TargetKind::Jtag,
                1 => TargetKind::Cheetah,
                _ => TargetKind::Renesas,
            };
            let lbl = lr_ref.text().trim().to_string();
            let label = if lbl.is_empty() {
                format!("Custom {} ({:04x})", target.short_name(), vid)
            } else {
                lbl
            };
            let _ = tx_rule.send(WorkerCommand::AddCustomUsbRule(CustomUsbRule {
                vid,
                pid,
                target,
                label,
            }));
            vp_ref.set_text("");
            lr_ref.set_text("");
            toast_rule("Saved custom USB VID:PID rule");
        });

        top_cols.append(&session_panel);
        top_cols.append(&rules_panel);

        // Saved Custom Device Rules
        let rules_hdr = make_section_header("SAVED CUSTOM DEVICE RULES", None::<&gtk4::Widget>);
        let rules_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        rules_list.add_css_class("boxed-list");

        // Session Event Log
        let log_filter_mode = Rc::new(Cell::new(0u8));
        let log_search = Rc::new(RefCell::new(String::new()));
        let last_log_fp = Rc::new(RefCell::new("__init__".to_string()));
        let last_rules_fp = Rc::new(RefCell::new("__init__".to_string()));
        let last_snap: Rc<RefCell<Option<BenchSnapshot>>> = Rc::new(RefCell::new(None));

        let log_controls = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk4::Align::Center)
            .build();
        let search_entry = gtk4::SearchEntry::builder()
            .placeholder_text("Search events…")
            .width_chars(24)
            .build();
        let filter_dd = gtk4::DropDown::from_strings(&["All", "Warn & Fail", "Pass & Info"]);
        log_controls.append(&search_entry);
        log_controls.append(&filter_dd);

        let log_hdr = make_section_header("SESSION EVENT LOG", Some(&log_controls));
        let log_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        log_list.add_css_class("boxed-list");

        // Recessed Terminal Frame for Linux udev Rules
        let udev_frame = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(0)
            .build();
        udev_frame.add_css_class("terminal-frame");

        let udev_hdr = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        udev_hdr.add_css_class("terminal-header");

        let udev_title = gtk4::Label::builder()
            .label("/etc/udev/rules.d/99-sigprobe.rules")
            .xalign(0.0)
            .hexpand(true)
            .valign(gtk4::Align::Center)
            .build();
        udev_title.add_css_class("section-kicker");
        udev_title.add_css_class("monospace");

        let copy_cmd_content = adw::ButtonContent::builder()
            .icon_name("utilities-terminal-symbolic")
            .label("Copy Install Cmd")
            .build();
        let copy_cmd_btn = gtk4::Button::builder()
            .child(&copy_cmd_content)
            .valign(gtk4::Align::Center)
            .build();
        copy_cmd_btn.add_css_class("btn-compact");
        let toast_cmd = Rc::clone(&on_toast);
        copy_cmd_btn.connect_clicked(move |_| {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(UDEV_INSTALL_CMD);
                toast_cmd("Copied udev + group install command");
            }
        });

        let copy_rules_content = adw::ButtonContent::builder()
            .icon_name("edit-copy-symbolic")
            .label("Copy Rules")
            .build();
        let copy_btn = gtk4::Button::builder()
            .child(&copy_rules_content)
            .valign(gtk4::Align::Center)
            .build();
        copy_btn.add_css_class("btn-compact");
        let toast_udev = Rc::clone(&on_toast);
        copy_btn.connect_clicked(move |_| {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(UDEV_RULES_TEMPLATE);
                toast_udev("Copied 99-sigprobe.rules to clipboard");
            }
        });

        udev_hdr.append(&udev_title);
        udev_hdr.append(&copy_cmd_btn);
        udev_hdr.append(&copy_btn);

        let udev_view = gtk4::TextView::builder()
            .editable(false)
            .monospace(true)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(14)
            .right_margin(14)
            .build();
        udev_view.buffer().set_text(UDEV_RULES_TEMPLATE);
        udev_view.add_css_class("console-view");

        let udev_scroll = gtk4::ScrolledWindow::builder()
            .min_content_height(268)
            .child(&udev_view)
            .build();

        udev_frame.append(&udev_hdr);
        udev_frame.append(&udev_scroll);

        content.append(&top_cols);
        content.append(&rules_hdr);
        content.append(&rules_list);
        content.append(&log_hdr);
        content.append(&log_list);
        content.append(&make_section_header(
            "LINUX UDEV PERMISSIONS TEMPLATE",
            None::<&gtk4::Widget>,
        ));
        content.append(&udev_frame);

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
            poll_dd,
            syncing,
            log_list,
            rules_list,
            log_filter_mode,
            log_search,
            last_log_fp,
            last_rules_fp,
            last_snap,
            cmd_tx,
            on_toast,
        };

        let p_flt = page.clone();
        filter_dd.connect_selected_notify(move |dd| {
            p_flt.log_filter_mode.set(dd.selected() as u8);
            p_flt.last_log_fp.borrow_mut().clear();
            if let Some(snap) = p_flt.last_snap.borrow().as_ref() {
                p_flt.render_logs(snap);
            }
        });

        let p_srch = page.clone();
        search_entry.connect_search_changed(move |e| {
            *p_srch.log_search.borrow_mut() = e.text().to_string().to_ascii_lowercase();
            p_srch.last_log_fp.borrow_mut().clear();
            if let Some(snap) = p_srch.last_snap.borrow().as_ref() {
                p_srch.render_logs(snap);
            }
        });

        page
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    pub fn sync_from_config(&self, cfg: &ProbeConfig) {
        self.syncing.set(true);
        self.poll_dd
            .set_selected(closest_poll_index(cfg.poll_interval_ms));
        self.syncing.set(false);
    }

    pub fn update(&self, snap: &BenchSnapshot) {
        self.render_rules(snap);
        self.render_logs(snap);
        *self.last_snap.borrow_mut() = Some(snap.clone());
    }

    fn render_rules(&self, snap: &BenchSnapshot) {
        let fp: String = snap
            .config
            .custom_usb_rules
            .iter()
            .map(|r| format!("{}:{:?}:{}", r.vid_pid_display(), r.target, r.label))
            .collect::<Vec<_>>()
            .join("|");
        if *self.last_rules_fp.borrow() == fp {
            return;
        }
        *self.last_rules_fp.borrow_mut() = fp;

        clear_listbox(&self.rules_list);
        if snap.config.custom_usb_rules.is_empty() {
            let empty = make_plain_row(
                "Using built-in hardware signatures",
                "Covers SEGGER J-Link, ST-LINK, CMSIS-DAP, FTDI MPSSE, Total Phase Cheetah, and Renesas E1/E2/E2 Lite/SCIF.",
            );
            self.rules_list.append(&empty);
            return;
        }

        for (idx, rule) in snap.config.custom_usb_rules.iter().enumerate() {
            let row = make_plain_row(
                &format!("{} — {}", rule.vid_pid_display(), rule.label),
                &format!("Mapped to {}", rule.target.display_name()),
            );
            let rm_btn = gtk4::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text("Remove custom rule")
                .valign(gtk4::Align::Center)
                .build();
            rm_btn.add_css_class("flat");
            let tx = self.cmd_tx.clone();
            let toast = Rc::clone(&self.on_toast);
            rm_btn.connect_clicked(move |_| {
                let _ = tx.send(WorkerCommand::RemoveCustomUsbRule(idx));
                toast("Removed custom USB rule");
            });
            row.add_suffix(&rm_btn);
            self.rules_list.append(&row);
        }
    }

    fn render_logs(&self, snap: &BenchSnapshot) {
        let mode = self.log_filter_mode.get();
        let query = self.log_search.borrow().clone();

        let filtered: Vec<_> = snap
            .logs
            .iter()
            .rev()
            .filter(|e| match mode {
                1 => matches!(e.level, CheckSeverity::Warn | CheckSeverity::Fail),
                2 => matches!(e.level, CheckSeverity::Pass | CheckSeverity::Info),
                _ => true,
            })
            .filter(|e| {
                query.is_empty()
                    || e.message.to_ascii_lowercase().contains(&query)
                    || e.device_id
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&query)
            })
            .take(50)
            .collect();

        let fp = format!(
            "{}:{}:{}:{}",
            mode,
            query,
            filtered.len(),
            filtered
                .first()
                .map(|l| format!("{}:{}", l.timestamp.timestamp_millis(), l.message))
                .unwrap_or_default()
        );
        if *self.last_log_fp.borrow() == fp {
            return;
        }
        *self.last_log_fp.borrow_mut() = fp;

        clear_listbox(&self.log_list);
        if filtered.is_empty() {
            let empty = make_plain_row("No matching events", "Adjust or clear the search filter.");
            self.log_list.append(&empty);
            return;
        }

        for entry in filtered {
            let prefix = entry
                .target
                .map(|t| format!("[{}] ", t.short_name()))
                .unwrap_or_default();
            let dev_suffix = entry
                .device_id
                .as_deref()
                .map(|id| format!(" · {id}"))
                .unwrap_or_default();
            let row = make_plain_row(
                &format!("{prefix}{}", entry.message),
                &format!("{}{dev_suffix}", entry.timestamp.format("%H:%M:%S UTC")),
            );
            row.add_css_class(severity_row_css(entry.level));
            let badge = make_badge(entry.level.label(), severity_css(entry.level));
            badge.set_valign(gtk4::Align::Center);
            row.add_suffix(&badge);
            self.log_list.append(&row);
        }
    }
}

fn closest_poll_index(ms: u64) -> u32 {
    POLL_INTERVALS_MS
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| (**v as i64 - ms as i64).abs())
        .map(|(i, _)| i as u32)
        .unwrap_or(3)
}
