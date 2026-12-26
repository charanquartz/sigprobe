use crate::views::{clear_listbox, make_badge, severity_css};
use gtk4::gdk;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::model::BenchSnapshot;
use sigprobe_core::report::UDEV_RULES_TEMPLATE;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct LogsPage {
    root: gtk4::ScrolledWindow,
    log_list: gtk4::ListBox,
    last_log_fp: Rc<RefCell<String>>,
}

impl LogsPage {
    pub fn new(
        on_export_json: Rc<dyn Fn()>,
        on_export_md: Rc<dyn Fn()>,
        on_reset_flaps: Rc<dyn Fn()>,
        on_copied_udev: Rc<dyn Fn()>,
    ) -> Self {
        let content = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .margin_top(16)
            .margin_bottom(24)
            .margin_start(18)
            .margin_end(18)
            .build();

        let actions_group = adw::PreferencesGroup::builder()
            .title("Export &amp; Session Controls")
            .build();

        let btn_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();

        let md_btn = gtk4::Button::builder()
            .label("Export Markdown…")
            .build();
        md_btn.add_css_class("suggested-action");
        md_btn.connect_clicked(move |_| on_export_md());

        let json_btn = gtk4::Button::builder().label("Export JSON…").build();
        json_btn.connect_clicked(move |_| on_export_json());

        let reset_btn = gtk4::Button::builder()
            .label("Reset Flap Counters")
            .build();
        reset_btn.connect_clicked(move |_| on_reset_flaps());

        btn_box.append(&md_btn);
        btn_box.append(&json_btn);
        btn_box.append(&reset_btn);
        actions_group.add(&btn_box);

        let log_group = adw::PreferencesGroup::builder()
            .title("Session Event Log")
            .description("USB attach/detach transitions, config updates, and probe runs")
            .build();

        let log_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        log_list.add_css_class("boxed-list");
        log_group.add(&log_list);

        let copy_btn = gtk4::Button::builder()
            .icon_name("edit-copy-symbolic")
            .label("Copy Rules")
            .valign(gtk4::Align::Center)
            .build();
        copy_btn.add_css_class("flat");
        copy_btn.connect_clicked(move |_| {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(UDEV_RULES_TEMPLATE);
                on_copied_udev();
            }
        });

        let udev_group = adw::PreferencesGroup::builder()
            .title("Linux udev Rules (99-sigprobe.rules)")
            .description("Optional non-root rules for /etc/udev/rules.d/99-sigprobe.rules")
            .header_suffix(&copy_btn)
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
        udev_view.add_css_class("card");

        let udev_scroll = gtk4::ScrolledWindow::builder()
            .min_content_height(210)
            .child(&udev_view)
            .build();
        udev_group.add(&udev_scroll);

        content.append(&actions_group);
        content.append(&log_group);
        content.append(&udev_group);

        let clamp = adw::Clamp::builder()
            .maximum_size(1140)
            .child(&content)
            .build();

        let root = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&clamp)
            .build();

        Self {
            root,
            log_list,
            last_log_fp: Rc::new(RefCell::new(String::new())),
        }
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    pub fn update(&self, snap: &BenchSnapshot) {
        let fp = format!(
            "{}:{}",
            snap.logs.len(),
            snap.logs
                .last()
                .map(|l| format!("{}:{}", l.timestamp.timestamp_millis(), l.message))
                .unwrap_or_default()
        );
        if *self.last_log_fp.borrow() == fp {
            return;
        }
        *self.last_log_fp.borrow_mut() = fp;

        clear_listbox(&self.log_list);
        for entry in snap.logs.iter().rev().take(40) {
            let prefix = entry
                .target
                .map(|t| format!("[{}] ", t.short_name()))
                .unwrap_or_default();
            let row = adw::ActionRow::builder()
                .title(format!("{prefix}{}", entry.message))
                .subtitle(entry.timestamp.format("%Y-%m-%d %H:%M:%S UTC").to_string())
                .use_markup(false)
                .build();
            let badge = make_badge(entry.level.label(), severity_css(entry.level));
            badge.set_valign(gtk4::Align::Center);
            row.add_suffix(&badge);
            self.log_list.append(&row);
        }
    }
}
