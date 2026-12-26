use crate::views::{clear_listbox, make_badge, set_badge_style, state_css};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::model::{BenchSnapshot, TargetKind, TargetSnapshot};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
struct TargetSummaryCard {
    state_badge: gtk4::Label,
    adapter_lbl: gtk4::Label,
    signal_bar: gtk4::LevelBar,
    signal_lbl: gtk4::Label,
    metrics_lbl: gtk4::Label,
    counts_lbl: gtk4::Label,
}

#[derive(Clone)]
pub struct OverviewPage {
    root: gtk4::ScrolledWindow,
    banner: adw::Banner,
    host_row: adw::ActionRow,
    openocd_row: adw::ActionRow,
    groups_row: adw::ActionRow,
    jtag_card: TargetSummaryCard,
    cheetah_card: TargetSummaryCard,
    renesas_card: TargetSummaryCard,
    usb_list: gtk4::ListBox,
    show_root_hubs: Rc<Cell<bool>>,
    last_usb_fp: Rc<RefCell<String>>,
    last_snap: Rc<RefCell<Option<BenchSnapshot>>>,
}

impl OverviewPage {
    pub fn new(on_select_target: Rc<dyn Fn(TargetKind)>) -> Self {
        let content = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .margin_top(16)
            .margin_bottom(24)
            .margin_start(18)
            .margin_end(18)
            .build();

        let banner = adw::Banner::builder().revealed(false).build();

        let cards_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(true)
            .spacing(12)
            .build();

        let (jtag_widget, jtag_card) = build_summary_card(
            TargetKind::Jtag,
            "JTAG / SWD",
            "network-wired-symbolic",
            "TAP chain, VTref, TCK sweep",
            Rc::clone(&on_select_target),
        );
        let (cheetah_widget, cheetah_card) = build_summary_card(
            TargetKind::Cheetah,
            "Cheetah SPI",
            "media-flash-symbolic",
            "USB HS, SPI sweep, Flash 0x9F",
            Rc::clone(&on_select_target),
        );
        let (renesas_widget, renesas_card) = build_summary_card(
            TargetKind::Renesas,
            "Renesas Board",
            "computer-symbolic",
            "E2 emulator, SCIF UART, link",
            on_select_target,
        );

        cards_box.append(&jtag_widget);
        cards_box.append(&cheetah_widget);
        cards_box.append(&renesas_widget);

        let env_group = adw::PreferencesGroup::builder()
            .title("Host Environment")
            .build();

        let host_row = adw::ActionRow::builder()
            .title("Host & Kernel")
            .use_markup(false)
            .build();
        let openocd_row = adw::ActionRow::builder()
            .title("OpenOCD")
            .use_markup(false)
            .build();
        let groups_row = adw::ActionRow::builder()
            .title("Device Access Groups")
            .use_markup(false)
            .build();

        env_group.add(&host_row);
        env_group.add(&openocd_row);
        env_group.add(&groups_row);

        let show_root_hubs = Rc::new(Cell::new(false));
        let last_usb_fp = Rc::new(RefCell::new(String::new()));
        let last_snap: Rc<RefCell<Option<BenchSnapshot>>> = Rc::new(RefCell::new(None));

        let hub_switch_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk4::Align::Center)
            .build();
        let hub_lbl = gtk4::Label::builder().label("Show root hubs").build();
        hub_lbl.add_css_class("caption");
        hub_lbl.add_css_class("dim-label");
        let hub_switch = gtk4::Switch::builder()
            .active(false)
            .valign(gtk4::Align::Center)
            .build();
        hub_switch_box.append(&hub_lbl);
        hub_switch_box.append(&hub_switch);

        let usb_group = adw::PreferencesGroup::builder()
            .title("USB Devices")
            .description("Read directly from /sys/bus/usb/devices")
            .header_suffix(&hub_switch_box)
            .build();

        let usb_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        usb_list.add_css_class("boxed-list");
        usb_group.add(&usb_list);

        content.append(&banner);
        content.append(&cards_box);
        content.append(&env_group);
        content.append(&usb_group);

        let clamp = adw::Clamp::builder()
            .maximum_size(1140)
            .child(&content)
            .build();

        let root = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&clamp)
            .build();

        let page = Self {
            root,
            banner,
            host_row,
            openocd_row,
            groups_row,
            jtag_card,
            cheetah_card,
            renesas_card,
            usb_list,
            show_root_hubs,
            last_usb_fp,
            last_snap,
        };

        let page_for_toggle = page.clone();
        hub_switch.connect_active_notify(move |sw| {
            page_for_toggle.show_root_hubs.set(sw.is_active());
            page_for_toggle.last_usb_fp.borrow_mut().clear();
            if let Some(snap) = page_for_toggle.last_snap.borrow().as_ref() {
                page_for_toggle.render_usb_list(snap);
            }
        });

        page
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    pub fn update(&self, snap: &BenchSnapshot) {
        update_card(&self.jtag_card, &snap.jtag);
        update_card(&self.cheetah_card, &snap.cheetah);
        update_card(&self.renesas_card, &snap.renesas);

        if snap.mode.is_simulated() {
            self.banner.set_title(&format!(
                "Simulator mode: {} — switch header dropdown to Live Hardware for physical boards.",
                snap.mode.label()
            ));
            self.banner.set_revealed(true);
        } else {
            let present = snap.targets().iter().filter(|t| t.state.is_present()).count();
            if present == 0 {
                self.banner.set_title(
                    "No JTAG, Cheetah SPI, or Renesas hardware detected. Connect a device or pick a Simulator profile above.",
                );
                self.banner.set_revealed(true);
            } else {
                self.banner.set_revealed(false);
            }
        }

        self.host_row
            .set_subtitle(&format!("{} — Linux {}", snap.hostname, snap.kernel));
        self.openocd_row
            .set_subtitle(snap.openocd_version.as_deref().unwrap_or("Not installed"));
        self.groups_row.set_subtitle(&format!(
            "plugdev: {}  |  dialout: {}",
            if snap.user_in_plugdev { "member" } else { "not a member" },
            if snap.user_in_dialout { "member" } else { "not a member" }
        ));

        self.render_usb_list(snap);
        *self.last_snap.borrow_mut() = Some(snap.clone());
    }

    fn render_usb_list(&self, snap: &BenchSnapshot) {
        let include_hubs = self.show_root_hubs.get();
        let filtered: Vec<_> = snap
            .all_usb_devices
            .iter()
            .filter(|d| include_hubs || !d.is_root_hub)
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
            let empty = adw::ActionRow::builder()
                .title("No peripheral USB devices found")
                .subtitle("Enable 'Show root hubs' to inspect host controllers.")
                .use_markup(false)
                .build();
            self.usb_list.append(&empty);
            return;
        }

        for dev in filtered {
            let mut sub = format!(
                "{} | {} Mbps | {} mA | driver: {} | rw: {}/{}",
                dev.dev_node,
                dev.speed_mbps.unwrap_or(0),
                dev.max_power_ma.unwrap_or(0),
                dev.driver.as_deref().unwrap_or("usbfs"),
                if dev.readable { "r" } else { "-" },
                if dev.writable { "w" } else { "-" },
            );
            if !dev.tty_nodes.is_empty() {
                sub.push_str(&format!(" | tty: {}", dev.tty_nodes.join(", ")));
            }

            let row = adw::ActionRow::builder()
                .title(format!("{} ({})", dev.probe_label, dev.vid_pid()))
                .subtitle(&sub)
                .use_markup(false)
                .build();

            let badge = match dev.matched_target {
                Some(k) => make_badge(k.short_name(), "badge-ok"),
                None if dev.is_root_hub => make_badge("HUB", "badge-neutral"),
                None => make_badge("USB", "badge-neutral"),
            };
            badge.set_valign(gtk4::Align::Center);
            row.add_suffix(&badge);
            self.usb_list.append(&row);
        }
    }
}

fn build_summary_card(
    kind: TargetKind,
    title: &str,
    icon_name: &str,
    subtitle: &str,
    on_select: Rc<dyn Fn(TargetKind)>,
) -> (gtk4::Box, TargetSummaryCard) {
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

    let icon = gtk4::Image::builder()
        .icon_name(icon_name)
        .pixel_size(18)
        .valign(gtk4::Align::Start)
        .margin_top(2)
        .build();
    icon.add_css_class("dim-label");

    let title_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .build();
    let title_lbl = gtk4::Label::builder().label(title).xalign(0.0).build();
    title_lbl.add_css_class("heading");
    let sub_lbl = gtk4::Label::builder().label(subtitle).xalign(0.0).build();
    sub_lbl.add_css_class("caption");
    sub_lbl.add_css_class("dim-label");
    title_box.append(&title_lbl);
    title_box.append(&sub_lbl);

    let state_badge = make_badge("Disconnected", "badge-err");
    state_badge.set_valign(gtk4::Align::Start);

    header.append(&icon);
    header.append(&title_box);
    header.append(&state_badge);

    let adapter_lbl = gtk4::Label::builder()
        .label("—")
        .xalign(0.0)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .build();
    adapter_lbl.add_css_class("caption");
    adapter_lbl.add_css_class("monospace");

    let sig_row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();
    let sig_cap = gtk4::Label::builder()
        .label("Signal")
        .xalign(0.0)
        .hexpand(true)
        .build();
    sig_cap.add_css_class("caption");
    sig_cap.add_css_class("dim-label");
    let signal_lbl = gtk4::Label::builder().label("0%").build();
    signal_lbl.add_css_class("monospace");
    signal_lbl.add_css_class("numeric");
    signal_lbl.add_css_class("heading");
    sig_row.append(&sig_cap);
    sig_row.append(&signal_lbl);

    let signal_bar = gtk4::LevelBar::for_interval(0.0, 100.0);
    signal_bar.add_offset_value(gtk4::LEVEL_BAR_OFFSET_LOW, 45.0);
    signal_bar.add_offset_value(gtk4::LEVEL_BAR_OFFSET_HIGH, 75.0);
    signal_bar.add_offset_value(gtk4::LEVEL_BAR_OFFSET_FULL, 100.0);

    let metrics_lbl = gtk4::Label::builder()
        .label("Rail: —  |  Clk: —  |  Flaps: 0")
        .xalign(0.0)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .build();
    metrics_lbl.add_css_class("caption");
    metrics_lbl.add_css_class("monospace");
    metrics_lbl.add_css_class("numeric");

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

    let open_btn = gtk4::Button::builder()
        .label("Details")
        .build();
    open_btn.add_css_class("flat");
    open_btn.connect_clicked(move |_| on_select(kind));

    footer.append(&counts_lbl);
    footer.append(&open_btn);

    card.append(&header);
    card.append(&adapter_lbl);
    card.append(&sig_row);
    card.append(&signal_bar);
    card.append(&metrics_lbl);
    card.append(&footer);

    (
        card,
        TargetSummaryCard {
            state_badge,
            adapter_lbl,
            signal_bar,
            signal_lbl,
            metrics_lbl,
            counts_lbl,
        },
    )
}

fn update_card(card: &TargetSummaryCard, snap: &TargetSnapshot) {
    set_badge_style(&card.state_badge, snap.state.label(), state_css(snap.state));
    if card.adapter_lbl.text() != snap.adapter_name {
        card.adapter_lbl.set_label(&snap.adapter_name);
    }

    let pct = snap.metrics.signal_strength_pct;
    card.signal_lbl.set_label(&format!("{pct}%"));
    card.signal_bar.set_value(f64::from(pct));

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
        "Rail: {rail}  |  Clk: {clk}  |  Flaps: {}",
        snap.metrics.disconnect_flaps
    ));

    let (pass, warn, fail) = snap.count_by_severity();
    card.counts_lbl
        .set_label(&format!("{pass} pass · {warn} warn · {fail} fail"));
}
