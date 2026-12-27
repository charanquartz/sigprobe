use crate::app::WorkerCommand;
use crate::views::{make_section_header, make_stacked_field, make_status_dot};
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::{ActionRowExt, AlertDialogExt, AlertDialogExtManual, PreferencesRowExt};
use sigprobe_core::config::{default_config_path, load_config_from};
use sigprobe_core::mcp::{clear_audit_log, load_audit_events, resolve_audit_log_path};
use sigprobe_core::model::{
    BenchSnapshot, FaultProfile, JtagHeaderLayout, JtagTransport, ProbeConfig, RenesasFamily,
    SpiBitOrder, ThemeMode,
};
use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;
use std::sync::mpsc::Sender;

const SESSION_AGE_OPTIONS: &[(&str, u64)] = &[
    ("Keep all (count limit only)", 0),
    ("15 minutes", 900),
    ("1 hour", 3_600),
    ("6 hours", 21_600),
    ("24 hours", 86_400),
    ("7 days", 604_800),
];

const AUDIT_AGE_OPTIONS: &[(&str, u32)] = &[
    ("Keep forever (count limit only)", 0),
    ("1 day", 1),
    ("7 days", 7),
    ("30 days", 30),
    ("90 days", 90),
    ("365 days", 365),
];

const BAUD_RATES: &[u32] = &[
    9_600, 19_200, 38_400, 57_600, 115_200, 230_400, 460_800, 921_600,
];

const SPI_SS_LINES: &[u8] = &[0, 1, 2];

#[derive(Clone)]
pub struct SettingsPage {
    root: gtk4::ScrolledWindow,
    cat_list: gtk4::ListBox,
    stack: gtk4::Stack,
    retention_summary_lbl: gtk4::Label,
    rules_summary_lbl: gtk4::Label,
    sync_fn: Rc<dyn Fn(&ProbeConfig)>,
}

impl SettingsPage {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &adw::ApplicationWindow,
        cmd_tx: Sender<WorkerCommand>,
        config_state: Rc<RefCell<ProbeConfig>>,
        on_config_changed: Rc<dyn Fn(ProbeConfig)>,
        on_apply_theme: Rc<dyn Fn(ThemeMode)>,
        on_open_logs_setup: Rc<dyn Fn()>,
        on_toast: Rc<dyn Fn(&str)>,
    ) -> Self {
        let cfg_path = default_config_path();
        let cfg_now = config_state.borrow().clone();

        let content = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .margin_top(14)
            .margin_bottom(22)
            .margin_start(18)
            .margin_end(18)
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
        let title_lbl = gtk4::Label::builder().label("Settings").xalign(0.0).build();
        title_lbl.add_css_class("title-2");
        let sub_lbl = gtk4::Label::builder()
            .label(format!(
                "All preferences auto-saved to {}",
                cfg_path.display()
            ))
            .xalign(0.0)
            .width_chars(12)
            .ellipsize(gtk4::pango::EllipsizeMode::Middle)
            .build();
        sub_lbl.add_css_class("caption");
        sub_lbl.add_css_class("dim-label");
        title_col.append(&title_lbl);
        title_col.append(&sub_lbl);

        let autosave_pill = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(6)
            .valign(gtk4::Align::Center)
            .tooltip_text("Every change is written immediately to config.json")
            .build();
        autosave_pill.add_css_class("autosave-pill");
        let autosave_dot = make_status_dot("dot-ok");
        let autosave_lbl = gtk4::Label::builder().label("Auto-saved").build();
        autosave_pill.append(&autosave_dot);
        autosave_pill.append(&autosave_lbl);

        let copy_content = adw::ButtonContent::builder()
            .icon_name("edit-copy-symbolic")
            .label("Copy Path")
            .build();
        let copy_path_btn = gtk4::Button::builder()
            .child(&copy_content)
            .valign(gtk4::Align::Center)
            .tooltip_text("Copy config.json path to clipboard")
            .build();
        let p_copy = cfg_path.display().to_string();
        let t_copy = Rc::clone(&on_toast);
        copy_path_btn.connect_clicked(move |_| {
            if let Some(d) = gdk::Display::default() {
                d.clipboard().set_text(&p_copy);
                t_copy("Copied config file path");
            }
        });

        let hdr_actions = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk4::Align::Center)
            .build();
        hdr_actions.append(&autosave_pill);
        hdr_actions.append(&copy_path_btn);

        hdr_row.append(&swatch);
        hdr_row.append(&title_col);
        hdr_row.append(&hdr_actions);

        // === Locked 2-Column Settings Split ===
        let paned = gtk4::Paned::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .position(232)
            .resize_start_child(false)
            .resize_end_child(true)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .vexpand(true)
            .build();
        paned.add_css_class("sigprobe-split");

        let cat_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::Single)
            .margin_end(10)
            .valign(gtk4::Align::Start)
            .width_request(196)
            .build();
        cat_list.add_css_class("boxed-list");
        cat_list.add_css_class("settings-nav");

        let cats = [
            (
                "general",
                "General",
                "Theme, startup & polling",
                "preferences-desktop-appearance-symbolic",
            ),
            (
                "retention",
                "Logs & Retention",
                "Age & entry limits",
                "document-open-recent-symbolic",
            ),
            (
                "probes",
                "Hardware Probes",
                "JTAG, SPI & UART",
                "network-wired-symbolic",
            ),
            (
                "flasher",
                "Flasher Safety",
                "Confirm, defaults & timeout",
                "drive-harddisk-solidstate-symbolic",
            ),
            (
                "mcp",
                "MCP & Agents",
                "HTTP, origins, auth & tasks",
                "system-run-symbolic",
            ),
            (
                "backup",
                "Backup & Reset",
                "Import, export & defaults",
                "document-save-symbolic",
            ),
        ];
        for (_, title, sub, icon) in cats {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .activatable(true)
                .build();
            row.set_title(title);
            row.set_subtitle(sub);
            let img = gtk4::Image::builder()
                .icon_name(icon)
                .pixel_size(16)
                .valign(gtk4::Align::Center)
                .build();
            img.add_css_class("dim-label");
            row.add_prefix(&img);
            cat_list.append(&row);
        }

        let stack = gtk4::Stack::builder()
            .transition_type(gtk4::StackTransitionType::Crossfade)
            .transition_duration(90)
            .hhomogeneous(true)
            .vhomogeneous(false)
            .margin_start(10)
            .hexpand(true)
            .build();

        let save_gen = Rc::new(Cell::new(0u64));
        let pulse_saved: Rc<dyn Fn()> = {
            let pill = autosave_pill.clone();
            let lbl = autosave_lbl.clone();
            let seq = Rc::clone(&save_gen);
            Rc::new(move || {
                let next = seq.get().wrapping_add(1);
                seq.set(next);
                lbl.set_label("Saved just now");
                pill.add_css_class("is-fresh");
                let p = pill.clone();
                let l = lbl.clone();
                let g = Rc::clone(&seq);
                glib::timeout_add_local_once(std::time::Duration::from_millis(1800), move || {
                    if g.get() == next {
                        l.set_label("Auto-saved");
                        p.remove_css_class("is-fresh");
                    }
                });
            })
        };

        let syncing = Rc::new(Cell::new(false));
        let update_cfg = {
            let state = Rc::clone(&config_state);
            let cb = Rc::clone(&on_config_changed);
            let sy = Rc::clone(&syncing);
            let pulse = Rc::clone(&pulse_saved);
            Rc::new(move |f: &dyn Fn(&mut ProbeConfig)| {
                if sy.get() {
                    return;
                }
                let mut c = state.borrow().clone();
                f(&mut c);
                *state.borrow_mut() = c.clone();
                pulse();
                cb(c);
            })
        };

        // -----------------------------------------------------------------
        // Category 1: General (Appearance, Startup & Polling)
        // -----------------------------------------------------------------
        let gen_box = make_cat_box();
        let gen_card = make_card("APPEARANCE & STARTUP");

        let theme_dd = gtk4::DropDown::from_strings(&["Dark (Graphite)", "Light", "Follow System"]);
        theme_dd.set_selected(match cfg_now.theme_mode {
            ThemeMode::Dark => 0,
            ThemeMode::Light => 1,
            ThemeMode::System => 2,
        });
        let uc_t = Rc::clone(&update_cfg);
        let th_cb = Rc::clone(&on_apply_theme);
        let sy_t = Rc::clone(&syncing);
        theme_dd.connect_selected_notify(move |dd| {
            if sy_t.get() {
                return;
            }
            let mode = match dd.selected() {
                1 => ThemeMode::Light,
                2 => ThemeMode::System,
                _ => ThemeMode::Dark,
            };
            th_cb(mode);
            uc_t(&|c| c.theme_mode = mode);
        });
        gen_card.append(&make_stacked_field("THEME", &theme_dd));

        let mode_labels: Vec<&str> = FaultProfile::ALL.iter().map(|m| m.label()).collect();
        let startup_dd = gtk4::DropDown::from_strings(&mode_labels);
        let init_m = FaultProfile::ALL
            .iter()
            .position(|&m| m == cfg_now.default_mode)
            .unwrap_or(0) as u32;
        startup_dd.set_selected(init_m);
        let uc_sm = Rc::clone(&update_cfg);
        startup_dd.connect_selected_notify(move |dd| {
            if let Some(&m) = FaultProfile::ALL.get(dd.selected() as usize) {
                uc_sm(&|c| c.default_mode = m);
            }
        });
        gen_card.append(&make_stacked_field("DEFAULT STARTUP MODE", &startup_dd));

        let poll_spin = make_spin(250.0, 10_000.0, 250.0, cfg_now.poll_interval_ms as f64);
        let uc_p = Rc::clone(&update_cfg);
        poll_spin.connect_value_changed(move |sp| {
            let ms = sp.value().round() as u64;
            uc_p(&|c| c.poll_interval_ms = ms);
        });
        gen_card.append(&make_stacked_field("POLL INTERVAL (MS)", &poll_spin));

        let gen_list = make_boxed_list();
        let sw_paused = make_switch_row(
            "Start Polling Paused",
            "Wait for manual Probe (Ctrl+R) or Resume on launch",
            cfg_now.start_paused,
        );
        let uc_sp = Rc::clone(&update_cfg);
        sw_paused.1.connect_active_notify(move |s| {
            let v = s.is_active();
            uc_sp(&|c| c.start_paused = v);
        });
        let sw_toasts = make_switch_row(
            "Show Toast Notifications",
            "Display transient confirmation banners at bottom center",
            cfg_now.show_toasts,
        );
        let uc_st = Rc::clone(&update_cfg);
        sw_toasts.1.connect_active_notify(move |s| {
            let v = s.is_active();
            uc_st(&|c| c.show_toasts = v);
        });
        let sw_hotplug = make_switch_row(
            "Instant USB Hotplug Rescan",
            "Watch /sys/bus/usb and resample immediately when probes attach or unplug",
            cfg_now.usb_hotplug_enabled,
        );
        let uc_hp = Rc::clone(&update_cfg);
        sw_hotplug.1.connect_active_notify(move |s| {
            let v = s.is_active();
            uc_hp(&|c| c.usb_hotplug_enabled = v);
        });
        gen_list.append(&sw_paused.0);
        gen_list.append(&sw_toasts.0);
        gen_list.append(&sw_hotplug.0);
        gen_card.append(&gen_list);
        gen_box.append(&gen_card);

        // -----------------------------------------------------------------
        // Category 2: Logs & Retention
        // -----------------------------------------------------------------
        let ret_box = make_cat_box();
        let ret_card = make_card("SESSION & AUDIT LOG RETENTION");

        let retention_summary_lbl = gtk4::Label::builder()
            .label("Session log: 0 entries · Audit file: 0 events")
            .xalign(0.0)
            .width_chars(12)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        retention_summary_lbl.add_css_class("caption");
        retention_summary_lbl.add_css_class("monospace");
        retention_summary_lbl.add_css_class("dim-label");
        ret_card.append(&retention_summary_lbl);

        let ses_grid = make_2col_grid();
        let ses_max_spin = make_spin(25.0, 10_000.0, 25.0, cfg_now.session_log_max_entries as f64);
        let uc_sme = Rc::clone(&update_cfg);
        ses_max_spin.connect_value_changed(move |sp| {
            let v = sp.value().round() as usize;
            uc_sme(&|c| c.session_log_max_entries = v);
        });
        let ses_age_labels: Vec<&str> = SESSION_AGE_OPTIONS.iter().map(|(l, _)| *l).collect();
        let ses_age_dd = gtk4::DropDown::from_strings(&ses_age_labels);
        ses_age_dd.set_selected(
            SESSION_AGE_OPTIONS
                .iter()
                .position(|(_, v)| *v == cfg_now.session_log_max_age_secs)
                .unwrap_or(0) as u32,
        );
        let uc_sa = Rc::clone(&update_cfg);
        ses_age_dd.connect_selected_notify(move |dd| {
            if let Some(&(_, secs)) = SESSION_AGE_OPTIONS.get(dd.selected() as usize) {
                uc_sa(&|c| c.session_log_max_age_secs = secs);
            }
        });
        ses_grid.attach(
            &make_stacked_field("SESSION LOG MAX ENTRIES", &ses_max_spin),
            0,
            0,
            1,
            1,
        );
        ses_grid.attach(
            &make_stacked_field("SESSION LOG MAX AGE", &ses_age_dd),
            1,
            0,
            1,
            1,
        );
        ret_card.append(&ses_grid);

        let aud_grid = make_2col_grid();
        let aud_max_spin = make_spin(50.0, 50_000.0, 50.0, cfg_now.audit_log_max_events as f64);
        let uc_ame = Rc::clone(&update_cfg);
        aud_max_spin.connect_value_changed(move |sp| {
            let v = sp.value().round() as usize;
            uc_ame(&|c| c.audit_log_max_events = v);
        });
        let aud_age_labels: Vec<&str> = AUDIT_AGE_OPTIONS.iter().map(|(l, _)| *l).collect();
        let aud_age_dd = gtk4::DropDown::from_strings(&aud_age_labels);
        aud_age_dd.set_selected(
            AUDIT_AGE_OPTIONS
                .iter()
                .position(|(_, v)| *v == cfg_now.audit_log_max_age_days)
                .unwrap_or(3) as u32,
        );
        let uc_aa = Rc::clone(&update_cfg);
        aud_age_dd.connect_selected_notify(move |dd| {
            if let Some(&(_, days)) = AUDIT_AGE_OPTIONS.get(dd.selected() as usize) {
                uc_aa(&|c| c.audit_log_max_age_days = days);
            }
        });
        aud_grid.attach(
            &make_stacked_field("AUDIT JSONL MAX EVENTS", &aud_max_spin),
            0,
            0,
            1,
            1,
        );
        aud_grid.attach(
            &make_stacked_field("AUDIT JSONL MAX AGE", &aud_age_dd),
            1,
            0,
            1,
            1,
        );
        ret_card.append(&aud_grid);

        let aud_list = make_boxed_list();
        let sw_audit = make_switch_row(
            "Enable Agent Audit Logging",
            "Append every MCP stdio, Streamable HTTP, and sandbox tool call to JSONL",
            cfg_now.audit_log_enabled,
        );
        let uc_ae = Rc::clone(&update_cfg);
        sw_audit.1.connect_active_notify(move |s| {
            let v = s.is_active();
            uc_ae(&|c| c.audit_log_enabled = v);
        });
        aud_list.append(&sw_audit.0);
        ret_card.append(&aud_list);

        let aud_path_entry = gtk4::Entry::builder()
            .placeholder_text("Default: ~/.local/state/sigprobe/agent-events.jsonl")
            .text(cfg_now.audit_log_path.clone().unwrap_or_default())
            .hexpand(true)
            .build();
        aud_path_entry.add_css_class("monospace");
        let uc_ap = Rc::clone(&update_cfg);
        aud_path_entry.connect_changed(move |e| {
            let t = e.text().trim().to_string();
            uc_ap(&|c| c.audit_log_path = if t.is_empty() { None } else { Some(t.clone()) });
        });
        ret_card.append(&make_stacked_field(
            "CUSTOM AUDIT LOG PATH (OPTIONAL)",
            &aud_path_entry,
        ));

        let ret_btns = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk4::Align::Center)
            .margin_top(2)
            .build();
        let prune_content = adw::ButtonContent::builder()
            .icon_name("view-refresh-symbolic")
            .label("Prune Logs Now")
            .build();
        let prune_btn = gtk4::Button::builder()
            .child(&prune_content)
            .valign(gtk4::Align::Center)
            .build();
        prune_btn.add_css_class("btn-probe");
        let tx_pr = cmd_tx.clone();
        prune_btn.connect_clicked(move |_| {
            let _ = tx_pr.send(WorkerCommand::PruneLogs);
        });
        let ret_spacer = gtk4::Box::builder().hexpand(true).build();
        let clear_linked = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .valign(gtk4::Align::Center)
            .build();
        clear_linked.add_css_class("linked");
        let clr_ses_btn = gtk4::Button::builder()
            .label("Clear Session Log")
            .valign(gtk4::Align::Center)
            .build();
        let tx_cs = cmd_tx.clone();
        let t_cs = Rc::clone(&on_toast);
        clr_ses_btn.connect_clicked(move |_| {
            let _ = tx_cs.send(WorkerCommand::ClearLogs);
            t_cs("Cleared session log");
        });
        let clr_aud_btn = gtk4::Button::builder()
            .label("Clear Audit File")
            .valign(gtk4::Align::Center)
            .build();
        let st_ca = Rc::clone(&config_state);
        let t_ca = Rc::clone(&on_toast);
        clr_aud_btn.connect_clicked(move |_| {
            let p = resolve_audit_log_path(&st_ca.borrow());
            let _ = clear_audit_log(&p);
            t_ca("Cleared agent audit log file");
        });
        clear_linked.append(&clr_ses_btn);
        clear_linked.append(&clr_aud_btn);
        ret_btns.append(&prune_btn);
        ret_btns.append(&ret_spacer);
        ret_btns.append(&clear_linked);
        ret_card.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
        ret_card.append(&ret_btns);
        ret_box.append(&ret_card);

        // -----------------------------------------------------------------
        // Category 3: Hardware Probes (JTAG / Cheetah SPI / Renesas SCIF)
        // -----------------------------------------------------------------
        let prb_box = make_cat_box();

        let jtag_card = make_card("JTAG / SWD & OPENOCD");
        let jg = make_2col_grid();
        let jt_tr_dd = gtk4::DropDown::from_strings(&["JTAG", "SWD"]);
        jt_tr_dd.set_selected(u32::from(cfg_now.jtag_transport == JtagTransport::Swd));
        let uc_jt = Rc::clone(&update_cfg);
        jt_tr_dd.connect_selected_notify(move |dd| {
            let t = if dd.selected() == 1 {
                JtagTransport::Swd
            } else {
                JtagTransport::Jtag
            };
            uc_jt(&|c| c.jtag_transport = t);
        });
        let jt_khz = make_spin(10.0, 50_000.0, 100.0, cfg_now.jtag_tck_khz as f64);
        let uc_jk = Rc::clone(&update_cfg);
        jt_khz.connect_value_changed(move |sp| {
            let v = sp.value().round() as u32;
            uc_jk(&|c| c.jtag_tck_khz = v);
        });
        let jt_hdr_dd = gtk4::DropDown::from_strings(&["10-Pin Cortex", "20-Pin ARM"]);
        jt_hdr_dd.set_selected(u32::from(cfg_now.jtag_header == JtagHeaderLayout::Arm20Pin));
        let uc_jh = Rc::clone(&update_cfg);
        jt_hdr_dd.connect_selected_notify(move |dd| {
            let h = if dd.selected() == 1 {
                JtagHeaderLayout::Arm20Pin
            } else {
                JtagHeaderLayout::Arm10Pin
            };
            uc_jh(&|c| c.jtag_header = h);
        });
        let jt_if_entry = gtk4::Entry::builder()
            .placeholder_text("Auto-detect from USB VID:PID")
            .text(cfg_now.jtag_custom_cfg.clone().unwrap_or_default())
            .build();
        jt_if_entry.add_css_class("monospace");
        let uc_ji = Rc::clone(&update_cfg);
        jt_if_entry.connect_changed(move |e| {
            let t = e.text().trim().to_string();
            uc_ji(&|c| c.jtag_custom_cfg = if t.is_empty() { None } else { Some(t.clone()) });
        });
        jg.attach(
            &make_stacked_field("DEFAULT TRANSPORT", &jt_tr_dd),
            0,
            0,
            1,
            1,
        );
        jg.attach(&make_stacked_field("TCK CLOCK (KHZ)", &jt_khz), 1, 0, 1, 1);
        jg.attach(
            &make_stacked_field("IDC HEADER LAYOUT", &jt_hdr_dd),
            0,
            1,
            1,
            1,
        );
        jg.attach(
            &make_stacked_field("CUSTOM INTERFACE .CFG", &jt_if_entry),
            1,
            1,
            1,
            1,
        );
        jtag_card.append(&jg);

        let jt_tgt_entry = gtk4::Entry::builder()
            .placeholder_text("Optional default target script (e.g. target/renesas_rcar_gen3.cfg)")
            .text(cfg_now.jtag_target_cfg.clone().unwrap_or_default())
            .build();
        jt_tgt_entry.add_css_class("monospace");
        let uc_jtg = Rc::clone(&update_cfg);
        jt_tgt_entry.connect_changed(move |e| {
            let t = e.text().trim().to_string();
            uc_jtg(&|c| c.jtag_target_cfg = if t.is_empty() { None } else { Some(t.clone()) });
        });
        jtag_card.append(&make_stacked_field(
            "DEFAULT OPENOCD TARGET .CFG",
            &jt_tgt_entry,
        ));
        prb_box.append(&jtag_card);

        let spi_card = make_card("TOTAL PHASE CHEETAH SPI (1679:2002)");
        let sg = make_2col_grid();
        let spi_khz = make_spin(1_000.0, 40_000.0, 1_000.0, cfg_now.cheetah_max_khz as f64);
        let uc_sk = Rc::clone(&update_cfg);
        spi_khz.connect_value_changed(move |sp| {
            let v = sp.value().round() as u32;
            uc_sk(&|c| c.cheetah_max_khz = v);
        });
        let spi_mode_dd = gtk4::DropDown::from_strings(&[
            "Mode 0 (0,0)",
            "Mode 1 (0,1)",
            "Mode 2 (1,0)",
            "Mode 3 (1,1)",
        ]);
        spi_mode_dd.set_selected(u32::from(cfg_now.cheetah_spi_mode.min(3)));
        let uc_smode = Rc::clone(&update_cfg);
        spi_mode_dd.connect_selected_notify(move |dd| {
            let m = dd.selected() as u8;
            uc_smode(&|c| c.cheetah_spi_mode = m);
        });
        let spi_ord_dd = gtk4::DropDown::from_strings(&["MSB First", "LSB First"]);
        spi_ord_dd.set_selected(u32::from(
            cfg_now.cheetah_bit_order == SpiBitOrder::LsbFirst,
        ));
        let uc_so = Rc::clone(&update_cfg);
        spi_ord_dd.connect_selected_notify(move |dd| {
            let o = if dd.selected() == 1 {
                SpiBitOrder::LsbFirst
            } else {
                SpiBitOrder::MsbFirst
            };
            uc_so(&|c| c.cheetah_bit_order = o);
        });
        let spi_ss_dd = gtk4::DropDown::from_strings(&["SS0#", "SS1#", "SS2#"]);
        spi_ss_dd.set_selected(
            SPI_SS_LINES
                .iter()
                .position(|&s| s == cfg_now.cheetah_ss_line)
                .unwrap_or(0) as u32,
        );
        let uc_ss = Rc::clone(&update_cfg);
        spi_ss_dd.connect_selected_notify(move |dd| {
            let s = dd.selected().min(2) as u8;
            uc_ss(&|c| c.cheetah_ss_line = s);
        });
        sg.attach(
            &make_stacked_field("MAX SWEEP BITRATE (KHZ)", &spi_khz),
            0,
            0,
            1,
            1,
        );
        sg.attach(
            &make_stacked_field("SPI CLOCK MODE", &spi_mode_dd),
            1,
            0,
            1,
            1,
        );
        sg.attach(&make_stacked_field("BIT ORDER", &spi_ord_dd), 0, 1, 1, 1);
        sg.attach(
            &make_stacked_field("CHIP SELECT LINE", &spi_ss_dd),
            1,
            1,
            1,
            1,
        );
        spi_card.append(&sg);

        let spi_list = make_boxed_list();
        let sw_pwr = make_switch_row(
            "Enable +5V Target Power by Default",
            "Energizes Cheetah Pin 4/6 rail on active transactions",
            cfg_now.cheetah_target_power,
        );
        let uc_pwr = Rc::clone(&update_cfg);
        sw_pwr.1.connect_active_notify(move |s| {
            let v = s.is_active();
            uc_pwr(&|c| c.cheetah_target_power = v);
        });
        spi_list.append(&sw_pwr.0);
        spi_card.append(&spi_list);

        let lib_entry = gtk4::Entry::builder()
            .placeholder_text("/usr/local/lib/cheetah.so")
            .text(cfg_now.cheetah_lib_path.clone().unwrap_or_default())
            .build();
        lib_entry.add_css_class("monospace");
        let uc_lib = Rc::clone(&update_cfg);
        lib_entry.connect_changed(move |e| {
            let t = e.text().trim().to_string();
            uc_lib(&|c| c.cheetah_lib_path = if t.is_empty() { None } else { Some(t.clone()) });
        });
        spi_card.append(&make_stacked_field("CHEETAH.SO LIBRARY PATH", &lib_entry));
        prb_box.append(&spi_card);

        let ren_card = make_card("RENESAS BOARDS & SCIF UART");
        let rg = make_2col_grid();
        let fam_labels: Vec<&str> = RenesasFamily::ALL.iter().map(|f| f.label()).collect();
        let fam_dd = gtk4::DropDown::from_strings(&fam_labels);
        fam_dd.set_selected(
            RenesasFamily::ALL
                .iter()
                .position(|&f| f == cfg_now.renesas_family)
                .unwrap_or(0) as u32,
        );
        let uc_fam = Rc::clone(&update_cfg);
        fam_dd.connect_selected_notify(move |dd| {
            if let Some(&f) = RenesasFamily::ALL.get(dd.selected() as usize) {
                uc_fam(&|c| c.renesas_family = f);
            }
        });
        let baud_labels: Vec<String> = BAUD_RATES.iter().map(|b| b.to_string()).collect();
        let baud_refs: Vec<&str> = baud_labels.iter().map(String::as_str).collect();
        let baud_dd = gtk4::DropDown::from_strings(&baud_refs);
        baud_dd.set_selected(
            BAUD_RATES
                .iter()
                .position(|&b| b == cfg_now.renesas_baud)
                .unwrap_or(4) as u32,
        );
        let uc_b = Rc::clone(&update_cfg);
        baud_dd.connect_selected_notify(move |dd| {
            if let Some(&b) = BAUD_RATES.get(dd.selected() as usize) {
                uc_b(&|c| c.renesas_baud = b);
            }
        });
        rg.attach(
            &make_stacked_field("BOARD FAMILY PRESET", &fam_dd),
            0,
            0,
            1,
            1,
        );
        rg.attach(
            &make_stacked_field("DEFAULT SCIF BAUD", &baud_dd),
            1,
            0,
            1,
            1,
        );
        ren_card.append(&rg);
        prb_box.append(&ren_card);

        // -----------------------------------------------------------------
        // Category 4: Flasher Safety & Defaults
        // -----------------------------------------------------------------
        let fl_box = make_cat_box();
        let fl_card = make_card("FLASHER SAFETY, DEFAULTS & TIMEOUTS");

        let fl_list = make_boxed_list();
        let sw_fconf = make_switch_row(
            "Confirm Before Live Flash / Erase",
            "Show warning modal before modifying real target flash",
            cfg_now.flash_confirm_live,
        );
        let uc_fc = Rc::clone(&update_cfg);
        sw_fconf.1.connect_active_notify(move |s| {
            let v = s.is_active();
            uc_fc(&|c| c.flash_confirm_live = v);
        });
        let sw_ferase = make_switch_row(
            "Erase Sectors Before Write (Default)",
            "Pre-erase target sectors on startup in Flash Programmer",
            cfg_now.flash_erase_before_write,
        );
        let uc_fe = Rc::clone(&update_cfg);
        sw_ferase.1.connect_active_notify(move |s| {
            let v = s.is_active();
            uc_fe(&|c| c.flash_erase_before_write = v);
        });
        let sw_fver = make_switch_row(
            "Verify CRC-32 & Bytes After Write (Default)",
            "Readback verify flashed bytes automatically",
            cfg_now.flash_verify_after_write,
        );
        let uc_fv = Rc::clone(&update_cfg);
        sw_fver.1.connect_active_notify(move |s| {
            let v = s.is_active();
            uc_fv(&|c| c.flash_verify_after_write = v);
        });
        let sw_frst = make_switch_row(
            "Reset & Run Target After Flash (Default)",
            "Issue reset run when flashing completes",
            cfg_now.flash_reset_after_flash,
        );
        let uc_fr = Rc::clone(&update_cfg);
        sw_frst.1.connect_active_notify(move |s| {
            let v = s.is_active();
            uc_fr(&|c| c.flash_reset_after_flash = v);
        });
        fl_list.append(&sw_fconf.0);
        fl_list.append(&sw_ferase.0);
        fl_list.append(&sw_fver.0);
        fl_list.append(&sw_frst.0);
        fl_card.append(&fl_list);

        let fg = make_2col_grid();
        let tmin_spin = make_spin(10.0, 1_800.0, 10.0, cfg_now.flash_timeout_min_secs as f64);
        let tmax_spin = make_spin(60.0, 3_600.0, 60.0, cfg_now.flash_timeout_max_secs as f64);
        let uc_tmin = Rc::clone(&update_cfg);
        let tmax_ref = tmax_spin.clone();
        tmin_spin.connect_value_changed(move |sp| {
            let v = sp.value().round() as u64;
            if (tmax_ref.value().round() as u64) < v {
                tmax_ref.set_value(v as f64);
            }
            uc_tmin(&|c| {
                c.flash_timeout_min_secs = v;
                if c.flash_timeout_max_secs < v {
                    c.flash_timeout_max_secs = v;
                }
            });
        });
        let uc_tmax = Rc::clone(&update_cfg);
        let tmin_ref = tmin_spin.clone();
        tmax_spin.connect_value_changed(move |sp| {
            let v = sp.value().round() as u64;
            if (tmin_ref.value().round() as u64) > v {
                tmin_ref.set_value(v as f64);
            }
            uc_tmax(&|c| {
                c.flash_timeout_max_secs = v;
                if c.flash_timeout_min_secs > v {
                    c.flash_timeout_min_secs = v;
                }
            });
        });
        let hist_spin = make_spin(5.0, 50.0, 1.0, cfg_now.flash_history_limit as f64);
        let uc_hl = Rc::clone(&update_cfg);
        hist_spin.connect_value_changed(move |sp| {
            let v = sp.value().round() as usize;
            uc_hl(&|c| c.flash_history_limit = v);
        });
        fg.attach(
            &make_stacked_field("MIN OPENOCD TIMEOUT (SEC)", &tmin_spin),
            0,
            0,
            1,
            1,
        );
        fg.attach(
            &make_stacked_field("MAX OPENOCD TIMEOUT (SEC)", &tmax_spin),
            1,
            0,
            1,
            1,
        );
        fg.attach(
            &make_stacked_field("RECENT OPERATIONS LIMIT", &hist_spin),
            0,
            1,
            1,
            1,
        );
        fl_card.append(&fg);
        fl_box.append(&fl_card);

        // -----------------------------------------------------------------
        // Category 5: MCP 2026-07-28 & AI Agents
        // -----------------------------------------------------------------
        let mcp_box = make_cat_box();
        let mcp_card = make_card("MCP 2026-07-28 SERVER & TASK LIMITS");

        let mcp_list = make_boxed_list();
        let sw_mw = make_switch_row(
            "Arm Flash Write & Erase by Default",
            "Unsafe on live hardware — keep off unless automating verified flashes",
            cfg_now.mcp_allow_writes_default,
        );
        let uc_mw = Rc::clone(&update_cfg);
        sw_mw.1.connect_active_notify(move |s| {
            let v = s.is_active();
            uc_mw(&|c| c.mcp_allow_writes_default = v);
        });
        mcp_list.append(&sw_mw.0);
        mcp_card.append(&mcp_list);

        let bind_entry = gtk4::Entry::builder()
            .text(&cfg_now.mcp_http_bind)
            .placeholder_text("127.0.0.1:8787")
            .build();
        bind_entry.add_css_class("monospace");
        let uc_bind = Rc::clone(&update_cfg);
        bind_entry.connect_changed(move |e| {
            let t = e.text().trim().to_string();
            uc_bind(&|c| {
                c.mcp_http_bind = if t.is_empty() {
                    "127.0.0.1:8787".into()
                } else {
                    t.clone()
                }
            });
        });
        mcp_card.append(&make_stacked_field(
            "DEFAULT HTTP BIND ADDRESS",
            &bind_entry,
        ));

        let origins_entry = gtk4::Entry::builder()
            .text(cfg_now.mcp_http_allowed_origins.join(", "))
            .placeholder_text("Comma-separated extra origins (localhost always allowed)")
            .build();
        origins_entry.add_css_class("monospace");
        let uc_org = Rc::clone(&update_cfg);
        origins_entry.connect_changed(move |e| {
            let list: Vec<String> = e
                .text()
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            uc_org(&|c| c.mcp_http_allowed_origins = list.clone());
        });
        mcp_card.append(&make_stacked_field(
            "ALLOWED EXTRA HTTP ORIGINS",
            &origins_entry,
        ));

        let tok_entry = gtk4::PasswordEntry::builder()
            .show_peek_icon(true)
            .placeholder_text("Optional Bearer token for POST /mcp")
            .text(cfg_now.mcp_http_auth_token.clone().unwrap_or_default())
            .build();
        let uc_tok = Rc::clone(&update_cfg);
        tok_entry.connect_changed(move |e| {
            let t = e.text().trim().to_string();
            uc_tok(&|c| c.mcp_http_auth_token = if t.is_empty() { None } else { Some(t.clone()) });
        });
        mcp_card.append(&make_stacked_field(
            "HTTP BEARER AUTH TOKEN (OPTIONAL)",
            &tok_entry,
        ));

        let mg = make_2col_grid();
        let ttl_spin = make_spin(1.0, 10_080.0, 5.0, cfg_now.mcp_task_ttl_mins as f64);
        let uc_ttl = Rc::clone(&update_cfg);
        ttl_spin.connect_value_changed(move |sp| {
            let v = sp.value().round() as u64;
            uc_ttl(&|c| c.mcp_task_ttl_mins = v);
        });
        let mtask_spin = make_spin(5.0, 512.0, 5.0, cfg_now.mcp_max_tasks as f64);
        let uc_mt = Rc::clone(&update_cfg);
        mtask_spin.connect_value_changed(move |sp| {
            let v = sp.value().round() as usize;
            uc_mt(&|c| c.mcp_max_tasks = v);
        });
        mg.attach(
            &make_stacked_field("DURABLE TASK TTL (MIN)", &ttl_spin),
            0,
            0,
            1,
            1,
        );
        mg.attach(
            &make_stacked_field("MAX RETAINED TASKS", &mtask_spin),
            1,
            0,
            1,
            1,
        );
        mcp_card.append(&mg);
        mcp_box.append(&mcp_card);

        // -----------------------------------------------------------------
        // Category 6: Backup, Rules Summary & Reset
        // -----------------------------------------------------------------
        let bk_box = make_cat_box();
        let bk_card = make_card("CONFIGURATION BACKUP, RULES & RESET");

        let rules_summary_lbl = gtk4::Label::builder()
            .label("Custom USB rules: 0 · Bay aliases: 0")
            .xalign(0.0)
            .build();
        rules_summary_lbl.add_css_class("caption");
        rules_summary_lbl.add_css_class("monospace");
        rules_summary_lbl.add_css_class("dim-label");
        bk_card.append(&rules_summary_lbl);

        let bk_btns = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk4::Align::Center)
            .build();
        let export_content = adw::ButtonContent::builder()
            .icon_name("document-save-symbolic")
            .label("Export Settings…")
            .build();
        let export_btn = gtk4::Button::builder()
            .child(&export_content)
            .valign(gtk4::Align::Center)
            .build();
        export_btn.add_css_class("btn-probe");
        let io_linked = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .valign(gtk4::Align::Center)
            .build();
        io_linked.add_css_class("linked");
        let import_btn = gtk4::Button::builder()
            .label("Import Settings…")
            .valign(gtk4::Align::Center)
            .build();
        let reload_btn = gtk4::Button::builder()
            .label("Reload from Disk")
            .valign(gtk4::Align::Center)
            .build();
        io_linked.append(&import_btn);
        io_linked.append(&reload_btn);

        let rules_list = make_boxed_list();
        let rules_row = adw::ActionRow::builder().use_markup(false).build();
        rules_row.set_title("Custom USB Rules & Bay Aliases");
        rules_row.set_subtitle(
            "Manage VID:PID fixture overrides and physical bay labels in Logs & Setup",
        );
        let open_rules_btn = gtk4::Button::builder()
            .label("Open Logs & Setup")
            .valign(gtk4::Align::Center)
            .build();
        rules_row.add_suffix(&open_rules_btn);
        rules_list.append(&rules_row);

        let danger_card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(10)
            .build();
        danger_card.add_css_class("panel-danger");
        danger_card.append(&make_section_header("DANGER ZONE", None::<&gtk4::Widget>));
        let reset_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(16)
            .build();
        let reset_text = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .valign(gtk4::Align::Center)
            .build();
        let reset_title = gtk4::Label::builder()
            .label("Reset all settings to defaults")
            .xalign(0.0)
            .build();
        reset_title.add_css_class("heading");
        let reset_sub = gtk4::Label::builder()
            .label("Clears custom paths, retention rules, flasher defaults, MCP settings, bay aliases, and custom USB rules.")
            .xalign(0.0)
            .wrap(true)
            .build();
        reset_sub.add_css_class("caption");
        reset_sub.add_css_class("dim-label");
        reset_text.append(&reset_title);
        reset_text.append(&reset_sub);
        let reset_btn = gtk4::Button::builder()
            .label("Reset Defaults")
            .valign(gtk4::Align::Center)
            .build();
        reset_btn.add_css_class("destructive-action");
        reset_row.append(&reset_text);
        reset_row.append(&reset_btn);
        danger_card.append(&reset_row);

        let st_exp = Rc::clone(&config_state);
        let win_exp = window.clone();
        let t_exp = Rc::clone(&on_toast);
        export_btn.connect_clicked(move |_| {
            let dlg = gtk4::FileDialog::builder()
                .title("Export SigProbe Settings JSON")
                .initial_name("sigprobe-config.json")
                .build();
            let payload = serde_json::to_string_pretty(&*st_exp.borrow()).unwrap_or_default();
            let t = Rc::clone(&t_exp);
            dlg.save(Some(&win_exp), gio::Cancellable::NONE, move |res| {
                if let Ok(f) = res
                    && let Some(p) = f.path()
                {
                    match fs::write(&p, payload) {
                        Ok(()) => t("Exported settings JSON"),
                        Err(e) => t(&format!("Export failed: {e}")),
                    }
                }
            });
        });

        // Build complete config -> UI synchronizer (guarded against signal re-entrancy).
        let sync_fn: Rc<dyn Fn(&ProbeConfig)> = {
            let sy = Rc::clone(&syncing);
            let theme_dd = theme_dd.clone();
            let startup_dd = startup_dd.clone();
            let poll_spin = poll_spin.clone();
            let sw_paused = sw_paused.1.clone();
            let sw_toasts = sw_toasts.1.clone();
            let sw_hotplug = sw_hotplug.1.clone();
            let ses_max_spin = ses_max_spin.clone();
            let ses_age_dd = ses_age_dd.clone();
            let aud_max_spin = aud_max_spin.clone();
            let aud_age_dd = aud_age_dd.clone();
            let sw_audit = sw_audit.1.clone();
            let aud_path_entry = aud_path_entry.clone();
            let jt_tr_dd = jt_tr_dd.clone();
            let jt_khz = jt_khz.clone();
            let jt_hdr_dd = jt_hdr_dd.clone();
            let jt_if_entry = jt_if_entry.clone();
            let jt_tgt_entry = jt_tgt_entry.clone();
            let spi_khz = spi_khz.clone();
            let spi_mode_dd = spi_mode_dd.clone();
            let spi_ord_dd = spi_ord_dd.clone();
            let spi_ss_dd = spi_ss_dd.clone();
            let sw_pwr = sw_pwr.1.clone();
            let lib_entry = lib_entry.clone();
            let fam_dd = fam_dd.clone();
            let baud_dd = baud_dd.clone();
            let sw_fconf = sw_fconf.1.clone();
            let sw_ferase = sw_ferase.1.clone();
            let sw_fver = sw_fver.1.clone();
            let sw_frst = sw_frst.1.clone();
            let tmin_spin = tmin_spin.clone();
            let tmax_spin = tmax_spin.clone();
            let hist_spin = hist_spin.clone();
            let sw_mw = sw_mw.1.clone();
            let bind_entry = bind_entry.clone();
            let origins_entry = origins_entry.clone();
            let tok_entry = tok_entry.clone();
            let ttl_spin = ttl_spin.clone();
            let mtask_spin = mtask_spin.clone();
            Rc::new(move |cfg: &ProbeConfig| {
                sy.set(true);
                theme_dd.set_selected(match cfg.theme_mode {
                    ThemeMode::Dark => 0,
                    ThemeMode::Light => 1,
                    ThemeMode::System => 2,
                });
                let sm = FaultProfile::ALL
                    .iter()
                    .position(|&m| m == cfg.default_mode)
                    .unwrap_or(0) as u32;
                startup_dd.set_selected(sm);
                poll_spin.set_value(cfg.poll_interval_ms as f64);
                sw_paused.set_active(cfg.start_paused);
                sw_toasts.set_active(cfg.show_toasts);
                sw_hotplug.set_active(cfg.usb_hotplug_enabled);

                ses_max_spin.set_value(cfg.session_log_max_entries as f64);
                ses_age_dd.set_selected(
                    SESSION_AGE_OPTIONS
                        .iter()
                        .position(|(_, v)| *v == cfg.session_log_max_age_secs)
                        .unwrap_or(0) as u32,
                );
                aud_max_spin.set_value(cfg.audit_log_max_events as f64);
                aud_age_dd.set_selected(
                    AUDIT_AGE_OPTIONS
                        .iter()
                        .position(|(_, v)| *v == cfg.audit_log_max_age_days)
                        .unwrap_or(3) as u32,
                );
                sw_audit.set_active(cfg.audit_log_enabled);
                set_entry_if_diff(&aud_path_entry, cfg.audit_log_path.as_deref().unwrap_or(""));

                jt_tr_dd.set_selected(u32::from(cfg.jtag_transport == JtagTransport::Swd));
                jt_khz.set_value(cfg.jtag_tck_khz as f64);
                jt_hdr_dd.set_selected(u32::from(cfg.jtag_header == JtagHeaderLayout::Arm20Pin));
                set_entry_if_diff(&jt_if_entry, cfg.jtag_custom_cfg.as_deref().unwrap_or(""));
                set_entry_if_diff(&jt_tgt_entry, cfg.jtag_target_cfg.as_deref().unwrap_or(""));

                spi_khz.set_value(cfg.cheetah_max_khz as f64);
                spi_mode_dd.set_selected(u32::from(cfg.cheetah_spi_mode.min(3)));
                spi_ord_dd.set_selected(u32::from(cfg.cheetah_bit_order == SpiBitOrder::LsbFirst));
                spi_ss_dd.set_selected(
                    SPI_SS_LINES
                        .iter()
                        .position(|&s| s == cfg.cheetah_ss_line)
                        .unwrap_or(0) as u32,
                );
                sw_pwr.set_active(cfg.cheetah_target_power);
                set_entry_if_diff(&lib_entry, cfg.cheetah_lib_path.as_deref().unwrap_or(""));

                fam_dd.set_selected(
                    RenesasFamily::ALL
                        .iter()
                        .position(|&f| f == cfg.renesas_family)
                        .unwrap_or(0) as u32,
                );
                baud_dd.set_selected(
                    BAUD_RATES
                        .iter()
                        .position(|&b| b == cfg.renesas_baud)
                        .unwrap_or(4) as u32,
                );

                sw_fconf.set_active(cfg.flash_confirm_live);
                sw_ferase.set_active(cfg.flash_erase_before_write);
                sw_fver.set_active(cfg.flash_verify_after_write);
                sw_frst.set_active(cfg.flash_reset_after_flash);
                tmin_spin.set_value(cfg.flash_timeout_min_secs as f64);
                tmax_spin.set_value(cfg.flash_timeout_max_secs as f64);
                hist_spin.set_value(cfg.flash_history_limit as f64);

                sw_mw.set_active(cfg.mcp_allow_writes_default);
                set_entry_if_diff(&bind_entry, &cfg.mcp_http_bind);
                set_entry_if_diff(&origins_entry, &cfg.mcp_http_allowed_origins.join(", "));
                let tok = cfg.mcp_http_auth_token.as_deref().unwrap_or("");
                if !tok_entry.has_focus() && tok_entry.text().as_str() != tok {
                    tok_entry.set_text(tok);
                }
                ttl_spin.set_value(cfg.mcp_task_ttl_mins as f64);
                mtask_spin.set_value(cfg.mcp_max_tasks as f64);
                sy.set(false);
            })
        };

        let st_imp = Rc::clone(&config_state);
        let cb_imp = Rc::clone(&on_config_changed);
        let th_imp = Rc::clone(&on_apply_theme);
        let sf_imp = Rc::clone(&sync_fn);
        let pl_imp = Rc::clone(&pulse_saved);
        let win_imp = window.clone();
        let t_imp = Rc::clone(&on_toast);
        import_btn.connect_clicked(move |_| {
            let dlg = gtk4::FileDialog::builder()
                .title("Import SigProbe Settings JSON")
                .build();
            let st = Rc::clone(&st_imp);
            let cb = Rc::clone(&cb_imp);
            let th = Rc::clone(&th_imp);
            let sf = Rc::clone(&sf_imp);
            let pl = Rc::clone(&pl_imp);
            let t = Rc::clone(&t_imp);
            dlg.open(Some(&win_imp), gio::Cancellable::NONE, move |res| {
                if let Ok(f) = res
                    && let Some(p) = f.path()
                {
                    match fs::read_to_string(&p)
                        .map_err(|e| e.to_string())
                        .and_then(|s| {
                            serde_json::from_str::<ProbeConfig>(&s).map_err(|e| e.to_string())
                        }) {
                        Ok(loaded) => {
                            th(loaded.theme_mode);
                            *st.borrow_mut() = loaded.clone();
                            sf(&loaded);
                            pl();
                            cb(loaded);
                            t("Imported settings JSON");
                        }
                        Err(e) => t(&format!("Invalid settings JSON: {e}")),
                    }
                }
            });
        });

        let st_rel = Rc::clone(&config_state);
        let cb_rel = Rc::clone(&on_config_changed);
        let th_rel = Rc::clone(&on_apply_theme);
        let sf_rel = Rc::clone(&sync_fn);
        let pl_rel = Rc::clone(&pulse_saved);
        let t_rel = Rc::clone(&on_toast);
        let p_rel = cfg_path.clone();
        reload_btn.connect_clicked(move |_| {
            let loaded = load_config_from(&p_rel);
            th_rel(loaded.theme_mode);
            *st_rel.borrow_mut() = loaded.clone();
            sf_rel(&loaded);
            pl_rel();
            cb_rel(loaded);
            t_rel("Reloaded settings from disk");
        });

        let go_rules = Rc::clone(&on_open_logs_setup);
        open_rules_btn.connect_clicked(move |_| go_rules());

        let win_rst = window.clone();
        let st_rst = Rc::clone(&config_state);
        let cb_rst = Rc::clone(&on_config_changed);
        let th_rst = Rc::clone(&on_apply_theme);
        let sf_rst = Rc::clone(&sync_fn);
        let pl_rst = Rc::clone(&pulse_saved);
        let t_rst = Rc::clone(&on_toast);
        reset_btn.connect_clicked(move |_| {
            let dlg = adw::AlertDialog::builder()
                .heading("Reset all settings to defaults?")
                .body("This clears custom paths, retention rules, flasher defaults, MCP settings, bay aliases, and custom USB rules.")
                .build();
            dlg.add_response("cancel", "Cancel");
            dlg.add_response("reset", "Reset Defaults");
            dlg.set_response_appearance("reset", adw::ResponseAppearance::Destructive);
            let st = Rc::clone(&st_rst);
            let cb = Rc::clone(&cb_rst);
            let th = Rc::clone(&th_rst);
            let sf = Rc::clone(&sf_rst);
            let pl = Rc::clone(&pl_rst);
            let t = Rc::clone(&t_rst);
            dlg.choose(Some(&win_rst), gio::Cancellable::NONE, move |resp| {
                if resp == "reset" {
                    let def = ProbeConfig::default();
                    th(def.theme_mode);
                    *st.borrow_mut() = def.clone();
                    sf(&def);
                    pl();
                    cb(def);
                    t("Settings reset to defaults");
                }
            });
        });

        bk_btns.append(&export_btn);
        bk_btns.append(&io_linked);
        bk_card.append(&bk_btns);
        bk_card.append(&rules_list);
        bk_box.append(&bk_card);
        bk_box.append(&danger_card);

        stack.add_named(&gen_box, Some("general"));
        stack.add_named(&ret_box, Some("retention"));
        stack.add_named(&prb_box, Some("probes"));
        stack.add_named(&fl_box, Some("flasher"));
        stack.add_named(&mcp_box, Some("mcp"));
        stack.add_named(&bk_box, Some("backup"));
        stack.set_visible_child_name("general");

        let st_nav = stack.clone();
        cat_list.connect_row_selected(move |_, row_opt| {
            if let Some(row) = row_opt
                && let Some(&(name, _, _, _)) = cats.get(row.index() as usize)
            {
                st_nav.set_visible_child_name(name);
            }
        });
        if let Some(first) = cat_list.row_at_index(0) {
            cat_list.select_row(Some(&first));
        }

        let right_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vexpand(true)
            .hexpand(true)
            .child(&stack)
            .build();

        paned.set_start_child(Some(&cat_list));
        paned.set_end_child(Some(&right_scroll));

        content.append(&hdr_row);
        content.append(&paned);

        let clamp = adw::Clamp::builder()
            .maximum_size(1560)
            .tightening_threshold(1200)
            .child(&content)
            .build();

        let root = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&clamp)
            .build();

        Self {
            root,
            cat_list,
            stack,
            retention_summary_lbl,
            rules_summary_lbl,
            sync_fn,
        }
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    pub fn sync_from_config(&self, cfg: &ProbeConfig) {
        (self.sync_fn)(cfg);
    }

    pub fn set_category(&self, name: &str) {
        self.stack.set_visible_child_name(name);
        let idx = match name {
            "general" => 0,
            "retention" => 1,
            "probes" => 2,
            "flasher" => 3,
            "mcp" => 4,
            "backup" => 5,
            _ => 0,
        };
        if let Some(r) = self.cat_list.row_at_index(idx) {
            self.cat_list.select_row(Some(&r));
        }
    }

    pub fn update_snapshot(&self, snap: &BenchSnapshot) {
        let aud_path = resolve_audit_log_path(&snap.config);
        let aud_count = load_audit_events(&aud_path, 50_000).len();
        self.retention_summary_lbl.set_label(&format!(
            "Session log: {}/{} entries · Audit file: {}/{} events ({})",
            snap.logs.len(),
            snap.config.session_log_max_entries,
            aud_count,
            snap.config.audit_log_max_events,
            aud_path.display()
        ));
        self.rules_summary_lbl.set_label(&format!(
            "Custom USB rules: {} · Bay aliases: {}",
            snap.config.custom_usb_rules.len(),
            snap.config.device_aliases.len()
        ));
    }
}

fn set_entry_if_diff(entry: &gtk4::Entry, value: &str) {
    if !entry.has_focus() && entry.text().as_str() != value {
        entry.set_text(value);
    }
}

fn make_cat_box() -> gtk4::Box {
    gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(12)
        .valign(gtk4::Align::Start)
        .build()
}

fn make_card(title: &str) -> gtk4::Box {
    let b = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .build();
    b.add_css_class("panel-surface");
    b.append(&make_section_header(title, None::<&gtk4::Widget>));
    b
}

fn make_boxed_list() -> gtk4::ListBox {
    let l = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .valign(gtk4::Align::Start)
        .build();
    l.add_css_class("boxed-list");
    l
}

fn make_2col_grid() -> gtk4::Grid {
    gtk4::Grid::builder()
        .column_homogeneous(true)
        .column_spacing(12)
        .row_spacing(10)
        .build()
}

fn make_spin(min: f64, max: f64, step: f64, val: f64) -> gtk4::SpinButton {
    let adj = gtk4::Adjustment::new(val.clamp(min, max), min, max, step, step * 5.0, 0.0);
    let sp = gtk4::SpinButton::builder()
        .adjustment(&adj)
        .numeric(true)
        .hexpand(true)
        .build();
    sp.add_css_class("monospace");
    sp
}

fn make_switch_row(title: &str, subtitle: &str, active: bool) -> (adw::ActionRow, gtk4::Switch) {
    let r = adw::ActionRow::builder().use_markup(false).build();
    r.set_title(title);
    r.set_subtitle(subtitle);
    let sw = gtk4::Switch::builder()
        .active(active)
        .valign(gtk4::Align::Center)
        .build();
    r.add_suffix(&sw);
    r.set_activatable_widget(Some(&sw));
    (r, sw)
}
