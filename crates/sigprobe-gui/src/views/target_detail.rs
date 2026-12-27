use crate::app::WorkerCommand;
use crate::views::{
    clear_listbox, make_badge, make_metric_strip, make_plain_row, make_section_header,
    set_adapter_labels, set_badge_style, set_value_tone, severity_css, severity_row_css, state_css,
    target_accent, target_swatch_css, target_value_tone,
};
use crate::widgets::gauges::{TapChainDiagram, UartHealthChart, VoltageRailMeter};
use crate::widgets::logic_timing::LogicTimingAnalyzer;
use crate::widgets::pin_matrix::PinMatrix;
use crate::widgets::signal_chart::{ClockSweepChart, SignalChart};
use gtk4::gdk;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::model::{
    CheckSeverity, JtagHeaderLayout, JtagTransport, ProbeConfig, RenesasFamily, SpiBitOrder,
    TargetKind, TargetSnapshot,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::Sender;

const JTAG_SPEEDS_KHZ: &[u32] = &[100, 500, 1_000, 4_000, 12_000];
const CHEETAH_MAX_KHZ: &[u32] = &[5_000, 10_000, 20_000, 40_000];
const RENESAS_BAUDS: &[u32] = &[
    9_600, 19_200, 38_400, 57_600, 115_200, 230_400, 460_800, 921_600,
];

#[derive(Clone)]
pub struct TargetDetailPage {
    kind: TargetKind,
    root: gtk4::ScrolledWindow,
    inner_stack: gtk4::Stack,
    selected_slot: Rc<Cell<usize>>,
    slot_linked_box: gtk4::Box,
    last_slots_fp: Rc<RefCell<String>>,
    current_device_id: Rc<RefCell<String>>,
    alias_btn: gtk4::MenuButton,
    alias_entry: gtk4::Entry,
    title_lbl: gtk4::Label,
    state_badge: gtk4::Label,
    adapter_lbl: gtk4::Label,
    adapter_vid_lbl: gtk4::Label,
    kpi_signal: gtk4::Label,
    kpi_rail: gtk4::Label,
    kpi_clock: gtk4::Label,
    kpi_ber_lat: gtk4::Label,
    kpi_flaps: gtk4::Label,
    rail_meter: VoltageRailMeter,
    signal_chart: SignalChart,
    sweep_chart: Option<ClockSweepChart>,
    uart_chart: Option<UartHealthChart>,
    tap_diagram: Option<TapChainDiagram>,
    logic_analyzer: LogicTimingAnalyzer,
    pin_hdr_lbl: gtk4::Label,
    pin_matrix: PinMatrix,
    console_view: gtk4::TextView,
    console_buffer: gtk4::TextBuffer,
    extra_sub_lbl: gtk4::Label,
    extra_list: gtk4::ListBox,
    checks_list: gtk4::ListBox,
    check_filter_mode: Rc<Cell<u8>>,
    last_extra_fp: Rc<RefCell<String>>,
    last_checks_fp: Rc<RefCell<String>>,
    last_devices: Rc<RefCell<Vec<TargetSnapshot>>>,
    sync_params: Rc<dyn Fn(&ProbeConfig)>,
}

impl TargetDetailPage {
    pub fn new(
        kind: TargetKind,
        cmd_tx: Sender<WorkerCommand>,
        config_state: Rc<RefCell<ProbeConfig>>,
        on_config_changed: Rc<dyn Fn(ProbeConfig)>,
        on_toast: Rc<dyn Fn(&str)>,
    ) -> Self {
        let (title, has_sweep, extra_title, pin_title) = match kind {
            TargetKind::Jtag => (
                "JTAG / SWD",
                true,
                "TAP CHAIN (IDCODE)",
                "10-PIN ARM CORTEX / JTAG IDC HEADER",
            ),
            TargetKind::Cheetah => (
                "Total Phase Cheetah SPI",
                true,
                "CHEETAH SDK & NOR FLASH REGISTERS",
                "10-PIN TOTAL PHASE SPI RIBBON HEADER",
            ),
            TargetKind::Renesas => (
                "Renesas Board",
                false,
                "SCIF / UART TELEMETRY",
                "10-PIN RENESAS SCIF / DEBUG HEADER",
            ),
        };
        let accent = target_accent(kind);

        let content = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(14)
            .margin_top(16)
            .margin_bottom(24)
            .margin_start(20)
            .margin_end(20)
            .build();

        let selected_slot = Rc::new(Cell::new(0usize));
        let current_device_id = Rc::new(RefCell::new(String::new()));
        let last_devices: Rc<RefCell<Vec<TargetSnapshot>>> = Rc::new(RefCell::new(Vec::new()));

        let inner_stack = gtk4::Stack::builder()
            .transition_type(gtk4::StackTransitionType::Crossfade)
            .transition_duration(90)
            .hhomogeneous(false)
            .vhomogeneous(false)
            .build();

        // === Row 1: Clean Flush Page Header (No bloated outer card!) ===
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
        swatch.add_css_class(target_swatch_css(kind));

        let title_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        let title_lbl = gtk4::Label::builder()
            .label(title)
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        title_lbl.add_css_class("title-2");
        let adapter_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(6)
            .build();
        let adapter_lbl = gtk4::Label::builder()
            .label("None attached")
            .xalign(0.0)
            .width_chars(8)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        adapter_lbl.add_css_class("caption");
        adapter_lbl.add_css_class("dim-label");
        let adapter_vid_lbl = gtk4::Label::builder()
            .valign(gtk4::Align::Center)
            .visible(false)
            .build();
        adapter_vid_lbl.add_css_class("vid-chip");
        adapter_row.append(&adapter_lbl);
        adapter_row.append(&adapter_vid_lbl);
        title_col.append(&title_lbl);
        title_col.append(&adapter_row);

        // Multi-device slot switcher (visible only when 2+ probes of this kind exist)
        let slot_linked_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .halign(gtk4::Align::Start)
            .valign(gtk4::Align::Center)
            .visible(false)
            .build();
        slot_linked_box.add_css_class("linked");

        // Discreet Rename Bay Alias Popover
        let alias_pop_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(6)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        let alias_entry = gtk4::Entry::builder()
            .placeholder_text("Bay alias (e.g. Bay-1 R-Car)")
            .width_chars(22)
            .build();
        let alias_save_btn = gtk4::Button::builder().label("Save").build();
        alias_save_btn.add_css_class("suggested-action");
        alias_pop_box.append(&alias_entry);
        alias_pop_box.append(&alias_save_btn);

        let alias_pop = gtk4::Popover::builder().child(&alias_pop_box).build();
        let alias_btn = gtk4::MenuButton::builder()
            .icon_name("document-edit-symbolic")
            .popover(&alias_pop)
            .tooltip_text("Rename physical bay alias")
            .valign(gtk4::Align::Center)
            .visible(false)
            .build();
        alias_btn.add_css_class("flat");

        let title_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(6)
            .halign(gtk4::Align::Start)
            .build();
        // Detach title_lbl from title_col BEFORE reparenting into title_row
        title_col.remove(&title_lbl);
        title_row.append(&title_lbl);
        title_row.append(&alias_btn);
        title_col.prepend(&title_row);

        let save_alias_fn = {
            let tx_a = cmd_tx.clone();
            let id_a = Rc::clone(&current_device_id);
            let en_a = alias_entry.clone();
            let pop_a = alias_pop.clone();
            let toast_a = Rc::clone(&on_toast);
            Rc::new(move || {
                pop_a.popdown();
                let dev_id = id_a.borrow().clone();
                if dev_id.is_empty() || dev_id.ends_with(":none") {
                    toast_a("Connect a device or select a Simulator profile to assign an alias");
                    return;
                }
                let text = en_a.text().trim().to_string();
                let opt = if text.is_empty() {
                    None
                } else {
                    Some(text.clone())
                };
                let _ = tx_a.send(WorkerCommand::SetDeviceAlias {
                    device_id: dev_id,
                    alias: opt,
                });
                toast_a(if text.is_empty() {
                    "Cleared bay alias"
                } else {
                    "Saved bay alias"
                });
            })
        };
        let sa1 = Rc::clone(&save_alias_fn);
        alias_save_btn.connect_clicked(move |_| sa1());
        let sa2 = Rc::clone(&save_alias_fn);
        alias_entry.connect_activate(move |_| sa2());

        let state_badge = make_badge("Disconnected", "badge-neutral");
        state_badge.set_valign(gtk4::Align::Center);

        let tab_switcher = gtk4::StackSwitcher::builder()
            .stack(&inner_stack)
            .valign(gtk4::Align::Center)
            .build();
        tab_switcher.add_css_class("sigprobe-tabs");

        hdr_row.append(&swatch);
        hdr_row.append(&title_col);
        hdr_row.append(&state_badge);
        hdr_row.append(&tab_switcher);

        // === Row 2: Hairline-Separated Telemetry Strip + Voltage Rail Tolerance Meter ===
        let (metric_strip, metrics) = make_metric_strip(&[
            ("SIGNAL", "0%"),
            ("TARGET RAIL", "—"),
            ("MAX CLEAN CLOCK", "—"),
            ("BER · LATENCY", "—"),
            ("FLAPS · UPTIME", "0 (0s)"),
        ]);
        let kpi_signal = metrics[0].clone();
        let kpi_rail = metrics[1].clone();
        let kpi_clock = metrics[2].clone();
        let kpi_ber_lat = metrics[3].clone();
        let kpi_flaps = metrics[4].clone();
        let rail_meter = VoltageRailMeter::new();

        // === Row 3: Compact Hardware Parameter Toolbar ===
        let (param_bar, sync_params) = build_param_controls_row(
            kind,
            Rc::clone(&config_state),
            Rc::clone(&on_config_changed),
        );
        param_bar.add_css_class("param-bar");

        // =====================================================================
        // TAB 1: Telemetry, Protocol Inspector & Diagnostic Checks
        // =====================================================================
        let tab_telemetry = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .build();

        let charts_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(true)
            .spacing(12)
            .build();
        let signal_chart = SignalChart::new("SIGNAL QUALITY & RAIL SCOPE", accent);
        charts_box.append(signal_chart.widget());

        let sweep_chart = if has_sweep {
            let sweep_title = match kind {
                TargetKind::Jtag => "TCK FREQUENCY SWEEP PASS RATE & JITTER",
                TargetKind::Cheetah => "SPI BITRATE SWEEP PASS RATE & JITTER",
                TargetKind::Renesas => "CLOCK SWEEP",
            };
            let sc = ClockSweepChart::new(sweep_title);
            charts_box.append(sc.widget());
            Some(sc)
        } else {
            None
        };

        let uart_chart = if kind == TargetKind::Renesas {
            let uc = UartHealthChart::new();
            charts_box.append(uc.widget());
            Some(uc)
        } else {
            None
        };

        let bottom_split = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(true)
            .spacing(16)
            .build();

        // Left: Diagnostic Checks
        let checks_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .build();
        let check_filter_mode = Rc::new(Cell::new(0u8));
        let check_filter_dd = gtk4::DropDown::from_strings(&["All", "Issues", "Passed"]);
        check_filter_dd.set_valign(gtk4::Align::Center);
        let checks_hdr = make_section_header("DIAGNOSTIC CHECKS", Some(&check_filter_dd));
        let checks_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        checks_list.add_css_class("boxed-list");
        checks_col.append(&checks_hdr);
        checks_col.append(&checks_list);

        // Right: Protocol-Specific Telemetry
        let extra_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .build();
        let extra_sub_lbl = gtk4::Label::builder()
            .label("")
            .xalign(1.0)
            .margin_start(12)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        extra_sub_lbl.add_css_class("caption");
        extra_sub_lbl.add_css_class("monospace");
        extra_sub_lbl.add_css_class("dim-label");
        let extra_hdr = make_section_header(extra_title, Some(&extra_sub_lbl));
        let tap_diagram = if kind == TargetKind::Jtag {
            Some(TapChainDiagram::new())
        } else {
            None
        };
        let extra_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        extra_list.add_css_class("boxed-list");
        extra_col.append(&extra_hdr);
        if let Some(td) = &tap_diagram {
            extra_col.append(td.widget());
        }
        extra_col.append(&extra_list);

        bottom_split.append(&checks_col);
        bottom_split.append(&extra_col);

        tab_telemetry.append(&charts_box);
        tab_telemetry.append(&bottom_split);

        // =====================================================================
        // TAB 2: Saleae-Inspired Multi-Channel Logic Timing Analyzer
        // =====================================================================
        let logic_analyzer = LogicTimingAnalyzer::new(kind);

        // =====================================================================
        // TAB 3: Physical IDC Pinout Schematic + Live Pin Table
        // =====================================================================
        let tab_pins = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(10)
            .build();
        let pin_hdr_lbl = gtk4::Label::builder()
            .label(pin_title)
            .xalign(0.0)
            .hexpand(true)
            .build();
        pin_hdr_lbl.add_css_class("section-kicker");
        let pin_sub = gtk4::Label::builder()
            .label("Pin 1 square gold pad · Live logic state & rail voltage")
            .build();
        pin_sub.add_css_class("caption");
        pin_sub.add_css_class("dim-label");
        let pin_hdr_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        pin_hdr_row.append(&pin_hdr_lbl);
        pin_hdr_row.append(&pin_sub);

        let pin_matrix = PinMatrix::new();
        tab_pins.append(&pin_hdr_row);
        tab_pins.append(pin_matrix.widget());

        // =====================================================================
        // TAB 4: Interactive Hardware Terminal Console
        // =====================================================================
        let (workbench_widget, console_view, console_buffer) = build_interactive_workbench(
            kind,
            cmd_tx,
            Rc::clone(&selected_slot),
            Rc::clone(&on_toast),
        );

        inner_stack.add_titled(&tab_telemetry, Some("telemetry"), "Telemetry");
        inner_stack.add_titled(logic_analyzer.widget(), Some("logic"), "Logic");
        inner_stack.add_titled(&tab_pins, Some("pinout"), "Pinout");
        inner_stack.add_titled(&workbench_widget, Some("console"), "Console");

        content.append(&hdr_row);
        content.append(&slot_linked_box);
        content.append(&metric_strip);
        content.append(rail_meter.widget());
        content.append(&param_bar);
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
            kind,
            root,
            inner_stack,
            selected_slot,
            slot_linked_box,
            last_slots_fp: Rc::new(RefCell::new(String::new())),
            current_device_id,
            alias_btn,
            alias_entry,
            title_lbl,
            state_badge,
            adapter_lbl,
            adapter_vid_lbl,
            kpi_signal,
            kpi_rail,
            kpi_clock,
            kpi_ber_lat,
            kpi_flaps,
            rail_meter,
            signal_chart,
            sweep_chart,
            uart_chart,
            tap_diagram,
            logic_analyzer,
            pin_hdr_lbl,
            pin_matrix,
            console_view,
            console_buffer,
            extra_sub_lbl,
            extra_list,
            checks_list,
            check_filter_mode,
            last_extra_fp: Rc::new(RefCell::new("__init__".to_string())),
            last_checks_fp: Rc::new(RefCell::new("__init__".to_string())),
            last_devices,
            sync_params,
        };

        let p_flt = page.clone();
        check_filter_dd.connect_selected_notify(move |dd| {
            p_flt.check_filter_mode.set(dd.selected() as u8);
            p_flt.last_checks_fp.borrow_mut().clear();
            let list = p_flt.last_devices.borrow().clone();
            if let Some(active) = list.get(p_flt.selected_slot.get()).or_else(|| list.first()) {
                p_flt.update_checks_section(active);
            }
        });

        page
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    pub fn sync_from_config(&self, cfg: &ProbeConfig) {
        (self.sync_params)(cfg);
    }

    pub fn set_tab(&self, tab_name: &str) {
        self.inner_stack.set_visible_child_name(tab_name);
    }

    pub fn select_slot(&self, slot: usize) {
        self.selected_slot.set(slot);
        self.last_slots_fp.borrow_mut().clear();
        self.last_extra_fp.borrow_mut().clear();
        self.last_checks_fp.borrow_mut().clear();
        let list = self.last_devices.borrow().clone();
        if !list.is_empty() {
            let refs: Vec<&TargetSnapshot> = list.iter().collect();
            self.update_devices(&refs);
        }
    }

    pub fn append_tool_output(&self, heading: &str, output: &str, ok: bool) {
        let ts = chrono::Utc::now().format("%H:%M:%S");
        let mut end = self.console_buffer.end_iter();
        self.console_buffer
            .insert_with_tags_by_name(&mut end, &format!("[{ts}] "), &["ts"]);
        self.console_buffer.insert_with_tags_by_name(
            &mut end,
            if ok { "OK " } else { "ERR " },
            &[if ok { "ok" } else { "err" }],
        );
        self.console_buffer.insert_with_tags_by_name(
            &mut end,
            &format!("{heading}\n"),
            &["heading"],
        );
        self.console_buffer
            .insert(&mut end, &format!("{output}\n\n"));

        let mark = self.console_buffer.create_mark(None, &end, false);
        self.console_view
            .scroll_to_mark(&mark, 0.0, false, 0.0, 1.0);
        self.console_buffer.delete_mark(&mark);
    }

    pub fn update_devices(&self, devices: &[&TargetSnapshot]) {
        if devices.is_empty() {
            return;
        }
        *self.last_devices.borrow_mut() = devices.iter().map(|d| (*d).clone()).collect();

        let mut idx = self.selected_slot.get();
        if idx >= devices.len() {
            idx = 0;
            self.selected_slot.set(0);
        }

        self.slot_linked_box.set_visible(devices.len() > 1);
        if devices.len() > 1 {
            let slots_fp = format!(
                "sel={idx}|{}",
                devices
                    .iter()
                    .enumerate()
                    .map(|(i, d)| format!(
                        "{i}:{}:{}:{}",
                        d.device_id,
                        d.display_label(),
                        d.metrics.signal_strength_pct
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            if *self.last_slots_fp.borrow() != slots_fp {
                *self.last_slots_fp.borrow_mut() = slots_fp;
                while let Some(child) = self.slot_linked_box.first_child() {
                    self.slot_linked_box.remove(&child);
                }
                for (i, dev) in devices.iter().enumerate() {
                    let btn = gtk4::ToggleButton::builder()
                        .label(format!("#{} {}", i + 1, dev.display_label()))
                        .active(i == idx)
                        .build();
                    let p = self.clone();
                    btn.connect_clicked(move |_| p.select_slot(i));
                    self.slot_linked_box.append(&btn);
                }
            }
        }

        let snap = devices[idx];
        self.alias_btn
            .set_visible(!snap.device_id.is_empty() && !snap.device_id.ends_with(":none"));
        let prev_id = self.current_device_id.borrow().clone();
        if prev_id != snap.device_id {
            *self.current_device_id.borrow_mut() = snap.device_id.clone();
            self.alias_entry
                .set_text(snap.alias.as_deref().unwrap_or(""));
        }

        let display_title = snap.display_label();
        if self.title_lbl.text() != display_title {
            self.title_lbl.set_label(&display_title);
        }
        set_badge_style(&self.state_badge, snap.state.label(), state_css(snap.state));
        set_adapter_labels(&self.adapter_lbl, &self.adapter_vid_lbl, &snap.adapter_name);

        self.kpi_signal
            .set_label(&format!("{}%", snap.metrics.signal_strength_pct));
        set_value_tone(
            &self.kpi_signal,
            if snap.metrics.signal_strength_pct == 0 {
                "val-muted"
            } else if snap.metrics.signal_strength_pct >= 75 {
                target_value_tone(self.kind)
            } else if snap.metrics.signal_strength_pct >= 40 {
                "val-warn"
            } else {
                "val-err"
            },
        );

        self.kpi_rail.set_label(
            &snap
                .metrics
                .vtarget_mv
                .map(|v| format!("{:.2} V", f64::from(v) / 1000.0))
                .unwrap_or_else(|| "—".into()),
        );
        set_value_tone(
            &self.kpi_rail,
            if snap.metrics.vtarget_mv.is_some() {
                "val-amber"
            } else {
                "val-muted"
            },
        );

        self.kpi_clock.set_label(
            &snap
                .metrics
                .max_stable_khz
                .map(|k| {
                    if k >= 1000 {
                        format!("{:.1} MHz", f64::from(k) / 1000.0)
                    } else {
                        format!("{k} kHz")
                    }
                })
                .unwrap_or_else(|| "—".into()),
        );
        set_value_tone(
            &self.kpi_clock,
            if snap.metrics.max_stable_khz.is_some() {
                "val-cyan"
            } else {
                "val-muted"
            },
        );

        let ber_str = snap
            .metrics
            .bit_error_rate
            .map(|b| format!("{:.2}%", b * 100.0))
            .unwrap_or_else(|| "—".into());
        let lat_str = snap
            .metrics
            .latency_ms
            .map(|l| format!("{l:.1} ms"))
            .unwrap_or_else(|| "—".into());
        self.kpi_ber_lat
            .set_label(&format!("{ber_str} · {lat_str}"));
        set_value_tone(
            &self.kpi_ber_lat,
            if snap.metrics.bit_error_rate.is_none() && snap.metrics.latency_ms.is_none() {
                "val-muted"
            } else if snap.metrics.bit_error_rate.unwrap_or(0.0) > 0.01 {
                "val-warn"
            } else {
                "val-ok"
            },
        );

        self.kpi_flaps.set_label(&format!(
            "{} ({}s)",
            snap.metrics.disconnect_flaps, snap.metrics.uptime_secs
        ));
        set_value_tone(
            &self.kpi_flaps,
            if snap.metrics.disconnect_flaps == 0 {
                "val-muted"
            } else {
                "val-err"
            },
        );

        let nom_mv = if snap.display_label().contains("1.8V") {
            1800
        } else if self.kind == TargetKind::Cheetah || snap.display_label().contains("RH850") {
            5000
        } else {
            3300
        };
        self.rail_meter.update(snap.metrics.vtarget_mv, nom_mv);
        self.signal_chart
            .update(&snap.history_signal, &snap.history_voltage_mv);
        if let Some(sc) = &self.sweep_chart {
            sc.update(&snap.metrics.clock_sweep);
        }
        if let Some(uc) = &self.uart_chart {
            uc.update(snap.uart.as_ref());
        }
        if let Some(td) = &self.tap_diagram {
            td.update(&snap.jtag_taps);
        }
        self.logic_analyzer.update(snap);

        if self.kind == TargetKind::Jtag {
            let hdr_title = if snap.pins.len() == 20 {
                "20-PIN ARM JTAG IDC HEADER"
            } else {
                "10-PIN ARM CORTEX / JTAG IDC HEADER"
            };
            if self.pin_hdr_lbl.text() != hdr_title {
                self.pin_hdr_lbl.set_label(hdr_title);
            }
        }
        self.pin_matrix.update(&snap.pins);
        self.update_extra_section(snap);
        self.update_checks_section(snap);
    }

    fn update_extra_section(&self, snap: &TargetSnapshot) {
        let fp = match self.kind {
            TargetKind::Jtag => snap
                .jtag_taps
                .iter()
                .map(|t| format!("{}:{:08x}:{}", t.index, t.idcode, t.status))
                .collect::<Vec<_>>()
                .join("|"),
            TargetKind::Cheetah => format!(
                "{:?}|{:?}|{:?}",
                snap.cheetah_driver_loaded, snap.cheetah_flash_jedec, snap.cheetah_flash
            ),
            TargetKind::Renesas => format!("{:?}|{:?}", snap.renesas_family_hint, snap.uart),
        };
        if *self.last_extra_fp.borrow() == fp {
            return;
        }
        *self.last_extra_fp.borrow_mut() = fp;

        clear_listbox(&self.extra_list);
        match self.kind {
            TargetKind::Jtag => {
                if snap.jtag_taps.is_empty() {
                    let row = make_plain_row(
                        "No TAPs detected",
                        "Connect a probe and press Probe (Ctrl+R) or switch to a Simulator mode.",
                    );
                    self.extra_list.append(&row);
                } else {
                    for tap in &snap.jtag_taps {
                        let row = make_plain_row(
                            &format!(
                                "TAP #{}: 0x{:08X} — {}",
                                tap.index, tap.idcode, tap.manufacturer
                            ),
                            &format!(
                                "Part 0x{:04X} · Rev {} · IR {} bits · {}",
                                tap.part_number, tap.version, tap.ir_length, tap.status
                            ),
                        );
                        let ok = tap.status == "Valid TAP";
                        row.add_css_class(if ok { "sev-row-pass" } else { "sev-row-fail" });
                        let badge = if ok {
                            make_badge("VALID", "badge-ok")
                        } else {
                            make_badge("FAULT", "badge-err")
                        };
                        badge.set_valign(gtk4::Align::Center);
                        row.add_suffix(&badge);
                        self.extra_list.append(&row);
                    }
                }
            }
            TargetKind::Cheetah => {
                let drv_row = make_plain_row(
                    "Total Phase cheetah.so",
                    if snap.cheetah_driver_loaded == Some(true) {
                        "Loaded dynamically — active SPI sweeps & hex transceiver ready"
                    } else {
                        "Not installed — running in Linux sysfs USB-only mode"
                    },
                );
                let drv_badge = if snap.cheetah_driver_loaded == Some(true) {
                    drv_row.add_css_class("sev-row-pass");
                    make_badge("LOADED", "badge-ok")
                } else {
                    drv_row.add_css_class("sev-row-info");
                    make_badge("SYSFS", "badge-info")
                };
                drv_badge.set_valign(gtk4::Align::Center);
                drv_row.add_suffix(&drv_badge);
                self.extra_list.append(&drv_row);

                let jedec_row = make_plain_row(
                    "SPI Flash JEDEC ID (0x9F)",
                    snap.cheetah_flash_jedec
                        .as_deref()
                        .unwrap_or("No SPI Flash response"),
                );
                let jedec_badge = if snap.cheetah_flash_jedec.is_some() {
                    jedec_row.add_css_class("sev-row-pass");
                    make_badge("OK", "badge-ok")
                } else {
                    jedec_row.add_css_class("sev-row-neutral");
                    make_badge("NONE", "badge-neutral")
                };
                jedec_badge.set_valign(gtk4::Align::Center);
                jedec_row.add_suffix(&jedec_badge);
                self.extra_list.append(&jedec_row);

                if let Some(flash) = &snap.cheetah_flash {
                    let reg_row = make_plain_row(
                        "NOR Flash Registers (SR1 / SR2)",
                        &format!(
                            "{} · SR1={} · SR2={} · BUSY:{} WEL:{} BP:{} QE:{}",
                            flash.capacity_label,
                            flash
                                .sr1
                                .map(|v| format!("0x{v:02X}"))
                                .unwrap_or_else(|| "—".into()),
                            flash
                                .sr2
                                .map(|v| format!("0x{v:02X}"))
                                .unwrap_or_else(|| "—".into()),
                            bit(flash.busy),
                            bit(flash.write_enabled),
                            flash.block_protect_bits,
                            bit(flash.quad_enabled),
                        ),
                    );
                    let reg_badge = if flash.quad_enabled {
                        make_badge("QSPI", "badge-ok")
                    } else {
                        make_badge("SPI 1x", "badge-info")
                    };
                    reg_badge.set_valign(gtk4::Align::Center);
                    reg_row.add_suffix(&reg_badge);
                    self.extra_list.append(&reg_row);
                }
            }
            TargetKind::Renesas => {
                self.extra_sub_lbl
                    .set_label(snap.renesas_family_hint.as_deref().unwrap_or(""));
                if let Some(u) = &snap.uart {
                    let port_row = make_plain_row(
                        &format!("{} @ {} baud", u.port, u.baud_rate),
                        &format!(
                            "RX {} B · TX {} B · Access: {}",
                            u.rx_bytes,
                            u.tx_bytes,
                            if u.accessible { "RW" } else { "Denied" }
                        ),
                    );
                    port_row.add_css_class(if u.accessible {
                        "sev-row-pass"
                    } else {
                        "sev-row-warn"
                    });
                    self.extra_list.append(&port_row);

                    let modem_text = if u.modem_supported {
                        format!(
                            "CTS:{}  DSR:{}  DCD:{}  RI:{}  RTS:{}  DTR:{}",
                            bit(u.cts),
                            bit(u.dsr),
                            bit(u.dcd),
                            bit(u.ri),
                            bit(u.rts),
                            bit(u.dtr)
                        )
                    } else {
                        "Driver does not expose TIOCMGET modem lines".into()
                    };
                    let modem_row = make_plain_row("Modem Lines (TIOCMGET)", &modem_text);
                    self.extra_list.append(&modem_row);

                    let total_err = u.framing_errors + u.parity_errors + u.overrun_errors;
                    let err_sub = if u.icount_supported {
                        format!(
                            "Framing: {} · Parity: {} · Overrun: {} · Break: {}",
                            u.framing_errors, u.parity_errors, u.overrun_errors, u.break_count
                        )
                    } else {
                        "Driver returned ENOTTY for TIOCGICOUNT".into()
                    };
                    let err_row = make_plain_row("UART Counters (TIOCGICOUNT)", &err_sub);
                    let err_badge = if !u.icount_supported {
                        make_badge("N/A", "badge-neutral")
                    } else if total_err == 0 {
                        err_row.add_css_class("sev-row-pass");
                        make_badge("CLEAN", "badge-ok")
                    } else {
                        err_row.add_css_class("sev-row-fail");
                        make_badge(&format!("{total_err} ERR"), "badge-err")
                    };
                    err_badge.set_valign(gtk4::Align::Center);
                    err_row.add_suffix(&err_badge);
                    self.extra_list.append(&err_row);

                    if let Some(banner) = &u.banner_preview {
                        let ban_row = make_plain_row("Console RX Preview", banner);
                        self.extra_list.append(&ban_row);
                    }
                } else {
                    let row = make_plain_row(
                        "No serial port active",
                        "Connect a Renesas SCIF USB-UART bridge (/dev/ttyUSB* or /dev/ttyACM*).",
                    );
                    self.extra_list.append(&row);
                }
            }
        }
    }

    fn update_checks_section(&self, snap: &TargetSnapshot) {
        let mode = self.check_filter_mode.get();
        let filtered: Vec<_> = snap
            .checks
            .iter()
            .filter(|c| match mode {
                1 => matches!(c.status, CheckSeverity::Fail | CheckSeverity::Warn),
                2 => matches!(c.status, CheckSeverity::Pass),
                _ => true,
            })
            .collect();

        let fp = format!(
            "m={mode}|{}",
            filtered
                .iter()
                .map(|c| format!("{}:{:?}:{}:{}", c.id, c.status, c.measured, c.detail))
                .collect::<Vec<_>>()
                .join("|")
        );
        if *self.last_checks_fp.borrow() == fp {
            return;
        }
        *self.last_checks_fp.borrow_mut() = fp;

        clear_listbox(&self.checks_list);
        if filtered.is_empty() {
            let empty = make_plain_row(
                "No checks match this filter",
                "Switch filter back to 'All'.",
            );
            self.checks_list.append(&empty);
            return;
        }

        for check in filtered {
            let list_row = gtk4::ListBoxRow::builder()
                .activatable(false)
                .selectable(false)
                .build();
            list_row.add_css_class(severity_row_css(check.status));

            let vbox = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Vertical)
                .spacing(6)
                .build();
            vbox.add_css_class("check-card-row");

            // Top line: [Title]  [Category · 1 ms]  ...  [PASS/WARN/FAIL]
            let top = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(8)
                .build();
            let title_lbl = gtk4::Label::builder()
                .label(&check.name)
                .xalign(0.0)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .build();
            title_lbl.add_css_class("heading");

            let meta_txt = if check.duration_ms > 0 {
                format!("{} · {} ms", check.category, check.duration_ms)
            } else {
                check.category.clone()
            };
            let meta_lbl = gtk4::Label::builder()
                .label(&meta_txt)
                .xalign(0.0)
                .hexpand(true)
                .valign(gtk4::Align::Center)
                .build();
            meta_lbl.add_css_class("check-meta-tag");

            let badge = make_badge(check.status.label(), severity_css(check.status));
            badge.set_valign(gtk4::Align::Center);

            top.append(&title_lbl);
            top.append(&meta_lbl);
            top.append(&badge);

            // Second line: 2-column Measured vs Expected grid
            let kv_grid = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .homogeneous(true)
                .spacing(12)
                .build();
            kv_grid.add_css_class("check-kv-grid");

            let meas_col = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Vertical)
                .spacing(1)
                .build();
            let meas_k = gtk4::Label::builder().label("MEASURED").xalign(0.0).build();
            meas_k.add_css_class("check-kv-label");
            let meas_v = gtk4::Label::builder()
                .label(&check.measured)
                .xalign(0.0)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .tooltip_text(&check.measured)
                .build();
            meas_v.add_css_class("check-kv-val");
            meas_col.append(&meas_k);
            meas_col.append(&meas_v);

            let exp_col = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Vertical)
                .spacing(1)
                .build();
            let exp_k = gtk4::Label::builder().label("EXPECTED").xalign(0.0).build();
            exp_k.add_css_class("check-kv-label");
            let exp_v = gtk4::Label::builder()
                .label(&check.expected)
                .xalign(0.0)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .tooltip_text(&check.expected)
                .build();
            exp_v.add_css_class("caption");
            exp_v.add_css_class("dim-label");
            exp_col.append(&exp_k);
            exp_col.append(&exp_v);

            kv_grid.append(&meas_col);
            kv_grid.append(&exp_col);

            vbox.append(&top);
            vbox.append(&kv_grid);

            if let Some(rem) = &check.remediation {
                let rem_lbl = gtk4::Label::builder()
                    .label(format!("Fix: {rem}"))
                    .xalign(0.0)
                    .wrap(true)
                    .build();
                rem_lbl.add_css_class("caption");
                rem_lbl.add_css_class(if check.status == CheckSeverity::Fail {
                    "val-err"
                } else {
                    "val-warn"
                });
                vbox.append(&rem_lbl);
            } else if !check.detail.is_empty() {
                let det_lbl = gtk4::Label::builder()
                    .label(&check.detail)
                    .xalign(0.0)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .tooltip_text(&check.detail)
                    .build();
                det_lbl.add_css_class("caption");
                det_lbl.add_css_class("dim-label");
                vbox.append(&det_lbl);
            }

            list_row.set_child(Some(&vbox));
            self.checks_list.append(&list_row);
        }
    }
}

type ConfigSyncFn = Rc<dyn Fn(&ProbeConfig)>;

fn build_param_controls_row(
    kind: TargetKind,
    config_state: Rc<RefCell<ProbeConfig>>,
    on_config_changed: Rc<dyn Fn(ProbeConfig)>,
) -> (gtk4::Box, ConfigSyncFn) {
    let row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(10)
        .build();

    let cfg_init = config_state.borrow().clone();
    let syncing = Rc::new(Cell::new(false));

    let sync_fn: Rc<dyn Fn(&ProbeConfig)> = match kind {
        TargetKind::Jtag => {
            row.append(&dim_caption("TRANSPORT"));
            let tr_dd = gtk4::DropDown::from_strings(&["JTAG", "SWD"]);
            tr_dd.set_selected(u32::from(cfg_init.jtag_transport == JtagTransport::Swd));
            let c1 = Rc::clone(&config_state);
            let cb1 = Rc::clone(&on_config_changed);
            let sy1 = Rc::clone(&syncing);
            tr_dd.connect_selected_notify(move |d| {
                if sy1.get() {
                    return;
                }
                let mut cfg = c1.borrow_mut();
                cfg.jtag_transport = if d.selected() == 1 {
                    JtagTransport::Swd
                } else {
                    JtagTransport::Jtag
                };
                cb1(cfg.clone());
            });
            row.append(&tr_dd);

            row.append(&dim_caption("TCK CLOCK"));
            let spd_dd =
                gtk4::DropDown::from_strings(&["100 kHz", "500 kHz", "1 MHz", "4 MHz", "12 MHz"]);
            let spd_idx = JTAG_SPEEDS_KHZ
                .iter()
                .enumerate()
                .min_by_key(|(_, s)| (**s as i64 - cfg_init.jtag_tck_khz as i64).abs())
                .map(|(i, _)| i as u32)
                .unwrap_or(2);
            spd_dd.set_selected(spd_idx);
            let c2 = Rc::clone(&config_state);
            let cb2 = Rc::clone(&on_config_changed);
            let sy2 = Rc::clone(&syncing);
            spd_dd.connect_selected_notify(move |d| {
                if sy2.get() {
                    return;
                }
                if let Some(&khz) = JTAG_SPEEDS_KHZ.get(d.selected() as usize) {
                    let mut cfg = c2.borrow_mut();
                    cfg.jtag_tck_khz = khz;
                    cb2(cfg.clone());
                }
            });
            row.append(&spd_dd);

            row.append(&dim_caption("IDC HEADER"));
            let hdr_dd = gtk4::DropDown::from_strings(&["10-Pin Cortex", "20-Pin ARM"]);
            hdr_dd.set_selected(u32::from(
                cfg_init.jtag_header == JtagHeaderLayout::Arm20Pin,
            ));
            let c3 = Rc::clone(&config_state);
            let cb3 = Rc::clone(&on_config_changed);
            let sy3 = Rc::clone(&syncing);
            hdr_dd.connect_selected_notify(move |d| {
                if sy3.get() {
                    return;
                }
                let mut cfg = c3.borrow_mut();
                cfg.jtag_header = if d.selected() == 1 {
                    JtagHeaderLayout::Arm20Pin
                } else {
                    JtagHeaderLayout::Arm10Pin
                };
                cb3(cfg.clone());
            });
            row.append(&hdr_dd);

            let sy = Rc::clone(&syncing);
            Rc::new(move |cfg: &ProbeConfig| {
                sy.set(true);
                tr_dd.set_selected(u32::from(cfg.jtag_transport == JtagTransport::Swd));
                let si = JTAG_SPEEDS_KHZ
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, s)| (**s as i64 - cfg.jtag_tck_khz as i64).abs())
                    .map(|(i, _)| i as u32)
                    .unwrap_or(2);
                spd_dd.set_selected(si);
                hdr_dd.set_selected(u32::from(cfg.jtag_header == JtagHeaderLayout::Arm20Pin));
                sy.set(false);
            })
        }
        TargetKind::Cheetah => {
            row.append(&dim_caption("MAX SPI"));
            let max_dd = gtk4::DropDown::from_strings(&["5 MHz", "10 MHz", "20 MHz", "40 MHz"]);
            let max_idx = CHEETAH_MAX_KHZ
                .iter()
                .enumerate()
                .min_by_key(|(_, s)| (**s as i64 - cfg_init.cheetah_max_khz as i64).abs())
                .map(|(i, _)| i as u32)
                .unwrap_or(3);
            max_dd.set_selected(max_idx);
            let c1 = Rc::clone(&config_state);
            let cb1 = Rc::clone(&on_config_changed);
            let sy1 = Rc::clone(&syncing);
            max_dd.connect_selected_notify(move |d| {
                if sy1.get() {
                    return;
                }
                if let Some(&khz) = CHEETAH_MAX_KHZ.get(d.selected() as usize) {
                    let mut cfg = c1.borrow_mut();
                    cfg.cheetah_max_khz = khz;
                    cb1(cfg.clone());
                }
            });
            row.append(&max_dd);

            row.append(&dim_caption("MODE"));
            let mode_dd = gtk4::DropDown::from_strings(&["Mode 0", "Mode 1", "Mode 2", "Mode 3"]);
            mode_dd.set_selected(u32::from(cfg_init.cheetah_spi_mode.min(3)));
            let c2 = Rc::clone(&config_state);
            let cb2 = Rc::clone(&on_config_changed);
            let sy2 = Rc::clone(&syncing);
            mode_dd.connect_selected_notify(move |d| {
                if sy2.get() {
                    return;
                }
                let mut cfg = c2.borrow_mut();
                cfg.cheetah_spi_mode = d.selected().min(3) as u8;
                cb2(cfg.clone());
            });
            row.append(&mode_dd);

            row.append(&dim_caption("ORDER"));
            let ord_dd = gtk4::DropDown::from_strings(&["MSB", "LSB"]);
            ord_dd.set_selected(u32::from(
                cfg_init.cheetah_bit_order == SpiBitOrder::LsbFirst,
            ));
            let c3 = Rc::clone(&config_state);
            let cb3 = Rc::clone(&on_config_changed);
            let sy3 = Rc::clone(&syncing);
            ord_dd.connect_selected_notify(move |d| {
                if sy3.get() {
                    return;
                }
                let mut cfg = c3.borrow_mut();
                cfg.cheetah_bit_order = if d.selected() == 1 {
                    SpiBitOrder::LsbFirst
                } else {
                    SpiBitOrder::MsbFirst
                };
                cb3(cfg.clone());
            });
            row.append(&ord_dd);

            row.append(&dim_caption("CHIP SELECT"));
            let ss_dd = gtk4::DropDown::from_strings(&["SS0#", "SS1#", "SS2#"]);
            ss_dd.set_selected(u32::from(cfg_init.cheetah_ss_line.min(2)));
            let c4 = Rc::clone(&config_state);
            let cb4 = Rc::clone(&on_config_changed);
            let sy4 = Rc::clone(&syncing);
            ss_dd.connect_selected_notify(move |d| {
                if sy4.get() {
                    return;
                }
                let mut cfg = c4.borrow_mut();
                cfg.cheetah_ss_line = d.selected().min(2) as u8;
                cb4(cfg.clone());
            });
            row.append(&ss_dd);

            row.append(&dim_caption("+5V RAIL"));
            let pwr_sw = gtk4::Switch::builder()
                .active(cfg_init.cheetah_target_power)
                .valign(gtk4::Align::Center)
                .build();
            let c5 = Rc::clone(&config_state);
            let cb5 = Rc::clone(&on_config_changed);
            let sy5 = Rc::clone(&syncing);
            pwr_sw.connect_active_notify(move |sw| {
                if sy5.get() {
                    return;
                }
                let mut cfg = c5.borrow_mut();
                cfg.cheetah_target_power = sw.is_active();
                cb5(cfg.clone());
            });
            row.append(&pwr_sw);

            let sy = Rc::clone(&syncing);
            Rc::new(move |cfg: &ProbeConfig| {
                sy.set(true);
                let mi = CHEETAH_MAX_KHZ
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, s)| (**s as i64 - cfg.cheetah_max_khz as i64).abs())
                    .map(|(i, _)| i as u32)
                    .unwrap_or(3);
                max_dd.set_selected(mi);
                mode_dd.set_selected(u32::from(cfg.cheetah_spi_mode.min(3)));
                ord_dd.set_selected(u32::from(cfg.cheetah_bit_order == SpiBitOrder::LsbFirst));
                ss_dd.set_selected(u32::from(cfg.cheetah_ss_line.min(2)));
                pwr_sw.set_active(cfg.cheetah_target_power);
                sy.set(false);
            })
        }
        TargetKind::Renesas => {
            row.append(&dim_caption("FAMILY"));
            let fam_labels: Vec<&str> = RenesasFamily::ALL.iter().map(|f| f.label()).collect();
            let fam_dd = gtk4::DropDown::from_strings(&fam_labels);
            let fam_idx = RenesasFamily::ALL
                .iter()
                .position(|&f| f == cfg_init.renesas_family)
                .unwrap_or(0) as u32;
            fam_dd.set_selected(fam_idx);
            let c1 = Rc::clone(&config_state);
            let cb1 = Rc::clone(&on_config_changed);
            let sy1 = Rc::clone(&syncing);
            fam_dd.connect_selected_notify(move |d| {
                if sy1.get() {
                    return;
                }
                if let Some(&fam) = RenesasFamily::ALL.get(d.selected() as usize) {
                    let mut cfg = c1.borrow_mut();
                    cfg.renesas_family = fam;
                    cb1(cfg.clone());
                }
            });
            row.append(&fam_dd);

            row.append(&dim_caption("SCIF BAUD"));
            let baud_dd = gtk4::DropDown::from_strings(&[
                "9600", "19200", "38400", "57600", "115200", "230400", "460800", "921600",
            ]);
            let baud_idx = RENESAS_BAUDS
                .iter()
                .position(|&b| b == cfg_init.renesas_baud)
                .unwrap_or(4) as u32;
            baud_dd.set_selected(baud_idx);
            let c2 = Rc::clone(&config_state);
            let cb2 = Rc::clone(&on_config_changed);
            let sy2 = Rc::clone(&syncing);
            baud_dd.connect_selected_notify(move |d| {
                if sy2.get() {
                    return;
                }
                if let Some(&baud) = RENESAS_BAUDS.get(d.selected() as usize) {
                    let mut cfg = c2.borrow_mut();
                    cfg.renesas_baud = baud;
                    cb2(cfg.clone());
                }
            });
            row.append(&baud_dd);

            let sy = Rc::clone(&syncing);
            Rc::new(move |cfg: &ProbeConfig| {
                sy.set(true);
                let fi = RenesasFamily::ALL
                    .iter()
                    .position(|&f| f == cfg.renesas_family)
                    .unwrap_or(0) as u32;
                fam_dd.set_selected(fi);
                let bi = RENESAS_BAUDS
                    .iter()
                    .position(|&b| b == cfg.renesas_baud)
                    .unwrap_or(4) as u32;
                baud_dd.set_selected(bi);
                sy.set(false);
            })
        }
    };

    (row, sync_fn)
}

fn build_interactive_workbench(
    kind: TargetKind,
    cmd_tx: Sender<WorkerCommand>,
    selected_slot: Rc<Cell<usize>>,
    on_toast: Rc<dyn Fn(&str)>,
) -> (gtk4::Box, gtk4::TextView, gtk4::TextBuffer) {
    let frame = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(0)
        .vexpand(true)
        .build();
    frame.add_css_class("terminal-frame");

    let (title, placeholder, default_val, presets): (&str, &str, &str, &[&str]) = match kind {
        TargetKind::Jtag => (
            "OPENOCD TCL CONSOLE",
            "OpenOCD TCL command (e.g. scan_chain, targets, adapter speed)",
            "scan_chain",
            &["scan_chain", "targets", "version", "reset halt"],
        ),
        TargetKind::Cheetah => (
            "SPI HEX TRANSCEIVER & LOOPBACK",
            "Hex TX bytes (e.g. 9F 00 00 00 for JEDEC, 05 00 for SR1)",
            "9F 00 00 00",
            &["9F 00 00 00", "05 00", "35 00", "AB 00 00 00 00"],
        ),
        TargetKind::Renesas => (
            "RENESAS SCIF CONSOLE & LINE CONTROL",
            "SCIF command (e.g. version, bdinfo, env, gpio)",
            "bdinfo",
            &["version", "bdinfo", "env", "gpio"],
        ),
    };

    // Terminal Header Bar
    let hdr = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();
    hdr.add_css_class("terminal-header");

    let title_lbl = gtk4::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .valign(gtk4::Align::Center)
        .build();
    title_lbl.add_css_class("section-kicker");
    title_lbl.add_css_class("monospace");
    hdr.append(&title_lbl);

    match kind {
        TargetKind::Cheetah => {
            let lb_btn = gtk4::Button::builder()
                .label("64B SPI Loopback")
                .tooltip_text("Shift 64-byte PRBS pattern to verify MOSI<->MISO signal integrity")
                .build();
            let tx = cmd_tx.clone();
            let slot = Rc::clone(&selected_slot);
            lb_btn.connect_clicked(move |_| {
                let _ = tx.send(WorkerCommand::RunSpiLoopback { slot: slot.get() });
            });
            hdr.append(&lb_btn);
        }
        TargetKind::Renesas => {
            let linked = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .build();
            linked.add_css_class("linked");

            let ab_btn = gtk4::Button::builder().label("Auto-Baud").build();
            let tx1 = cmd_tx.clone();
            let s1 = Rc::clone(&selected_slot);
            ab_btn.connect_clicked(move |_| {
                let _ = tx1.send(WorkerCommand::RunUartAutobaud { slot: s1.get() });
            });

            let lb_btn = gtk4::Button::builder().label("Loopback").build();
            let tx2 = cmd_tx.clone();
            let s2 = Rc::clone(&selected_slot);
            lb_btn.connect_clicked(move |_| {
                let _ = tx2.send(WorkerCommand::RunUartLoopback { slot: s2.get() });
            });

            let rts_toggle = gtk4::ToggleButton::builder()
                .label("RTS/DTR")
                .active(true)
                .build();
            let tx3 = cmd_tx.clone();
            let s3 = Rc::clone(&selected_slot);
            rts_toggle.connect_toggled(move |tb| {
                let on = tb.is_active();
                let _ = tx3.send(WorkerCommand::SetUartModem {
                    slot: s3.get(),
                    rts: on,
                    dtr: on,
                });
            });

            let brk_btn = gtk4::Button::builder().label("Send BREAK").build();
            let tx4 = cmd_tx.clone();
            let s4 = Rc::clone(&selected_slot);
            brk_btn.connect_clicked(move |_| {
                let _ = tx4.send(WorkerCommand::SendUartBreak { slot: s4.get() });
            });

            linked.append(&ab_btn);
            linked.append(&lb_btn);
            linked.append(&rts_toggle);
            linked.append(&brk_btn);
            hdr.append(&linked);
        }
        TargetKind::Jtag => {}
    }

    let copy_con_btn = gtk4::Button::builder()
        .label("Copy")
        .tooltip_text("Copy console transcript to clipboard")
        .build();
    copy_con_btn.add_css_class("flat");
    let clear_btn = gtk4::Button::builder().label("Clear").build();
    clear_btn.add_css_class("flat");
    hdr.append(&copy_con_btn);
    hdr.append(&clear_btn);

    // Recessed Dark Console Output
    let console_view = gtk4::TextView::builder()
        .editable(false)
        .monospace(true)
        .wrap_mode(gtk4::WrapMode::WordChar)
        .top_margin(12)
        .bottom_margin(12)
        .left_margin(14)
        .right_margin(14)
        .build();
    console_view.add_css_class("console-view");
    let console_buffer = console_view.buffer();
    let tag_table = console_buffer.tag_table();
    let tag_ts = gtk4::TextTag::builder()
        .name("ts")
        .foreground("#6e7b8e")
        .build();
    let tag_ok = gtk4::TextTag::builder()
        .name("ok")
        .foreground("#3fb950")
        .weight(700)
        .build();
    let tag_err = gtk4::TextTag::builder()
        .name("err")
        .foreground("#ff7b72")
        .weight(700)
        .build();
    let tag_hdr = gtk4::TextTag::builder()
        .name("heading")
        .foreground("#79c0ff")
        .weight(600)
        .build();
    tag_table.add(&tag_ts);
    tag_table.add(&tag_ok);
    tag_table.add(&tag_err);
    tag_table.add(&tag_hdr);
    console_buffer
        .set_text("Console ready. Enter a command below or select a preset to execute.\n\n");

    let buf_clear = console_buffer.clone();
    clear_btn.connect_clicked(move |_| buf_clear.set_text(""));

    let buf_copy = console_buffer.clone();
    copy_con_btn.connect_clicked(move |_| {
        let text = buf_copy
            .text(&buf_copy.start_iter(), &buf_copy.end_iter(), false)
            .to_string();
        if let Some(d) = gdk::Display::default() {
            d.clipboard().set_text(&text);
            on_toast("Copied console transcript");
        }
    });

    let scroll = gtk4::ScrolledWindow::builder()
        .min_content_height(320)
        .vexpand(true)
        .child(&console_view)
        .build();

    // Bottom Terminal Prompt Bar
    let prompt_wrap = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(8)
        .build();
    prompt_wrap.add_css_class("terminal-prompt-bar");

    let input_row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();
    let chevron = gtk4::Label::builder()
        .label("❯")
        .valign(gtk4::Align::Center)
        .build();
    chevron.add_css_class("monospace");
    chevron.add_css_class("val-cyan");

    let entry = gtk4::Entry::builder()
        .placeholder_text(placeholder)
        .text(default_val)
        .hexpand(true)
        .build();
    entry.add_css_class("monospace");

    let send_btn = gtk4::Button::builder()
        .label(match kind {
            TargetKind::Jtag => "Run TCL",
            TargetKind::Cheetah => "Shift SPI",
            TargetKind::Renesas => "Send SCIF",
        })
        .build();
    send_btn.add_css_class("suggested-action");

    let dispatch = {
        let tx = cmd_tx;
        let slot = selected_slot;
        let e = entry.clone();
        Rc::new(move || {
            let text = e.text().to_string();
            let s = slot.get();
            match kind {
                TargetKind::Jtag => {
                    let _ = tx.send(WorkerCommand::RunOpenOcdCmd { slot: s, cmd: text });
                }
                TargetKind::Cheetah => {
                    let _ = tx.send(WorkerCommand::RunSpiXfer { slot: s, hex: text });
                }
                TargetKind::Renesas => {
                    let _ = tx.send(WorkerCommand::RunUartCmd { slot: s, cmd: text });
                }
            }
        })
    };

    let d1 = Rc::clone(&dispatch);
    send_btn.connect_clicked(move |_| d1());
    let d2 = Rc::clone(&dispatch);
    entry.connect_activate(move |_| d2());

    input_row.append(&chevron);
    input_row.append(&entry);
    input_row.append(&send_btn);

    let chips_row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(6)
        .build();
    chips_row.append(&dim_caption("PRESETS"));
    for &preset in presets {
        let chip = gtk4::Button::builder().label(preset).build();
        chip.add_css_class("cmd-chip");
        chip.add_css_class("monospace");
        let e = entry.clone();
        let d = Rc::clone(&dispatch);
        chip.connect_clicked(move |_| {
            e.set_text(preset);
            d();
        });
        chips_row.append(&chip);
    }

    prompt_wrap.append(&input_row);
    prompt_wrap.append(&chips_row);

    frame.append(&hdr);
    frame.append(&scroll);
    frame.append(&prompt_wrap);

    (frame, console_view, console_buffer)
}

fn dim_caption(text: &str) -> gtk4::Label {
    let lbl = gtk4::Label::builder()
        .label(text)
        .valign(gtk4::Align::Center)
        .build();
    lbl.add_css_class("field-label");
    lbl
}

fn bit(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}
