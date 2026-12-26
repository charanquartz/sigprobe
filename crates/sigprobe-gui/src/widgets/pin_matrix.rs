use gtk4::prelude::*;
use sigprobe_core::model::{PinLogicLevel, PinReading};
use std::cell::RefCell;
use std::rc::Rc;

/// Physical 2-column IDC dual-row pin-header visualizer wrapped inside a subtle connector shroud.
/// Odd pins on the left rail, even pins on the right rail, Pin 1 marked cleanly in emerald.
#[derive(Clone)]
pub struct PinMatrix {
    frame: gtk4::Box,
    grid: gtk4::Grid,
    last_fingerprint: Rc<RefCell<String>>,
}

impl PinMatrix {
    pub fn new() -> Self {
        let frame = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .build();
        frame.add_css_class("idc-shroud");

        let legend = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(12)
            .build();
        let left_hdr = gtk4::Label::builder()
            .label("ODD PINS (1 · 3 · 5 …)")
            .xalign(0.0)
            .hexpand(true)
            .build();
        left_hdr.add_css_class("caption");
        left_hdr.add_css_class("dim-label");
        left_hdr.add_css_class("monospace");

        let right_hdr = gtk4::Label::builder()
            .label("EVEN PINS (2 · 4 · 6 …)")
            .xalign(0.0)
            .hexpand(true)
            .build();
        right_hdr.add_css_class("caption");
        right_hdr.add_css_class("dim-label");
        right_hdr.add_css_class("monospace");

        legend.append(&left_hdr);
        legend.append(&right_hdr);

        let grid = gtk4::Grid::builder()
            .column_homogeneous(true)
            .row_spacing(5)
            .column_spacing(10)
            .build();

        frame.append(&legend);
        frame.append(&grid);

        Self {
            frame,
            grid,
            last_fingerprint: Rc::new(RefCell::new(String::new())),
        }
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.frame
    }

    pub fn update(&self, pins: &[PinReading]) {
        let fp: String = pins
            .iter()
            .map(|p| {
                format!(
                    "{}:{}:{:?}:{:?}:{}:{}",
                    p.pin_number, p.name, p.voltage_mv, p.level, p.healthy, p.note
                )
            })
            .collect::<Vec<_>>()
            .join("|");

        if *self.last_fingerprint.borrow() == fp {
            return;
        }
        *self.last_fingerprint.borrow_mut() = fp;

        while let Some(child) = self.grid.first_child() {
            self.grid.remove(&child);
        }

        for (idx, pin) in pins.iter().enumerate() {
            let col = ((pin.pin_number.saturating_sub(1)) % 2) as i32;
            let row = (idx / 2) as i32;

            let cell = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(10)
                .build();
            cell.add_css_class("pin-row");
            if !pin.healthy && pin.level != PinLogicLevel::Unavailable {
                cell.add_css_class("pin-row-fault");
            }

            let num = gtk4::Label::builder()
                .label(format!("{:>2}", pin.pin_number))
                .width_chars(2)
                .xalign(0.5)
                .valign(gtk4::Align::Center)
                .build();
            num.add_css_class("pin-index");
            if pin.pin_number == 1 {
                num.add_css_class("pin-index-one");
            }

            let info = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Vertical)
                .spacing(1)
                .hexpand(true)
                .build();

            let top = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(6)
                .build();
            let name = gtk4::Label::builder()
                .label(&pin.name)
                .xalign(0.0)
                .hexpand(true)
                .build();
            name.add_css_class("heading");
            name.add_css_class("monospace");

            let volt_lbl = gtk4::Label::builder()
                .label(
                    pin.voltage_mv
                        .map(|mv| format!("{:.2} V", f64::from(mv) / 1000.0))
                        .unwrap_or_else(|| "—".into()),
                )
                .build();
            volt_lbl.add_css_class("caption");
            volt_lbl.add_css_class("monospace");
            volt_lbl.add_css_class("numeric");
            volt_lbl.add_css_class("dim-label");

            top.append(&name);
            top.append(&volt_lbl);

            let sub = gtk4::Label::builder()
                .label(format!("{} · {}", pin.role, pin.note))
                .xalign(0.0)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .build();
            sub.add_css_class("caption");
            sub.add_css_class("dim-label");

            info.append(&top);
            info.append(&sub);

            let badge = gtk4::Label::builder().label(pin.level.label()).build();
            badge.add_css_class("state-badge");
            badge.add_css_class(level_css_class(pin.level));
            badge.set_valign(gtk4::Align::Center);

            cell.append(&num);
            cell.append(&info);
            cell.append(&badge);

            self.grid.attach(&cell, col, row, 1, 1);
        }
    }
}

fn level_css_class(level: PinLogicLevel) -> &'static str {
    match level {
        PinLogicLevel::High | PinLogicLevel::Power => "badge-ok",
        PinLogicLevel::Clocking => "badge-info",
        PinLogicLevel::Floating => "badge-warn",
        PinLogicLevel::Shorted => "badge-err",
        PinLogicLevel::Low
        | PinLogicLevel::Ground
        | PinLogicLevel::NotConnected
        | PinLogicLevel::Unavailable => "badge-neutral",
    }
}
