use crate::app::WorkerCommand;
use crate::views::{
    clear_listbox, make_badge, make_metric_strip, make_plain_row, make_status_dot, set_badge_style,
    set_dot_style, state_css, state_dot_css, target_accent, target_icon,
};
use crate::widgets::signal_chart::MiniSparkline;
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
    metrics_lbl: gtk4::Label,
    counts_lbl: gtk4::Label,
}

#[derive(Clone)]
pub struct OverviewPage {
    root: gtk4::ScrolledWindow,
    banner: adw::Banner,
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
    groups_row: adw::ActionRow,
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
            .spacing(18)
            .margin_top(18)
            .margin_bottom(24)
            .margin_start(22)
            .margin_end(22)
            .build();

        let banner = adw::Banner::builder()
            .revealed(false)
            .title("No physical JTAG, Cheetah SPI, or Renesas boards attached.")
            .button_label("Try 6-Board Simulator")
            .build();
        let demo_cb = Rc::clone(&on_launch_fleet_demo);
        banner.connect_button_clicked(move |_| demo_cb());

        // Single sleek hairline-separated Fleet Metric Strip (replaces 5 heavy boxes)
        let (kpi_strip, kpi_vals) = make_metric_strip(&[
            ("Fleet Health", "0%"),
            ("Connected Hardware", "0 / 3"),
            ("Checks", "0 fail · 0 warn"),
            ("Disconnect Flaps", "0"),
            ("Poll Latency", "—"),
        ]);
        let kpi_health = kpi_vals[0].clone();
        let kpi_connected = kpi_vals[1].clone();
        let kpi_faults = kpi_vals[2].clone();
        let kpi_flaps = kpi_vals[3].clone();
        let kpi_poll = kpi_vals[4].clone();

        // Connected Hardware Channels Header + FlowBox
        let fleet_hdr = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();
        let fleet_title = gtk4::Label::builder()
            .label("Hardware Channels")
            .xalign(0.0)
            .hexpand(true)
            .build();
        fleet_title.add_css_class("heading");
        let fleet_count_lbl = gtk4::Label::builder()
            .label("1 JTAG · 1 Cheetah · 1 Renesas")
            .build();
        fleet_count_lbl.add_css_class("caption");
        fleet_count_lbl.add_css_class("dim-label");
        fleet_hdr.append(&fleet_title);
        fleet_hdr.append(&fleet_count_lbl);

        let fleet_flow = gtk4::FlowBox::builder()
            .homogeneous(true)
            .min_children_per_line(1)
            .max_children_per_line(3)
            .row_spacing(12)
            .column_spacing(12)
            .selection_mode(gtk4::SelectionMode::None)
            .build();

        // Host Environment PreferencesGroup
        let env_group = adw::PreferencesGroup::builder()
            .title("Host Environment")
            .build();
        let host_row = make_plain_row("Host & Kernel", "");
        let openocd_row = make_plain_row("OpenOCD Backend", "");
        let groups_row = make_plain_row("Device Access Groups", "");
        env_group.add(&host_row);
        env_group.add(&openocd_row);
        env_group.add(&groups_row);

        // USB Bus Inspector
        let show_root_hubs = Rc::new(Cell::new(false));
        let usb_search_text = Rc::new(RefCell::new(String::new()));
        let last_usb_fp = Rc::new(RefCell::new(String::new()));
        let last_snap: Rc<RefCell<Option<BenchSnapshot>>> = Rc::new(RefCell::new(None));

        let usb_controls = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .valign(gtk4::Align::Center)
            .build();
        let usb_search = gtk4::SearchEntry::builder()
            .placeholder_text("Filter VID:PID, driver, device…")
            .width_chars(24)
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

        let usb_group = adw::PreferencesGroup::builder()
            .title("USB Bus Inspector")
            .description("Enumerated from /sys/bus/usb/devices — click + on any custom fixture to map its VID:PID")
            .header_suffix(&usb_controls)
            .build();

        let usb_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        usb_list.add_css_class("boxed-list");
        usb_group.add(&usb_list);

        content.append(&banner);
        content.append(&kpi_strip);
        content.append(&fleet_hdr);
        content.append(&fleet_flow);
        content.append(&env_group);
        content.append(&usb_group);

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
            banner,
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
            groups_row,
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

        self.kpi_health
            .set_label(&format!("{}%", snap.overall_health_pct()));
        self.kpi_connected
            .set_label(&format!("{connected} / {total} active"));
        self.kpi_faults
            .set_label(&format!("{fails} fail · {warns} warn"));
        self.kpi_flaps.set_label(&snap.total_flaps().to_string());
        self.kpi_poll
            .set_label(&format!("{} ms", snap.poll_duration_ms));

        self.fleet_count_lbl.set_label(&format!(
            "{} JTAG · {} Cheetah · {} Renesas",
            snap.devices_of(TargetKind::Jtag).len(),
            snap.devices_of(TargetKind::Cheetah).len(),
            snap.devices_of(TargetKind::Renesas).len(),
        ));

        // Only reveal banner in Live mode when zero hardware is attached (keep Simulator clean!)
        self.banner
            .set_revealed(snap.mode == FaultProfile::LiveHardware && connected == 0);

        self.sync_fleet_cards(snap);

        self.host_row
            .set_subtitle(&format!("{} — Linux {}", snap.hostname, snap.kernel));
        self.openocd_row
            .set_subtitle(snap.openocd_version.as_deref().unwrap_or("Not installed"));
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

            // Discreet "+" popover button for custom VID:PID mapping (no ugly text plastered on webcams!)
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

fn build_fleet_card(
    snap: &TargetSnapshot,
    on_inspect: Rc<dyn Fn(TargetKind, usize)>,
) -> (gtk4::Box, FleetCardWidgets) {
    let card = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .build();
    card.add_css_class("card");
    card.add_css_class("sigprobe-card");

    let header = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();

    let dot = make_status_dot(state_dot_css(snap.state));
    let icon = gtk4::Image::builder()
        .icon_name(target_icon(snap.kind))
        .pixel_size(16)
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

    let signal_lbl = gtk4::Label::builder().label("—").build();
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

    // Sparkline only visible when device is connected/present (no dead flat 0% box!)
    let sparkline = MiniSparkline::new(target_accent(snap.kind));
    sparkline.widget().set_visible(snap.state.is_present());

    let metrics_lbl = gtk4::Label::builder()
        .label("Rail —  ·  Clock —  ·  Flaps 0")
        .xalign(0.0)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .build();
    metrics_lbl.add_css_class("caption");
    metrics_lbl.add_css_class("monospace");
    metrics_lbl.add_css_class("numeric");
    metrics_lbl.add_css_class("dim-label");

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
    counts_lbl.add_css_class("dim-label");

    let inspect_btn = gtk4::Button::builder().label("Inspect →").build();
    inspect_btn.add_css_class("flat");
    let k = snap.kind;
    let slot = snap.slot_index;
    inspect_btn.connect_clicked(move |_| on_inspect(k, slot));

    footer.append(&counts_lbl);
    footer.append(&inspect_btn);

    card.append(&header);
    card.append(sparkline.widget());
    card.append(&metrics_lbl);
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
            metrics_lbl,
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
        card.sparkline
            .update(&snap.history_signal, target_accent(snap.kind));
    } else {
        card.signal_lbl.set_label("—");
    }

    let rail = snap
        .metrics
        .vtarget_mv
        .map(|v| format!("{:.2} V", f64::from(v) / 1000.0))
        .unwrap_or_else(|| "—".into());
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
    card.metrics_lbl.set_label(&format!(
        "Rail {rail}  ·  Clock {clk}  ·  Flaps {}",
        snap.metrics.disconnect_flaps
    ));

    let (pass, warn, fail) = snap.count_by_severity();
    card.counts_lbl
        .set_label(&format!("{pass} pass · {warn} warn · {fail} fail"));
}
