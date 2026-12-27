use crate::app::WorkerCommand;
use crate::views::{
    clear_listbox, make_badge, make_metric_strip, make_plain_row, make_section_header,
    make_status_dot, set_badge_style, set_dot_style, set_value_tone, state_css, state_dot_css,
    target_accent, target_icon, target_value_tone,
};
use crate::widgets::signal_chart::MiniSparkline;
use gtk4::gdk;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::model::{
    BenchSnapshot, CustomUsbRule, FaultProfile, TargetKind, TargetSnapshot,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::Sender;

#[derive(Clone)]
struct FleetCardWidgets {
    device_id: String,
    kind: TargetKind,
    slot_index: usize,
    dot: gtk4::Box,
    title_lbl: gtk4::Label,
    state_badge: gtk4::Label,
    adapter_lbl: gtk4::Label,
    signal_lbl: gtk4::Label,
    sparkline: MiniSparkline,
    rail_val: gtk4::Label,
    clock_val: gtk4::Label,
    flaps_val: gtk4::Label,
    counts_lbl: gtk4::Label,
}

#[derive(Clone)]
pub struct OverviewPage {
    root: gtk4::ScrolledWindow,
    notice_strip: gtk4::Box,
    kpi_health: gtk4::Label,
    kpi_connected: gtk4::Label,
    kpi_faults: gtk4::Label,
    kpi_flaps: gtk4::Label,
    kpi_poll: gtk4::Label,
    fleet_flow: gtk4::FlowBox,
    fleet_count_lbl: gtk4::Label,
    fleet_cards: Rc<RefCell<Vec<FleetCardWidgets>>>,
    fleet_fp: Rc<RefCell<String>>,
    host_row: adw::ActionRow,
    openocd_row: adw::ActionRow,
    openocd_badge: gtk4::Label,
    groups_row: adw::ActionRow,
    groups_badge: gtk4::Label,
    usb_list: gtk4::ListBox,
    usb_search_text: Rc<RefCell<String>>,
    show_root_hubs: Rc<Cell<bool>>,
    last_usb_fp: Rc<RefCell<String>>,
    last_snap: Rc<RefCell<Option<BenchSnapshot>>>,
    on_inspect_device: Rc<dyn Fn(TargetKind, usize)>,
    cmd_tx: Sender<WorkerCommand>,
    on_toast: Rc<dyn Fn(&str)>,
}

impl OverviewPage {
    pub fn new(
        cmd_tx: Sender<WorkerCommand>,
        on_inspect_device: Rc<dyn Fn(TargetKind, usize)>,
        on_launch_fleet_demo: Rc<dyn Fn()>,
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

        // Sleek single-line recessed notice strip (replaces chunky AdwBanner)
        let notice_strip = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .visible(false)
            .build();
        notice_strip.add_css_class("notice-strip");
        let notice_dot = make_status_dot("dot-info");
        let notice_lbl = gtk4::Label::builder()
            .label("No physical JTAG, Cheetah SPI, or Renesas boards attached on USB.")
            .xalign(0.0)
            .hexpand(true)
            .build();
        notice_lbl.add_css_class("caption");
        let demo_btn = gtk4::Button::builder()
            .label("Launch 6-Board Simulator")
            .build();
        demo_btn.add_css_class("btn-probe");
        let demo_cb = Rc::clone(&on_launch_fleet_demo);
        demo_btn.connect_clicked(move |_| demo_cb());
        notice_strip.append(&notice_dot);
        notice_strip.append(&notice_lbl);
        notice_strip.append(&demo_btn);

        // Unified 5-cell Telemetry Strip
        let (kpi_strip, kpi_vals) = make_metric_strip(&[
            ("FLEET HEALTH", "0%"),
            ("CONNECTED", "0 / 3"),
            ("CHECKS", "0 fail · 0 warn"),
            ("FLAPS", "0"),
            ("POLL LATENCY", "—"),
        ]);
        let kpi_health = kpi_vals[0].clone();
        let kpi_connected = kpi_vals[1].clone();
        let kpi_faults = kpi_vals[2].clone();
        let kpi_flaps = kpi_vals[3].clone();
        let kpi_poll = kpi_vals[4].clone();

        // Hardware Channels Section Header + FlowBox
        let fleet_count_lbl = gtk4::Label::builder()
            .label("1 JTAG · 1 Cheetah · 1 Renesas")
            .build();
        fleet_count_lbl.add_css_class("caption");
        fleet_count_lbl.add_css_class("monospace");
        fleet_count_lbl.add_css_class("dim-label");
        let fleet_hdr = make_section_header("HARDWARE CHANNELS", Some(&fleet_count_lbl));

        let fleet_flow = gtk4::FlowBox::builder()
            .homogeneous(true)
            .min_children_per_line(1)
            .max_children_per_line(3)
            .row_spacing(12)
            .column_spacing(12)
            .selection_mode(gtk4::SelectionMode::None)
            .build();

        // Host Environment Section
        let env_hdr = make_section_header("HOST ENVIRONMENT", None::<&gtk4::Widget>);
        let env_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        env_list.add_css_class("boxed-list");

        let host_row = make_plain_row("Host & Kernel", "");
        let host_badge = make_badge("LINUX", "badge-info");
        host_badge.set_valign(gtk4::Align::Center);
        host_row.add_suffix(&host_badge);

        let openocd_row = make_plain_row("OpenOCD Backend", "");
        let openocd_badge = make_badge("CHECKING", "badge-neutral");
        openocd_badge.set_valign(gtk4::Align::Center);
        openocd_row.add_suffix(&openocd_badge);

        let groups_row = make_plain_row("Device Access Groups", "");
        let groups_badge = make_badge("CHECKING", "badge-neutral");
        groups_badge.set_valign(gtk4::Align::Center);
        groups_row.add_suffix(&groups_badge);

        env_list.append(&host_row);
        env_list.append(&openocd_row);
        env_list.append(&groups_row);

        // USB Bus Inspector Section
        let show_root_hubs = Rc::new(Cell::new(false));
        let usb_search_text = Rc::new(RefCell::new(String::new()));
        let last_usb_fp = Rc::new(RefCell::new("__init__".to_string()));
        let last_snap: Rc<RefCell<Option<BenchSnapshot>>> = Rc::new(RefCell::new(None));

        let usb_controls = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .valign(gtk4::Align::Center)
            .build();
        let usb_search = gtk4::SearchEntry::builder()
            .placeholder_text("Filter VID:PID, driver, device…")
            .width_chars(26)
            .build();
        let hub_lbl = gtk4::Label::builder().label("Root hubs").build();
        hub_lbl.add_css_class("caption");
        hub_lbl.add_css_class("dim-label");
        let hub_switch = gtk4::Switch::builder()
            .active(false)
            .valign(gtk4::Align::Center)
            .build();
        usb_controls.append(&usb_search);
        usb_controls.append(&hub_lbl);
        usb_controls.append(&hub_switch);

        let usb_hdr = make_section_header("USB BUS INSPECTOR (/sys/bus/usb)", Some(&usb_controls));
        let usb_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        usb_list.add_css_class("boxed-list");

        content.append(&notice_strip);
        content.append(&kpi_strip);
        content.append(&fleet_hdr);
        content.append(&fleet_flow);
        content.append(&env_hdr);
        content.append(&env_list);
        content.append(&usb_hdr);
        content.append(&usb_list);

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
            notice_strip,
            kpi_health,
            kpi_connected,
            kpi_faults,
            kpi_flaps,
            kpi_poll,
            fleet_flow,
            fleet_count_lbl,
            fleet_cards: Rc::new(RefCell::new(Vec::new())),
            fleet_fp: Rc::new(RefCell::new(String::new())),
            host_row,
            openocd_row,
            openocd_badge,
            groups_row,
            groups_badge,
            usb_list,
            usb_search_text,
            show_root_hubs,
            last_usb_fp,
            last_snap,
            on_inspect_device,
            cmd_tx,
            on_toast,
        };

        let p_toggle = page.clone();
        hub_switch.connect_active_notify(move |sw| {
            p_toggle.show_root_hubs.set(sw.is_active());
            p_toggle.last_usb_fp.borrow_mut().clear();
            if let Some(snap) = p_toggle.last_snap.borrow().as_ref() {
                p_toggle.render_usb_list(snap);
            }
        });

        let p_search = page.clone();
        usb_search.connect_search_changed(move |entry| {
            *p_search.usb_search_text.borrow_mut() = entry.text().to_string().to_ascii_lowercase();
            p_search.last_usb_fp.borrow_mut().clear();
            if let Some(snap) = p_search.last_snap.borrow().as_ref() {
                p_search.render_usb_list(snap);
            }
        });

        page
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    pub fn update(&self, snap: &BenchSnapshot) {
        let connected = snap.connected_count();
        let total = snap.devices.len();
        let (fails, warns) = snap.total_faults();

        let health = snap.overall_health_pct();
        let flaps = snap.total_flaps();

        self.kpi_health.set_label(&format!("{health}%"));
        set_value_tone(
            &self.kpi_health,
            if connected == 0 {
                "val-muted"
            } else if health >= 75 {
                "val-ok"
            } else if health >= 45 {
                "val-warn"
            } else {
                "val-err"
            },
        );

        self.kpi_connected
            .set_label(&format!("{connected} / {total} active"));
        set_value_tone(
            &self.kpi_connected,
            if connected > 0 {
                "val-cyan"
            } else {
                "val-muted"
            },
        );

        self.kpi_faults
            .set_label(&format!("{fails} fail · {warns} warn"));
        set_value_tone(
            &self.kpi_faults,
            if fails > 0 {
                "val-err"
            } else if warns > 0 {
                "val-warn"
            } else {
                "val-ok"
            },
        );

        self.kpi_flaps.set_label(&flaps.to_string());
        set_value_tone(
            &self.kpi_flaps,
            if flaps == 0 { "val-ok" } else { "val-warn" },
        );

        self.kpi_poll
            .set_label(&format!("{} ms", snap.poll_duration_ms));
        set_value_tone(&self.kpi_poll, "val-cyan");

        self.fleet_count_lbl.set_label(&format!(
            "{} JTAG · {} Cheetah · {} Renesas",
            snap.devices_of(TargetKind::Jtag).len(),
            snap.devices_of(TargetKind::Cheetah).len(),
            snap.devices_of(TargetKind::Renesas).len(),
        ));

        self.notice_strip
            .set_visible(snap.mode == FaultProfile::LiveHardware && connected == 0);

        self.sync_fleet_cards(snap);

        self.host_row
            .set_subtitle(&format!("{} — Linux {}", snap.hostname, snap.kernel));
        if let Some(ver) = snap.openocd_version.as_deref() {
            self.openocd_row.set_subtitle(ver);
            set_badge_style(&self.openocd_badge, "READY", "badge-ok");
        } else {
            self.openocd_row.set_subtitle("Not installed");
            set_badge_style(&self.openocd_badge, "MISSING", "badge-warn");
        }
        self.groups_row.set_subtitle(&format!(
            "plugdev: {}  ·  dialout: {}",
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
        } else if !snap.user_in_dialout && snap.user_in_plugdev {
            set_badge_style(&self.groups_badge, "ADD DIALOUT", "badge-warn");
        } else {
            set_badge_style(&self.groups_badge, "PERMISSIONS", "badge-warn");
        }

        self.render_usb_list(snap);
        *self.last_snap.borrow_mut() = Some(snap.clone());
    }

    fn sync_fleet_cards(&self, snap: &BenchSnapshot) {
        let structural_fp: String = snap
            .devices
            .iter()
            .map(|d| format!("{}:{:?}:{}", d.device_id, d.kind, d.slot_index))
            .collect::<Vec<_>>()
            .join("|");

        if *self.fleet_fp.borrow() != structural_fp {
            *self.fleet_fp.borrow_mut() = structural_fp;
            while let Some(child) = self.fleet_flow.first_child() {
                self.fleet_flow.remove(&child);
            }
            let mut new_cards = Vec::with_capacity(snap.devices.len());
            for dev in &snap.devices {
                let (widget, card) = build_fleet_card(dev, Rc::clone(&self.on_inspect_device));
                self.fleet_flow.insert(&widget, -1);
                new_cards.push(card);
            }
            *self.fleet_cards.borrow_mut() = new_cards;
        }

        let cards = self.fleet_cards.borrow();
        for (card, dev) in cards.iter().zip(snap.devices.iter()) {
            let _ = (&card.device_id, card.kind, card.slot_index);
            update_fleet_card(card, dev);
        }
    }

    fn render_usb_list(&self, snap: &BenchSnapshot) {
        let include_hubs = self.show_root_hubs.get();
        let query = self.usb_search_text.borrow().clone();

        let filtered: Vec<_> = snap
            .all_usb_devices
            .iter()
            .filter(|d| include_hubs || !d.is_root_hub)
            .filter(|d| {
                if query.is_empty() {
                    return true;
                }
                d.probe_label.to_ascii_lowercase().contains(&query)
                    || d.vid_pid().contains(&query)
                    || d.product.to_ascii_lowercase().contains(&query)
                    || d.manufacturer.to_ascii_lowercase().contains(&query)
                    || d.driver
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&query)
            })
            .collect();

        let fp: String = filtered
            .iter()
            .map(|d| {
                format!(
                    "{}:{}:{}:{:?}:{}:{}",
                    d.dev_node,
                    d.vid_pid(),
                    d.speed_mbps.unwrap_or(0),
                    d.matched_target,
                    d.accessible(),
                    d.tty_nodes.join(",")
                )
            })
            .collect::<Vec<_>>()
            .join("|");

        if *self.last_usb_fp.borrow() == fp {
            return;
        }
        *self.last_usb_fp.borrow_mut() = fp;

        clear_listbox(&self.usb_list);
        if filtered.is_empty() {
            let empty = make_plain_row(
                "No matching USB devices",
                "Adjust the search filter or toggle 'Root hubs'.",
            );
            self.usb_list.append(&empty);
            return;
        }

        for dev in filtered {
            let mut sub = format!(
                "{} · {} Mbps · {} mA · driver: {} · rw: {}/{}",
                dev.dev_node,
                dev.speed_mbps.unwrap_or(0),
                dev.max_power_ma.unwrap_or(0),
                dev.driver.as_deref().unwrap_or("usbfs"),
                if dev.readable { "r" } else { "-" },
                if dev.writable { "w" } else { "-" },
            );
            if !dev.serial.is_empty() {
                sub.push_str(&format!(" · S/N: {}", dev.serial));
            }
            if !dev.tty_nodes.is_empty() {
                sub.push_str(&format!(" · tty: {}", dev.tty_nodes.join(", ")));
            }

            let row = make_plain_row(&format!("{} ({})", dev.probe_label, dev.vid_pid()), &sub);

            let suffix_box = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(6)
                .valign(gtk4::Align::Center)
                .build();

            if dev.matched_target.is_none() && !dev.is_root_hub {
                let vid = dev.vid;
                let pid = dev.pid;
                let lbl_name = if dev.product.is_empty() {
                    dev.probe_label.clone()
                } else {
                    dev.product.clone()
                };
                let pop_box = gtk4::Box::builder()
                    .orientation(gtk4::Orientation::Vertical)
                    .spacing(3)
                    .margin_top(4)
                    .margin_bottom(4)
                    .margin_start(4)
                    .margin_end(4)
                    .build();
                let pop = gtk4::Popover::builder().child(&pop_box).build();

                for (kind, text) in [
                    (TargetKind::Jtag, "Map as JTAG / SWD Probe"),
                    (TargetKind::Cheetah, "Map as Cheetah SPI"),
                    (TargetKind::Renesas, "Map as Renesas Board"),
                ] {
                    let b = gtk4::Button::builder().label(text).build();
                    b.add_css_class("flat");
                    let tx = self.cmd_tx.clone();
                    let toast = Rc::clone(&self.on_toast);
                    let name_c = lbl_name.clone();
                    let p_close = pop.clone();
                    b.connect_clicked(move |_| {
                        p_close.popdown();
                        let _ = tx.send(WorkerCommand::AddCustomUsbRule(CustomUsbRule {
                            vid,
                            pid: Some(pid),
                            target: kind,
                            label: name_c.clone(),
                        }));
                        toast(&format!(
                            "Mapped {:04x}:{:04x} -> {}",
                            vid,
                            pid,
                            kind.short_name()
                        ));
                    });
                    pop_box.append(&b);
                }

                let map_btn = gtk4::MenuButton::builder()
                    .icon_name("list-add-symbolic")
                    .popover(&pop)
                    .tooltip_text("Map this USB VID:PID as a custom hardware rule")
                    .build();
                map_btn.add_css_class("flat");
                suffix_box.append(&map_btn);
            }

            let badge = match dev.matched_target {
                Some(k) => make_badge(k.short_name(), "badge-ok"),
                None if dev.is_root_hub => make_badge("HUB", "badge-neutral"),
                None => make_badge("USB", "badge-neutral"),
            };
            suffix_box.append(&badge);
            row.add_suffix(&suffix_box);
            self.usb_list.append(&row);
        }
    }
}

fn make_spec_cell(caption: &str) -> (gtk4::Box, gtk4::Label) {
    let cell = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(1)
        .hexpand(true)
        .build();
    let k = gtk4::Label::builder().label(caption).xalign(0.0).build();
    k.add_css_class("spec-k");
    let v = gtk4::Label::builder()
        .label("—")
        .xalign(0.0)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .build();
    v.add_css_class("spec-v");
    v.add_css_class("numeric");
    cell.append(&k);
    cell.append(&v);
    (cell, v)
}

fn build_fleet_card(
    snap: &TargetSnapshot,
    on_inspect: Rc<dyn Fn(TargetKind, usize)>,
) -> (gtk4::Box, FleetCardWidgets) {
    let card = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .build();
    card.add_css_class("channel-card");
    if let Some(ptr) = gdk::Cursor::from_name("pointer", None) {
        card.set_cursor(Some(&ptr));
    }

    // Clicking anywhere on the card inspects that hardware slot
    let click = gtk4::GestureClick::new();
    let k_click = snap.kind;
    let slot_click = snap.slot_index;
    let cb_click = Rc::clone(&on_inspect);
    click.connect_released(move |_, _, _, _| cb_click(k_click, slot_click));
    card.add_controller(click);

    // Row 1: Tightly aligned [dot] [icon] [Title / Adapter] ... [Signal %] [State]
    let header = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();

    let dot = make_status_dot(state_dot_css(snap.state));
    let icon = gtk4::Image::builder()
        .icon_name(target_icon(snap.kind))
        .pixel_size(15)
        .valign(gtk4::Align::Center)
        .build();
    icon.add_css_class("dim-label");

    let title_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(1)
        .hexpand(true)
        .build();
    let title_lbl = gtk4::Label::builder()
        .label(snap.display_label())
        .xalign(0.0)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .build();
    title_lbl.add_css_class("heading");

    let adapter_lbl = gtk4::Label::builder()
        .label(&snap.adapter_name)
        .xalign(0.0)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .build();
    adapter_lbl.add_css_class("caption");
    adapter_lbl.add_css_class("dim-label");
    adapter_lbl.add_css_class("monospace");
    title_box.append(&title_lbl);
    title_box.append(&adapter_lbl);

    let signal_lbl = gtk4::Label::builder()
        .label("—")
        .valign(gtk4::Align::Center)
        .build();
    signal_lbl.add_css_class("title-4");
    signal_lbl.add_css_class("numeric");
    signal_lbl.add_css_class("monospace");

    let state_badge = make_badge(snap.state.label(), state_css(snap.state));
    state_badge.set_valign(gtk4::Align::Center);

    header.append(&dot);
    header.append(&icon);
    header.append(&title_box);
    header.append(&signal_lbl);
    header.append(&state_badge);

    // Row 2: Recessed precision mini-oscilloscope (visible when device is present)
    let sparkline = MiniSparkline::new(target_accent(snap.kind));
    sparkline.widget().set_visible(snap.state.is_present());

    // Row 3: Hairline-divided 3-column tabular spec strip
    let specs_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(10)
        .build();
    specs_box.add_css_class("card-specs");

    let (rail_cell, rail_val) = make_spec_cell("RAIL");
    let sep1 = gtk4::Separator::new(gtk4::Orientation::Vertical);
    let (clock_cell, clock_val) = make_spec_cell("CLOCK");
    let sep2 = gtk4::Separator::new(gtk4::Orientation::Vertical);
    let (flaps_cell, flaps_val) = make_spec_cell("FLAPS");

    specs_box.append(&rail_cell);
    specs_box.append(&sep1);
    specs_box.append(&clock_cell);
    specs_box.append(&sep2);
    specs_box.append(&flaps_cell);

    // Row 4: Check counts + subtle Inspect affordance
    let footer = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();
    let counts_lbl = gtk4::Label::builder()
        .label("0 pass · 0 warn · 0 fail")
        .xalign(0.0)
        .hexpand(true)
        .build();
    counts_lbl.add_css_class("caption");
    counts_lbl.add_css_class("monospace");

    let open_lbl = gtk4::Label::builder().label("Inspect ›").build();
    open_lbl.add_css_class("caption");
    open_lbl.add_css_class("dim-label");

    footer.append(&counts_lbl);
    footer.append(&open_lbl);

    card.append(&header);
    card.append(sparkline.widget());
    card.append(&specs_box);
    card.append(&footer);

    (
        card,
        FleetCardWidgets {
            device_id: snap.device_id.clone(),
            kind: snap.kind,
            slot_index: snap.slot_index,
            dot,
            title_lbl,
            state_badge,
            adapter_lbl,
            signal_lbl,
            sparkline,
            rail_val,
            clock_val,
            flaps_val,
            counts_lbl,
        },
    )
}

fn update_fleet_card(card: &FleetCardWidgets, snap: &TargetSnapshot) {
    let label = snap.display_label();
    if card.title_lbl.text() != label {
        card.title_lbl.set_label(&label);
    }
    set_dot_style(&card.dot, state_dot_css(snap.state));
    set_badge_style(&card.state_badge, snap.state.label(), state_css(snap.state));
    if card.adapter_lbl.text() != snap.adapter_name {
        card.adapter_lbl.set_label(&snap.adapter_name);
    }

    let present = snap.state.is_present();
    card.sparkline.widget().set_visible(present);
    if present {
        card.signal_lbl
            .set_label(&format!("{}%", snap.metrics.signal_strength_pct));
        set_value_tone(&card.signal_lbl, target_value_tone(snap.kind));
        card.sparkline
            .update(&snap.history_signal, target_accent(snap.kind));
    } else {
        card.signal_lbl.set_label("—");
        set_value_tone(&card.signal_lbl, "val-muted");
    }

    let rail = snap
        .metrics
        .vtarget_mv
        .map(|v| format!("{:.2} V", f64::from(v) / 1000.0))
        .unwrap_or_else(|| "—".into());
    card.rail_val.set_label(&rail);
    set_value_tone(
        &card.rail_val,
        if snap.metrics.vtarget_mv.is_some() {
            "val-amber"
        } else {
            "val-muted"
        },
    );

    let clk = snap
        .metrics
        .max_stable_khz
        .map(|k| {
            if k >= 1000 {
                format!("{:.1} MHz", f64::from(k) / 1000.0)
            } else {
                format!("{k} kHz")
            }
        })
        .unwrap_or_else(|| "—".into());
    card.clock_val.set_label(&clk);
    set_value_tone(
        &card.clock_val,
        if snap.metrics.max_stable_khz.is_some() {
            "val-cyan"
        } else {
            "val-muted"
        },
    );

    card.flaps_val
        .set_label(&snap.metrics.disconnect_flaps.to_string());
    set_value_tone(
        &card.flaps_val,
        if snap.metrics.disconnect_flaps == 0 {
            "val-muted"
        } else {
            "val-err"
        },
    );

    let (pass, warn, fail) = snap.count_by_severity();
    card.counts_lbl
        .set_label(&format!("{pass} pass · {warn} warn · {fail} fail"));
    set_value_tone(
        &card.counts_lbl,
        if fail > 0 {
            "val-err"
        } else if warn > 0 {
            "val-warn"
        } else if pass > 0 {
            "val-ok"
        } else {
            "val-muted"
        },
    );
}
