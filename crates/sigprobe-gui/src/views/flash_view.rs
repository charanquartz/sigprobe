use crate::app::WorkerCommand;
use crate::views::{
    clear_listbox, make_badge, make_metric_strip, make_plain_row, make_section_header,
    make_stacked_field, set_badge_style, set_value_tone,
};
use crate::widgets::flash_map::FlashMemoryMap;
use gtk4::gdk;
use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::{ActionRowExt, AlertDialogExt};
use sigprobe_core::flasher::{
    FlashJobConfig, FlashOpKind, FlashOpResult, RenesasFlashPreset, check_expected_hashes,
    diff_firmware_files, generate_sample_srec, inspect_firmware_file, parse_byte_length,
    parse_u64_addr,
};
use sigprobe_core::model::{BenchSnapshot, ProbeConfig, TargetKind};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;

#[derive(Clone)]
struct FlashHistoryEntry {
    op_label: String,
    ok: bool,
    bytes: usize,
    crc32: Option<u32>,
    duration_ms: u64,
    time_hms: String,
}

#[derive(Clone)]
pub struct FlashPage {
    root: gtk4::ScrolledWindow,
    probe_dd: gtk4::DropDown,
    probe_model: gtk4::StringList,
    probe_sub_lbl: gtk4::Label,
    selected_slot: Rc<Cell<usize>>,
    live_mode: Rc<Cell<bool>>,
    last_probes_fp: Rc<RefCell<String>>,
    selected_file: Rc<RefCell<Option<PathBuf>>>,
    file_name_lbl: gtk4::Label,
    file_meta_lbl: gtk4::Label,
    crc_val_lbl: gtk4::Label,
    sha_val_lbl: gtk4::Label,
    last_crc_full: Rc<RefCell<String>>,
    last_sha_full: Rc<RefCell<String>>,
    status_title_lbl: gtk4::Label,
    status_badge: gtk4::Label,
    progress_bar: gtk4::ProgressBar,
    flash_map: FlashMemoryMap,
    last_base_addr: Rc<Cell<u64>>,
    last_bank_len: Rc<Cell<u64>>,
    full_hex_text: Rc<RefCell<String>>,
    metric_exp_crc: gtk4::Label,
    metric_tgt_crc: gtk4::Label,
    metric_matched: gtk4::Label,
    metric_speed: gtk4::Label,
    config_state: Rc<RefCell<ProbeConfig>>,
    sw_erase: gtk4::Switch,
    sw_verify: gtk4::Switch,
    sw_reset: gtk4::Switch,
    inspector_stack: gtk4::Stack,
    log_view: gtk4::TextView,
    log_buffer: gtk4::TextBuffer,
    hex_buffer: gtk4::TextBuffer,
    history_list: gtk4::ListBox,
    recent_history: Rc<RefCell<VecDeque<FlashHistoryEntry>>>,
    sample_btn: gtk4::Button,
    write_btn: gtk4::Button,
    action_widgets: Vec<gtk4::Widget>,
}

impl FlashPage {
    pub fn new(
        window: &adw::ApplicationWindow,
        cmd_tx: Sender<WorkerCommand>,
        config_state: Rc<RefCell<ProbeConfig>>,
        on_toast: Rc<dyn Fn(&str)>,
    ) -> Self {
        let init_cfg = config_state.borrow().clone();
        let selected_slot = Rc::new(Cell::new(0usize));
        let last_probes_fp = Rc::new(RefCell::new(String::new()));
        let selected_file: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
        let last_crc_full = Rc::new(RefCell::new(String::new()));
        let last_sha_full = Rc::new(RefCell::new(String::new()));
        let flash_map = FlashMemoryMap::new();
        let last_base_addr = Rc::new(Cell::new(0u64));
        let last_bank_len = Rc::new(Cell::new(65_536u64));
        let full_hex_text = Rc::new(RefCell::new(String::new()));

        let outer = gtk4::Paned::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .position(416)
            .resize_start_child(false)
            .resize_end_child(true)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .margin_top(12)
            .margin_bottom(14)
            .margin_start(18)
            .margin_end(18)
            .build();
        outer.add_css_class("sigprobe-split");

        // =====================================================================
        // LEFT INSPECTOR: Compact Stacked Fields (ZERO dropdown clipping!)
        // =====================================================================
        let left_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .margin_end(10)
            .width_request(340)
            .build();

        // --- Panel 1: Target & Memory Map ---
        let target_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(7)
            .build();
        target_panel.add_css_class("panel-surface");
        target_panel.append(&make_section_header(
            "TARGET & MEMORY MAP",
            None::<&gtk4::Widget>,
        ));

        let probe_model = gtk4::StringList::new(&["#1 JTAG / SWD (Waiting for probe…)"]);
        let probe_dd = gtk4::DropDown::builder()
            .model(&probe_model)
            .hexpand(true)
            .build();
        let slot_for_dd = Rc::clone(&selected_slot);
        probe_dd.connect_selected_notify(move |dd| {
            let sel = dd.selected();
            if sel != gtk4::INVALID_LIST_POSITION {
                slot_for_dd.set(sel as usize);
            }
        });
        let probe_sub_lbl = gtk4::Label::builder()
            .label("JTAG @ 1000 kHz · VTref — · Live OpenOCD")
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        probe_sub_lbl.add_css_class("caption");
        probe_sub_lbl.add_css_class("monospace");
        probe_sub_lbl.add_css_class("dim-label");

        let probe_block = make_stacked_field("JTAG / SWD PROBE", &probe_dd);
        probe_block.append(&probe_sub_lbl);

        let preset_labels: Vec<&str> = RenesasFlashPreset::ALL.iter().map(|p| p.label()).collect();
        let preset_model = gtk4::StringList::new(&preset_labels);
        let preset_dd = gtk4::DropDown::builder()
            .model(&preset_model)
            .selected(1) // R-Car Gen3/Gen4 default
            .hexpand(true)
            .build();
        let preset_block = make_stacked_field("RENESAS FAMILY", &preset_dd);

        let addr_entry = gtk4::Entry::builder()
            .text("0x00000000")
            .hexpand(true)
            .build();
        addr_entry.add_css_class("monospace");

        let len_entry = gtk4::Entry::builder().text("64K").hexpand(true).build();
        len_entry.add_css_class("monospace");

        let mem_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(true)
            .spacing(10)
            .build();
        mem_row.append(&make_stacked_field("BASE ADDRESS (HEX)", &addr_entry));
        mem_row.append(&make_stacked_field("ERASE / READ LENGTH", &len_entry));

        let bank_spin = gtk4::SpinButton::with_range(0.0, 7.0, 1.0);
        bank_spin.set_value(0.0);
        bank_spin.set_width_chars(4);

        let target_cfg_entry = gtk4::Entry::builder()
            .text("target/renesas_rcar_gen3.cfg")
            .hexpand(true)
            .build();
        target_cfg_entry.add_css_class("monospace");

        let cfg_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();
        let bank_field = make_stacked_field("BANK", &bank_spin);
        bank_field.set_hexpand(false);
        cfg_row.append(&bank_field);
        cfg_row.append(&make_stacked_field(
            "OPENOCD TARGET CONFIG",
            &target_cfg_entry,
        ));

        let addr_for_preset = addr_entry.clone();
        let cfg_for_preset = target_cfg_entry.clone();
        preset_dd.connect_selected_notify(move |dd| {
            if let Some(&preset) = RenesasFlashPreset::ALL.get(dd.selected() as usize) {
                addr_for_preset.set_text(&format!("0x{:08X}", preset.default_base_addr()));
                cfg_for_preset.set_text(preset.default_target_cfg().unwrap_or(""));
            }
        });

        let fm_sync1 = flash_map.clone();
        let ba_sync1 = Rc::clone(&last_base_addr);
        let bl_sync1 = Rc::clone(&last_bank_len);
        let len_for_addr = len_entry.clone();
        addr_entry.connect_changed(move |e| {
            if let Ok(a) = parse_u64_addr(&e.text()) {
                let l = parse_byte_length(&len_for_addr.text())
                    .map(|v| v as u64)
                    .unwrap_or_else(|_| bl_sync1.get());
                ba_sync1.set(a);
                bl_sync1.set(l);
                fm_sync1.set_window(a, l);
            }
        });

        let fm_sync2 = flash_map.clone();
        let ba_sync2 = Rc::clone(&last_base_addr);
        let bl_sync2 = Rc::clone(&last_bank_len);
        let addr_for_len = addr_entry.clone();
        len_entry.connect_changed(move |e| {
            if let Ok(l) = parse_byte_length(&e.text()) {
                let a = parse_u64_addr(&addr_for_len.text()).unwrap_or_else(|_| ba_sync2.get());
                ba_sync2.set(a);
                bl_sync2.set(l as u64);
                fm_sync2.set_window(a, l as u64);
            }
        });

        target_panel.append(&probe_block);
        target_panel.append(&preset_block);
        target_panel.append(&mem_row);
        target_panel.append(&cfg_row);

        // --- Panel 2: Firmware Image & Checksums ---
        let image_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(6)
            .build();
        image_panel.add_css_class("panel-surface");

        let img_btns = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(4)
            .valign(gtk4::Align::Center)
            .build();

        let browse_btn = gtk4::Button::builder()
            .label("Browse…")
            .valign(gtk4::Align::Center)
            .tooltip_text("Select .mot, .srec, .hex, .bin, .elf, or .uf2 firmware image")
            .build();
        browse_btn.add_css_class("btn-compact");

        let sample_btn = gtk4::Button::builder()
            .label("Sample .mot")
            .valign(gtk4::Align::Center)
            .tooltip_text("Generate a valid 4 KiB Renesas Motorola S-Record (.mot) sample in /tmp")
            .build();
        sample_btn.add_css_class("btn-compact");

        let reinspect_btn = gtk4::Button::builder()
            .label("Re-inspect")
            .valign(gtk4::Align::Center)
            .tooltip_text("Re-parse image and verify file checksums")
            .build();
        reinspect_btn.add_css_class("btn-compact");

        // Compact golden Hash Gate popover (zero extra vertical space in left column)
        let hash_pop_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(10)
            .margin_end(10)
            .width_request(300)
            .build();
        let expect_crc_entry = gtk4::Entry::builder()
            .placeholder_text("e.g. E0719F18 (optional)")
            .build();
        expect_crc_entry.add_css_class("monospace");
        let expect_sha_entry = gtk4::Entry::builder()
            .placeholder_text("64-char SHA-256 hex (optional)")
            .build();
        expect_sha_entry.add_css_class("monospace");
        let hash_clear_btn = gtk4::Button::builder()
            .label("Clear Expected Hashes")
            .halign(gtk4::Align::End)
            .build();
        hash_clear_btn.add_css_class("flat");
        hash_pop_box.append(&make_stacked_field(
            "EXPECTED CRC-32 GATE",
            &expect_crc_entry,
        ));
        hash_pop_box.append(&make_stacked_field(
            "EXPECTED SHA-256 GATE",
            &expect_sha_entry,
        ));
        hash_pop_box.append(&hash_clear_btn);
        let hash_pop = gtk4::Popover::builder().child(&hash_pop_box).build();
        let hash_gate_btn = gtk4::MenuButton::builder()
            .label("Hash Gate")
            .popover(&hash_pop)
            .valign(gtk4::Align::Center)
            .tooltip_text("Refuse Write/Verify unless image matches expected CRC-32 or SHA-256")
            .build();
        hash_gate_btn.add_css_class("btn-compact");

        let hg_ref1 = hash_gate_btn.clone();
        let sha_ref1 = expect_sha_entry.clone();
        expect_crc_entry.connect_changed(move |e| {
            let active = !e.text().trim().is_empty() || !sha_ref1.text().trim().is_empty();
            hg_ref1.set_label(if active { "Hash Set" } else { "Hash Gate" });
            if active {
                hg_ref1.add_css_class("btn-hash-active");
            } else {
                hg_ref1.remove_css_class("btn-hash-active");
            }
        });
        let hg_ref2 = hash_gate_btn.clone();
        let crc_ref2 = expect_crc_entry.clone();
        expect_sha_entry.connect_changed(move |e| {
            let active = !e.text().trim().is_empty() || !crc_ref2.text().trim().is_empty();
            hg_ref2.set_label(if active { "Hash Set" } else { "Hash Gate" });
            if active {
                hg_ref2.add_css_class("btn-hash-active");
            } else {
                hg_ref2.remove_css_class("btn-hash-active");
            }
        });
        let crc_clr = expect_crc_entry.clone();
        let sha_clr = expect_sha_entry.clone();
        hash_clear_btn.connect_clicked(move |_| {
            crc_clr.set_text("");
            sha_clr.set_text("");
        });

        img_btns.append(&browse_btn);
        img_btns.append(&sample_btn);
        img_btns.append(&reinspect_btn);

        image_panel.append(&make_section_header("FIRMWARE IMAGE", Some(&img_btns)));

        let file_name_lbl = gtk4::Label::builder()
            .label("No firmware image loaded")
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::Middle)
            .build();
        file_name_lbl.add_css_class("heading");
        let file_meta_lbl = gtk4::Label::builder()
            .label("Supports .mot / .srec, Intel HEX, BIN, ELF, UF2")
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        file_meta_lbl.add_css_class("caption");
        file_meta_lbl.add_css_class("monospace");
        file_meta_lbl.add_css_class("dim-label");

        let (crc_row, crc_val_lbl) = make_digest_row(
            "CRC-32",
            Rc::clone(&last_crc_full),
            Rc::clone(&on_toast),
            "Copied CRC-32 checksum",
        );
        // Place Hash Gate directly alongside the CRC-32 readout it checks
        crc_row.append(&hash_gate_btn);
        let (sha_row, sha_val_lbl) = make_digest_row(
            "SHA-256",
            Rc::clone(&last_sha_full),
            Rc::clone(&on_toast),
            "Copied full SHA-256 digest",
        );

        image_panel.append(&file_name_lbl);
        image_panel.append(&file_meta_lbl);
        image_panel.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
        image_panel.append(&crc_row);
        image_panel.append(&sha_row);

        // --- Panel 3: Compact Program Pipeline Toggles ---
        let opts_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(4)
            .build();
        opts_panel.add_css_class("panel-surface");
        opts_panel.append(&make_section_header(
            "PROGRAM PIPELINE",
            None::<&gtk4::Widget>,
        ));

        let (r_erase, sw_erase) = make_compact_switch(
            "Erase sectors before write",
            init_cfg.flash_erase_before_write,
        );
        let (r_verify, sw_verify) = make_compact_switch(
            "Verify CRC-32 & bytes after write",
            init_cfg.flash_verify_after_write,
        );
        let (r_reset, sw_reset) = make_compact_switch(
            "Reset & run target after flash",
            init_cfg.flash_reset_after_flash,
        );

        opts_panel.append(&r_erase);
        opts_panel.append(&r_verify);
        opts_panel.append(&r_reset);

        // --- Panel 4: Recent Flash Operations History (last 5 runs with CRC & time) ---
        let history_panel = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .vexpand(true)
            .build();
        history_panel.add_css_class("panel-surface");
        history_panel.append(&make_section_header(
            "RECENT OPERATIONS",
            None::<&gtk4::Widget>,
        ));

        let history_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        history_list.add_css_class("boxed-list");
        let empty_hist = make_plain_row(
            "No flash operations yet",
            "Last 5 flash, verify, erase, and readback runs appear here.",
        );
        history_list.append(&empty_hist);
        history_panel.append(&history_list);

        let recent_history: Rc<RefCell<VecDeque<FlashHistoryEntry>>> =
            Rc::new(RefCell::new(VecDeque::with_capacity(5)));

        left_col.append(&target_panel);
        left_col.append(&image_panel);
        left_col.append(&opts_panel);
        left_col.append(&history_panel);

        // =====================================================================
        // RIGHT WORKSPACE: Command Bar, Telemetry Strip & Recessed Log/Hex View
        // =====================================================================
        let right_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .hexpand(true)
            .build();

        // Action Command Bar
        let action_bar = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();

        let write_content = adw::ButtonContent::builder()
            .icon_name("document-send-symbolic")
            .label("Flash & Verify")
            .build();
        let write_btn = gtk4::Button::builder()
            .child(&write_content)
            .valign(gtk4::Align::Center)
            .build();
        write_btn.add_css_class("suggested-action");

        let linked_ops = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .valign(gtk4::Align::Center)
            .build();
        linked_ops.add_css_class("linked");
        let verify_btn = gtk4::Button::builder().label("Verify").build();
        let blank_btn = gtk4::Button::builder().label("Blank Check").build();
        let read_btn = gtk4::Button::builder().label("Readback…").build();
        let diff_btn = gtk4::Button::builder()
            .label("Diff…")
            .tooltip_text("Compare loaded firmware against a second image or readback dump")
            .build();
        linked_ops.append(&verify_btn);
        linked_ops.append(&blank_btn);
        linked_ops.append(&read_btn);
        linked_ops.append(&diff_btn);

        let bar_spacer = gtk4::Box::builder().hexpand(true).build();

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
        let erase_content = adw::ButtonContent::builder()
            .icon_name("edit-clear-all-symbolic")
            .label("Erase")
            .build();
        let erase_menu_btn = gtk4::MenuButton::builder()
            .child(&erase_content)
            .popover(&erase_popover)
            .valign(gtk4::Align::Center)
            .tooltip_text("Erase address range or full flash bank")
            .build();
        erase_menu_btn.add_css_class("btn-erase-caution");

        action_bar.append(&write_btn);
        action_bar.append(&linked_ops);
        action_bar.append(&bar_spacer);
        action_bar.append(&erase_menu_btn);

        // Status & CRC Telemetry Panel
        let status_card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(10)
            .build();
        status_card.add_css_class("panel-surface");

        let status_top = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();
        let status_title_lbl = gtk4::Label::builder()
            .label(
                "Ready — load a firmware image or click Sample .mot to generate a 4 KiB S-Record",
            )
            .xalign(0.0)
            .hexpand(true)
            .width_chars(12)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        status_title_lbl.add_css_class("heading");
        let status_badge = make_badge("READY", "badge-neutral");
        status_badge.set_valign(gtk4::Align::Center);
        status_top.append(&status_title_lbl);
        status_top.append(&status_badge);

        let progress_bar = gtk4::ProgressBar::builder().build();

        let (metric_strip, metric_vals) = make_metric_strip(&[
            ("EXPECTED CRC-32", "—"),
            ("TARGET CRC-32", "—"),
            ("VERIFIED BYTES", "—"),
            ("THROUGHPUT", "—"),
        ]);
        let metric_exp_crc = metric_vals[0].clone();
        let metric_tgt_crc = metric_vals[1].clone();
        let metric_matched = metric_vals[2].clone();
        let metric_speed = metric_vals[3].clone();

        status_card.append(&status_top);
        status_card.append(&progress_bar);
        status_card.append(flash_map.widget());
        status_card.append(&metric_strip);

        // Recessed Dark Terminal & Hex Preview Frame
        let inspector_frame = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(0)
            .vexpand(true)
            .build();
        inspector_frame.add_css_class("terminal-frame");

        let inspector_stack = gtk4::Stack::builder()
            .transition_type(gtk4::StackTransitionType::Crossfade)
            .transition_duration(90)
            .vexpand(true)
            .build();

        let inspector_hdr = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        inspector_hdr.add_css_class("terminal-header");

        let switcher = gtk4::StackSwitcher::builder()
            .stack(&inspector_stack)
            .build();
        switcher.add_css_class("sigprobe-tabs");
        let insp_spacer = gtk4::Box::builder().hexpand(true).build();
        let hex_search = gtk4::SearchEntry::builder()
            .placeholder_text("Filter hex/ASCII…")
            .width_chars(18)
            .visible(false)
            .build();
        let copy_hex_btn = gtk4::Button::builder()
            .label("Copy Hex")
            .visible(false)
            .build();
        copy_hex_btn.add_css_class("flat");
        let clear_log_btn = gtk4::Button::builder().label("Clear Log").build();
        clear_log_btn.add_css_class("flat");
        inspector_hdr.append(&switcher);
        inspector_hdr.append(&insp_spacer);
        inspector_hdr.append(&hex_search);
        inspector_hdr.append(&copy_hex_btn);
        inspector_hdr.append(&clear_log_btn);

        let log_view = gtk4::TextView::builder()
            .editable(false)
            .monospace(true)
            .wrap_mode(gtk4::WrapMode::None)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(14)
            .right_margin(14)
            .build();
        log_view.add_css_class("console-view");
        let log_buffer = log_view.buffer();
        let log_tags = log_buffer.tag_table();
        log_tags.add(
            &gtk4::TextTag::builder()
                .name("ts")
                .foreground("#6e7b8e")
                .build(),
        );
        log_tags.add(
            &gtk4::TextTag::builder()
                .name("ok")
                .foreground("#3fb950")
                .weight(700)
                .build(),
        );
        log_tags.add(
            &gtk4::TextTag::builder()
                .name("err")
                .foreground("#ff7b72")
                .weight(700)
                .build(),
        );
        log_tags.add(
            &gtk4::TextTag::builder()
                .name("heading")
                .foreground("#79c0ff")
                .weight(600)
                .build(),
        );
        log_buffer.set_text("Flasher ready. Switch header mode to 'Sim: 6-Board Lab Fleet' to test full Erase -> Write -> Verify -> Readback in virtual Renesas flash.\n\n");
        let log_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .min_content_height(320)
            .vexpand(true)
            .child(&log_view)
            .build();

        let hex_view = gtk4::TextView::builder()
            .editable(false)
            .monospace(true)
            .wrap_mode(gtk4::WrapMode::None)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(14)
            .right_margin(14)
            .build();
        hex_view.add_css_class("console-view");
        let hex_buffer = hex_view.buffer();
        hex_buffer.set_text("Inspect a firmware image or run Readback to view 16-byte aligned Hex + ASCII memory rows.\n");
        let hex_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .min_content_height(320)
            .vexpand(true)
            .child(&hex_view)
            .build();

        inspector_stack.add_titled(&log_scroll, Some("log"), "Verification Log");
        inspector_stack.add_titled(&hex_scroll, Some("hex"), "Hex & ASCII Preview");

        let clr_ref = clear_log_btn.clone();
        let cpy_ref = copy_hex_btn.clone();
        let srch_ref = hex_search.clone();
        inspector_stack.connect_visible_child_name_notify(move |st| {
            let is_hex = st.visible_child_name().as_deref() == Some("hex");
            clr_ref.set_visible(!is_hex);
            cpy_ref.set_visible(is_hex);
            srch_ref.set_visible(is_hex);
        });

        let hb_filter = hex_buffer.clone();
        let raw_hex_ref = Rc::clone(&full_hex_text);
        hex_search.connect_search_changed(move |entry| {
            let q = entry.text().trim().to_ascii_lowercase();
            let raw = raw_hex_ref.borrow();
            if raw.is_empty() {
                return;
            }
            if q.is_empty() {
                hb_filter.set_text(&raw);
            } else {
                let matched: Vec<&str> = raw
                    .lines()
                    .filter(|l| l.to_ascii_lowercase().contains(&q))
                    .collect();
                if matched.is_empty() {
                    hb_filter.set_text(&format!("No hex/ASCII rows matching '{q}'.\n"));
                } else {
                    hb_filter.set_text(&matched.join("\n"));
                }
            }
        });

        let lb_clr = log_buffer.clone();
        clear_log_btn.connect_clicked(move |_| lb_clr.set_text(""));

        let hb_copy = hex_buffer.clone();
        let toast_hex = Rc::clone(&on_toast);
        copy_hex_btn.connect_clicked(move |_| {
            let text = hb_copy
                .text(&hb_copy.start_iter(), &hb_copy.end_iter(), false)
                .to_string();
            if let Some(d) = gdk::Display::default() {
                d.clipboard().set_text(&text);
                toast_hex("Copied Hex & ASCII preview");
            }
        });

        inspector_frame.append(&inspector_hdr);
        inspector_frame.append(&inspector_stack);

        right_col.set_margin_start(10);
        right_col.append(&action_bar);
        right_col.append(&status_card);
        right_col.append(&inspector_frame);

        outer.set_start_child(Some(&left_col));
        outer.set_end_child(Some(&right_col));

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
            diff_btn.clone().upcast(),
            erase_menu_btn.clone().upcast(),
            reinspect_btn.clone().upcast(),
        ];

        let live_mode = Rc::new(Cell::new(false));
        let page = Self {
            root,
            probe_dd,
            probe_model,
            probe_sub_lbl,
            selected_slot,
            last_probes_fp,
            selected_file,
            file_name_lbl,
            file_meta_lbl,
            crc_val_lbl,
            sha_val_lbl,
            last_crc_full,
            last_sha_full,
            status_title_lbl,
            status_badge,
            progress_bar,
            flash_map,
            last_base_addr,
            last_bank_len,
            live_mode: Rc::clone(&live_mode),
            full_hex_text,
            metric_exp_crc,
            metric_tgt_crc,
            metric_matched,
            metric_speed,
            config_state: Rc::clone(&config_state),
            sw_erase: sw_erase.clone(),
            sw_verify: sw_verify.clone(),
            sw_reset: sw_reset.clone(),
            inspector_stack,
            log_view,
            log_buffer,
            hex_buffer,
            history_list,
            recent_history,
            sample_btn: sample_btn.clone(),
            write_btn: write_btn.clone(),
            action_widgets,
        };

        let build_job: Rc<dyn Fn(bool) -> Result<FlashJobConfig, String>> = {
            let pr = preset_dd.clone();
            let ar = addr_entry.clone();
            let lr = len_entry.clone();
            let br = bank_spin.clone();
            let tr = target_cfg_entry.clone();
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

        let dispatch_raw: Rc<dyn Fn(FlashOpKind, bool, Option<PathBuf>)> = {
            let p_self = page.clone();
            let tx = cmd_tx.clone();
            let bj = Rc::clone(&build_job);
            let toast = Rc::clone(&on_toast);
            let crc_gate = expect_crc_entry.clone();
            let sha_gate = expect_sha_entry.clone();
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
                    // Enforce golden hash gate before sending Write/Verify to worker
                    if matches!(op, FlashOpKind::Write | FlashOpKind::Verify) {
                        let exp_crc = crc_gate.text().trim().to_string();
                        let exp_sha = sha_gate.text().trim().to_string();
                        if !exp_crc.is_empty() || !exp_sha.is_empty() {
                            let Some(ref img_path) = img else {
                                toast("Load a firmware image first to check expected hash");
                                return;
                            };
                            let gate_res = inspect_firmware_file(img_path, job.base_address)
                                .and_then(|parsed| {
                                    check_expected_hashes(
                                        &parsed.info,
                                        (!exp_crc.is_empty()).then_some(exp_crc.as_str()),
                                        (!exp_sha.is_empty()).then_some(exp_sha.as_str()),
                                    )
                                });
                            if let Err(e) = gate_res {
                                set_badge_style(&p_self.status_badge, "HASH FAIL", "badge-err");
                                p_self.status_title_lbl.set_label(&format!("Blocked: {e}"));
                                toast(&format!("Hash gate failed: {e}"));
                                return;
                            }
                        }
                    }
                    p_self.last_base_addr.set(job.base_address);
                    p_self.last_bank_len.set(job.length as u64);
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

        // Destructive operations on a real probe get an explicit confirmation first.
        let dispatch_op: Rc<dyn Fn(FlashOpKind, bool, Option<PathBuf>)> = {
            let raw = Rc::clone(&dispatch_raw);
            let live = Rc::clone(&live_mode);
            let cfg_c = Rc::clone(&config_state);
            let win = window.clone();
            let bj = Rc::clone(&build_job);
            Rc::new(move |op, full_erase, out_path| {
                let destructive = matches!(op, FlashOpKind::Erase | FlashOpKind::Write);
                if !destructive || !live.get() || !cfg_c.borrow().flash_confirm_live {
                    raw(op, full_erase, out_path);
                    return;
                }
                let what = match (op, full_erase) {
                    (FlashOpKind::Erase, true) => "erase the ENTIRE flash bank".to_string(),
                    (FlashOpKind::Erase, false) => match bj(false) {
                        Ok(j) => format!("erase {} bytes at 0x{:08X}", j.length, j.base_address),
                        Err(_) => "erase the configured range".to_string(),
                    },
                    _ => "program the selected image".to_string(),
                };
                let dialog = adw::AlertDialog::new(
                    Some("Modify target flash?"),
                    Some(&format!(
                        "This will {what} on the connected target. This cannot be undone."
                    )),
                );
                dialog.add_response("cancel", "Cancel");
                dialog.add_response("go", "Continue");
                dialog.set_response_appearance("go", adw::ResponseAppearance::Destructive);
                dialog.set_default_response(Some("cancel"));
                dialog.set_close_response("cancel");
                let raw2 = Rc::clone(&raw);
                dialog.connect_response(None, move |_, resp| {
                    if resp == "go" {
                        raw2(op, full_erase, out_path.clone());
                    }
                });
                adw::prelude::AdwDialogExt::present(&dialog, Some(&win));
            })
        };

        // Browse Firmware
        let win_browse = window.clone();
        let p_browse = page.clone();
        let disp_browse = Rc::clone(&dispatch_op);
        browse_btn.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::builder()
                .title("Select Firmware Image (.mot, .srec, .hex, .bin, .elf, .uf2)")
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
        let ar_gen = addr_entry.clone();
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

        let win_diff = window.clone();
        let p_diff = page.clone();
        let ar_diff = addr_entry.clone();
        let toast_diff = Rc::clone(&on_toast);
        diff_btn.connect_clicked(move |_| {
            let Some(img_a) = p_diff.selected_file.borrow().clone() else {
                toast_diff("Load or generate image A first before comparing");
                return;
            };
            let dialog = gtk4::FileDialog::builder()
                .title("Compare Against Image / Readback (.mot, .hex, .bin, .elf, .uf2)")
                .build();
            let p = p_diff.clone();
            let base = parse_u64_addr(&ar_diff.text()).unwrap_or(0);
            let toast = Rc::clone(&toast_diff);
            dialog.open(Some(&win_diff), gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res
                    && let Some(img_b) = file.path()
                {
                    p.inspector_stack.set_visible_child_name("log");
                    let ts = chrono::Utc::now().format("%H:%M:%S");
                    match diff_firmware_files(&img_a, &img_b, base) {
                        Ok((ia, ib, diff)) => {
                            let ok = diff.passed;
                            let summary = if ok {
                                format!("Image Diff MATCH — all {} bytes identical", diff.total_bytes)
                            } else {
                                format!(
                                    "Image Diff MISMATCH — {}/{} byte(s) differ (first @ 0x{:08X})",
                                    diff.mismatched_bytes,
                                    diff.total_bytes,
                                    diff.first_mismatch_addr.unwrap_or(base)
                                )
                            };
                            set_badge_style(
                                &p.status_badge,
                                if ok { "MATCH" } else { "DIFF" },
                                if ok { "badge-ok" } else { "badge-err" },
                            );
                            p.status_title_lbl.set_label(&summary);
                            let mut body = format!(
                                "{summary}\n  A: {} ({}, {} B, CRC32 0x{:08X})\n  B: {} ({}, {} B, CRC32 0x{:08X})\n",
                                ia.path, ia.format.label(), ia.payload_bytes, ia.crc32,
                                ib.path, ib.format.label(), ib.payload_bytes, ib.crc32
                            );
                            if !ok {
                                body.push_str(&format!(
                                    "  First diff @ 0x{:08X}: A=0x{:02X} vs B={}\n",
                                    diff.first_mismatch_addr.unwrap_or(base),
                                    diff.first_expected.unwrap_or(0),
                                    diff.first_actual
                                        .map(|v| format!("0x{v:02X}"))
                                        .unwrap_or_else(|| "EOF".into())
                                ));
                            }
                            body.push('\n');
                            let mut end = p.log_buffer.end_iter();
                            p.log_buffer.insert_with_tags_by_name(&mut end, &format!("[{ts}] "), &["ts"]);
                            p.log_buffer.insert_with_tags_by_name(
                                &mut end,
                                if ok { "PASS " } else { "FAIL " },
                                &[if ok { "ok" } else { "err" }],
                            );
                            p.log_buffer.insert_with_tags_by_name(&mut end, "Image Diff\n", &["heading"]);
                            p.log_buffer.insert(&mut end, &body);
                            let mark = p.log_buffer.create_mark(None, &end, false);
                            p.log_view.scroll_to_mark(&mark, 0.0, false, 0.0, 1.0);
                            p.log_buffer.delete_mark(&mark);
                        }
                        Err(e) => toast(&format!("Diff failed: {e}")),
                    }
                }
            });
        });

        page
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    pub fn sync_from_config(&self, cfg: &ProbeConfig) {
        self.sw_erase.set_active(cfg.flash_erase_before_write);
        self.sw_verify.set_active(cfg.flash_verify_after_write);
        self.sw_reset.set_active(cfg.flash_reset_after_flash);
    }

    pub fn trigger_demo_sample(&self) {
        self.sample_btn.emit_clicked();
    }

    pub fn trigger_demo_write(&self) {
        self.write_btn.emit_clicked();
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
            self.probe_dd.set_selected(clamped as u32);
        }

        let idx = self.selected_slot.get().min(jtags.len() - 1);
        let active = jtags[idx];
        let rail = active
            .metrics
            .vtarget_mv
            .map(|v| format!("{:.2} V", f64::from(v) / 1000.0))
            .unwrap_or_else(|| "—".into());
        self.live_mode.set(!snap.mode.is_simulated());
        self.probe_sub_lbl.set_label(&format!(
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
        self.flash_map
            .update_from_result(res, self.last_base_addr.get(), self.last_bank_len.get());

        if let Some(info) = &res.image_info {
            let fname = std::path::Path::new(&info.path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&info.path);
            self.file_name_lbl.set_label(fname);
            self.file_meta_lbl.set_label(&format!(
                "{} · {} B · 0x{:08X}–0x{:08X}",
                info.format.label(),
                info.payload_bytes,
                info.base_address,
                info.end_address
            ));

            let crc_s = format!("0x{:08X}", info.crc32);
            self.crc_val_lbl.set_label(&crc_s);
            set_value_tone(&self.crc_val_lbl, "val-cyan");
            *self.last_crc_full.borrow_mut() = crc_s;

            let sha_short = format!("{}…{}", &info.sha256[..14], &info.sha256[52..]);
            self.sha_val_lbl.set_label(&sha_short);
            self.sha_val_lbl.set_tooltip_text(Some(&info.sha256));
            *self.last_sha_full.borrow_mut() = info.sha256.clone();
        }

        self.metric_exp_crc.set_label(
            &res.expected_crc32
                .map(|c| format!("0x{c:08X}"))
                .unwrap_or_else(|| "—".into()),
        );
        set_value_tone(
            &self.metric_exp_crc,
            if res.expected_crc32.is_some() {
                "val-cyan"
            } else {
                "val-muted"
            },
        );

        self.metric_tgt_crc.set_label(
            &res.target_crc32
                .map(|c| format!("0x{c:08X}"))
                .unwrap_or_else(|| "—".into()),
        );
        let tgt_crc_tone = match (res.expected_crc32, res.target_crc32) {
            (Some(e), Some(t)) if e == t => "val-ok",
            (Some(_), Some(_)) => "val-err",
            (_, Some(_)) => "val-cyan",
            _ => "val-muted",
        };
        set_value_tone(&self.metric_tgt_crc, tgt_crc_tone);

        if let Some(diff) = &res.verify_diff {
            self.metric_matched
                .set_label(&format!("{} / {} B", diff.matched_bytes, diff.total_bytes));
            set_value_tone(
                &self.metric_matched,
                if diff.matched_bytes == diff.total_bytes {
                    "val-ok"
                } else {
                    "val-err"
                },
            );
        } else if res.bytes_processed > 0 {
            self.metric_matched
                .set_label(&format!("{} B", res.bytes_processed));
            set_value_tone(&self.metric_matched, "val-ok");
        } else {
            self.metric_matched.set_label("—");
            set_value_tone(&self.metric_matched, "val-muted");
        }

        self.metric_speed.set_label(&if res.throughput_kbps > 0.0 {
            format!("{:.0} KB/s · {}ms", res.throughput_kbps, res.duration_ms)
        } else {
            format!("{} ms", res.duration_ms)
        });
        set_value_tone(
            &self.metric_speed,
            if res.throughput_kbps > 0.0 {
                "val-amber"
            } else {
                "val-muted"
            },
        );

        if let Some(hex) = &res.hex_preview {
            *self.full_hex_text.borrow_mut() = hex.clone();
            self.hex_buffer.set_text(hex);
            if matches!(res.op, FlashOpKind::Inspect | FlashOpKind::Readback) {
                self.inspector_stack.set_visible_child_name("hex");
            }
        }
        if !matches!(res.op, FlashOpKind::Inspect | FlashOpKind::Readback) {
            self.inspector_stack.set_visible_child_name("log");
        }

        let ts = res.completed_at.format("%H:%M:%S");
        let mut body = format!("{}\n", res.summary);
        for step in &res.steps {
            body.push_str(&format!("  • {step}\n"));
        }
        if let Some(diff) = &res.verify_diff {
            body.push_str(&format!(
                "  Verify: {}/{} B matched | Exp 0x{:08X} vs Target 0x{:08X}\n",
                diff.matched_bytes, diff.total_bytes, diff.expected_crc32, diff.actual_crc32
            ));
        }
        if !res.raw_log.trim().is_empty() {
            body.push_str(&format!(
                "  --- OpenOCD / Engine ---\n  {}\n",
                res.raw_log.trim()
            ));
        }
        body.push('\n');

        let mut end = self.log_buffer.end_iter();
        self.log_buffer
            .insert_with_tags_by_name(&mut end, &format!("[{ts}] "), &["ts"]);
        self.log_buffer.insert_with_tags_by_name(
            &mut end,
            if res.ok { "PASS " } else { "FAIL " },
            &[if res.ok { "ok" } else { "err" }],
        );
        self.log_buffer.insert_with_tags_by_name(
            &mut end,
            &format!("{}\n", res.op.label()),
            &["heading"],
        );
        self.log_buffer.insert(&mut end, &body);

        let mark = self.log_buffer.create_mark(None, &end, false);
        self.log_view.scroll_to_mark(&mark, 0.0, false, 0.0, 1.0);
        self.log_buffer.delete_mark(&mark);

        // Record non-inspect flash operations in the Recent Operations history
        if res.op != FlashOpKind::Inspect {
            let max_hist = self.config_state.borrow().flash_history_limit.clamp(5, 50);
            let mut hist = self.recent_history.borrow_mut();
            while hist.len() >= max_hist {
                hist.pop_back();
            }
            hist.push_front(FlashHistoryEntry {
                op_label: res.op.label().to_string(),
                ok: res.ok,
                bytes: res.bytes_processed,
                crc32: res.target_crc32.or(res.expected_crc32),
                duration_ms: res.duration_ms,
                time_hms: ts.to_string(),
            });
            clear_listbox(&self.history_list);
            for item in hist.iter() {
                let title = if item.bytes > 0 {
                    format!("{} · {} B", item.op_label, item.bytes)
                } else {
                    item.op_label.clone()
                };
                let crc_txt = item
                    .crc32
                    .map(|c| format!("CRC 0x{c:08X} · "))
                    .unwrap_or_default();
                let sub = format!("{crc_txt}{} ms · {}", item.duration_ms, item.time_hms);
                let row = make_plain_row(&title, &sub);
                row.add_css_class(if item.ok {
                    "sev-row-pass"
                } else {
                    "sev-row-fail"
                });
                let badge = make_badge(
                    if item.ok { "PASS" } else { "FAIL" },
                    if item.ok { "badge-ok" } else { "badge-err" },
                );
                badge.set_valign(gtk4::Align::Center);
                row.add_suffix(&badge);
                self.history_list.append(&row);
            }
        }
    }
}

fn make_digest_row(
    label: &str,
    full_val: Rc<RefCell<String>>,
    on_toast: Rc<dyn Fn(&str)>,
    toast_msg: &'static str,
) -> (gtk4::Box, gtk4::Label) {
    let row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();
    let k = gtk4::Label::builder()
        .label(label)
        .width_chars(8)
        .xalign(0.0)
        .valign(gtk4::Align::Center)
        .build();
    k.add_css_class("field-label");
    k.add_css_class("monospace");

    let v = gtk4::Label::builder()
        .label("—")
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .valign(gtk4::Align::Center)
        .build();
    v.add_css_class("caption");
    v.add_css_class("monospace");
    v.add_css_class("dim-label");

    let copy_btn = gtk4::Button::builder()
        .icon_name("edit-copy-symbolic")
        .tooltip_text(format!("Copy {label}"))
        .valign(gtk4::Align::Center)
        .build();
    copy_btn.add_css_class("flat");
    copy_btn.connect_clicked(move |_| {
        let s = full_val.borrow().clone();
        if !s.is_empty()
            && let Some(d) = gdk::Display::default()
        {
            d.clipboard().set_text(&s);
            on_toast(toast_msg);
        }
    });

    row.append(&k);
    row.append(&v);
    row.append(&copy_btn);
    (row, v)
}

fn make_compact_switch(title: &str, initial: bool) -> (gtk4::Box, gtk4::Switch) {
    let row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(10)
        .build();
    row.add_css_class("compact-switch-row");

    let lbl = gtk4::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .valign(gtk4::Align::Center)
        .build();
    let sw = gtk4::Switch::builder()
        .active(initial)
        .valign(gtk4::Align::Center)
        .build();
    row.append(&lbl);
    row.append(&sw);
    (row, sw)
}
