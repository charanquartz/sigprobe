use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita as adw;
use sigprobe_core::model::{
    BenchSnapshot, CheckSeverity, DeviceSoakStats, JtagTapDevice, TargetKind, UartTelemetry,
};
use std::cell::RefCell;
use std::rc::Rc;

struct GaugePalette {
    bg: (f64, f64, f64),
    well: (f64, f64, f64),
    border: (f64, f64, f64, f64),
    track: (f64, f64, f64, f64),
    fg: (f64, f64, f64, f64),
    muted: (f64, f64, f64, f64),
}

fn palette() -> GaugePalette {
    if adw::StyleManager::default().is_dark() {
        GaugePalette {
            bg: (0.086, 0.106, 0.137),          // #161b23
            well: (0.035, 0.043, 0.059),        // #090b0f
            border: (0.141, 0.169, 0.220, 1.0), // #242b38
            track: (0.165, 0.200, 0.260, 0.72),
            fg: (0.902, 0.929, 0.953, 0.96),
            muted: (0.545, 0.592, 0.659, 0.88),
        }
    } else {
        GaugePalette {
            bg: (1.0, 1.0, 1.0),
            well: (0.957, 0.969, 0.984),
            border: (0.831, 0.863, 0.910, 1.0),
            track: (0.855, 0.882, 0.922, 0.90),
            fg: (0.067, 0.094, 0.153, 0.96),
            muted: (0.380, 0.435, 0.510, 0.88),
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

// ============================================================================
// 1. Overview Visual Telemetry Deck: Arc Health Gauge + Check Bar + Channel Bars
// ============================================================================

#[derive(Clone, Default)]
struct FleetVisualData {
    health_pct: u8,
    connected: usize,
    total: usize,
    pass: usize,
    warn: usize,
    fail: usize,
    info: usize,
    flaps: u32,
    poll_ms: u64,
    channels: Vec<(String, TargetKind, u8, Option<u32>, bool)>,
}

#[derive(Clone)]
pub struct FleetVisualDeck {
    area: gtk4::DrawingArea,
    data: Rc<RefCell<FleetVisualData>>,
}

impl FleetVisualDeck {
    pub fn new() -> Self {
        let area = gtk4::DrawingArea::builder()
            .content_height(162)
            .hexpand(true)
            .build();
        let data = Rc::new(RefCell::new(FleetVisualData::default()));
        let d_ref = Rc::clone(&data);
        area.set_draw_func(move |_da, cr, w, h| {
            draw_fleet_deck(cr, f64::from(w), f64::from(h), &d_ref.borrow());
        });
        Self { area, data }
    }

    pub fn widget(&self) -> &gtk4::DrawingArea {
        &self.area
    }

    pub fn update(&self, snap: &BenchSnapshot) {
        let mut pass = 0usize;
        let mut warn = 0usize;
        let mut fail = 0usize;
        let mut info = 0usize;
        for dev in &snap.devices {
            for c in &dev.checks {
                match c.status {
                    CheckSeverity::Pass => pass += 1,
                    CheckSeverity::Warn => warn += 1,
                    CheckSeverity::Fail => fail += 1,
                    CheckSeverity::Info | CheckSeverity::Skipped => info += 1,
                }
            }
        }
        let channels = snap
            .devices
            .iter()
            .take(6)
            .map(|d| {
                (
                    d.display_label(),
                    d.kind,
                    d.metrics.signal_strength_pct,
                    d.metrics.vtarget_mv,
                    d.state.is_present(),
                )
            })
            .collect();

        *self.data.borrow_mut() = FleetVisualData {
            health_pct: snap.overall_health_pct(),
            connected: snap.connected_count(),
            total: snap.devices.len(),
            pass,
            warn,
            fail,
            info,
            flaps: snap.total_flaps(),
            poll_ms: snap.poll_duration_ms,
            channels,
        };
        self.area.queue_draw();
    }
}

fn draw_fleet_deck(cr: &cairo::Context, w: f64, h: f64, d: &FleetVisualData) {
    let pal = palette();
    let gap = 12.0;
    let left_w = 218.0;
    let mid_w = ((w - left_w - gap * 2.0) * 0.44).clamp(240.0, 380.0);
    let right_w = (w - left_w - mid_w - gap * 2.0).max(200.0);

    // --- Panel 1: Radial Health Arc Gauge ---
    draw_panel_box(cr, 0.0, 0.0, left_w, h, &pal);
    draw_kicker(cr, 14.0, 20.0, "FLEET HEALTH", &pal);

    let cx = left_w * 0.5;
    let cy = h * 0.60;
    let r = 46.0;
    let start_a = 0.78 * std::f64::consts::PI;
    let end_a = 2.22 * std::f64::consts::PI;
    let sweep_total = end_a - start_a;

    // Background track arc (MUST call new_path so show_text current point never draws a stray line!)
    cr.new_path();
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_width(8.0);
    cr.set_source_rgba(pal.track.0, pal.track.1, pal.track.2, pal.track.3);
    cr.arc(cx, cy, r, start_a, end_a);
    let _ = cr.stroke();

    // Active glowing value arc
    let frac = f64::from(d.health_pct.min(100)) / 100.0;
    let arc_col = if d.connected == 0 {
        (0.42, 0.48, 0.56)
    } else if d.health_pct >= 75 {
        (0.247, 0.725, 0.314) // #3fb950
    } else if d.health_pct >= 45 {
        (0.890, 0.702, 0.255) // #e3b341
    } else {
        (0.973, 0.3176, 0.286) // #f85149
    };

    if frac > 0.005 {
        let cur_end = start_a + sweep_total * frac;
        cr.new_path();
        cr.set_line_width(12.5);
        cr.set_source_rgba(arc_col.0, arc_col.1, arc_col.2, 0.18);
        cr.arc(cx, cy, r, start_a, cur_end);
        let _ = cr.stroke();

        cr.new_path();
        cr.set_line_width(8.0);
        cr.set_source_rgb(arc_col.0, arc_col.1, arc_col.2);
        cr.arc(cx, cy, r, start_a, cur_end);
        let _ = cr.stroke();
    }

    // Tick marks around outer perimeter
    cr.set_line_width(1.0);
    for i in 0..=10 {
        let a = start_a + sweep_total * (f64::from(i) / 10.0);
        let r0 = r + 7.0;
        let r1 = r + if i % 5 == 0 { 11.0 } else { 9.0 };
        cr.new_path();
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.45);
        cr.move_to(cx + a.cos() * r0, cy + a.sin() * r0);
        cr.line_to(cx + a.cos() * r1, cy + a.sin() * r1);
        let _ = cr.stroke();
    }

    // Center bold readout
    let pct_s = format!("{}%", d.health_pct);
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(20.0);
    cr.set_source_rgba(pal.fg.0, pal.fg.1, pal.fg.2, pal.fg.3);
    if let Ok(ext) = cr.text_extents(&pct_s) {
        cr.move_to(cx - ext.width() * 0.5, cy + 4.0);
        let _ = cr.show_text(&pct_s);
    }

    let conn_s = format!("{}/{} ONLINE", d.connected, d.total);
    cr.set_font_size(11.0);
    cr.set_source_rgba(arc_col.0, arc_col.1, arc_col.2, 0.95);
    if let Ok(ext) = cr.text_extents(&conn_s) {
        cr.move_to(cx - ext.width() * 0.5, cy + 21.0);
        let _ = cr.show_text(&conn_s);
    }

    // --- Panel 2: Check Distribution Stacked Bar + Latency & Flaps ---
    let mx = left_w + gap;
    draw_panel_box(cr, mx, 0.0, mid_w, h, &pal);
    draw_kicker(cr, mx + 14.0, 20.0, "DIAGNOSTIC CHECK DISTRIBUTION", &pal);

    let total_checks = (d.pass + d.warn + d.fail + d.info).max(1) as f64;
    let bx = mx + 14.0;
    let by = 36.0;
    let bw = mid_w - 28.0;
    let bh = 16.0;

    cr.set_source_rgba(pal.track.0, pal.track.1, pal.track.2, pal.track.3);
    rounded_rect(cr, bx, by, bw, bh, 5.0);
    let _ = cr.fill();

    let segs: [(usize, (f64, f64, f64), &str); 4] = [
        (d.pass, (0.247, 0.725, 0.314), "PASS"),
        (d.info, (0.220, 0.741, 0.973), "INFO"),
        (d.warn, (0.890, 0.702, 0.255), "WARN"),
        (d.fail, (0.973, 0.3176, 0.286), "FAIL"),
    ];
    let active_segs = segs.iter().filter(|(c, _, _)| *c > 0).count();
    let seg_gap = 2.0;
    let usable_bw = (bw - seg_gap * active_segs.saturating_sub(1) as f64).max(10.0);
    let mut cur_x = bx;
    let mut drawn = 0usize;
    for (count, col, _) in &segs {
        if *count == 0 {
            continue;
        }
        drawn += 1;
        let sw = if drawn == active_segs {
            (bx + bw - cur_x).max(4.0)
        } else {
            (usable_bw * (*count as f64 / total_checks)).max(4.0)
        };
        let draw_w = sw.min((bx + bw) - cur_x);
        if draw_w > 0.5 {
            cr.set_source_rgb(col.0, col.1, col.2);
            rounded_rect(cr, cur_x, by, draw_w, bh, 3.0);
            let _ = cr.fill();
            cur_x += draw_w + seg_gap;
        }
    }

    // Legend counters
    let leg_y = 72.0;
    let col_step = bw / 4.0;
    for (idx, (count, col, label)) in segs.iter().enumerate() {
        let lx = bx + (idx as f64) * col_step;
        cr.new_path();
        cr.set_source_rgb(col.0, col.1, col.2);
        cr.arc(lx + 4.0, leg_y - 3.5, 3.2, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();

        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(12.5);
        cr.set_source_rgba(pal.fg.0, pal.fg.1, pal.fg.2, pal.fg.3);
        cr.move_to(lx + 12.0, leg_y);
        let _ = cr.show_text(&count.to_string());

        cr.set_font_size(11.0);
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, pal.muted.3);
        cr.move_to(lx + 12.0, leg_y + 15.0);
        let _ = cr.show_text(label);
    }

    // Bottom horizontal divider + Poll Latency & Disconnect Flaps visual meter
    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, 0.85);
    cr.set_line_width(1.0);
    cr.move_to(bx, 104.5);
    cr.line_to(bx + bw, 104.5);
    let _ = cr.stroke();

    // Poll Latency meter bar
    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.0);
    cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, pal.muted.3);
    cr.move_to(bx, 123.0);
    let _ = cr.show_text("SCAN TIME");

    let poll_s = format!("{} ms", d.poll_ms);
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(12.0);
    cr.set_source_rgb(0.345, 0.651, 1.0);
    if let Ok(ext) = cr.text_extents(&poll_s) {
        cr.move_to(bx + bw * 0.56 - ext.width(), 123.0);
        let _ = cr.show_text(&poll_s);
    }

    let lat_bar_w = bw * 0.56;
    let lat_frac = (d.poll_ms as f64 / 40.0).clamp(0.10, 1.0);
    cr.set_source_rgba(pal.track.0, pal.track.1, pal.track.2, pal.track.3);
    rounded_rect(cr, bx, 132.0, lat_bar_w, 7.0, 3.5);
    let _ = cr.fill();
    cr.set_source_rgb(0.345, 0.651, 1.0);
    rounded_rect(cr, bx, 132.0, (lat_bar_w * lat_frac).max(16.0), 7.0, 3.5);
    let _ = cr.fill();

    // Flaps summary on right half (calm neutral when 0; red only on actual flaps)
    let fx = bx + bw * 0.64;
    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.0);
    cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, pal.muted.3);
    cr.move_to(fx, 123.0);
    let _ = cr.show_text("USB FLAPS");
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(13.0);
    if d.flaps == 0 {
        cr.set_source_rgba(pal.fg.0, pal.fg.1, pal.fg.2, 0.78);
    } else {
        cr.set_source_rgb(0.973, 0.3176, 0.286);
    }
    cr.move_to(fx, 142.0);
    let _ = cr.show_text(&format!("{} events", d.flaps));

    // --- Panel 3: Live Channel Signal Bar Matrix ---
    let rx = mx + mid_w + gap;
    draw_panel_box(cr, rx, 0.0, right_w, h, &pal);
    draw_kicker(cr, rx + 14.0, 21.0, "CHANNEL SIGNAL COMPARISON", &pal);

    let cx0 = rx + 14.0;
    let cw = right_w - 28.0;
    let count = d.channels.len().max(1);
    let row_h = ((h - 40.0) / count as f64).clamp(18.0, 32.0);
    let label_w = (cw * 0.38).clamp(112.0, 172.0);
    let pct_w = 56.0;
    let bar_x = cx0 + label_w;
    let bar_w = (cw - label_w - pct_w).max(40.0);

    for (idx, (name, kind, sig, v_mv, present)) in d.channels.iter().enumerate() {
        let ry = 33.0 + (idx as f64) * row_h;
        let mid_y = ry + row_h * 0.5;
        let col = match kind {
            TargetKind::Jtag => (0.220, 0.741, 0.973),
            TargetKind::Cheetah => (0.247, 0.725, 0.314),
            TargetKind::Renesas => (0.655, 0.545, 0.980),
        };

        // Tiny color swatch
        cr.new_path();
        cr.set_source_rgba(col.0, col.1, col.2, if *present { 0.95 } else { 0.32 });
        cr.arc(cx0 + 3.5, mid_y, 2.8, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();

        // Channel label in clean sans-serif (clipped cleanly to label_w)
        cr.save().ok();
        cr.rectangle(cx0 + 10.0, ry, label_w - 14.0, row_h);
        cr.clip();
        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(11.5);
        cr.set_source_rgba(
            pal.fg.0,
            pal.fg.1,
            pal.fg.2,
            if *present { 0.94 } else { 0.48 },
        );
        cr.move_to(cx0 + 11.0, mid_y + 4.0);
        let _ = cr.show_text(name);
        cr.restore().ok();

        // Track + value bar + 75% pass-gate tick
        let bh_s = 7.0;
        let by_s = mid_y - bh_s * 0.5;
        cr.set_source_rgba(pal.track.0, pal.track.1, pal.track.2, pal.track.3);
        rounded_rect(cr, bar_x, by_s, bar_w, bh_s, 3.5);
        let _ = cr.fill();

        if *present && *sig > 0 {
            let fill_col = if *sig >= 75 {
                col
            } else if *sig >= 45 {
                (0.890, 0.702, 0.255)
            } else {
                (0.973, 0.3176, 0.286)
            };
            let fw = (bar_w * (f64::from(*sig) / 100.0)).max(4.0);
            cr.set_source_rgb(fill_col.0, fill_col.1, fill_col.2);
            rounded_rect(cr, bar_x, by_s, fw, bh_s, 3.5);
            let _ = cr.fill();
        }

        // 75% pass gate tick
        let gate_x = (bar_x + bar_w * 0.75).round() + 0.5;
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.40);
        cr.set_line_width(1.0);
        cr.move_to(gate_x, by_s - 2.0);
        cr.line_to(gate_x, by_s + bh_s + 2.0);
        let _ = cr.stroke();

        // Right numeric readout (% or IDLE)
        let txt = if *present {
            format!("{sig:>3}%")
        } else {
            "IDLE".into()
        };
        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        if *present {
            cr.set_source_rgba(pal.fg.0, pal.fg.1, pal.fg.2, 0.92);
        } else {
            cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.52);
        }
        let _ = v_mv;
        if let Ok(ext) = cr.text_extents(&txt) {
            cr.move_to(rx + right_w - 14.0 - ext.width(), mid_y + 4.0);
            let _ = cr.show_text(&txt);
        }
    }
}

fn draw_panel_box(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, pal: &GaugePalette) {
    cr.set_source_rgb(pal.bg.0, pal.bg.1, pal.bg.2);
    rounded_rect(cr, x, y, w, h, 9.0);
    let _ = cr.fill();
    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, pal.border.3);
    cr.set_line_width(1.0);
    rounded_rect(cr, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 9.0);
    let _ = cr.stroke();
}

fn draw_kicker(cr: &cairo::Context, x: f64, y: f64, text: &str, pal: &GaugePalette) {
    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.0);
    cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.92);
    cr.move_to(x, y);
    let _ = cr.show_text(text);
}

// ============================================================================
// 2. Voltage Rail Tolerance Window Meter (0V .. 5.5V with ±5% green window)
// ============================================================================

#[derive(Clone)]
pub struct VoltageRailMeter {
    area: gtk4::DrawingArea,
    state: Rc<RefCell<(Option<u32>, u32)>>, // (measured_mv, nominal_mv)
}

impl VoltageRailMeter {
    pub fn new() -> Self {
        let area = gtk4::DrawingArea::builder()
            .content_height(54)
            .hexpand(true)
            .build();
        let state = Rc::new(RefCell::new((None, 3300)));
        let s_ref = Rc::clone(&state);
        area.set_draw_func(move |_da, cr, w, h| {
            let (meas, nom) = *s_ref.borrow();
            draw_voltage_rail_meter(cr, f64::from(w), f64::from(h), meas, nom);
        });
        Self { area, state }
    }

    pub fn widget(&self) -> &gtk4::DrawingArea {
        &self.area
    }

    pub fn update(&self, measured_mv: Option<u32>, nominal_mv: u32) {
        *self.state.borrow_mut() = (measured_mv, nominal_mv);
        self.area.queue_draw();
    }
}

fn draw_voltage_rail_meter(
    cr: &cairo::Context,
    w: f64,
    h: f64,
    measured_mv: Option<u32>,
    nominal_mv: u32,
) {
    let pal = palette();
    cr.set_source_rgb(pal.well.0, pal.well.1, pal.well.2);
    rounded_rect(cr, 0.0, 0.0, w, h, 8.0);
    let _ = cr.fill();
    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, pal.border.3);
    cr.set_line_width(1.0);
    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 8.0);
    let _ = cr.stroke();

    let pad_l = 14.0;
    let pad_r = 14.0;
    let title_w = 158.0;
    let readout_w = 138.0;
    let bar_x = pad_l + title_w;
    let bar_w = (w - pad_l - pad_r - title_w - readout_w).max(120.0);
    let bar_y = 14.0;
    let bar_h = 10.0;
    let max_mv = 5500.0;

    // Left label
    draw_kicker(cr, pad_l, 22.0, "TARGET RAIL METER", &pal);
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Normal,
    );
    cr.set_font_size(11.0);
    cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.85);
    cr.move_to(pad_l, 40.0);
    let _ = cr.show_text(&format!("NOM {:.2}V ±5%", f64::from(nominal_mv) / 1000.0));

    // Scale track
    cr.set_source_rgba(pal.track.0, pal.track.1, pal.track.2, pal.track.3);
    rounded_rect(cr, bar_x, bar_y, bar_w, bar_h, 4.0);
    let _ = cr.fill();

    // Safe ±5% nominal tolerance window (translucent emerald zone)
    let low_mv = f64::from(nominal_mv) * 0.93;
    let high_mv = (f64::from(nominal_mv) * 1.07).min(max_mv);
    let zx0 = bar_x + (low_mv / max_mv) * bar_w;
    let zx1 = bar_x + (high_mv / max_mv) * bar_w;
    cr.set_source_rgba(0.247, 0.725, 0.314, 0.28);
    cr.rectangle(zx0, bar_y - 2.0, (zx1 - zx0).max(4.0), bar_h + 4.0);
    let _ = cr.fill();
    cr.set_source_rgba(0.247, 0.725, 0.314, 0.72);
    cr.set_line_width(1.0);
    cr.rectangle(
        zx0 + 0.5,
        bar_y - 1.5,
        (zx1 - zx0 - 1.0).max(3.0),
        bar_h + 3.0,
    );
    let _ = cr.stroke();

    // Scale ticks (0V, 1.8V, 3.3V, 5.0V)
    cr.set_font_size(11.0);
    for (mv, lbl) in [
        (0.0, "0V"),
        (1800.0, "1.8V"),
        (3300.0, "3.3V"),
        (5000.0, "5.0V"),
    ] {
        let tx = (bar_x + (mv / max_mv) * bar_w).round() + 0.5;
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.45);
        cr.move_to(tx, bar_y + bar_h + 1.0);
        cr.line_to(tx, bar_y + bar_h + 4.0);
        let _ = cr.stroke();
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.82);
        cr.move_to((tx - 11.0).max(bar_x), bar_y + bar_h + 16.0);
        let _ = cr.show_text(lbl);
    }

    // Measured needle + fill + status text
    let (status_txt, status_col) = if let Some(mv) = measured_mv {
        let frac = (f64::from(mv) / max_mv).clamp(0.0, 1.0);
        let in_band = f64::from(mv) >= low_mv && f64::from(mv) <= high_mv;
        let col = if in_band {
            (0.247, 0.725, 0.314)
        } else if mv < 1200 {
            (0.973, 0.3176, 0.286)
        } else {
            (0.890, 0.702, 0.255)
        };
        let fill_w = (bar_w * frac).max(3.0);
        cr.set_source_rgba(col.0, col.1, col.2, 0.55);
        rounded_rect(cr, bar_x, bar_y + 1.5, fill_w, bar_h - 3.0, 2.5);
        let _ = cr.fill();

        // Glowing needle marker
        let nx = bar_x + bar_w * frac;
        cr.new_path();
        cr.set_source_rgba(col.0, col.1, col.2, 0.30);
        cr.arc(nx, bar_y + bar_h * 0.5, 7.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
        cr.new_path();
        cr.set_source_rgb(col.0, col.1, col.2);
        cr.arc(nx, bar_y + bar_h * 0.5, 3.6, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();

        let state_lbl = if in_band {
            "IN SPEC"
        } else if mv < 1200 {
            "BROWNOUT"
        } else {
            "DRIFT"
        };
        (format!("{:.2}V · {state_lbl}", f64::from(mv) / 1000.0), col)
    } else {
        ("NO RAIL".into(), (0.52, 0.58, 0.65))
    };

    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.5);
    cr.set_source_rgb(status_col.0, status_col.1, status_col.2);
    if let Ok(ext) = cr.text_extents(&status_txt) {
        cr.move_to(w - pad_r - ext.width(), 30.0);
        let _ = cr.show_text(&status_txt);
    }
}

// ============================================================================
// 3. JTAG TAP Scan Chain Block Topology Diagram
// ============================================================================

#[derive(Clone)]
pub struct TapChainDiagram {
    area: gtk4::DrawingArea,
    taps: Rc<RefCell<Vec<JtagTapDevice>>>,
}

impl TapChainDiagram {
    pub fn new() -> Self {
        let area = gtk4::DrawingArea::builder()
            .content_height(84)
            .hexpand(true)
            .build();
        let taps: Rc<RefCell<Vec<JtagTapDevice>>> = Rc::new(RefCell::new(Vec::new()));
        let t_ref = Rc::clone(&taps);
        area.set_draw_func(move |_da, cr, w, h| {
            draw_tap_chain(cr, f64::from(w), f64::from(h), &t_ref.borrow());
        });
        Self { area, taps }
    }

    pub fn widget(&self) -> &gtk4::DrawingArea {
        &self.area
    }

    pub fn update(&self, taps: &[JtagTapDevice]) {
        *self.taps.borrow_mut() = taps.to_vec();
        self.area.queue_draw();
    }
}

fn draw_tap_chain(cr: &cairo::Context, w: f64, h: f64, taps: &[JtagTapDevice]) {
    let pal = palette();
    cr.set_source_rgb(pal.well.0, pal.well.1, pal.well.2);
    rounded_rect(cr, 0.0, 0.0, w, h, 8.0);
    let _ = cr.fill();
    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, pal.border.3);
    cr.set_line_width(1.0);
    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 8.0);
    let _ = cr.stroke();

    let mid_y = h * 0.5;
    let pad = 14.0;

    // TDI & TDO endpoint pills
    draw_endpoint_tag(cr, pad, mid_y, "TDI", (0.220, 0.741, 0.973));
    draw_endpoint_tag(cr, w - pad - 38.0, mid_y, "TDO", (0.247, 0.725, 0.314));

    let chain_x0 = pad + 42.0;
    let chain_x1 = w - pad - 42.0;

    if taps.is_empty() {
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.40);
        cr.set_line_width(1.4);
        cr.set_dash(&[4.0, 4.0], 0.0);
        cr.move_to(chain_x0, mid_y);
        cr.line_to(chain_x1, mid_y);
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);

        let msg = "OPEN SCAN CHAIN — NO TAPS DETECTED";
        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.78);
        if let Ok(ext) = cr.text_extents(msg) {
            let rx = (w - ext.width()) * 0.5;
            cr.set_source_rgb(pal.well.0, pal.well.1, pal.well.2);
            cr.rectangle(rx - 6.0, mid_y - 9.0, ext.width() + 12.0, 18.0);
            let _ = cr.fill();
            cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.78);
            cr.move_to(rx, mid_y + 4.0);
            let _ = cr.show_text(msg);
        }
        return;
    }

    let n = taps.len().min(4);
    let span = (chain_x1 - chain_x0).max(80.0);
    let arrow_gap = 20.0;
    let box_w = ((span - arrow_gap * (n as f64 + 1.0)) / n as f64).clamp(118.0, 224.0);
    let total_used = box_w * n as f64 + arrow_gap * (n as f64 + 1.0);
    let start_x = chain_x0 + ((span - total_used) * 0.5).max(0.0);

    // Connect TDI -> first box
    draw_arrow(cr, chain_x0, mid_y, start_x + arrow_gap, mid_y, &pal);

    for (i, tap) in taps.iter().take(n).enumerate() {
        let bx = start_x + arrow_gap + (i as f64) * (box_w + arrow_gap);
        let by = 10.0;
        let bh = h - 20.0;
        let ok = tap.status == "Valid TAP";
        let col = if ok {
            (0.247, 0.725, 0.314)
        } else {
            (0.973, 0.3176, 0.286)
        };

        cr.set_source_rgba(col.0, col.1, col.2, 0.12);
        rounded_rect(cr, bx, by, box_w, bh, 6.0);
        let _ = cr.fill();
        cr.set_source_rgba(col.0, col.1, col.2, 0.65);
        cr.set_line_width(1.2);
        rounded_rect(cr, bx + 0.5, by + 0.5, box_w - 1.0, bh - 1.0, 6.0);
        let _ = cr.stroke();

        cr.save().ok();
        cr.rectangle(bx + 6.0, by, box_w - 12.0, bh);
        cr.clip();

        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgb(col.0, col.1, col.2);
        cr.move_to(bx + 9.0, by + 17.0);
        let _ = cr.show_text(&format!("TAP#{} · IR {}", tap.index, tap.ir_length));

        cr.set_font_size(11.5);
        cr.set_source_rgba(pal.fg.0, pal.fg.1, pal.fg.2, 0.95);
        cr.move_to(bx + 9.0, by + 35.0);
        let _ = cr.show_text(&format!("0x{:08X}", tap.idcode));

        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.90);
        cr.move_to(bx + 9.0, by + 52.0);
        let _ = cr.show_text(&tap.manufacturer);
        cr.restore().ok();

        let next_x = if i + 1 < n {
            bx + box_w + arrow_gap
        } else {
            chain_x1
        };
        draw_arrow(cr, bx + box_w, mid_y, next_x, mid_y, &pal);
    }
}

fn draw_endpoint_tag(cr: &cairo::Context, x: f64, mid_y: f64, text: &str, col: (f64, f64, f64)) {
    cr.set_source_rgba(col.0, col.1, col.2, 0.16);
    rounded_rect(cr, x, mid_y - 11.0, 38.0, 22.0, 5.0);
    let _ = cr.fill();
    cr.set_source_rgba(col.0, col.1, col.2, 0.65);
    cr.set_line_width(1.0);
    rounded_rect(cr, x + 0.5, mid_y - 10.5, 37.0, 21.0, 5.0);
    let _ = cr.stroke();
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.0);
    cr.set_source_rgb(col.0, col.1, col.2);
    cr.move_to(x + 8.0, mid_y + 4.0);
    let _ = cr.show_text(text);
}

fn draw_arrow(cr: &cairo::Context, x0: f64, y: f64, x1: f64, _y1: f64, pal: &GaugePalette) {
    cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.65);
    cr.set_line_width(1.3);
    cr.move_to(x0 + 1.0, y);
    cr.line_to(x1 - 3.0, y);
    let _ = cr.stroke();
    cr.move_to(x1 - 6.0, y - 3.5);
    cr.line_to(x1 - 1.0, y);
    cr.line_to(x1 - 6.0, y + 3.5);
    cr.close_path();
    let _ = cr.fill();
}

// ============================================================================
// 4. Renesas SCIF / UART Error Bar Chart & 6-LED Modem Line Bank
// ============================================================================

#[derive(Clone)]
pub struct UartHealthChart {
    area: gtk4::DrawingArea,
    uart: Rc<RefCell<Option<UartTelemetry>>>,
}

impl UartHealthChart {
    pub fn new() -> Self {
        let area = gtk4::DrawingArea::builder()
            .content_height(212)
            .hexpand(true)
            .build();
        let uart: Rc<RefCell<Option<UartTelemetry>>> = Rc::new(RefCell::new(None));
        let u_ref = Rc::clone(&uart);
        area.set_draw_func(move |_da, cr, w, h| {
            draw_uart_health(cr, f64::from(w), f64::from(h), u_ref.borrow().as_ref());
        });
        Self { area, uart }
    }

    pub fn widget(&self) -> &gtk4::DrawingArea {
        &self.area
    }

    pub fn update(&self, uart: Option<&UartTelemetry>) {
        *self.uart.borrow_mut() = uart.cloned();
        self.area.queue_draw();
    }
}

fn draw_uart_health(cr: &cairo::Context, w: f64, h: f64, uart: Option<&UartTelemetry>) {
    let pal = palette();
    cr.set_source_rgb(pal.well.0, pal.well.1, pal.well.2);
    rounded_rect(cr, 0.0, 0.0, w, h, 9.0);
    let _ = cr.fill();
    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, pal.border.3);
    cr.set_line_width(1.0);
    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 9.0);
    let _ = cr.stroke();

    draw_kicker(cr, 16.0, 20.0, "SCIF UART COUNTERS & MODEM LEDS", &pal);

    let Some(u) = uart else {
        // Standby front-panel view: dimmed 6-LED modem bank + clear status text
        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.78);
        let msg = "STANDBY — NO ACTIVE SCIF UART BRIDGE";
        if let Ok(ext) = cr.text_extents(msg) {
            cr.move_to(((w - ext.width()) * 0.5).max(16.0), 78.0);
            let _ = cr.show_text(msg);
        }
        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(11.0);
        let sub = "Connect a Renesas SCIF USB-UART bridge or select a Simulator profile.";
        if let Ok(ext) = cr.text_extents(sub) {
            cr.move_to(((w - ext.width()) * 0.5).max(16.0), 99.0);
            let _ = cr.show_text(sub);
        }

        let pad_l = 16.0;
        let plot_w = (w - 32.0).max(80.0);
        let led_y = h - 42.0;
        cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, 0.75);
        cr.set_line_width(1.0);
        cr.move_to(pad_l, led_y - 14.0);
        cr.line_to(pad_l + plot_w, led_y - 14.0);
        let _ = cr.stroke();
        let names = ["CTS", "DSR", "DCD", "RI", "RTS", "DTR"];
        let step = plot_w / 6.0;
        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        for (i, name) in names.iter().enumerate() {
            let lx = pad_l + step * (i as f64 + 0.5);
            cr.new_path();
            cr.set_source_rgba(pal.track.0, pal.track.1, pal.track.2, 0.85);
            cr.arc(lx, led_y + 4.0, 5.0, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.58);
            if let Ok(ext) = cr.text_extents(name) {
                cr.move_to(lx - ext.width() * 0.5, led_y + 25.0);
                let _ = cr.show_text(name);
            }
        }
        return;
    };

    // Right-aligned port/baud HUD
    let hud = format!("{} @ {} baud", u.port, u.baud_rate);
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.0);
    cr.set_source_rgb(0.655, 0.545, 0.980);
    if let Ok(ext) = cr.text_extents(&hud) {
        cr.move_to((w - 16.0 - ext.width()).max(230.0), 21.0);
        let _ = cr.show_text(&hud);
    }

    // Top Half: 4 Error Bars (Framing, Parity, Overrun, Break)
    let pad_l = 16.0;
    let pad_r = 16.0;
    let plot_w = (w - pad_l - pad_r).max(80.0);
    let bar_top = 46.0;
    let bar_h = 70.0;

    let metrics: [(&str, u32, (f64, f64, f64)); 4] = [
        ("FRAMING", u.framing_errors, (0.973, 0.3176, 0.286)),
        ("PARITY", u.parity_errors, (0.890, 0.702, 0.255)),
        ("OVERRUN", u.overrun_errors, (0.973, 0.3176, 0.286)),
        ("BREAK", u.break_count, (0.655, 0.545, 0.980)),
    ];
    let max_val = metrics.iter().map(|m| m.1).max().unwrap_or(0).max(5) as f64;
    let slot_w = plot_w / 4.0;
    let bw = (slot_w * 0.28).clamp(18.0, 34.0);

    // Baseline
    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, 0.85);
    cr.set_line_width(1.0);
    cr.move_to(pad_l, bar_top + bar_h + 0.5);
    cr.line_to(pad_l + plot_w, bar_top + bar_h + 0.5);
    let _ = cr.stroke();

    for (i, (label, val, col)) in metrics.iter().enumerate() {
        let cx = pad_l + slot_w * (i as f64 + 0.5);
        let bx = cx - bw * 0.5;
        let frac = if *val == 0 {
            0.0
        } else {
            (f64::from(*val) / max_val).clamp(0.16, 1.0)
        };
        let bh = (bar_h * frac).max(3.0);
        let by = bar_top + bar_h - bh;

        // Calm neutral tick when 0 errors; reserve bright color for actual faults
        let active_col = if *val == 0 { (0.38, 0.44, 0.53) } else { *col };

        cr.set_source_rgba(active_col.0, active_col.1, active_col.2, 0.26);
        rounded_rect(cr, bx, by, bw, bh, 3.5);
        let _ = cr.fill();
        cr.set_source_rgb(active_col.0, active_col.1, active_col.2);
        cr.rectangle(bx + 1.0, by, (bw - 2.0).max(2.0), 2.5);
        let _ = cr.fill();

        let val_s = val.to_string();
        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.5);
        if *val == 0 {
            cr.set_source_rgba(pal.fg.0, pal.fg.1, pal.fg.2, 0.75);
        } else {
            cr.set_source_rgb(active_col.0, active_col.1, active_col.2);
        }
        if let Ok(ext) = cr.text_extents(&val_s) {
            cr.move_to(cx - ext.width() * 0.5, by - 6.0);
            let _ = cr.show_text(&val_s);
        }

        cr.set_font_size(11.0);
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.88);
        if let Ok(ext) = cr.text_extents(label) {
            cr.move_to(cx - ext.width() * 0.5, bar_top + bar_h + 15.0);
            let _ = cr.show_text(label);
        }
    }

    // Bottom Half: 6-LED TIOCMGET Modem Line Indicator Strip
    let led_y = h - 42.0;
    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, 0.75);
    cr.move_to(pad_l, led_y - 14.0);
    cr.line_to(pad_l + plot_w, led_y - 14.0);
    let _ = cr.stroke();

    let leds: [(&str, bool); 6] = [
        ("CTS", u.cts),
        ("DSR", u.dsr),
        ("DCD", u.dcd),
        ("RI", u.ri),
        ("RTS", u.rts),
        ("DTR", u.dtr),
    ];
    let led_step = plot_w / 6.0;
    for (i, (name, on)) in leds.iter().enumerate() {
        let lx = pad_l + led_step * (i as f64 + 0.5);
        let col = if *on {
            (0.247, 0.725, 0.314)
        } else {
            (0.32, 0.37, 0.44)
        };
        if *on {
            cr.new_path();
            cr.set_source_rgba(col.0, col.1, col.2, 0.25);
            cr.arc(lx, led_y + 4.0, 9.5, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        }
        cr.new_path();
        cr.set_source_rgb(col.0, col.1, col.2);
        cr.arc(lx, led_y + 4.0, 5.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();

        cr.set_font_size(11.0);
        cr.set_source_rgba(pal.fg.0, pal.fg.1, pal.fg.2, if *on { 0.95 } else { 0.55 });
        if let Ok(ext) = cr.text_extents(name) {
            cr.move_to(lx - ext.width() * 0.5, led_y + 25.0);
            let _ = cr.show_text(name);
        }
    }
}

// ============================================================================
// 5. Bench Lab Soak Distribution Chart (Min/Avg/Max Signal Range + p95 Latency)
// ============================================================================

#[derive(Clone)]
pub struct SoakStatsChart {
    area: gtk4::DrawingArea,
    stats: Rc<RefCell<Vec<DeviceSoakStats>>>,
}

impl SoakStatsChart {
    pub fn new() -> Self {
        let area = gtk4::DrawingArea::builder()
            .content_height(184)
            .hexpand(true)
            .build();
        let stats: Rc<RefCell<Vec<DeviceSoakStats>>> = Rc::new(RefCell::new(Vec::new()));
        let s_ref = Rc::clone(&stats);
        area.set_draw_func(move |_da, cr, w, h| {
            draw_soak_chart(cr, f64::from(w), f64::from(h), &s_ref.borrow());
        });
        Self { area, stats }
    }

    pub fn widget(&self) -> &gtk4::DrawingArea {
        &self.area
    }

    pub fn update(&self, devices: &[DeviceSoakStats]) {
        *self.stats.borrow_mut() = devices.to_vec();
        self.area.queue_draw();
    }
}

fn draw_soak_chart(cr: &cairo::Context, w: f64, h: f64, stats: &[DeviceSoakStats]) {
    let pal = palette();
    cr.set_source_rgb(pal.well.0, pal.well.1, pal.well.2);
    rounded_rect(cr, 0.0, 0.0, w, h, 9.0);
    let _ = cr.fill();
    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, pal.border.3);
    cr.set_line_width(1.0);
    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 9.0);
    let _ = cr.stroke();

    draw_kicker(
        cr,
        14.0,
        20.0,
        "SIGNAL RANGE (MIN · AVG · MAX) & P95 LATENCY",
        &pal,
    );

    if stats.is_empty() {
        // Subtle calibrated scale guides in standby instead of a blank black rectangle
        let pad_x = 18.0;
        let gw = (w - pad_x * 2.0).max(80.0);
        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(11.0);
        for (frac, lbl) in [(0.0, "0%"), (0.5, "50%"), (0.75, "75% GATE"), (1.0, "100%")] {
            let gx = (pad_x + gw * frac).round() + 0.5;
            cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, 0.45);
            cr.set_dash(&[3.0, 4.0], 0.0);
            cr.move_to(gx, 32.0);
            cr.line_to(gx, h - 24.0);
            let _ = cr.stroke();
            cr.set_dash(&[], 0.0);
            cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.65);
            let tx = if frac > 0.9 { gx - 30.0 } else { gx - 10.0 };
            cr.move_to(tx.max(pad_x), h - 8.0);
            let _ = cr.show_text(lbl);
        }

        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(11.5);
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.92);
        let msg = "Start a soak test to plot per-channel stability bands & p95 latency.";
        if let Ok(ext) = cr.text_extents(msg) {
            let rx = ((w - ext.width()) * 0.5).max(16.0);
            cr.set_source_rgb(pal.well.0, pal.well.1, pal.well.2);
            cr.rectangle(rx - 8.0, h * 0.50 - 12.0, ext.width() + 16.0, 22.0);
            let _ = cr.fill();
            cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.92);
            cr.move_to(rx, h * 0.50 + 3.0);
            let _ = cr.show_text(msg);
        }
        return;
    }

    let pad_l = 14.0;
    let pad_r = 14.0;
    let rows = stats.len().min(6);
    let row_h = ((h - 38.0) / rows as f64).clamp(21.0, 27.0);
    let label_w = 148.0;
    let lat_w = 74.0;
    let bar_x = pad_l + label_w;
    let bar_w = (w - pad_l - pad_r - label_w - lat_w).max(80.0);

    // 75% gate vertical guide
    let gx = (bar_x + bar_w * 0.75).round() + 0.5;
    cr.set_source_rgba(0.247, 0.725, 0.314, 0.32);
    cr.set_dash(&[3.0, 3.0], 0.0);
    cr.move_to(gx, 30.0);
    cr.line_to(gx, h - 8.0);
    let _ = cr.stroke();
    cr.set_dash(&[], 0.0);

    for (i, d) in stats.iter().take(rows).enumerate() {
        let ry = 33.0 + (i as f64) * row_h;
        let cy = ry + row_h * 0.5;

        cr.save().ok();
        cr.rectangle(pad_l, ry, label_w - 8.0, row_h);
        cr.clip();
        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(11.5);
        cr.set_source_rgba(pal.fg.0, pal.fg.1, pal.fg.2, 0.94);
        cr.move_to(pad_l, cy + 4.0);
        let _ = cr.show_text(&d.label);
        cr.restore().ok();

        // Background 0..100 track
        cr.set_source_rgba(pal.track.0, pal.track.1, pal.track.2, pal.track.3);
        rounded_rect(cr, bar_x, cy - 3.5, bar_w, 7.0, 3.5);
        let _ = cr.fill();

        let col = if d.fail_cycles > 0 {
            (0.973, 0.3176, 0.286)
        } else if d.degraded_cycles > 0 {
            (0.890, 0.702, 0.255)
        } else {
            (0.247, 0.725, 0.314)
        };

        // Min..Max whisker range band
        let x_min = bar_x + (f64::from(d.min_signal.min(100)) / 100.0) * bar_w;
        let x_max = bar_x + (f64::from(d.max_signal.min(100)) / 100.0) * bar_w;
        let x_avg = bar_x + (d.avg_signal.clamp(0.0, 100.0) / 100.0) * bar_w;

        cr.set_source_rgba(col.0, col.1, col.2, 0.40);
        rounded_rect(cr, x_min, cy - 4.0, (x_max - x_min).max(4.0), 8.0, 3.0);
        let _ = cr.fill();

        // End caps + bold avg dot
        cr.set_source_rgb(col.0, col.1, col.2);
        cr.set_line_width(1.6);
        cr.move_to(x_min, cy - 5.5);
        cr.line_to(x_min, cy + 5.5);
        cr.move_to(x_max, cy - 5.5);
        cr.line_to(x_max, cy + 5.5);
        let _ = cr.stroke();

        cr.new_path();
        cr.arc(x_avg, cy, 4.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();

        // p95 latency readout on right
        let lat_s = format!("{:.1} ms", d.p95_latency_ms);
        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgb(0.345, 0.651, 1.0);
        if let Ok(ext) = cr.text_extents(&lat_s) {
            cr.move_to(w - pad_r - ext.width(), cy + 4.0);
            let _ = cr.show_text(&lat_s);
        }
    }
}
