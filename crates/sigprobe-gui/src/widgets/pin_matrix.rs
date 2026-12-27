use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita as adw;
use sigprobe_core::model::{PinLogicLevel, PinReading};
use std::cell::RefCell;
use std::rc::Rc;

/// Physical IDC header visualizer combining a live Cairo PCB connector diagram (with keyway notch,
/// chamfered Pin-1 gold pad, and state-colored pins) alongside the detailed 2-column pinout table.
#[derive(Clone)]
pub struct PinMatrix {
    outer: gtk4::Box,
    pcb_area: gtk4::DrawingArea,
    pins_state: Rc<RefCell<Vec<PinReading>>>,
    grid: gtk4::Grid,
    last_fingerprint: Rc<RefCell<String>>,
}

impl PinMatrix {
    pub fn new() -> Self {
        let outer = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(16)
            .build();

        let pins_state: Rc<RefCell<Vec<PinReading>>> = Rc::new(RefCell::new(Vec::new()));
        let pcb_area = gtk4::DrawingArea::builder()
            .content_width(304)
            .content_height(328)
            .valign(gtk4::Align::Start)
            .build();

        let p_draw = Rc::clone(&pins_state);
        pcb_area.set_draw_func(move |_da, cr, w, h| {
            draw_idc_pcb(cr, f64::from(w), f64::from(h), &p_draw.borrow());
        });

        // Right-hand structured 2-column pinout table
        let table_frame = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .hexpand(true)
            .build();
        table_frame.add_css_class("idc-shroud");

        let legend = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();
        let left_hdr = gtk4::Label::builder()
            .label("ODD PINS (1 · 3 · 5 …)")
            .xalign(0.0)
            .hexpand(true)
            .build();
        left_hdr.add_css_class("field-label");
        left_hdr.add_css_class("monospace");

        let right_hdr = gtk4::Label::builder()
            .label("EVEN PINS (2 · 4 · 6 …)")
            .xalign(0.0)
            .hexpand(true)
            .build();
        right_hdr.add_css_class("field-label");
        right_hdr.add_css_class("monospace");

        legend.append(&left_hdr);
        legend.append(&right_hdr);

        let grid = gtk4::Grid::builder()
            .column_homogeneous(true)
            .row_spacing(6)
            .column_spacing(10)
            .build();

        table_frame.append(&legend);
        table_frame.append(&grid);

        outer.append(&pcb_area);
        outer.append(&table_frame);

        Self {
            outer,
            pcb_area,
            pins_state,
            grid,
            last_fingerprint: Rc::new(RefCell::new(String::new())),
        }
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.outer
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
        *self.pins_state.borrow_mut() = pins.to_vec();

        let rows = (pins.len().div_ceil(2)).max(5);
        self.pcb_area
            .set_content_height((rows as i32 * 40 + 96).max(300));
        self.pcb_area.queue_draw();

        while let Some(child) = self.grid.first_child() {
            self.grid.remove(&child);
        }

        for (idx, pin) in pins.iter().enumerate() {
            let col = ((pin.pin_number.saturating_sub(1)) % 2) as i32;
            let row = (idx / 2) as i32;

            let cell = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(9)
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
            // Only highlight energized live rails (>100mV); keep 0.00V GND muted neutral
            if pin.voltage_mv.unwrap_or(0) > 100 {
                volt_lbl.add_css_class("pin-volt");
            } else {
                volt_lbl.add_css_class("dim-label");
            }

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

fn draw_idc_pcb(cr: &cairo::Context, w: f64, h: f64, pins: &[PinReading]) {
    let dark = adw::StyleManager::default().is_dark();
    let (bg, border, shroud_fill, shroud_stroke, silk) = if dark {
        (
            (0.039, 0.047, 0.067),       // #0a0c11 deep matte PCB
            (0.137, 0.165, 0.212, 1.0),  // #232a36
            (0.075, 0.094, 0.125),       // #131820 shroud body
            (0.220, 0.265, 0.340, 0.85), // silkscreen outline
            (0.680, 0.735, 0.810, 0.90), // silkscreen text
        )
    } else {
        (
            (0.955, 0.968, 0.982),
            (0.816, 0.851, 0.902, 1.0),
            (0.895, 0.918, 0.948),
            (0.450, 0.510, 0.595, 0.85),
            (0.220, 0.275, 0.350, 0.92),
        )
    };

    // PCB substrate frame
    cr.set_source_rgb(bg.0, bg.1, bg.2);
    rounded_rect(cr, 0.0, 0.0, w, h, 10.0);
    let _ = cr.fill();
    cr.set_source_rgba(border.0, border.1, border.2, border.3);
    cr.set_line_width(1.0);
    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 10.0);
    let _ = cr.stroke();

    // Top silkscreen header title
    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.0);
    cr.set_source_rgba(silk.0, silk.1, silk.2, 0.78);
    let title = format!("IDC-{} TOP VIEW", pins.len().max(10));
    if let Ok(ext) = cr.text_extents(&title) {
        cr.move_to((w - ext.width()) * 0.5, 22.0);
        let _ = cr.show_text(&title);
    }

    let rows = pins.len().div_ceil(2).max(5);
    let pitch = 38.0;
    let body_w = 88.0;
    let body_h = (rows as f64) * pitch + 18.0;
    let bx = (w - body_w) * 0.5;
    let by = 38.0;

    // IDC Connector Shroud with Left Polarization Keyway Notch
    let notch_h = 26.0;
    let notch_w = 7.0;
    let notch_y = by + (body_h - notch_h) * 0.5;

    cr.set_source_rgb(shroud_fill.0, shroud_fill.1, shroud_fill.2);
    rounded_rect(cr, bx, by, body_w, body_h, 6.0);
    let _ = cr.fill();

    cr.set_source_rgba(
        shroud_stroke.0,
        shroud_stroke.1,
        shroud_stroke.2,
        shroud_stroke.3,
    );
    cr.set_line_width(1.4);
    rounded_rect(cr, bx + 0.5, by + 0.5, body_w - 1.0, body_h - 1.0, 6.0);
    let _ = cr.stroke();

    // Polarization keyway cutout on left side of shroud
    cr.set_source_rgb(bg.0, bg.1, bg.2);
    cr.rectangle(bx - 1.0, notch_y, notch_w + 1.0, notch_h);
    let _ = cr.fill();
    cr.set_source_rgba(
        shroud_stroke.0,
        shroud_stroke.1,
        shroud_stroke.2,
        shroud_stroke.3,
    );
    cr.set_line_width(1.3);
    cr.move_to(bx, notch_y);
    cr.line_to(bx + notch_w, notch_y);
    cr.line_to(bx + notch_w, notch_y + notch_h);
    cr.line_to(bx, notch_y + notch_h);
    let _ = cr.stroke();

    // Pin 1 silkscreen triangle marker
    cr.set_source_rgba(0.890, 0.702, 0.255, 0.95);
    cr.move_to(bx - 11.0, by + 17.0);
    cr.line_to(bx - 4.0, by + 21.0);
    cr.line_to(bx - 11.0, by + 25.0);
    cr.close_path();
    let _ = cr.fill();

    let col_x = [bx + 26.0, bx + body_w - 26.0];

    for (idx, pin) in pins.iter().enumerate() {
        let col = (pin.pin_number.saturating_sub(1) % 2) as usize;
        let row = idx / 2;
        let cx = col_x[col];
        let cy = by + 21.0 + (row as f64) * pitch;

        let (ring_col, core_col) = pin_state_rgb(pin);

        // Outer pad (square chamfered pad for Pin 1, circular plated through-hole for others)
        if pin.pin_number == 1 {
            cr.set_source_rgba(ring_col.0, ring_col.1, ring_col.2, 0.28);
            rounded_rect(cr, cx - 12.5, cy - 12.5, 25.0, 25.0, 4.0);
            let _ = cr.fill();
            cr.set_source_rgb(ring_col.0, ring_col.1, ring_col.2);
            cr.set_line_width(1.6);
            rounded_rect(cr, cx - 11.0, cy - 11.0, 22.0, 22.0, 3.0);
            let _ = cr.stroke();
        } else {
            cr.new_path();
            cr.set_source_rgba(ring_col.0, ring_col.1, ring_col.2, 0.22);
            cr.arc(cx, cy, 12.0, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.new_path();
            cr.set_source_rgb(ring_col.0, ring_col.1, ring_col.2);
            cr.set_line_width(1.4);
            cr.arc(cx, cy, 10.5, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
        }

        // Inner dark barrel + pin number
        cr.new_path();
        cr.set_source_rgb(core_col.0, core_col.1, core_col.2);
        cr.arc(cx, cy, 8.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();

        let num_s = format!("{}", pin.pin_number);
        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgba(0.94, 0.96, 0.99, 0.96);
        if let Ok(ext) = cr.text_extents(&num_s) {
            cr.move_to(cx - ext.width() * 0.5, cy + ext.height() * 0.5 - 0.5);
            let _ = cr.show_text(&num_s);
        }

        // Silkscreen pin short name flanking left (odd) or right (even)
        let short_name = pin.name.split('/').next().unwrap_or(&pin.name).trim();
        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgba(silk.0, silk.1, silk.2, silk.3);
        if col == 0 {
            if let Ok(ext) = cr.text_extents(short_name) {
                let gap = if pin.pin_number == 1 { 18.0 } else { 12.0 };
                cr.move_to((bx - gap - ext.width()).max(6.0), cy + 3.5);
                let _ = cr.show_text(short_name);
            }
        } else {
            cr.move_to(bx + body_w + 12.0, cy + 3.5);
            let _ = cr.show_text(short_name);
        }
    }

    // Compact legend footer inside PCB panel
    let ly = by + body_h + 23.0;
    let items: [(&str, (f64, f64, f64)); 4] = [
        ("PWR", (0.890, 0.702, 0.255)),
        ("CLK", (0.220, 0.741, 0.973)),
        ("HI", (0.247, 0.725, 0.314)),
        ("FLT", (0.973, 0.3176, 0.286)),
    ];
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.0);
    let step = (w - 28.0) / items.len() as f64;
    for (i, (label, col)) in items.iter().enumerate() {
        let lx = 18.0 + (i as f64) * step;
        cr.new_path();
        cr.set_source_rgb(col.0, col.1, col.2);
        cr.arc(lx, ly - 3.0, 3.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
        cr.set_source_rgba(silk.0, silk.1, silk.2, 0.78);
        cr.move_to(lx + 7.0, ly);
        let _ = cr.show_text(label);
    }
}

fn pin_state_rgb(pin: &PinReading) -> ((f64, f64, f64), (f64, f64, f64)) {
    if !pin.healthy && pin.level != PinLogicLevel::Unavailable {
        return ((0.973, 0.3176, 0.286), (0.38, 0.11, 0.11));
    }
    match pin.level {
        PinLogicLevel::Power => ((0.890, 0.702, 0.255), (0.28, 0.21, 0.07)),
        PinLogicLevel::Clocking => ((0.220, 0.741, 0.973), (0.07, 0.22, 0.30)),
        PinLogicLevel::High => ((0.247, 0.725, 0.314), (0.08, 0.24, 0.12)),
        PinLogicLevel::Floating => ((0.824, 0.600, 0.133), (0.25, 0.18, 0.06)),
        PinLogicLevel::Shorted => ((0.973, 0.3176, 0.286), (0.38, 0.11, 0.11)),
        PinLogicLevel::Low
        | PinLogicLevel::Ground
        | PinLogicLevel::NotConnected
        | PinLogicLevel::Unavailable => ((0.33, 0.38, 0.46), (0.11, 0.14, 0.18)),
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

fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(
        x + r,
        y + h - r,
        r,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
    );
    cr.arc(
        x + r,
        y + r,
        r,
        std::f64::consts::PI,
        3.0 * std::f64::consts::FRAC_PI_2,
    );
    cr.close_path();
}
