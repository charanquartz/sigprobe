use crate::app::WorkerCommand;
use crate::views::{
    clear_listbox, make_badge, make_metric_strip, make_plain_row, set_badge_style, severity_css,
    state_css, target_accent,
};
use crate::widgets::pin_matrix::PinMatrix;
use crate::widgets::signal_chart::{ClockSweepChart, SignalChart};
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
const RENESAS_BAUDS: &[u32] = &[9_600, 38_400, 57_600, 115_200, 230_400, 460_800, 921_600];

#[derive(Clone)]
pub struct TargetDetailPage {
    kind: TargetKind,
    root: gtk4::ScrolledWindow,
    selected_slot: Rc<Cell<usize>>,
    slot_linked_box: gtk4::Box,
    last_slots_fp: Rc<RefCell<String>>,
    current_device_id: Rc<RefCell<String>>,
    alias_entry: gtk4::Entry,
    title_lbl: gtk4::Label,
    state_badge: gtk4::Label,
    adapter_lbl: gtk4::Label,
    kpi_signal: gtk4::Label,
    kpi_rail: gtk4::Label,
    kpi_clock: gtk4::Label,
    kpi_ber_lat: gtk4::Label,
    kpi_flaps: gtk4::Label,
    signal_chart: SignalChart,
    sweep_chart: Option<ClockSweepChart>,
    pin_group: adw::PreferencesGroup,
    pin_matrix: PinMatrix,
    console_buffer: gtk4::TextBuffer,
    extra_group: adw::PreferencesGroup,
    extra_list: gtk4::ListBox,
    checks_list: gtk4::ListBox,
    check_filter_mode: Rc<Cell<u8>>,
    last_extra_fp: Rc<RefCell<String>>,
    last_checks_fp: Rc<RefCell<String>>,
    last_devices: Rc<RefCell<Vec<TargetSnapshot>>>,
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
                "TAP Chain (IDCODE)",
                "10-Pin ARM Cortex / JTAG IDC Header",
            ),
            TargetKind::Cheetah => (
                "Total Phase Cheetah SPI",
                true,
                "Cheetah SDK &amp; NOR Flash Registers",
                "10-Pin Total Phase SPI Ribbon Header",
            ),
            TargetKind::Renesas => (
                "Renesas Board",
                false,
                "SCIF / UART Telemetry",
                "10-Pin Renesas SCIF / Debug Header",
            ),
        };
        let accent = target_accent(kind);

        let content = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .margin_top(16)
            .margin_bottom(24)
            .margin_start(22)
            .margin_end(22)
            .build();

        let selected_slot = Rc::new(Cell::new(0usize));
        let current_device_id = Rc::new(RefCell::new(String::new()));
        let last_devices: Rc<RefCell<Vec<TargetSnapshot>>> = Rc::new(RefCell::new(Vec::new()));

        // === Single Unified Top Header (No separate channel card, no nested KPI boxes!) ===
        let top_card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .build();
        top_card.add_css_class("card");
        top_card.add_css_class("sigprobe-card");

        // Row 1: Title + adapter + linked channel switcher + discreet Rename Alias popover + State badge
        let hdr_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();

        let title_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        let title_lbl = gtk4::Label::builder().label(title).xalign(0.0).build();
        title_lbl.add_css_class("title-2");
        let adapter_lbl = gtk4::Label::builder()
            .label("None attached")
            .xalign(0.0)
            .build();
        adapter_lbl.add_css_class("caption");
        adapter_lbl.add_css_class("monospace");
        adapter_lbl.add_css_class("dim-label");
        title_col.append(&title_lbl);
        title_col.append(&adapter_lbl);

        // Native `.linked` segmented channel switcher (hidden when only 1 device slot)
        let slot_linked_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .valign(gtk4::Align::Center)
            .visible(false)
            .build();
        slot_linked_box.add_css_class("linked");

        // Discreet Rename Bay Alias Popover (no permanent bulky input box!)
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
            .build();
        alias_btn.add_css_class("flat");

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

        hdr_row.append(&title_col);
        hdr_row.append(&slot_linked_box);
        hdr_row.append(&alias_btn);
        hdr_row.append(&state_badge);

        // Row 2: Hairline-separated horizontal metrics strip
        let (metric_strip, metrics) = make_metric_strip(&[
            ("Signal", "0%"),
            ("Target Rail", "—"),
            ("Max Clean Clock", "—"),
            ("BER · Latency", "—"),
            ("Flaps · Uptime", "0 (0s)"),
        ]);
        let kpi_signal = metrics[0].clone();
        let kpi_rail = metrics[1].clone();
        let kpi_clock = metrics[2].clone();
        let kpi_ber_lat = metrics[3].clone();
        let kpi_flaps = metrics[4].clone();

        // Row 3: Compact Hardware Parameters + Sub-View StackSwitcher on the right!
        let inner_stack = gtk4::Stack::builder()
            .transition_type(gtk4::StackTransitionType::Crossfade)
            .transition_duration(100)
            .build();

        let controls_and_tabs = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(12)
            .build();
        let param_row = build_param_controls_row(
            kind,
            Rc::clone(&config_state),
            Rc::clone(&on_config_changed),
        );
        param_row.set_hexpand(true);
        let tab_switcher = gtk4::StackSwitcher::builder()
            .stack(&inner_stack)
            .valign(gtk4::Align::Center)
            .build();
        controls_and_tabs.append(&param_row);
        controls_and_tabs.append(&tab_switcher);

        top_card.append(&hdr_row);
        top_card.append(&metric_strip);
        top_card.append(&controls_and_tabs);

        // =====================================================================
        // TAB 1: Telemetry, Protocol Info & Diagnostic Checks (Fits above fold!)
        // =====================================================================
        let tab_telemetry = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .build();

        let charts_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(has_sweep)
            .spacing(12)
            .build();
        let signal_chart = SignalChart::new("Signal Quality & Rail Scope", accent);
        charts_box.append(signal_chart.widget());

        let sweep_chart = if has_sweep {
            let sweep_title = match kind {
                TargetKind::Jtag => "TCK Frequency Sweep Pass Rate & Jitter",
                TargetKind::Cheetah => "SPI Bitrate Sweep Pass Rate & Jitter",
                TargetKind::Renesas => "Clock Sweep",
            };
            let sc = ClockSweepChart::new(sweep_title);
            charts_box.append(sc.widget());
            Some(sc)
        } else {
            None
        };

        // Side-by-side Checks (left) + Protocol Summary (right) on widescreen!
        let bottom_split = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(16)
            .build();

        let check_filter_mode = Rc::new(Cell::new(0u8));
        let check_filter_dd = gtk4::DropDown::from_strings(&["All", "Issues", "Passed"]);
        check_filter_dd.set_valign(gtk4::Align::Center);

        let checks_group = adw::PreferencesGroup::builder()
            .title("Diagnostic Checks")
            .header_suffix(&check_filter_dd)
            .hexpand(true)
            .build();
        let checks_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        checks_list.add_css_class("boxed-list");
        checks_group.add(&checks_list);

        let extra_group = adw::PreferencesGroup::builder()
            .title(extra_title)
            .hexpand(true)
            .build();
        let extra_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        extra_list.add_css_class("boxed-list");
        extra_group.add(&extra_list);

        bottom_split.append(&checks_group);
        bottom_split.append(&extra_group);

        tab_telemetry.append(&charts_box);
        tab_telemetry.append(&bottom_split);

        // =====================================================================
        // TAB 2: Physical IDC Pinout Header
        // =====================================================================
        let tab_pins = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .build();
        let pin_group = adw::PreferencesGroup::builder()
            .title(pin_title)
            .description("Physical 2-column IDC header view — Pin 1 marked in emerald")
            .build();
        let pin_matrix = PinMatrix::new();
        pin_group.add(pin_matrix.widget());
        tab_pins.append(&pin_group);

        // =====================================================================
        // TAB 3: Full-Width Interactive Hardware Console & Loopback Tools
        // =====================================================================
        let (workbench_widget, console_buffer) =
            build_interactive_workbench(kind, cmd_tx, Rc::clone(&selected_slot));

        inner_stack.add_titled(&tab_telemetry, Some("telemetry"), "Telemetry & Checks");
        inner_stack.add_titled(&tab_pins, Some("pinout"), "Pinout Header");
        inner_stack.add_titled(&workbench_widget, Some("console"), "Console & Tools");

        content.append(&top_card);
        content.append(&inner_stack);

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
            kind,
            root,
            selected_slot,
            slot_linked_box,
            last_slots_fp: Rc::new(RefCell::new(String::new())),
            current_device_id,
            alias_entry,
            title_lbl,
            state_badge,
            adapter_lbl,
            kpi_signal,
            kpi_rail,
            kpi_clock,
            kpi_ber_lat,
            kpi_flaps,
            signal_chart,
            sweep_chart,
            pin_group,
            pin_matrix,
            console_buffer,
            extra_group,
            extra_list,
            checks_list,
            check_filter_mode,
            last_extra_fp: Rc::new(RefCell::new(String::new())),
            last_checks_fp: Rc::new(RefCell::new(String::new())),
            last_devices,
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
        let prefix = if ok { "OK" } else { "ERR" };
        let ts = chrono::Utc::now().format("%H:%M:%S");
        let block = format!("[{ts} | {prefix}] {heading}\n{output}\n\n");
        let mut end = self.console_buffer.end_iter();
        self.console_buffer.insert(&mut end, &block);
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

        // Only show linked channel switcher when 2+ hardware devices of this type are connected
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
        if self.adapter_lbl.text() != snap.adapter_name {
            self.adapter_lbl.set_label(&snap.adapter_name);
        }

        self.kpi_signal
            .set_label(&format!("{}%", snap.metrics.signal_strength_pct));
        self.kpi_rail.set_label(
            &snap
                .metrics
                .vtarget_mv
                .map(|v| format!("{:.2} V", f64::from(v) / 1000.0))
                .unwrap_or_else(|| "—".into()),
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

        self.kpi_flaps.set_label(&format!(
            "{} ({}s)",
            snap.metrics.disconnect_flaps, snap.metrics.uptime_secs
        ));

        self.signal_chart
            .update(&snap.history_signal, &snap.history_voltage_mv);
        if let Some(sc) = &self.sweep_chart {
            sc.update(&snap.metrics.clock_sweep);
        }

        if self.kind == TargetKind::Jtag {
            let hdr_title = if snap.pins.len() == 20 {
                "20-Pin ARM JTAG IDC Header"
            } else {
                "10-Pin ARM Cortex / JTAG IDC Header"
            };
            if self.pin_group.title() != hdr_title {
                self.pin_group.set_title(hdr_title);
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
                        "Connect a probe and press Probe (Ctrl+R) or open the Console & Tools tab.",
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
                        let badge = if tap.status == "Valid TAP" {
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
                    make_badge("LOADED", "badge-ok")
                } else {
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
                    make_badge("OK", "badge-ok")
                } else {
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
                let escaped = snap
                    .renesas_family_hint
                    .as_deref()
                    .map(|s| gtk4::glib::markup_escape_text(s).to_string());
                self.extra_group.set_description(escaped.as_deref());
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
                        make_badge("CLEAN", "badge-ok")
                    } else {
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
            let dur = if check.duration_ms > 0 {
                format!(" · {} ms", check.duration_ms)
            } else {
                String::new()
            };
            let mut sub = format!(
                "{}{dur} · Measured: {} (expected: {})\n{}",
                check.category, check.measured, check.expected, check.detail
            );
            if let Some(rem) = &check.remediation {
                sub.push_str(&format!("\nFix: {rem}"));
            }

            let row = make_plain_row(&check.name, &sub);
            row.set_subtitle_lines(4);
            let badge = make_badge(check.status.label(), severity_css(check.status));
            badge.set_valign(gtk4::Align::Center);
            row.add_suffix(&badge);
            self.checks_list.append(&row);
        }
    }
}

fn build_param_controls_row(
    kind: TargetKind,
    config_state: Rc<RefCell<ProbeConfig>>,
    on_config_changed: Rc<dyn Fn(ProbeConfig)>,
) -> gtk4::Box {
    let row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();

    let cfg_init = config_state.borrow().clone();

    match kind {
        TargetKind::Jtag => {
            row.append(&dim_caption("Transport"));
            let tr_dd = gtk4::DropDown::from_strings(&["JTAG", "SWD"]);
            tr_dd.set_selected(if cfg_init.jtag_transport == JtagTransport::Swd {
                1
            } else {
                0
            });
            let c1 = Rc::clone(&config_state);
            let cb1 = Rc::clone(&on_config_changed);
            tr_dd.connect_selected_notify(move |d| {
                let mut cfg = c1.borrow_mut();
                cfg.jtag_transport = if d.selected() == 1 {
                    JtagTransport::Swd
                } else {
                    JtagTransport::Jtag
                };
                cb1(cfg.clone());
            });
            row.append(&tr_dd);

            row.append(&dim_caption("TCK"));
            let spd_dd =
                gtk4::DropDown::from_strings(&["100 kHz", "500 kHz", "1 MHz", "4 MHz", "12 MHz"]);
            let spd_idx = JTAG_SPEEDS_KHZ
                .iter()
                .position(|&s| s == cfg_init.jtag_tck_khz)
                .unwrap_or(2) as u32;
            spd_dd.set_selected(spd_idx);
            let c2 = Rc::clone(&config_state);
            let cb2 = Rc::clone(&on_config_changed);
            spd_dd.connect_selected_notify(move |d| {
                if let Some(&khz) = JTAG_SPEEDS_KHZ.get(d.selected() as usize) {
                    let mut cfg = c2.borrow_mut();
                    cfg.jtag_tck_khz = khz;
                    cb2(cfg.clone());
                }
            });
            row.append(&spd_dd);

            row.append(&dim_caption("Header"));
            let hdr_dd = gtk4::DropDown::from_strings(&["10-Pin Cortex", "20-Pin ARM"]);
            hdr_dd.set_selected(if cfg_init.jtag_header == JtagHeaderLayout::Arm20Pin {
                1
            } else {
                0
            });
            let c3 = Rc::clone(&config_state);
            let cb3 = Rc::clone(&on_config_changed);
            hdr_dd.connect_selected_notify(move |d| {
                let mut cfg = c3.borrow_mut();
                cfg.jtag_header = if d.selected() == 1 {
                    JtagHeaderLayout::Arm20Pin
                } else {
                    JtagHeaderLayout::Arm10Pin
                };
                cb3(cfg.clone());
            });
            row.append(&hdr_dd);
        }
        TargetKind::Cheetah => {
            row.append(&dim_caption("Max SPI"));
            let max_dd = gtk4::DropDown::from_strings(&["5 MHz", "10 MHz", "20 MHz", "40 MHz"]);
            let max_idx = CHEETAH_MAX_KHZ
                .iter()
                .position(|&s| s == cfg_init.cheetah_max_khz)
                .unwrap_or(3) as u32;
            max_dd.set_selected(max_idx);
            let c1 = Rc::clone(&config_state);
            let cb1 = Rc::clone(&on_config_changed);
            max_dd.connect_selected_notify(move |d| {
                if let Some(&khz) = CHEETAH_MAX_KHZ.get(d.selected() as usize) {
                    let mut cfg = c1.borrow_mut();
                    cfg.cheetah_max_khz = khz;
                    cb1(cfg.clone());
                }
            });
            row.append(&max_dd);

            row.append(&dim_caption("Mode"));
            let mode_dd = gtk4::DropDown::from_strings(&["Mode 0", "Mode 1", "Mode 2", "Mode 3"]);
            mode_dd.set_selected(u32::from(cfg_init.cheetah_spi_mode.min(3)));
            let c2 = Rc::clone(&config_state);
            let cb2 = Rc::clone(&on_config_changed);
            mode_dd.connect_selected_notify(move |d| {
                let mut cfg = c2.borrow_mut();
                cfg.cheetah_spi_mode = d.selected().min(3) as u8;
                cb2(cfg.clone());
            });
            row.append(&mode_dd);

            row.append(&dim_caption("Order"));
            let ord_dd = gtk4::DropDown::from_strings(&["MSB", "LSB"]);
            ord_dd.set_selected(if cfg_init.cheetah_bit_order == SpiBitOrder::LsbFirst {
                1
            } else {
                0
            });
            let c3 = Rc::clone(&config_state);
            let cb3 = Rc::clone(&on_config_changed);
            ord_dd.connect_selected_notify(move |d| {
                let mut cfg = c3.borrow_mut();
                cfg.cheetah_bit_order = if d.selected() == 1 {
                    SpiBitOrder::LsbFirst
                } else {
                    SpiBitOrder::MsbFirst
                };
                cb3(cfg.clone());
            });
            row.append(&ord_dd);

            row.append(&dim_caption("CS"));
            let ss_dd = gtk4::DropDown::from_strings(&["SS0#", "SS1#", "SS2#"]);
            ss_dd.set_selected(u32::from(cfg_init.cheetah_ss_line.min(2)));
            let c4 = Rc::clone(&config_state);
            let cb4 = Rc::clone(&on_config_changed);
            ss_dd.connect_selected_notify(move |d| {
                let mut cfg = c4.borrow_mut();
                cfg.cheetah_ss_line = d.selected().min(2) as u8;
                cb4(cfg.clone());
            });
            row.append(&ss_dd);

            row.append(&dim_caption("+5V"));
            let pwr_sw = gtk4::Switch::builder()
                .active(cfg_init.cheetah_target_power)
                .valign(gtk4::Align::Center)
                .build();
            let c5 = Rc::clone(&config_state);
            let cb5 = Rc::clone(&on_config_changed);
            pwr_sw.connect_active_notify(move |sw| {
                let mut cfg = c5.borrow_mut();
                cfg.cheetah_target_power = sw.is_active();
                cb5(cfg.clone());
            });
            row.append(&pwr_sw);
        }
        TargetKind::Renesas => {
            row.append(&dim_caption("Family"));
            let fam_labels: Vec<&str> = RenesasFamily::ALL.iter().map(|f| f.label()).collect();
            let fam_dd = gtk4::DropDown::from_strings(&fam_labels);
            let fam_idx = RenesasFamily::ALL
                .iter()
                .position(|&f| f == cfg_init.renesas_family)
                .unwrap_or(0) as u32;
            fam_dd.set_selected(fam_idx);
            let c1 = Rc::clone(&config_state);
            let cb1 = Rc::clone(&on_config_changed);
            fam_dd.connect_selected_notify(move |d| {
                if let Some(&fam) = RenesasFamily::ALL.get(d.selected() as usize) {
                    let mut cfg = c1.borrow_mut();
                    cfg.renesas_family = fam;
                    cb1(cfg.clone());
                }
            });
            row.append(&fam_dd);

            row.append(&dim_caption("SCIF Baud"));
            let baud_dd = gtk4::DropDown::from_strings(&[
                "9600", "38400", "57600", "115200", "230400", "460800", "921600",
            ]);
            let baud_idx = RENESAS_BAUDS
                .iter()
                .position(|&b| b == cfg_init.renesas_baud)
                .unwrap_or(3) as u32;
            baud_dd.set_selected(baud_idx);
            let c2 = Rc::clone(&config_state);
            let cb2 = Rc::clone(&on_config_changed);
            baud_dd.connect_selected_notify(move |d| {
                if let Some(&baud) = RENESAS_BAUDS.get(d.selected() as usize) {
                    let mut cfg = c2.borrow_mut();
                    cfg.renesas_baud = baud;
                    cb2(cfg.clone());
                }
            });
            row.append(&baud_dd);
        }
    }

    row
}

fn build_interactive_workbench(
    kind: TargetKind,
    cmd_tx: Sender<WorkerCommand>,
    selected_slot: Rc<Cell<usize>>,
) -> (gtk4::Box, gtk4::TextBuffer) {
    let card = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(12)
        .build();
    card.add_css_class("card");
    card.add_css_class("sigprobe-card");

    let (title, placeholder, default_val, presets): (&str, &str, &str, &[&str]) = match kind {
        TargetKind::Jtag => (
            "OpenOCD TCL Console",
            "OpenOCD TCL command (e.g. scan_chain, targets, adapter speed)",
            "scan_chain",
            &["scan_chain", "targets", "version", "reset halt"],
        ),
        TargetKind::Cheetah => (
            "SPI Hex Transceiver & Loopback",
            "Hex TX bytes (e.g. 9F 00 00 00 for JEDEC, 05 00 for SR1)",
            "9F 00 00 00",
            &["9F 00 00 00", "05 00", "35 00", "AB 00 00 00 00"],
        ),
        TargetKind::Renesas => (
            "Renesas SCIF Console & Line Control",
            "SCIF command (e.g. version, bdinfo, env, gpio)",
            "bdinfo",
            &["version", "bdinfo", "env", "gpio"],
        ),
    };

    let hdr = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();
    let title_lbl = gtk4::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .build();
    title_lbl.add_css_class("heading");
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

    let input_row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();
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

    let clear_btn = gtk4::Button::builder().label("Clear").build();
    clear_btn.add_css_class("flat");

    let console_view = gtk4::TextView::builder()
        .editable(false)
        .monospace(true)
        .wrap_mode(gtk4::WrapMode::WordChar)
        .top_margin(10)
        .bottom_margin(10)
        .left_margin(12)
        .right_margin(12)
        .build();
    console_view.add_css_class("console-view");
    let console_buffer = console_view.buffer();
    console_buffer.set_text("Ready — click a preset below or enter a command.\n");

    let buf_clear = console_buffer.clone();
    clear_btn.connect_clicked(move |_| buf_clear.set_text(""));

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

    input_row.append(&entry);
    input_row.append(&send_btn);
    input_row.append(&clear_btn);

    let chips_row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(6)
        .build();
    chips_row.append(&dim_caption("Quick commands:"));
    for &preset in presets {
        let chip = gtk4::Button::builder().label(preset).build();
        chip.add_css_class("flat");
        chip.add_css_class("monospace");
        let e = entry.clone();
        let d = Rc::clone(&dispatch);
        chip.connect_clicked(move |_| {
            e.set_text(preset);
            d();
        });
        chips_row.append(&chip);
    }

    let scroll = gtk4::ScrolledWindow::builder()
        .min_content_height(320)
        .vexpand(true)
        .child(&console_view)
        .build();

    card.append(&hdr);
    card.append(&input_row);
    card.append(&chips_row);
    card.append(&scroll);

    (card, console_buffer)
}

fn dim_caption(text: &str) -> gtk4::Label {
    let lbl = gtk4::Label::builder()
        .label(text)
        .valign(gtk4::Align::Center)
        .build();
    lbl.add_css_class("caption");
    lbl.add_css_class("dim-label");
    lbl
}

fn bit(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}
