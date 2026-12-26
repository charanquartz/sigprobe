use crate::app::WorkerCommand;
use crate::views::{clear_listbox, make_badge, make_plain_row, severity_css};
use gtk4::gdk;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::model::{BenchSnapshot, CheckSeverity, CustomUsbRule, ProbeConfig, TargetKind};
use sigprobe_core::report::UDEV_RULES_TEMPLATE;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::Sender;

const POLL_INTERVALS_MS: &[u64] = &[500, 1_000, 1_500, 3_000];

const UDEV_INSTALL_CMD: &str = "sudo cp assets/99-sigprobe.rules /etc/udev/rules.d/ && sudo udevadm control --reload-rules && sudo udevadm trigger && sudo usermod -aG plugdev,dialout \"$USER\"";

#[derive(Clone)]
pub struct LogsPage {
    root: gtk4::ScrolledWindow,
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
            .spacing(18)
            .margin_top(18)
            .margin_bottom(24)
            .margin_start(22)
            .margin_end(22)
            .build();

        // === TOP 2-COLUMN SECTION: Session & Exports (left) + Custom USB Rules (right) ===
        let top_cols = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(true)
            .spacing(20)
            .build();

        // Left: Session Settings & Exports (Native Libadwaita Rows!)
        let session_group = adw::PreferencesGroup::builder()
            .title("Session &amp; Reports")
            .build();

        let poll_model = gtk4::StringList::new(&["500 ms", "1.0 s", "1.5 s", "3.0 s"]);
        let init_poll_idx = POLL_INTERVALS_MS
            .iter()
            .position(|&v| v == config_state.borrow().poll_interval_ms)
            .unwrap_or(2) as u32;
        let poll_row = adw::ComboRow::builder()
            .title("Hardware Poll Interval")
            .subtitle("Background sysfs &amp; UART refresh cadence")
            .model(&poll_model)
            .selected(init_poll_idx)
            .build();
        let cfg_poll = Rc::clone(&config_state);
        let cb_poll = Rc::clone(&on_config_changed);
        poll_row.connect_selected_notify(move |row| {
            if let Some(&ms) = POLL_INTERVALS_MS.get(row.selected() as usize) {
                let mut cfg = cfg_poll.borrow_mut();
                cfg.poll_interval_ms = ms;
                cb_poll(cfg.clone());
            }
        });

        let export_row = make_plain_row(
            "Export Bench Report",
            "Save current multi-board telemetry and diagnostic checks",
        );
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
        export_row.add_suffix(&export_linked);

        let reset_row = make_plain_row(
            "Session Counters",
            "Reset USB disconnect flap counters or clear log history",
        );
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
        reset_row.add_suffix(&reset_linked);

        session_group.add(&poll_row);
        session_group.add(&export_row);
        session_group.add(&reset_row);

        // Right: Custom USB VID:PID Rules (Clean native PreferencesGroup rows — no raw floating inputs!)
        let add_rule_btn = gtk4::Button::builder()
            .label("Add Rule")
            .valign(gtk4::Align::Center)
            .build();

        let rules_group = adw::PreferencesGroup::builder()
            .title("Custom USB VID:PID Rules")
            .header_suffix(&add_rule_btn)
            .build();

        let vid_pid_row = adw::EntryRow::builder()
            .title("VID:PID Hex (e.g. 045b:0232 or 1209:*)")
            .build();
        let target_model = gtk4::StringList::new(&["JTAG / SWD", "Cheetah SPI", "Renesas Board"]);
        let target_row = adw::ComboRow::builder()
            .title("Classify As")
            .model(&target_model)
            .selected(2)
            .build();
        let label_row = adw::EntryRow::builder()
            .title("Fixture Label (optional)")
            .build();

        rules_group.add(&vid_pid_row);
        rules_group.add(&target_row);
        rules_group.add(&label_row);

        let tx_rule = cmd_tx.clone();
        let toast_rule = Rc::clone(&on_toast);
        let vp_ref = vid_pid_row.clone();
        let tr_ref = target_row.clone();
        let lr_ref = label_row.clone();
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

        top_cols.append(&session_group);
        top_cols.append(&rules_group);

        // Active custom rules list (only populated when user adds rules)
        let active_rules_group = adw::PreferencesGroup::builder()
            .title("Saved Custom Device Rules")
            .build();
        let rules_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        rules_list.add_css_class("boxed-list");
        active_rules_group.add(&rules_list);

        // === Session Event Log ===
        let log_filter_mode = Rc::new(Cell::new(0u8));
        let log_search = Rc::new(RefCell::new(String::new()));
        let last_log_fp = Rc::new(RefCell::new(String::new()));
        let last_rules_fp = Rc::new(RefCell::new(String::new()));
        let last_snap: Rc<RefCell<Option<BenchSnapshot>>> = Rc::new(RefCell::new(None));

        let log_controls = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk4::Align::Center)
            .build();
        let search_entry = gtk4::SearchEntry::builder()
            .placeholder_text("Search events…")
            .width_chars(22)
            .build();
        let filter_dd = gtk4::DropDown::from_strings(&["All", "Warn & Fail", "Pass & Info"]);
        log_controls.append(&search_entry);
        log_controls.append(&filter_dd);

        let log_group = adw::PreferencesGroup::builder()
            .title("Session Event Log")
            .header_suffix(&log_controls)
            .build();

        let log_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        log_list.add_css_class("boxed-list");
        log_group.add(&log_list);

        // === Linux udev Rules ===
        let udev_btns = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(6)
            .valign(gtk4::Align::Center)
            .build();

        let copy_cmd_btn = gtk4::Button::builder()
            .icon_name("utilities-terminal-symbolic")
            .label("Copy Install Cmd")
            .build();
        copy_cmd_btn.add_css_class("flat");
        let toast_cmd = Rc::clone(&on_toast);
        copy_cmd_btn.connect_clicked(move |_| {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(UDEV_INSTALL_CMD);
                toast_cmd("Copied udev + group install command");
            }
        });

        let copy_btn = gtk4::Button::builder()
            .icon_name("edit-copy-symbolic")
            .label("Copy Rules")
            .build();
        copy_btn.add_css_class("flat");
        let toast_udev = Rc::clone(&on_toast);
        copy_btn.connect_clicked(move |_| {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(UDEV_RULES_TEMPLATE);
                toast_udev("Copied 99-sigprobe.rules to clipboard");
            }
        });
        udev_btns.append(&copy_cmd_btn);
        udev_btns.append(&copy_btn);

        let udev_group = adw::PreferencesGroup::builder()
            .title("Linux udev Rules (99-sigprobe.rules)")
            .description("Install to /etc/udev/rules.d/99-sigprobe.rules for non-root USB &amp; serial access")
            .header_suffix(&udev_btns)
            .build();

        let udev_view = gtk4::TextView::builder()
            .editable(false)
            .monospace(true)
            .top_margin(10)
            .bottom_margin(10)
            .left_margin(12)
            .right_margin(12)
            .build();
        udev_view.buffer().set_text(UDEV_RULES_TEMPLATE);
        udev_view.add_css_class("console-view");

        let udev_scroll = gtk4::ScrolledWindow::builder()
            .min_content_height(190)
            .child(&udev_view)
            .build();
        udev_group.add(&udev_scroll);

        content.append(&top_cols);
        content.append(&active_rules_group);
        content.append(&log_group);
        content.append(&udev_group);

        let clamp = adw::Clamp::builder()
            .maximum_size(1540)
            .tightening_threshold(1200)
            .child(&content)
            .build();

        let root = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&clamp)
            .build();

        let page = Self {
            root,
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
            let badge = make_badge(entry.level.label(), severity_css(entry.level));
            badge.set_valign(gtk4::Align::Center);
            row.add_suffix(&badge);
            self.log_list.append(&row);
        }
    }
}
