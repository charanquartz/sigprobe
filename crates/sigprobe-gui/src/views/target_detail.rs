use crate::views::{clear_listbox, make_badge, set_badge_style, severity_css, state_css};
use crate::widgets::pin_matrix::PinMatrix;
use crate::widgets::signal_chart::{ClockSweepChart, SignalChart};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::model::{ProbeConfig, TargetKind, TargetSnapshot};
use std::cell::RefCell;
use std::rc::Rc;

const JTAG_SPEEDS_KHZ: &[u32] = &[100, 500, 1_000, 4_000, 12_000];
const CHEETAH_MAX_KHZ: &[u32] = &[5_000, 10_000, 20_000, 40_000];
const RENESAS_BAUDS: &[u32] = &[115_200, 230_400, 460_800, 921_600];

#[derive(Clone)]
pub struct TargetDetailPage {
    kind: TargetKind,
    root: gtk4::ScrolledWindow,
    state_badge: gtk4::Label,
    adapter_lbl: gtk4::Label,
    kpi_signal: gtk4::Label,
    kpi_rail: gtk4::Label,
    kpi_clock: gtk4::Label,
    kpi_flaps: gtk4::Label,
    signal_chart: SignalChart,
    sweep_chart: Option<ClockSweepChart>,
    pin_matrix: PinMatrix,
    extra_group: adw::PreferencesGroup,
    extra_list: gtk4::ListBox,
    checks_list: gtk4::ListBox,
    last_extra_fp: Rc<RefCell<String>>,
    last_checks_fp: Rc<RefCell<String>>,
}

impl TargetDetailPage {
    pub fn new(
        kind: TargetKind,
        config_state: Rc<RefCell<ProbeConfig>>,
        on_config_changed: Rc<dyn Fn(ProbeConfig)>,
    ) -> Self {
        let (title, subtitle, accent, has_sweep, extra_title, pin_title) = match kind {
            TargetKind::Jtag => (
                "JTAG / SWD Probe",
                "IEEE 1149.1 TAP chain, VTref rail, and TCK clock integrity",
                (0.21, 0.52, 0.89),
                true,
                "Detected TAP Chain (IDCODE)",
                "10-Pin ARM Cortex / JTAG IDC Header",
            ),
            TargetKind::Cheetah => (
                "Total Phase Cheetah SPI",
                "USB 2.0 High-Speed bus, SPI bitrate sweep, and Flash JEDEC probe",
                (0.18, 0.76, 0.49),
                true,
                "Cheetah Runtime SDK &amp; SPI Flash",
                "10-Pin Total Phase SPI Ribbon Header",
            ),
            TargetKind::Renesas => (
                "Renesas Target Board",
                "E1/E2/E2 Lite emulator, SCIF UART counters, and modem lines",
                (0.57, 0.25, 0.67),
                false,
                "SCIF / UART Telemetry",
                "10-Pin Renesas SCIF / Debug Header",
            ),
        };

        let content = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .margin_top(16)
            .margin_bottom(24)
            .margin_start(18)
            .margin_end(18)
            .build();

        let top_card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .build();
        top_card.add_css_class("card");
        top_card.add_css_class("sigprobe-card");

        let title_row = gtk4::Box::builder()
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
        let sub_lbl = gtk4::Label::builder().label(subtitle).xalign(0.0).build();
        sub_lbl.add_css_class("caption");
        sub_lbl.add_css_class("dim-label");
        let adapter_lbl = gtk4::Label::builder().label("—").xalign(0.0).build();
        adapter_lbl.add_css_class("monospace");
        adapter_lbl.add_css_class("caption");

        title_col.append(&title_lbl);
        title_col.append(&sub_lbl);
        title_col.append(&adapter_lbl);

        // Per-target interactive hardware parameter dropdown wired directly to ProbeConfig
        let param_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk4::Align::Center)
            .build();
        match kind {
            TargetKind::Jtag => {
                let lbl = gtk4::Label::builder().label("TCK:").build();
                lbl.add_css_class("caption");
                lbl.add_css_class("dim-label");
                let dd = gtk4::DropDown::from_strings(&[
                    "100 kHz", "500 kHz", "1 MHz", "4 MHz", "12 MHz",
                ]);
                dd.set_selected(2); // 1 MHz default
                let cfg_rc = Rc::clone(&config_state);
                let cb = Rc::clone(&on_config_changed);
                dd.connect_selected_notify(move |d| {
                    if let Some(&khz) = JTAG_SPEEDS_KHZ.get(d.selected() as usize) {
                        let mut cfg = cfg_rc.borrow_mut();
                        cfg.jtag_tck_khz = khz;
                        cb(cfg.clone());
                    }
                });
                param_box.append(&lbl);
                param_box.append(&dd);
            }
            TargetKind::Cheetah => {
                let lbl = gtk4::Label::builder().label("Max SPI:").build();
                lbl.add_css_class("caption");
                lbl.add_css_class("dim-label");
                let dd = gtk4::DropDown::from_strings(&["5 MHz", "10 MHz", "20 MHz", "40 MHz"]);
                dd.set_selected(3); // 40 MHz default
                let cfg_rc = Rc::clone(&config_state);
                let cb = Rc::clone(&on_config_changed);
                dd.connect_selected_notify(move |d| {
                    if let Some(&khz) = CHEETAH_MAX_KHZ.get(d.selected() as usize) {
                        let mut cfg = cfg_rc.borrow_mut();
                        cfg.cheetah_max_khz = khz;
                        cb(cfg.clone());
                    }
                });
                param_box.append(&lbl);
                param_box.append(&dd);
            }
            TargetKind::Renesas => {
                let lbl = gtk4::Label::builder().label("SCIF Baud:").build();
                lbl.add_css_class("caption");
                lbl.add_css_class("dim-label");
                let dd = gtk4::DropDown::from_strings(&["115200", "230400", "460800", "921600"]);
                dd.set_selected(0); // 115200 default
                let cfg_rc = Rc::clone(&config_state);
                let cb = Rc::clone(&on_config_changed);
                dd.connect_selected_notify(move |d| {
                    if let Some(&baud) = RENESAS_BAUDS.get(d.selected() as usize) {
                        let mut cfg = cfg_rc.borrow_mut();
                        cfg.renesas_baud = baud;
                        cb(cfg.clone());
                    }
                });
                param_box.append(&lbl);
                param_box.append(&dd);
            }
        }

        let state_badge = make_badge("Disconnected", "badge-err");
        state_badge.set_valign(gtk4::Align::Center);
        param_box.append(&state_badge);

        title_row.append(&title_col);
        title_row.append(&param_box);

        let kpi_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(true)
            .spacing(10)
            .build();
        let (k1, kpi_signal) = make_kpi_tile("Signal Score", "0%");
        let (k2, kpi_rail) = make_kpi_tile("Target Rail", "—");
        let (k3, kpi_clock) = make_kpi_tile("Max Clean Clock", "—");
        let (k4, kpi_flaps) = make_kpi_tile("Flaps / Uptime", "0");
        kpi_row.append(&k1);
        kpi_row.append(&k2);
        kpi_row.append(&k3);
        kpi_row.append(&k4);

        top_card.append(&title_row);
        top_card.append(&kpi_row);

        let charts_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(has_sweep)
            .spacing(12)
            .build();
        let signal_chart = SignalChart::new("Signal Quality History (%)", accent);
        charts_box.append(signal_chart.widget());

        let sweep_chart = if has_sweep {
            let sweep_title = match kind {
                TargetKind::Jtag => "TCK Frequency Sweep Pass Rate",
                TargetKind::Cheetah => "SPI Bitrate Sweep Pass Rate",
                TargetKind::Renesas => "Clock Sweep",
            };
            let sc = ClockSweepChart::new(sweep_title);
            charts_box.append(sc.widget());
            Some(sc)
        } else {
            None
        };

        let pin_group = adw::PreferencesGroup::builder()
            .title(pin_title)
            .description("Odd pins left, even pins right (Pin 1 marked)")
            .build();
        let pin_matrix = PinMatrix::new();
        pin_group.add(pin_matrix.widget());

        let extra_group = adw::PreferencesGroup::builder().title(extra_title).build();
        let extra_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        extra_list.add_css_class("boxed-list");
        extra_group.add(&extra_list);

        let checks_group = adw::PreferencesGroup::builder()
            .title("Diagnostic Checks")
            .build();
        let checks_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        checks_list.add_css_class("boxed-list");
        checks_group.add(&checks_list);

        content.append(&top_card);
        content.append(&charts_box);
        content.append(&pin_group);
        content.append(&extra_group);
        content.append(&checks_group);

        let clamp = adw::Clamp::builder()
            .maximum_size(1140)
            .child(&content)
            .build();

        let root = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&clamp)
            .build();

        Self {
            kind,
            root,
            state_badge,
            adapter_lbl,
            kpi_signal,
            kpi_rail,
            kpi_clock,
            kpi_flaps,
            signal_chart,
            sweep_chart,
            pin_matrix,
            extra_group,
            extra_list,
            checks_list,
            last_extra_fp: Rc::new(RefCell::new(String::new())),
            last_checks_fp: Rc::new(RefCell::new(String::new())),
        }
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    pub fn update(&self, snap: &TargetSnapshot) {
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
        self.kpi_flaps.set_label(&format!(
            "{}  ({}s)",
            snap.metrics.disconnect_flaps, snap.metrics.uptime_secs
        ));

        self.signal_chart
            .update(&snap.history_signal, &snap.history_voltage_mv);
        if let Some(sc) = &self.sweep_chart {
            sc.update(&snap.metrics.clock_sweep);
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
                "{:?}|{:?}",
                snap.cheetah_driver_loaded, snap.cheetah_flash_jedec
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
                    let row = adw::ActionRow::builder()
                        .title("No TAPs detected")
                        .subtitle("Connect a probe and press Ctrl+R to run an OpenOCD scan chain.")
                        .use_markup(false)
                        .build();
                    self.extra_list.append(&row);
                } else {
                    for tap in &snap.jtag_taps {
                        let row = adw::ActionRow::builder()
                            .title(format!(
                                "TAP #{}: 0x{:08X} — {}",
                                tap.index, tap.idcode, tap.manufacturer
                            ))
                            .subtitle(format!(
                                "Part 0x{:04X} · Rev {} · IR {} bits · {}",
                                tap.part_number, tap.version, tap.ir_length, tap.status
                            ))
                            .use_markup(false)
                            .build();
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
                let drv_row = adw::ActionRow::builder()
                    .title("Total Phase cheetah.so")
                    .subtitle(if snap.cheetah_driver_loaded == Some(true) {
                        "Loaded dynamically — active SPI clock sweep available"
                    } else {
                        "Not found — running in Linux sysfs USB-only mode"
                    })
                    .use_markup(false)
                    .build();
                let drv_badge = if snap.cheetah_driver_loaded == Some(true) {
                    make_badge("LOADED", "badge-ok")
                } else {
                    make_badge("SYSFS", "badge-info")
                };
                drv_badge.set_valign(gtk4::Align::Center);
                drv_row.add_suffix(&drv_badge);
                self.extra_list.append(&drv_row);

                let jedec_row = adw::ActionRow::builder()
                    .title("SPI Flash JEDEC ID (0x9F)")
                    .subtitle(
                        snap.cheetah_flash_jedec
                            .as_deref()
                            .unwrap_or("No SPI Flash response"),
                    )
                    .use_markup(false)
                    .build();
                let jedec_badge = if snap.cheetah_flash_jedec.is_some() {
                    make_badge("OK", "badge-ok")
                } else {
                    make_badge("NONE", "badge-neutral")
                };
                jedec_badge.set_valign(gtk4::Align::Center);
                jedec_row.add_suffix(&jedec_badge);
                self.extra_list.append(&jedec_row);
            }
            TargetKind::Renesas => {
                let escaped = snap
                    .renesas_family_hint
                    .as_deref()
                    .map(|s| gtk4::glib::markup_escape_text(s).to_string());
                self.extra_group.set_description(escaped.as_deref());
                if let Some(u) = &snap.uart {
                    let port_row = adw::ActionRow::builder()
                        .title(format!("{} @ {} baud", u.port, u.baud_rate))
                        .subtitle(format!(
                            "RX {} B · TX {} B · Access: {}",
                            u.rx_bytes,
                            u.tx_bytes,
                            if u.accessible { "RW" } else { "Denied" }
                        ))
                        .use_markup(false)
                        .build();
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
                    let modem_row = adw::ActionRow::builder()
                        .title("Modem Control Lines (TIOCMGET)")
                        .subtitle(&modem_text)
                        .use_markup(false)
                        .build();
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
                    let err_row = adw::ActionRow::builder()
                        .title("UART Hardware Counters (TIOCGICOUNT)")
                        .subtitle(&err_sub)
                        .use_markup(false)
                        .build();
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
                        let ban_row = adw::ActionRow::builder()
                            .title("Console RX Preview")
                            .subtitle(banner)
                            .use_markup(false)
                            .build();
                        self.extra_list.append(&ban_row);
                    }
                } else {
                    let row = adw::ActionRow::builder()
                        .title("No serial port active")
                        .subtitle("Connect a Renesas SCIF USB-UART bridge (/dev/ttyUSB* or /dev/ttyACM*).")
                        .use_markup(false)
                        .build();
                    self.extra_list.append(&row);
                }
            }
        }
    }

    fn update_checks_section(&self, snap: &TargetSnapshot) {
        let fp: String = snap
            .checks
            .iter()
            .map(|c| format!("{}:{:?}:{}:{}", c.id, c.status, c.measured, c.detail))
            .collect::<Vec<_>>()
            .join("|");
        if *self.last_checks_fp.borrow() == fp {
            return;
        }
        *self.last_checks_fp.borrow_mut() = fp;

        clear_listbox(&self.checks_list);
        for check in &snap.checks {
            let mut sub = format!(
                "{} · Measured: {} (expected: {})\n{}",
                check.category, check.measured, check.expected, check.detail
            );
            if let Some(rem) = &check.remediation {
                sub.push_str(&format!("\nRemediation: {rem}"));
            }

            let row = adw::ActionRow::builder()
                .title(&check.name)
                .subtitle(&sub)
                .subtitle_lines(4)
                .use_markup(false)
                .build();

            let badge = make_badge(check.status.label(), severity_css(check.status));
            badge.set_valign(gtk4::Align::Center);
            row.add_suffix(&badge);
            self.checks_list.append(&row);
        }
    }
}

fn make_kpi_tile(label: &str, value: &str) -> (gtk4::Box, gtk4::Label) {
    let tile = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(2)
        .build();
    tile.add_css_class("kpi-box");

    let cap = gtk4::Label::builder().label(label).xalign(0.0).build();
    cap.add_css_class("caption");
    cap.add_css_class("dim-label");

    let val = gtk4::Label::builder().label(value).xalign(0.0).build();
    val.add_css_class("title-3");
    val.add_css_class("monospace");
    val.add_css_class("numeric");

    tile.append(&cap);
    tile.append(&val);
    (tile, val)
}

fn bit(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}
