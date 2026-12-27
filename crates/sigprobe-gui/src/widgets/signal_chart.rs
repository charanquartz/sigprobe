use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita as adw;
use sigprobe_core::model::ClockSweepPoint;
use std::cell::RefCell;
use std::rc::Rc;

struct ChartPalette {
    bg: (f64, f64, f64),
    border: (f64, f64, f64, f64),
    grid: (f64, f64, f64, f64),
    fg: (f64, f64, f64, f64),
    muted: (f64, f64, f64, f64),
}

fn palette_for_theme() -> ChartPalette {
    if adw::StyleManager::default().is_dark() {
        ChartPalette {
            bg: (0.035, 0.043, 0.059),          // Recessed #090b0f
            border: (0.137, 0.165, 0.212, 1.0), // Crisp hairline #232a36
            grid: (0.200, 0.245, 0.320, 0.34),
            fg: (0.902, 0.929, 0.953, 0.95),
            muted: (0.545, 0.592, 0.659, 0.85),
        }
    } else {
        ChartPalette {
            bg: (0.988, 0.992, 0.996),
            border: (0.816, 0.851, 0.902, 1.0),
            grid: (0.067, 0.094, 0.153, 0.13),
            fg: (0.067, 0.094, 0.153, 0.95),
            muted: (0.380, 0.435, 0.510, 0.88),
        }
    }
}

/// Dual-trace oscilloscope chart: Signal Quality % (primary phosphor trace + soft ribbon)
/// and Target Rail Voltage mV (secondary amber dashed trace, right-hand V axis) + HUD stats.
#[derive(Clone)]
pub struct SignalChart {
    area: gtk4::DrawingArea,
    title: Rc<RefCell<String>>,
    signal_points: Rc<RefCell<Vec<u8>>>,
    voltage_points: Rc<RefCell<Vec<u32>>>,
}

impl SignalChart {
    pub fn new(title: &str, accent: (f64, f64, f64)) -> Self {
        let area = gtk4::DrawingArea::builder()
            .content_height(212)
            .hexpand(true)
            .build();

        let title_rc = Rc::new(RefCell::new(title.to_string()));
        let signal_rc = Rc::new(RefCell::new(Vec::<u8>::new()));
        let voltage_rc = Rc::new(RefCell::new(Vec::<u32>::new()));

        let t_ref = Rc::clone(&title_rc);
        let s_ref = Rc::clone(&signal_rc);
        let v_ref = Rc::clone(&voltage_rc);

        area.set_draw_func(move |_da, cr, w, h| {
            draw_signal_scope(
                cr,
                f64::from(w),
                f64::from(h),
                &t_ref.borrow(),
                &s_ref.borrow(),
                &v_ref.borrow(),
                accent,
            );
        });

        Self {
            area,
            title: title_rc,
            signal_points: signal_rc,
            voltage_points: voltage_rc,
        }
    }

    pub fn widget(&self) -> &gtk4::DrawingArea {
        &self.area
    }

    pub fn update(&self, signal: &[u8], voltage_mv: &[u32]) {
        *self.signal_points.borrow_mut() = signal.to_vec();
        *self.voltage_points.borrow_mut() = voltage_mv.to_vec();
        let _ = self.title.borrow();
        self.area.queue_draw();
    }
}

fn draw_signal_scope(
    cr: &cairo::Context,
    w: f64,
    h: f64,
    title: &str,
    signal: &[u8],
    voltage_mv: &[u32],
    accent: (f64, f64, f64),
) {
    let pal = palette_for_theme();
    let has_voltage = voltage_mv.iter().any(|&v| v > 0);
    let pad_l = 44.0;
    let pad_r = if has_voltage { 54.0 } else { 18.0 };
    let pad_t = 34.0;
    let pad_b = 24.0;
    let plot_w = (w - pad_l - pad_r).max(10.0);
    let plot_h = (h - pad_t - pad_b).max(10.0);

    cr.set_source_rgb(pal.bg.0, pal.bg.1, pal.bg.2);
    rounded_rect(cr, 0.0, 0.0, w, h, 9.0);
    let _ = cr.fill();

    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, pal.border.3);
    cr.set_line_width(1.0);
    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 9.0);
    let _ = cr.stroke();

    // Vertical oscilloscope graticule divisions
    cr.set_source_rgba(pal.grid.0, pal.grid.1, pal.grid.2, pal.grid.3 * 0.65);
    cr.set_line_width(1.0);
    for col in 1..6 {
        let x = (pad_l + plot_w * (f64::from(col) / 6.0)).round() + 0.5;
        cr.move_to(x, pad_t);
        cr.line_to(x, pad_t + plot_h);
        let _ = cr.stroke();
    }

    // Horizontal scale grid (Signal %) + right-hand voltage ticks
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Normal,
    );
    cr.set_font_size(9.5);
    for step in [0u8, 25, 50, 75, 100] {
        let y = (pad_t + plot_h * (1.0 - f64::from(step) / 100.0)).round() + 0.5;
        if step == 75 {
            cr.set_source_rgba(0.247, 0.725, 0.314, 0.34);
            cr.set_dash(&[3.0, 4.0], 0.0);
        } else {
            cr.set_source_rgba(pal.grid.0, pal.grid.1, pal.grid.2, pal.grid.3);
            cr.set_dash(&[], 0.0);
        }
        cr.set_line_width(1.0);
        cr.move_to(pad_l, y);
        cr.line_to(pad_l + plot_w, y);
        let _ = cr.stroke();

        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, pal.muted.3);
        cr.move_to(7.0, y + 3.0);
        let _ = cr.show_text(&format!("{step:>3}%"));

        if has_voltage && (step == 0 || step == 50 || step == 100) {
            let v_label = match step {
                100 => "5.5V",
                50 => "2.8V",
                _ => "0.0V",
            };
            cr.set_source_rgba(0.890, 0.702, 0.255, 0.78);
            cr.move_to(pad_l + plot_w + 11.0, y + 3.0);
            let _ = cr.show_text(v_label);
        }
    }
    cr.set_dash(&[], 0.0);

    // Kicker Title left (compact on narrow widths to prevent overlap with right-aligned HUD)
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(10.0);
    cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.92);
    cr.move_to(pad_l, 20.0);
    let shown_title = if w < 540.0 { "SIGNAL SCOPE" } else { title };
    let _ = cr.show_text(shown_title);

    // Live readout + min/avg/max summary right-aligned
    let latest_sig = signal.last().copied().unwrap_or(0);
    let latest_mv = voltage_mv.last().copied().unwrap_or(0);
    let readout = if !signal.is_empty() {
        let min_s = *signal.iter().min().unwrap_or(&0);
        let max_s = *signal.iter().max().unwrap_or(&0);
        let avg_s = signal.iter().map(|&v| f64::from(v)).sum::<f64>() / signal.len() as f64;
        if w < 540.0 {
            if latest_mv > 0 {
                format!(
                    "NOW {latest_sig}% · {min_s}–{max_s}% │ {:.2}V",
                    f64::from(latest_mv) / 1000.0
                )
            } else {
                format!("NOW {latest_sig}% · {min_s}–{max_s}%")
            }
        } else if latest_mv > 0 {
            format!(
                "NOW {latest_sig}% · MIN {min_s}% · AVG {avg_s:.0}% · MAX {max_s}%  │  {:.2}V",
                f64::from(latest_mv) / 1000.0
            )
        } else {
            format!("NOW {latest_sig}% · MIN {min_s}% · AVG {avg_s:.0}% · MAX {max_s}%")
        }
    } else {
        "COLLECTING…".into()
    };

    cr.set_font_size(10.0);
    if let Ok(ext) = cr.text_extents(&readout) {
        let rx = (w - 14.0 - ext.width()).max(pad_l + 96.0);
        cr.set_source_rgb(accent.0, accent.1, accent.2);
        cr.move_to(rx, 20.0);
        let _ = cr.show_text(&readout);
    }

    if signal.is_empty() {
        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, pal.muted.3);
        cr.move_to(pad_l + 8.0, pad_t + plot_h * 0.5);
        let _ = cr.show_text("Waiting for telemetry samples…");
        return;
    }

    let n = signal.len();
    let y_for_sig = |val: u8| -> f64 { pad_t + plot_h * (1.0 - f64::from(val.min(100)) / 100.0) };
    let sig_coords: Vec<(f64, f64)> = if n == 1 {
        let y = y_for_sig(signal[0]);
        vec![(pad_l, y), (pad_l + plot_w, y)]
    } else {
        signal
            .iter()
            .enumerate()
            .map(|(i, &val)| (pad_l + (i as f64 / (n - 1) as f64) * plot_w, y_for_sig(val)))
            .collect()
    };

    // Subtle soft glow gradient under primary trace (kept light & refined, never heavy)
    let grad = cairo::LinearGradient::new(0.0, pad_t, 0.0, pad_t + plot_h);
    grad.add_color_stop_rgba(0.0, accent.0, accent.1, accent.2, 0.14);
    grad.add_color_stop_rgba(0.6, accent.0, accent.1, accent.2, 0.04);
    grad.add_color_stop_rgba(1.0, accent.0, accent.1, accent.2, 0.0);
    cr.move_to(sig_coords[0].0, pad_t + plot_h);
    for &(x, y) in &sig_coords {
        cr.line_to(x, y);
    }
    cr.line_to(sig_coords[sig_coords.len() - 1].0, pad_t + plot_h);
    cr.close_path();
    let _ = cr.set_source(&grad);
    let _ = cr.fill();

    // Secondary rail voltage trace (0..5500 mV)
    if has_voltage && voltage_mv.len() == n {
        let y_for_mv = |mv: u32| -> f64 {
            let frac = (f64::from(mv) / 5500.0).clamp(0.0, 1.0);
            pad_t + plot_h * (1.0 - frac)
        };
        let volt_coords: Vec<(f64, f64)> = if n == 1 {
            let y = y_for_mv(voltage_mv[0]);
            vec![(pad_l, y), (pad_l + plot_w, y)]
        } else {
            voltage_mv
                .iter()
                .enumerate()
                .map(|(i, &mv)| (pad_l + (i as f64 / (n - 1) as f64) * plot_w, y_for_mv(mv)))
                .collect()
        };
        cr.set_source_rgba(0.890, 0.702, 0.255, 0.85);
        cr.set_line_width(1.4);
        cr.set_dash(&[4.0, 3.0], 0.0);
        for (i, &(x, y)) in volt_coords.iter().enumerate() {
            if i == 0 {
                cr.move_to(x, y);
            } else {
                cr.line_to(x, y);
            }
        }
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);
    }

    // Phosphor outer bloom + crisp core trace
    cr.set_line_join(cairo::LineJoin::Round);
    cr.set_line_cap(cairo::LineCap::Round);
    for (lw, alpha) in [(4.5, 0.16), (1.9, 1.0)] {
        cr.set_source_rgba(accent.0, accent.1, accent.2, alpha);
        cr.set_line_width(lw);
        for (i, &(x, y)) in sig_coords.iter().enumerate() {
            if i == 0 {
                cr.move_to(x, y);
            } else {
                cr.line_to(x, y);
            }
        }
        let _ = cr.stroke();
    }

    // Glowing live endpoint marker
    let &(lx, ly) = sig_coords.last().unwrap_or(&(pad_l + plot_w, pad_t));
    cr.new_path();
    cr.set_source_rgba(accent.0, accent.1, accent.2, 0.28);
    cr.arc(lx, ly, 6.5, 0.0, std::f64::consts::TAU);
    let _ = cr.fill();
    cr.new_path();
    cr.set_source_rgb(accent.0, accent.1, accent.2);
    cr.arc(lx, ly, 3.0, 0.0, std::f64::consts::TAU);
    let _ = cr.fill();

    // Bottom legend
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Normal,
    );
    cr.set_font_size(9.0);
    cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, pal.muted.3);
    cr.move_to(pad_l, h - 7.0);
    let legend = if has_voltage {
        format!("{n} samples · — Signal %   --- Rail Voltage (V)   --- 75% Pass Gate")
    } else {
        format!("{n} samples · — Signal %   --- 75% Pass Gate")
    };
    let _ = cr.show_text(&legend);
}

#[derive(Clone)]
pub struct ClockSweepChart {
    area: gtk4::DrawingArea,
    points: Rc<RefCell<Vec<ClockSweepPoint>>>,
    title: Rc<RefCell<String>>,
}

impl ClockSweepChart {
    pub fn new(title: &str) -> Self {
        let area = gtk4::DrawingArea::builder()
            .content_height(212)
            .hexpand(true)
            .build();

        let points = Rc::new(RefCell::new(Vec::<ClockSweepPoint>::new()));
        let title_rc = Rc::new(RefCell::new(title.to_string()));
        let p_ref = Rc::clone(&points);
        let t_ref = Rc::clone(&title_rc);

        area.set_draw_func(move |_da, cr, w, h| {
            draw_clock_sweep(
                cr,
                f64::from(w),
                f64::from(h),
                &t_ref.borrow(),
                &p_ref.borrow(),
            );
        });

        Self {
            area,
            points,
            title: title_rc,
        }
    }

    pub fn widget(&self) -> &gtk4::DrawingArea {
        &self.area
    }

    pub fn update(&self, sweep: &[ClockSweepPoint]) {
        *self.points.borrow_mut() = sweep.to_vec();
        let _ = self.title.borrow();
        self.area.queue_draw();
    }
}

fn draw_clock_sweep(cr: &cairo::Context, w: f64, h: f64, title: &str, points: &[ClockSweepPoint]) {
    let pal = palette_for_theme();
    let pad_l = 18.0;
    let pad_r = 16.0;
    let pad_t = 46.0;
    let pad_b = 34.0;
    let plot_w = (w - pad_l - pad_r).max(10.0);
    let plot_h = (h - pad_t - pad_b).max(10.0);

    cr.set_source_rgb(pal.bg.0, pal.bg.1, pal.bg.2);
    rounded_rect(cr, 0.0, 0.0, w, h, 9.0);
    let _ = cr.fill();

    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, pal.border.3);
    cr.set_line_width(1.0);
    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 9.0);
    let _ = cr.stroke();

    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(10.0);
    cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, 0.92);
    cr.move_to(pad_l, 20.0);
    let _ = cr.show_text(title);

    if points.is_empty() {
        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, pal.muted.3);
        let msg = "No sweep data yet — press Probe (Ctrl+R) or pick a Simulator mode.";
        if let Ok(ext) = cr.text_extents(msg) {
            cr.move_to(((w - ext.width()) * 0.5).max(pad_l), pad_t + plot_h * 0.5);
        } else {
            cr.move_to(pad_l, pad_t + plot_h * 0.5);
        }
        let _ = cr.show_text(msg);
        return;
    }

    for frac in [0.0, 0.5, 1.0] {
        let y = (pad_t + plot_h * (1.0 - frac)).round() + 0.5;
        cr.set_source_rgba(pal.grid.0, pal.grid.1, pal.grid.2, pal.grid.3);
        cr.move_to(pad_l, y);
        cr.line_to(pad_l + plot_w, y);
        let _ = cr.stroke();
    }

    let slot_w = plot_w / points.len() as f64;
    let bar_w = (slot_w * 0.48).clamp(24.0, 56.0);

    for (idx, pt) in points.iter().enumerate() {
        let cx = pad_l + slot_w * (idx as f64 + 0.5);
        let frac = (pt.pass_rate_pct / 100.0).clamp(0.0, 1.0);
        let bh = (plot_h * frac).max(3.0);
        let bx = cx - bar_w * 0.5;
        let by = pad_t + plot_h - bh;

        let col = if pt.ok {
            (0.247, 0.725, 0.314) // #3fb950
        } else if pt.pass_rate_pct > 50.0 {
            (0.890, 0.702, 0.255) // #e3b341
        } else {
            (0.973, 0.3176, 0.286) // #f85149
        };

        // Spectrum-analyzer translucent body + crisp glowing top cap
        cr.set_source_rgba(col.0, col.1, col.2, 0.22);
        rounded_rect(cr, bx, by, bar_w, bh, 4.0);
        let _ = cr.fill();

        cr.set_source_rgba(col.0, col.1, col.2, 0.55);
        cr.set_line_width(1.0);
        rounded_rect(
            cr,
            bx + 0.5,
            by + 0.5,
            bar_w - 1.0,
            (bh - 1.0).max(1.0),
            4.0,
        );
        let _ = cr.stroke();

        cr.set_source_rgb(col.0, col.1, col.2);
        cr.rectangle(bx + 1.0, by, (bar_w - 2.0).max(2.0), 2.5);
        let _ = cr.fill();

        let freq_lbl = if pt.freq_khz >= 1000 {
            format!("{}M", pt.freq_khz / 1000)
        } else {
            format!("{}k", pt.freq_khz)
        };
        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(10.0);
        cr.set_source_rgba(pal.fg.0, pal.fg.1, pal.fg.2, pal.fg.3);
        if let Ok(ext) = cr.text_extents(&freq_lbl) {
            cr.move_to(cx - ext.width() * 0.5, h - 17.0);
            let _ = cr.show_text(&freq_lbl);
        }

        if pt.jitter_ns > 0.0 {
            let jit_lbl = format!("{:.1}ns", pt.jitter_ns);
            cr.select_font_face(
                "monospace",
                cairo::FontSlant::Normal,
                cairo::FontWeight::Normal,
            );
            cr.set_font_size(8.5);
            cr.set_source_rgba(pal.muted.0, pal.muted.1, pal.muted.2, pal.muted.3);
            if let Ok(ext) = cr.text_extents(&jit_lbl) {
                cr.move_to(cx - ext.width() * 0.5, h - 5.0);
                let _ = cr.show_text(&jit_lbl);
            }
        }

        let pct_lbl = format!("{:.0}%", pt.pass_rate_pct);
        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(9.5);
        cr.set_source_rgba(col.0, col.1, col.2, 0.96);
        if let Ok(ext) = cr.text_extents(&pct_lbl) {
            cr.move_to(cx - ext.width() * 0.5, (by - 6.0).max(35.0));
            let _ = cr.show_text(&pct_lbl);
        }
    }
}

/// Recessed precision mini-oscilloscope sparkline for hardware fleet cards.
/// Uses subtle graticule + phosphor trace line with a shallow soft glow (never a flat pastel brick).
#[derive(Clone)]
pub struct MiniSparkline {
    area: gtk4::DrawingArea,
    points: Rc<RefCell<Vec<u8>>>,
    accent: Rc<RefCell<(f64, f64, f64)>>,
}

impl MiniSparkline {
    pub fn new(accent: (f64, f64, f64)) -> Self {
        let area = gtk4::DrawingArea::builder()
            .content_height(42)
            .hexpand(true)
            .build();
        let points = Rc::new(RefCell::new(Vec::<u8>::new()));
        let accent_rc = Rc::new(RefCell::new(accent));

        let p_ref = Rc::clone(&points);
        let a_ref = Rc::clone(&accent_rc);
        area.set_draw_func(move |_da, cr, w, h| {
            let pal = palette_for_theme();
            let w = f64::from(w);
            let h = f64::from(h);
            let pts = p_ref.borrow();
            let col = *a_ref.borrow();

            cr.set_source_rgb(pal.bg.0, pal.bg.1, pal.bg.2);
            rounded_rect(cr, 0.0, 0.0, w, h, 7.0);
            let _ = cr.fill();

            cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, pal.border.3);
            cr.set_line_width(1.0);
            rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 7.0);
            let _ = cr.stroke();

            // Subtle scope grid lines (50% solid faint, 75% dashed)
            let pad_x = 8.0;
            let pad_y = 6.0;
            let pw = (w - pad_x * 2.0).max(4.0);
            let ph = (h - pad_y * 2.0).max(4.0);

            for col_i in 1..5 {
                let gx = (pad_x + pw * (f64::from(col_i) / 5.0)).round() + 0.5;
                cr.set_source_rgba(pal.grid.0, pal.grid.1, pal.grid.2, pal.grid.3 * 0.45);
                cr.move_to(gx, pad_y);
                cr.line_to(gx, pad_y + ph);
                let _ = cr.stroke();
            }

            let y75 = (pad_y + ph * 0.25).round() + 0.5;
            cr.set_source_rgba(pal.grid.0, pal.grid.1, pal.grid.2, pal.grid.3 * 0.9);
            cr.set_dash(&[2.5, 3.5], 0.0);
            cr.move_to(pad_x, y75);
            cr.line_to(pad_x + pw, y75);
            let _ = cr.stroke();
            cr.set_dash(&[], 0.0);

            if pts.is_empty() {
                return;
            }
            let n = pts.len();
            // Auto-zoom slightly when all samples are high so subtle signal ripple is legible!
            let min_p = *pts.iter().min().unwrap_or(&0);
            let low_bound = if min_p >= 60 { 50.0 } else { 0.0 };
            let span = 100.0 - low_bound;

            let y_of = |v: u8| -> f64 {
                let norm = ((f64::from(v.min(100)) - low_bound) / span).clamp(0.0, 1.0);
                pad_y + ph * (1.0 - norm)
            };

            // When only 1 sample has arrived so far, span cleanly across the scope instead of a lone dot
            let coords: Vec<(f64, f64)> = if n == 1 {
                let y = y_of(pts[0]);
                vec![(pad_x, y), (pad_x + pw, y)]
            } else {
                pts.iter()
                    .enumerate()
                    .map(|(i, &v)| (pad_x + (i as f64 / (n - 1) as f64) * pw, y_of(v)))
                    .collect()
            };

            // Shallow top-to-bottom trace ribbon (0.12 -> 0.0) so it never looks like a solid brick
            let grad = cairo::LinearGradient::new(0.0, pad_y, 0.0, pad_y + ph);
            grad.add_color_stop_rgba(0.0, col.0, col.1, col.2, 0.14);
            grad.add_color_stop_rgba(0.55, col.0, col.1, col.2, 0.03);
            grad.add_color_stop_rgba(1.0, col.0, col.1, col.2, 0.0);
            cr.move_to(coords[0].0, pad_y + ph);
            for &(x, y) in &coords {
                cr.line_to(x, y);
            }
            cr.line_to(coords[coords.len() - 1].0, pad_y + ph);
            cr.close_path();
            let _ = cr.set_source(&grad);
            let _ = cr.fill();

            // Phosphor glow + crisp trace line
            cr.set_line_join(cairo::LineJoin::Round);
            cr.set_line_cap(cairo::LineCap::Round);
            for (lw, alpha) in [(3.8, 0.18), (1.7, 1.0)] {
                cr.set_source_rgba(col.0, col.1, col.2, alpha);
                cr.set_line_width(lw);
                for (i, &(x, y)) in coords.iter().enumerate() {
                    if i == 0 {
                        cr.move_to(x, y);
                    } else {
                        cr.line_to(x, y);
                    }
                }
                let _ = cr.stroke();
            }

            // Live pulsing endpoint dot
            let &(lx, ly) = coords.last().unwrap_or(&(pad_x + pw, pad_y));
            cr.new_path();
            cr.set_source_rgba(col.0, col.1, col.2, 0.30);
            cr.arc(lx, ly, 4.8, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.new_path();
            cr.set_source_rgb(col.0, col.1, col.2);
            cr.arc(lx, ly, 2.3, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        });

        Self {
            area,
            points,
            accent: accent_rc,
        }
    }

    pub fn widget(&self) -> &gtk4::DrawingArea {
        &self.area
    }

    pub fn update(&self, pts: &[u8], accent: (f64, f64, f64)) {
        *self.points.borrow_mut() = pts.to_vec();
        *self.accent.borrow_mut() = accent;
        self.area.queue_draw();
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
