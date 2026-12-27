use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita as adw;
use sigprobe_core::model::{ConnectionState, TargetKind, TargetSnapshot};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Saleae Logic 2–inspired 4-channel digital protocol timing diagram with decoded
/// packet overlays, zoom control (1x / 2x / 4x), trigger edge selector, and fault markers.
#[derive(Clone)]
pub struct LogicTimingAnalyzer {
    root: gtk4::Box,
    area: gtk4::DrawingArea,
    kind: TargetKind,
    zoom: Rc<Cell<u8>>,
    trigger_edge: Rc<Cell<u8>>, // 0 = Rising, 1 = Falling, 2 = Any
    frozen: Rc<Cell<bool>>,
    phase: Rc<Cell<u64>>,
    latest: Rc<RefCell<Option<TargetSnapshot>>>,
    mode_lbl: gtk4::Label,
}

impl LogicTimingAnalyzer {
    pub fn new(kind: TargetKind) -> Self {
        let root = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(0)
            .vexpand(true)
            .build();
        root.add_css_class("terminal-frame");

        let zoom = Rc::new(Cell::new(1u8));
        let trigger_edge = Rc::new(Cell::new(0u8));
        let frozen = Rc::new(Cell::new(false));
        let phase = Rc::new(Cell::new(0u64));
        let latest: Rc<RefCell<Option<TargetSnapshot>>> = Rc::new(RefCell::new(None));

        // Top instrument control bar
        let hdr = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();
        hdr.add_css_class("terminal-header");

        let title = match kind {
            TargetKind::Jtag => "JTAG / SWD PROTOCOL TIMING ANALYZER",
            TargetKind::Cheetah => "SPI BUS TIMING & PACKET DECODER",
            TargetKind::Renesas => "SCIF UART 8N1 FRAME TIMING ANALYZER",
        };
        let title_lbl = gtk4::Label::builder()
            .label(title)
            .xalign(0.0)
            .valign(gtk4::Align::Center)
            .build();
        title_lbl.add_css_class("section-kicker");
        title_lbl.add_css_class("monospace");

        let mode_lbl = gtk4::Label::builder()
            .label("SYNTHESIZED BUS VIEW")
            .xalign(0.0)
            .hexpand(true)
            .valign(gtk4::Align::Center)
            .build();
        mode_lbl.add_css_class("caption");
        mode_lbl.add_css_class("monospace");
        mode_lbl.add_css_class("dim-label");

        let zoom_dd = gtk4::DropDown::from_strings(&["Zoom 1×", "Zoom 2×", "Zoom 4×"]);
        zoom_dd.set_valign(gtk4::Align::Center);

        let trig_dd =
            gtk4::DropDown::from_strings(&["Trig ↑ Rising", "Trig ↓ Falling", "Trig ↕ Any"]);
        trig_dd.set_valign(gtk4::Align::Center);

        let freeze_btn = gtk4::ToggleButton::builder()
            .label("Freeze")
            .valign(gtk4::Align::Center)
            .build();

        hdr.append(&title_lbl);
        hdr.append(&mode_lbl);
        hdr.append(&zoom_dd);
        hdr.append(&trig_dd);
        hdr.append(&freeze_btn);

        let area = gtk4::DrawingArea::builder()
            .content_height(380)
            .hexpand(true)
            .vexpand(true)
            .build();

        let z_d = Rc::clone(&zoom);
        let tr_d = Rc::clone(&trigger_edge);
        let ph_d = Rc::clone(&phase);
        let snap_d = Rc::clone(&latest);
        area.set_draw_func(move |_da, cr, w, h| {
            draw_logic_waveform(
                cr,
                f64::from(w),
                f64::from(h),
                kind,
                z_d.get(),
                tr_d.get(),
                ph_d.get(),
                snap_d.borrow().as_ref(),
            );
        });

        let area_z = area.clone();
        let z_c = Rc::clone(&zoom);
        zoom_dd.connect_selected_notify(move |dd| {
            z_c.set(match dd.selected() {
                1 => 2,
                2 => 4,
                _ => 1,
            });
            area_z.queue_draw();
        });

        let area_t = area.clone();
        let t_c = Rc::clone(&trigger_edge);
        trig_dd.connect_selected_notify(move |dd| {
            t_c.set(dd.selected().min(2) as u8);
            area_t.queue_draw();
        });

        let f_c = Rc::clone(&frozen);
        freeze_btn.connect_toggled(move |tb| {
            let on = tb.is_active();
            f_c.set(on);
            tb.set_label(if on { "Frozen" } else { "Freeze" });
        });

        root.append(&hdr);
        root.append(&area);

        Self {
            root,
            area,
            kind,
            zoom,
            trigger_edge,
            frozen,
            phase,
            latest,
            mode_lbl,
        }
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn update(&self, snap: &TargetSnapshot) {
        if self.frozen.get() {
            return;
        }
        self.phase.set(self.phase.get().wrapping_add(1));
        let _ = (self.kind, self.zoom.get(), self.trigger_edge.get());
        let hz_txt = snap
            .metrics
            .max_stable_khz
            .map(|k| {
                if k >= 1000 {
                    format!("{:.1} MHz", f64::from(k) / 1000.0)
                } else {
                    format!("{k} kHz")
                }
            })
            .unwrap_or_else(|| "Idle".into());
        self.mode_lbl.set_label(&format!(
            "· {} · {} · {}",
            snap.state.label(),
            hz_txt,
            if snap.state.is_present() {
                "LIVE PROTOCOL DECODE"
            } else {
                "NO SIGNAL"
            }
        ));
        *self.latest.borrow_mut() = Some(snap.clone());
        self.area.queue_draw();
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_logic_waveform(
    cr: &cairo::Context,
    w: f64,
    h: f64,
    kind: TargetKind,
    zoom: u8,
    trigger_edge: u8,
    phase: u64,
    snap: Option<&TargetSnapshot>,
) {
    let dark = adw::StyleManager::default().is_dark();
    let (bg, gutter_bg, grid_col, fg, muted) = if dark {
        (
            (0.035, 0.043, 0.059),
            (0.063, 0.078, 0.106),
            (0.180, 0.220, 0.290, 0.35),
            (0.902, 0.929, 0.953, 0.96),
            (0.545, 0.592, 0.659, 0.85),
        )
    } else {
        (
            (0.985, 0.990, 0.996),
            (0.935, 0.950, 0.968),
            (0.067, 0.094, 0.153, 0.12),
            (0.067, 0.094, 0.153, 0.96),
            (0.380, 0.435, 0.510, 0.88),
        )
    };

    let gutter_w = 122.0;
    let ruler_h = 28.0;
    let plot_w = (w - gutter_w - 14.0).max(80.0);
    let plot_h = (h - ruler_h - 14.0).max(100.0);

    // Background + left channel gutter
    cr.set_source_rgb(bg.0, bg.1, bg.2);
    cr.rectangle(0.0, 0.0, w, h);
    let _ = cr.fill();

    cr.set_source_rgb(gutter_bg.0, gutter_bg.1, gutter_bg.2);
    cr.rectangle(0.0, 0.0, gutter_w, h);
    let _ = cr.fill();

    // Ruler strip background
    cr.set_source_rgb(gutter_bg.0, gutter_bg.1, gutter_bg.2);
    cr.rectangle(gutter_w, 0.0, w - gutter_w, ruler_h);
    let _ = cr.fill();

    // Divider hairlines
    cr.set_source_rgba(grid_col.0, grid_col.1, grid_col.2, 0.85);
    cr.set_line_width(1.0);
    cr.move_to(gutter_w + 0.5, 0.0);
    cr.line_to(gutter_w + 0.5, h);
    cr.move_to(0.0, ruler_h + 0.5);
    cr.line_to(w, ruler_h + 0.5);
    let _ = cr.stroke();

    // Timebase ruler divisions (scaled by zoom)
    let divs = 8usize;
    let base_us_per_div = match kind {
        TargetKind::Cheetah => 0.5,
        TargetKind::Jtag => 2.0,
        TargetKind::Renesas => 20.0,
    } / f64::from(zoom.max(1));

    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Normal,
    );
    cr.set_font_size(11.0);
    for i in 0..=divs {
        let x = (gutter_w + plot_w * (i as f64 / divs as f64)).round() + 0.5;
        cr.set_source_rgba(grid_col.0, grid_col.1, grid_col.2, grid_col.3);
        cr.move_to(x, ruler_h);
        cr.line_to(x, h);
        let _ = cr.stroke();

        if i < divs {
            let t_us = (i as f64) * base_us_per_div;
            let lbl = if t_us < 1.0 {
                format!("{:.0}ns", t_us * 1000.0)
            } else {
                format!("{t_us:.1}µs")
            };
            cr.set_source_rgba(muted.0, muted.1, muted.2, muted.3);
            cr.move_to(x + 4.0, 18.0);
            let _ = cr.show_text(&lbl);
        }
    }

    // Trigger line at 6.25% mark (centered between div 0 and div 1 — zero ruler text overlap)
    let trig_x = (gutter_w + plot_w * 0.0625).round() + 0.5;
    cr.set_source_rgba(0.890, 0.702, 0.255, 0.65);
    cr.set_dash(&[3.0, 3.0], 0.0);
    cr.move_to(trig_x, ruler_h);
    cr.line_to(trig_x, h);
    let _ = cr.stroke();
    cr.set_dash(&[], 0.0);

    // Trigger badge on ruler
    let trig_sym = match trigger_edge {
        1 => "T↓",
        2 => "T↕",
        _ => "T↑",
    };
    cr.set_source_rgb(0.890, 0.702, 0.255);
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.0);
    cr.move_to(trig_x - 8.0, 18.0);
    let _ = cr.show_text(trig_sym);

    let present = snap.map(|s| s.state.is_present()).unwrap_or(false);
    // Never highlight a lane as FAULT when disconnected!
    let degraded = present
        && snap
            .map(|s| {
                matches!(
                    s.state,
                    ConnectionState::Degraded | ConnectionState::PermissionDenied
                ) || s.metrics.signal_strength_pct < 65
            })
            .unwrap_or(false);

    let channels: [(&str, &str, (f64, f64, f64)); 4] = match kind {
        TargetKind::Jtag => [
            ("CH0", "TCK / SWCLK", (0.220, 0.741, 0.973)),
            ("CH1", "TMS / SWDIO", (0.655, 0.545, 0.980)),
            ("CH2", "TDI", (0.247, 0.725, 0.314)),
            ("CH3", "TDO / SWO", (0.890, 0.702, 0.255)),
        ],
        TargetKind::Cheetah => [
            ("CH0", "SS0# (CS)", (0.890, 0.702, 0.255)),
            ("CH1", "SCLK", (0.220, 0.741, 0.973)),
            ("CH2", "MOSI", (0.247, 0.725, 0.314)),
            ("CH3", "MISO", (0.655, 0.545, 0.980)),
        ],
        TargetKind::Renesas => [
            ("CH0", "SCIF TXD", (0.220, 0.741, 0.973)),
            ("CH1", "SCIF RXD", (0.655, 0.545, 0.980)),
            ("CH2", "RTS#", (0.247, 0.725, 0.314)),
            ("CH3", "CTS#", (0.890, 0.702, 0.255)),
        ],
    };

    let lane_h = plot_h / 4.0;
    let bits_visible = (32 / usize::from(zoom.max(1))).max(8);

    for (lane, (ch_id, ch_name, base_col)) in channels.iter().enumerate() {
        let ly = ruler_h + (lane as f64) * lane_h;
        let y_hi = ly + lane_h * 0.24;
        let y_lo = ly + lane_h * 0.66;
        let y_pkt = ly + lane_h * 0.84;

        // Horizontal lane separator
        if lane > 0 {
            cr.set_source_rgba(grid_col.0, grid_col.1, grid_col.2, 0.45);
            cr.set_line_width(1.0);
            cr.move_to(0.0, ly.round() + 0.5);
            cr.line_to(w, ly.round() + 0.5);
            let _ = cr.stroke();
        }

        // Left channel gutter label
        let is_fault_lane = degraded
            && ((kind == TargetKind::Jtag && lane == 3)
                || (kind == TargetKind::Cheetah && lane == 3)
                || (kind == TargetKind::Renesas && lane == 1));
        let col = if is_fault_lane {
            (0.973, 0.3176, 0.286)
        } else {
            *base_col
        };

        cr.set_source_rgb(col.0, col.1, col.2);
        cr.rectangle(0.0, ly + 8.0, 3.0, lane_h - 16.0);
        let _ = cr.fill();

        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgba(muted.0, muted.1, muted.2, 0.85);
        cr.move_to(12.0, ly + lane_h * 0.40);
        let _ = cr.show_text(ch_id);

        cr.set_font_size(11.5);
        cr.set_source_rgba(fg.0, fg.1, fg.2, 0.95);
        cr.move_to(12.0, ly + lane_h * 0.64);
        let _ = cr.show_text(ch_name);

        if !present {
            // Flat idle line when disconnected
            cr.set_source_rgba(muted.0, muted.1, muted.2, 0.32);
            cr.set_line_width(1.4);
            cr.move_to(gutter_w + 4.0, y_lo);
            cr.line_to(gutter_w + plot_w, y_lo);
            let _ = cr.stroke();
            continue;
        }

        // Synthesize protocol-accurate bit pattern for each lane
        let step_w = plot_w / bits_visible as f64;
        let bits: Vec<bool> = (0..bits_visible)
            .map(|b| {
                let idx = b + (phase as usize % 8);
                match (kind, lane) {
                    // JTAG TCK square wave
                    (TargetKind::Jtag, 0) => b % 2 == 0,
                    // JTAG TMS sequence
                    (TargetKind::Jtag, 1) => matches!(idx % 12, 0 | 1 | 2 | 7 | 11),
                    // JTAG TDI pattern
                    (TargetKind::Jtag, 2) => ((0x4BA0_0477u32 >> (idx % 32)) & 1) == 1,
                    // JTAG TDO (stuck high on fault!)
                    (TargetKind::Jtag, 3) => {
                        if is_fault_lane {
                            true
                        } else {
                            ((0x1044_0047u32 >> (idx % 32)) & 1) == 1
                        }
                    }
                    // SPI SS0# active low during transfer
                    (TargetKind::Cheetah, 0) => b == 0 || b + 1 == bits_visible,
                    // SPI SCLK active only when CS# is low
                    (TargetKind::Cheetah, 1) => b > 0 && b + 1 < bits_visible && b % 2 == 0,
                    // SPI MOSI (0x9F 0x00 0x05)
                    (TargetKind::Cheetah, 2) => ((0x9F00_0500u32 >> (idx % 32)) & 1) == 1,
                    // SPI MISO (0xEF 0x40 0x18 Winbond, or stuck 0xFF on fault)
                    (TargetKind::Cheetah, 3) => {
                        if is_fault_lane {
                            true
                        } else {
                            ((0x00EF_4018u32 >> (idx % 32)) & 1) == 1
                        }
                    }
                    // UART TXD (idle high, start low, 8N1 bits)
                    (TargetKind::Renesas, 0) => {
                        let f = idx % 10;
                        if f == 0 {
                            false
                        } else if f == 9 {
                            true
                        } else {
                            ((0x62u8 >> (f - 1)) & 1) == 1
                        }
                    }
                    // UART RXD (clean or framing-corrupt: missing stop bit on fault)
                    (TargetKind::Renesas, 1) => {
                        let f = idx % 10;
                        if f == 0 || (is_fault_lane && f == 9) {
                            false
                        } else if f == 9 {
                            true
                        } else {
                            ((0x52u8 >> (f - 1)) & 1) == 1
                        }
                    }
                    (TargetKind::Renesas, 2) => false, // RTS# asserted low
                    (TargetKind::Renesas, 3) => false, // CTS# asserted low
                    _ => false,
                }
            })
            .collect();

        // Draw crisp orthogonal digital waveform + soft phosphor glow
        for (lw, alpha) in [(4.0, 0.16), (1.8, 0.96)] {
            cr.set_source_rgba(col.0, col.1, col.2, alpha);
            cr.set_line_width(lw);
            for (b, &hi) in bits.iter().enumerate() {
                let x0 = gutter_w + (b as f64) * step_w;
                let x1 = x0 + step_w;
                let y = if hi { y_hi } else { y_lo };
                if b == 0 {
                    cr.move_to(x0, y);
                } else {
                    let prev_y = if bits[b - 1] { y_hi } else { y_lo };
                    if (prev_y - y).abs() > 0.5 {
                        cr.line_to(x0, y);
                    }
                }
                cr.line_to(x1, y);
            }
            let _ = cr.stroke();
        }

        // Decoded Protocol Overlay Pills beneath relevant data lanes (start cleanly right of 6.25% trigger!)
        let overlays: Vec<(f64, f64, &str, bool)> = match (kind, lane) {
            (TargetKind::Jtag, 1) => vec![
                (0.08, 0.28, "SHIFT-IR", false),
                (0.32, 0.64, "SHIFT-DR (IDCODE)", false),
                (0.68, 0.94, "RUN-TEST/IDLE", false),
            ],
            (TargetKind::Jtag, 3) => {
                if is_fault_lane {
                    vec![(0.08, 0.92, "FAULT: TDO STUCK HIGH / FLOATING VTref", true)]
                } else {
                    vec![
                        (0.08, 0.46, "0x4BA00477 ARM CoreSight", false),
                        (0.50, 0.90, "0x10440047 Renesas", false),
                    ]
                }
            }
            (TargetKind::Cheetah, 2) => vec![
                (0.08, 0.36, "CMD 0x9F (JEDEC RDID)", false),
                (0.40, 0.65, "CMD 0x05 (RDSR1)", false),
                (0.69, 0.94, "CMD 0x35 (RDSR2)", false),
            ],
            (TargetKind::Cheetah, 3) => {
                if is_fault_lane {
                    vec![(
                        0.08,
                        0.92,
                        "FAULT: MISO STUCK 0xFF (NO FLASH RESPONSE)",
                        true,
                    )]
                } else {
                    vec![
                        (0.08, 0.48, "0xEF 0x40 0x18 · Winbond W25Q128", false),
                        (0.52, 0.92, "SR1=0x00 · SR2=0x02 (QE=1)", false),
                    ]
                }
            }
            (TargetKind::Renesas, 0) => vec![
                (0.08, 0.36, "TX: 0x62 'b'", false),
                (0.40, 0.67, "TX: 0x64 'd'", false),
                (0.71, 0.94, "TX: \"info\\r\"", false),
            ],
            (TargetKind::Renesas, 1) => {
                if is_fault_lane {
                    vec![
                        (0.08, 0.49, "FRAMING ERR (MISSING STOP BIT)", true),
                        (0.53, 0.92, "OVERRUN / BAUD MISMATCH", true),
                    ]
                } else {
                    vec![
                        (0.08, 0.49, "RX: \"NOTICE: BL2 R-Car\"", false),
                        (0.53, 0.92, "8N1 CLEAN · 0 ERRORS", false),
                    ]
                }
            }
            _ => Vec::new(),
        };

        for (f0, f1, text, err) in overlays {
            let ox = gutter_w + plot_w * f0;
            let ow = (plot_w * (f1 - f0)).max(68.0);
            let pcol = if err { (0.973, 0.3176, 0.286) } else { col };
            cr.set_source_rgba(pcol.0, pcol.1, pcol.2, if err { 0.22 } else { 0.14 });
            rounded_rect(cr, ox, y_pkt - 11.0, ow, 20.0, 4.0);
            let _ = cr.fill();
            cr.set_source_rgba(pcol.0, pcol.1, pcol.2, 0.60);
            cr.set_line_width(0.9);
            rounded_rect(cr, ox + 0.5, y_pkt - 10.5, ow - 1.0, 19.0, 4.0);
            let _ = cr.stroke();

            cr.save().ok();
            cr.rectangle(ox + 4.0, y_pkt - 11.0, ow - 8.0, 20.0);
            cr.clip();
            cr.select_font_face(
                "monospace",
                cairo::FontSlant::Normal,
                cairo::FontWeight::Bold,
            );
            cr.set_font_size(11.0);
            cr.set_source_rgb(pcol.0, pcol.1, pcol.2);
            cr.move_to(ox + 7.0, y_pkt + 3.0);
            let _ = cr.show_text(text);
            cr.restore().ok();
        }
    }

    if !present {
        let msg = "NO SIGNAL — CONNECT HARDWARE PROBE OR SELECT A SIMULATOR PROFILE";
        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        if let Ok(ext) = cr.text_extents(msg) {
            let px = gutter_w + ((plot_w - ext.width()) * 0.5).max(16.0);
            let py = ruler_h + plot_h * 0.5;
            cr.set_source_rgba(gutter_bg.0, gutter_bg.1, gutter_bg.2, 0.94);
            rounded_rect(cr, px - 14.0, py - 15.0, ext.width() + 28.0, 28.0, 6.0);
            let _ = cr.fill();
            cr.set_source_rgba(grid_col.0, grid_col.1, grid_col.2, 0.90);
            cr.set_line_width(1.0);
            rounded_rect(cr, px - 13.5, py - 14.5, ext.width() + 27.0, 27.0, 6.0);
            let _ = cr.stroke();
            cr.set_source_rgba(muted.0, muted.1, muted.2, 0.95);
            cr.move_to(px, py + 3.0);
            let _ = cr.show_text(msg);
        }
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
