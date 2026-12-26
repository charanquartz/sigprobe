use crate::app::WorkerCommand;
use crate::views::{make_badge, make_metric_strip, make_plain_row, set_badge_style};
use gtk4::gdk;
use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::flasher::{
    FlashJobConfig, FlashOpKind, FlashOpResult, RenesasFlashPreset, generate_sample_srec,
    parse_byte_length, parse_u64_addr,
};
use sigprobe_core::model::{BenchSnapshot, TargetKind};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;

#[derive(Clone)]
pub struct FlashPage {
    root: gtk4::ScrolledWindow,
    probe_row: adw::ComboRow,
    probe_model: gtk4::StringList,
    selected_slot: Rc<Cell<usize>>,
    last_probes_fp: Rc<RefCell<String>>,
    selected_file: Rc<RefCell<Option<PathBuf>>>,
    file_row: adw::ActionRow,
    crc_row: adw::ActionRow,
    sha_row: adw::ActionRow,
    last_crc_full: Rc<RefCell<String>>,
    last_sha_full: Rc<RefCell<String>>,
    status_title_lbl: gtk4::Label,
    status_badge: gtk4::Label,
    progress_bar: gtk4::ProgressBar,
    metric_exp_crc: gtk4::Label,
    metric_tgt_crc: gtk4::Label,
    metric_matched: gtk4::Label,
    metric_speed: gtk4::Label,
    inspector_stack: gtk4::Stack,
    log_buffer: gtk4::TextBuffer,
    hex_buffer: gtk4::TextBuffer,
    action_widgets: Vec<gtk4::Widget>,
}

impl FlashPage {
    pub fn new(
        window: &adw::ApplicationWindow,
        cmd_tx: Sender<WorkerCommand>,
        on_toast: Rc<dyn Fn(&str)>,
    ) -> Self {
        let selected_slot = Rc::new(Cell::new(0usize));
        let last_probes_fp = Rc::new(RefCell::new(String::new()));
        let selected_file: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
        let last_crc_full = Rc::new(RefCell::new(String::new()));
        let last_sha_full = Rc::new(RefCell::new(String::new()));

        let outer = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(20)
            .margin_top(18)
            .margin_bottom(24)
            .margin_start(22)
            .margin_end(22)
            .build();

        // =====================================================================
        // LEFT COLUMN: Native Libadwaita Preferences (Target, Image, Options)
        // =====================================================================
        let left_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .width_request(420)
            .build();

        // --- Group 1: Target & Memory Map ---
        let target_group = adw::PreferencesGroup::builder()
            .title("Target &amp; Memory Map")
            .build();

        let probe_model = gtk4::StringList::new(&["JTAG #1 · Waiting for probe…"]);
        let probe_row = adw::ComboRow::builder()
            .title("JTAG / SWD Probe")
            .model(&probe_model)
            .build();
        probe_row.set_use_markup(false);
        let slot_for_dd = Rc::clone(&selected_slot);
        probe_row.connect_selected_notify(move |row| {
            let sel = row.selected();
            if sel != gtk4::INVALID_LIST_POSITION {
                slot_for_dd.set(sel as usize);
            }
        });

        let preset_labels: Vec<&str> = RenesasFlashPreset::ALL.iter().map(|p| p.label()).collect();
        let preset_model = gtk4::StringList::new(&preset_labels);
        let preset_row = adw::ComboRow::builder()
            .title("Renesas Family")
            .model(&preset_model)
            .selected(1) // R-Car Gen3/Gen4 default
            .build();
        preset_row.set_use_markup(false);

        let addr_row = adw::EntryRow::builder()
            .title("Base Address (Hex)")
            .text("0x00000000")
            .build();

        let len_row = adw::EntryRow::builder()
            .title("Erase / Read Length")
            .text("64K")
            .build();

        let bank_row = adw::SpinRow::with_range(0.0, 7.0, 1.0);
        bank_row.set_title("OpenOCD Flash Bank");
        bank_row.set_value(0.0);

        let target_cfg_row = adw::EntryRow::builder()
            .title("OpenOCD Target Config")
            .text("target/renesas_rcar_gen3.cfg")
            .build();

        let addr_for_preset = addr_row.clone();
        let cfg_for_preset = target_cfg_row.clone();
        preset_row.connect_selected_notify(move |row| {
            if let Some(&preset) = RenesasFlashPreset::ALL.get(row.selected() as usize) {
                addr_for_preset.set_text(&format!("0x{:08X}", preset.default_base_addr()));
                cfg_for_preset.set_text(preset.default_target_cfg().unwrap_or(""));
            }
        });

        target_group.add(&probe_row);
        target_group.add(&preset_row);
        target_group.add(&addr_row);
        target_group.add(&len_row);
        target_group.add(&bank_row);
        target_group.add(&target_cfg_row);

        // --- Group 2: Firmware Image & Checksums ---
        let image_header_actions = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(4)
            .valign(gtk4::Align::Center)
            .build();

        let browse_btn = gtk4::Button::builder()
            .label("Browse…")
            .tooltip_text("Select .mot, .srec, .hex, .bin, or .elf firmware image")
            .build();
        browse_btn.add_css_class("flat");

        let sample_btn = gtk4::Button::builder()
            .icon_name("document-new-symbolic")
            .tooltip_text("Generate a valid 4 KiB Renesas Motorola S-Record (.mot) sample in /tmp")
            .build();
        sample_btn.add_css_class("flat");

        let reinspect_btn = gtk4::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Re-parse image and verify file checksums")
            .build();
        reinspect_btn.add_css_class("flat");

        image_header_actions.append(&browse_btn);
        image_header_actions.append(&sample_btn);
        image_header_actions.append(&reinspect_btn);

        let image_group = adw::PreferencesGroup::builder()
            .title("Firmware Image")
            .header_suffix(&image_header_actions)
            .build();

        let file_row = make_plain_row(
            "No image selected",
            "Supports Motorola S-Record (.mot/.srec), Intel HEX, BIN, ELF",
        );

        let crc_row = make_plain_row("CRC-32 (IEEE)", "—");
        let crc_copy_btn = gtk4::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text("Copy CRC-32 checksum")
            .valign(gtk4::Align::Center)
            .build();
        crc_copy_btn.add_css_class("flat");
        let crc_ref = Rc::clone(&last_crc_full);
        let toast_crc = Rc::clone(&on_toast);
        crc_copy_btn.connect_clicked(move |_| {
            let v = crc_ref.borrow().clone();
            if !v.is_empty()
                && let Some(d) = gdk::Display::default()
            {
                d.clipboard().set_text(&v);
                toast_crc("Copied CRC-32 checksum");
            }
        });
        crc_row.add_suffix(&crc_copy_btn);

        let sha_row = make_plain_row("SHA-256 Digest", "—");
        let sha_copy_btn = gtk4::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text("Copy full 64-char SHA-256 digest")
            .valign(gtk4::Align::Center)
            .build();
        sha_copy_btn.add_css_class("flat");
        let sha_ref = Rc::clone(&last_sha_full);
        let toast_sha = Rc::clone(&on_toast);
        sha_copy_btn.connect_clicked(move |_| {
            let v = sha_ref.borrow().clone();
            if !v.is_empty()
                && let Some(d) = gdk::Display::default()
            {
                d.clipboard().set_text(&v);
                toast_sha("Copied full SHA-256 digest");
            }
        });
        sha_row.add_suffix(&sha_copy_btn);

        image_group.add(&file_row);
        image_group.add(&crc_row);
        image_group.add(&sha_row);

        // --- Group 3: Write Pipeline Options (native SwitchRows!) ---
        let opts_group = adw::PreferencesGroup::builder()
            .title("Program Pipeline")
            .build();

        let sw_erase = adw::SwitchRow::builder()
            .title("Erase sectors before write")
            .active(true)
            .build();
        let sw_verify = adw::SwitchRow::builder()
            .title("Verify CRC-32 &amp; bytes after write")
            .active(true)
            .build();
        let sw_reset = adw::SwitchRow::builder()
            .title("Reset &amp; run target after flash")
            .active(true)
            .build();

        opts_group.add(&sw_erase);
        opts_group.add(&sw_verify);
        opts_group.add(&sw_reset);

        left_col.append(&target_group);
        left_col.append(&image_group);
        left_col.append(&opts_group);

        // =====================================================================
        // RIGHT COLUMN: Action Bar, Verification Telemetry & Tabbed Inspector
        // =====================================================================
        let right_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .hexpand(true)
            .build();

        // --- Action Toolbar (1 Primary CTA + 1 Linked Secondary Group + 1 Safe Erase Menu) ---
        let action_bar = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();

        let write_btn = gtk4::Button::builder()
            .icon_name("document-send-symbolic")
            .label("Flash & Verify")
            .build();
        write_btn.add_css_class("suggested-action");

        let linked_ops = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .build();
        linked_ops.add_css_class("linked");
        let verify_btn = gtk4::Button::builder().label("Verify").build();
        let blank_btn = gtk4::Button::builder().label("Blank Check").build();
        let read_btn = gtk4::Button::builder().label("Readback…").build();
        linked_ops.append(&verify_btn);
        linked_ops.append(&blank_btn);
        linked_ops.append(&read_btn);

        let bar_spacer = gtk4::Box::builder().hexpand(true).build();

        // Safe Erase Popover Menu (eliminates muddy double red buttons)
        let erase_popover_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(4)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        let erase_range_item = gtk4::Button::builder()
            .label("Erase Configured Range")
            .halign(gtk4::Align::Fill)
            .build();
        erase_range_item.add_css_class("flat");
        let erase_full_item = gtk4::Button::builder()
            .label("Full Bank Erase (All Sectors)")
            .halign(gtk4::Align::Fill)
            .build();
        erase_full_item.add_css_class("destructive-action");
        erase_popover_box.append(&erase_range_item);
        erase_popover_box.append(&erase_full_item);

        let erase_popover = gtk4::Popover::builder().child(&erase_popover_box).build();
        let erase_menu_btn = gtk4::MenuButton::builder()
            .label("Erase")
            .icon_name("edit-clear-all-symbolic")
            .popover(&erase_popover)
            .tooltip_text("Erase address range or full flash bank")
            .build();

        action_bar.append(&write_btn);
        action_bar.append(&linked_ops);
        action_bar.append(&bar_spacer);
        action_bar.append(&erase_menu_btn);

        // --- Execution & Verification Summary Card ---
        let status_card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .build();
        status_card.add_css_class("card");
        status_card.add_css_class("sigprobe-card");

        let status_top = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();
        let status_title_lbl = gtk4::Label::builder()
            .label("Ready — select a firmware image or click the new-file icon to generate a 4 KiB sample .mot")
            .xalign(0.0)
            .hexpand(true)
            .wrap(true)
            .build();
        status_title_lbl.add_css_class("heading");
        let status_badge = make_badge("READY", "badge-neutral");
        status_badge.set_valign(gtk4::Align::Center);
        status_top.append(&status_title_lbl);
        status_top.append(&status_badge);

        let progress_bar = gtk4::ProgressBar::builder().build();

        let (metric_strip, metric_vals) = make_metric_strip(&[
            ("Expected CRC-32", "—"),
            ("Target CRC-32", "—"),
            ("Verified Bytes", "—"),
            ("Throughput", "—"),
        ]);
        let metric_exp_crc = metric_vals[0].clone();
        let metric_tgt_crc = metric_vals[1].clone();
        let metric_matched = metric_vals[2].clone();
        let metric_speed = metric_vals[3].clone();

        status_card.append(&status_top);
        status_card.append(&progress_bar);
        status_card.append(&metric_strip);

        // --- Full-Width Unified Inspector Card (Log | Hex & ASCII Preview) ---
        let inspector_card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(10)
            .vexpand(true)
            .build();
        inspector_card.add_css_class("card");
        inspector_card.add_css_class("sigprobe-card");

        let inspector_stack = gtk4::Stack::builder()
            .transition_type(gtk4::StackTransitionType::Crossfade)
            .transition_duration(100)
            .vexpand(true)
            .build();

        let inspector_hdr = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        let switcher = gtk4::StackSwitcher::builder()
            .stack(&inspector_stack)
            .build();
        let insp_spacer = gtk4::Box::builder().hexpand(true).build();
        let clear_log_btn = gtk4::Button::builder().label("Clear Log").build();
        clear_log_btn.add_css_class("flat");
        inspector_hdr.append(&switcher);
        inspector_hdr.append(&insp_spacer);
        inspector_hdr.append(&clear_log_btn);

        let log_view = gtk4::TextView::builder()
            .editable(false)
            .monospace(true)
            .wrap_mode(gtk4::WrapMode::WordChar)
            .top_margin(10)
            .bottom_margin(10)
            .left_margin(12)
            .right_margin(12)
            .build();
        log_view.add_css_class("console-view");
        let log_buffer = log_view.buffer();
        log_buffer.set_text("Flasher ready. Switch header mode to 'Sim: 6-Board Lab Fleet' to test full Erase -> Write -> Verify -> Readback in virtual Renesas flash.\n");
        let log_scroll = gtk4::ScrolledWindow::builder()
            .min_content_height(340)
            .vexpand(true)
            .child(&log_view)
            .build();

        let hex_view = gtk4::TextView::builder()
            .editable(false)
            .monospace(true)
            .top_margin(10)
            .bottom_margin(10)
            .left_margin(12)
            .right_margin(12)
            .build();
        hex_view.add_css_class("console-view");
        let hex_buffer = hex_view.buffer();
        hex_buffer.set_text("Inspect a firmware image or run Readback to view 16-byte aligned Hex + ASCII memory rows.\n");
        let hex_scroll = gtk4::ScrolledWindow::builder()
            .min_content_height(340)
            .vexpand(true)
            .child(&hex_view)
            .build();

        inspector_stack.add_titled(&log_scroll, Some("log"), "Verification Log");
        inspector_stack.add_titled(&hex_scroll, Some("hex"), "Hex & ASCII Preview");

        let lb_clr = log_buffer.clone();
        clear_log_btn.connect_clicked(move |_| lb_clr.set_text(""));

        inspector_card.append(&inspector_hdr);
        inspector_card.append(&inspector_stack);

        right_col.append(&action_bar);
        right_col.append(&status_card);
        right_col.append(&inspector_card);

        outer.append(&left_col);
        outer.append(&right_col);

        let clamp = adw::Clamp::builder()
            .maximum_size(1600)
            .tightening_threshold(1200)
            .child(&outer)
            .build();

        let root = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&clamp)
            .build();

        let action_widgets: Vec<gtk4::Widget> = vec![
            write_btn.clone().upcast(),
            verify_btn.clone().upcast(),
            blank_btn.clone().upcast(),
            read_btn.clone().upcast(),
            erase_menu_btn.clone().upcast(),
            reinspect_btn.clone().upcast(),
        ];

        let page = Self {
            root,
            probe_row,
            probe_model,
            selected_slot,
            last_probes_fp,
            selected_file,
            file_row,
            crc_row,
            sha_row,
            last_crc_full,
            last_sha_full,
            status_title_lbl,
            status_badge,
            progress_bar,
            metric_exp_crc,
            metric_tgt_crc,
            metric_matched,
            metric_speed,
            inspector_stack,
            log_buffer,
            hex_buffer,
            action_widgets,
        };

        // Build FlashJobConfig from native Libadwaita rows
        let build_job: Rc<dyn Fn(bool) -> Result<FlashJobConfig, String>> = {
            let pr = preset_row.clone();
            let ar = addr_row.clone();
            let lr = len_row.clone();
            let br = bank_row.clone();
            let tr = target_cfg_row.clone();
            let se = sw_erase.clone();
            let sv = sw_verify.clone();
            let sr = sw_reset.clone();
            Rc::new(move |full_bank_erase: bool| {
                let preset = RenesasFlashPreset::ALL
                    .get(pr.selected() as usize)
                    .copied()
                    .unwrap_or(RenesasFlashPreset::RCarQspiHyperFlash);
                let base_address = parse_u64_addr(&ar.text())?;
                let length = parse_byte_length(&lr.text())?;
                let tc = tr.text().trim().to_string();
                Ok(FlashJobConfig {
                    preset,
                    bank: br.value().round().max(0.0) as u32,
                    base_address,
                    length,
                    erase_before_write: se.is_active(),
                    full_bank_erase,
                    verify_after_write: sv.is_active(),
                    reset_after_flash: sr.is_active(),
                    target_cfg_override: if tc.is_empty() { None } else { Some(tc) },
                })
            })
        };

        let dispatch_op: Rc<dyn Fn(FlashOpKind, bool, Option<PathBuf>)> = {
            let p_self = page.clone();
            let tx = cmd_tx.clone();
            let bj = Rc::clone(&build_job);
            let toast = Rc::clone(&on_toast);
            Rc::new(
                move |op: FlashOpKind, full_erase: bool, out_path: Option<PathBuf>| {
                    let job = match bj(full_erase) {
                        Ok(j) => j,
                        Err(e) => {
                            toast(&e);
                            return;
                        }
                    };
                    let img = p_self.selected_file.borrow().clone();
                    p_self.set_busy(op);
                    let _ = tx.send(WorkerCommand::RunFlashOp {
                        op,
                        slot: p_self.selected_slot.get(),
                        job,
                        image_path: img,
                        output_path: out_path,
                    });
                },
            )
        };

        // Browse Firmware
        let win_browse = window.clone();
        let p_browse = page.clone();
        let disp_browse = Rc::clone(&dispatch_op);
        browse_btn.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::builder()
                .title("Select Renesas Firmware Image (.mot, .srec, .hex, .bin, .elf)")
                .build();
            let p = p_browse.clone();
            let disp = Rc::clone(&disp_browse);
            dialog.open(Some(&win_browse), gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res
                    && let Some(path) = file.path()
                {
                    *p.selected_file.borrow_mut() = Some(path);
                    disp(FlashOpKind::Inspect, false, None);
                }
            });
        });

        // Generate sample .mot
        let p_gen = page.clone();
        let ar_gen = addr_row.clone();
        let disp_gen = Rc::clone(&dispatch_op);
        let toast_gen = Rc::clone(&on_toast);
        sample_btn.connect_clicked(move |_| {
            let base = parse_u64_addr(&ar_gen.text()).unwrap_or(0);
            let path = std::env::temp_dir().join("sigprobe-renesas-sample.mot");
            let srec = generate_sample_srec(base, 4096, "SIGPROBE-RENESAS-4K");
            match fs::write(&path, srec) {
                Ok(()) => {
                    *p_gen.selected_file.borrow_mut() = Some(path);
                    toast_gen("Generated 4 KiB sample .mot in /tmp");
                    disp_gen(FlashOpKind::Inspect, false, None);
                }
                Err(e) => toast_gen(&format!("Sample generation failed: {e}")),
            }
        });

        let d_insp = Rc::clone(&dispatch_op);
        reinspect_btn.connect_clicked(move |_| d_insp(FlashOpKind::Inspect, false, None));

        let d_wr = Rc::clone(&dispatch_op);
        write_btn.connect_clicked(move |_| d_wr(FlashOpKind::Write, false, None));

        let d_ver = Rc::clone(&dispatch_op);
        verify_btn.connect_clicked(move |_| d_ver(FlashOpKind::Verify, false, None));

        let d_blk = Rc::clone(&dispatch_op);
        blank_btn.connect_clicked(move |_| d_blk(FlashOpKind::BlankCheck, false, None));

        let d_er = Rc::clone(&dispatch_op);
        let pop1 = erase_popover.clone();
        erase_range_item.connect_clicked(move |_| {
            pop1.popdown();
            d_er(FlashOpKind::Erase, false, None);
        });

        let d_ef = Rc::clone(&dispatch_op);
        let pop2 = erase_popover.clone();
        erase_full_item.connect_clicked(move |_| {
            pop2.popdown();
            d_ef(FlashOpKind::Erase, true, None);
        });

        let win_read = window.clone();
        let disp_read = Rc::clone(&dispatch_op);
        read_btn.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::builder()
                .title("Save Flash Readback Dump (.bin)")
                .initial_name(format!(
                    "renesas-dump-{}.bin",
                    chrono::Utc::now().format("%Y%m%d-%H%M%S")
                ))
                .build();
            let disp = Rc::clone(&disp_read);
            dialog.save(Some(&win_read), gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res
                    && let Some(path) = file.path()
                {
                    disp(FlashOpKind::Readback, false, Some(path));
                }
            });
        });

        page
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    fn set_busy(&self, op: FlashOpKind) {
        for w in &self.action_widgets {
            w.set_sensitive(false);
        }
        set_badge_style(&self.status_badge, "RUNNING", "badge-info");
        self.status_title_lbl
            .set_label(&format!("Executing {}…", op.label()));
        self.progress_bar.pulse();
    }

    pub fn update_snapshot(&self, snap: &BenchSnapshot) {
        let jtags = snap.devices_of(TargetKind::Jtag);
        if jtags.is_empty() {
            return;
        }

        let fp = format!(
            "mode={:?}|{}",
            snap.mode,
            jtags
                .iter()
                .enumerate()
                .map(|(i, d)| format!("{i}:{}:{}:{:?}", d.device_id, d.display_label(), d.state))
                .collect::<Vec<_>>()
                .join(",")
        );
        if *self.last_probes_fp.borrow() != fp {
            *self.last_probes_fp.borrow_mut() = fp;
            let prev = self.selected_slot.get();
            let n = self.probe_model.n_items();
            let items: Vec<String> = jtags
                .iter()
                .enumerate()
                .map(|(i, d)| format!("#{} {} ({})", i + 1, d.display_label(), d.state.label()))
                .collect();
            let refs: Vec<&str> = items.iter().map(String::as_str).collect();
            self.probe_model.splice(0, n, &refs);
            let clamped = prev.min(items.len().saturating_sub(1));
            self.selected_slot.set(clamped);
            self.probe_row.set_selected(clamped as u32);
        }

        let idx = self.selected_slot.get().min(jtags.len() - 1);
        let active = jtags[idx];
        let rail = active
            .metrics
            .vtarget_mv
            .map(|v| format!("{:.2} V", f64::from(v) / 1000.0))
            .unwrap_or_else(|| "—".into());
        self.probe_row.set_subtitle(&format!(
            "{} @ {} kHz · VTref {} · {}",
            snap.config.jtag_transport.label(),
            snap.config.jtag_tck_khz,
            rail,
            if snap.mode.is_simulated() {
                "Virtual Flash"
            } else {
                "Live OpenOCD"
            }
        ));
    }

    pub fn apply_flash_result(&self, res: &FlashOpResult) {
        for w in &self.action_widgets {
            w.set_sensitive(true);
        }

        if res.ok {
            set_badge_style(&self.status_badge, "PASS", "badge-ok");
            self.progress_bar.set_fraction(1.0);
        } else {
            set_badge_style(&self.status_badge, "FAIL", "badge-err");
            self.progress_bar.set_fraction(0.0);
        }
        self.status_title_lbl.set_label(&res.summary);

        if let Some(info) = &res.image_info {
            let fname = std::path::Path::new(&info.path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&info.path);
            self.file_row.set_title(fname);
            self.file_row.set_subtitle(&format!(
                "{} · {} B · 0x{:08X}–0x{:08X}",
                info.format.label(),
                info.payload_bytes,
                info.base_address,
                info.end_address
            ));

            let crc_s = format!("0x{:08X}", info.crc32);
            self.crc_row.set_subtitle(&crc_s);
            *self.last_crc_full.borrow_mut() = crc_s;

            let sha_short = format!("{}…{}", &info.sha256[..16], &info.sha256[52..]);
            self.sha_row.set_subtitle(&sha_short);
            self.sha_row.set_tooltip_text(Some(&info.sha256));
            *self.last_sha_full.borrow_mut() = info.sha256.clone();
        }

        self.metric_exp_crc.set_label(
            &res.expected_crc32
                .map(|c| format!("0x{c:08X}"))
                .unwrap_or_else(|| "—".into()),
        );
        self.metric_tgt_crc.set_label(
            &res.target_crc32
                .map(|c| format!("0x{c:08X}"))
                .unwrap_or_else(|| "—".into()),
        );
        if let Some(diff) = &res.verify_diff {
            self.metric_matched
                .set_label(&format!("{} / {} B", diff.matched_bytes, diff.total_bytes));
        } else if res.bytes_processed > 0 {
            self.metric_matched
                .set_label(&format!("{} B", res.bytes_processed));
        } else {
            self.metric_matched.set_label("—");
        }
        self.metric_speed.set_label(&if res.throughput_kbps > 0.0 {
            format!("{:.1} KB/s ({} ms)", res.throughput_kbps, res.duration_ms)
        } else {
            format!("{} ms", res.duration_ms)
        });

        if let Some(hex) = &res.hex_preview {
            self.hex_buffer.set_text(hex);
            if matches!(res.op, FlashOpKind::Inspect | FlashOpKind::Readback) {
                self.inspector_stack.set_visible_child_name("hex");
            }
        }
        if !matches!(res.op, FlashOpKind::Inspect | FlashOpKind::Readback) {
            self.inspector_stack.set_visible_child_name("log");
        }

        let ts = res.completed_at.format("%H:%M:%S");
        let st = if res.ok { "PASS" } else { "FAIL" };
        let mut entry = format!("[{ts} | {st}] {}\n{}\n", res.op.label(), res.summary);
        for step in &res.steps {
            entry.push_str(&format!("  • {step}\n"));
        }
        if let Some(diff) = &res.verify_diff {
            entry.push_str(&format!(
                "  Verify: {}/{} B matched | Exp 0x{:08X} vs Target 0x{:08X}\n",
                diff.matched_bytes, diff.total_bytes, diff.expected_crc32, diff.actual_crc32
            ));
        }
        if !res.raw_log.trim().is_empty() {
            entry.push_str(&format!(
                "  --- OpenOCD / Engine ---\n  {}\n",
                res.raw_log.trim()
            ));
        }
        entry.push('\n');
        let mut end = self.log_buffer.end_iter();
        self.log_buffer.insert(&mut end, &entry);
    }
}
