use gtk4::cairo;
use gtk4::prelude::*;
use libadwaita as adw;
use sigprobe_core::flasher::{FlashOpKind, FlashOpResult};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SectorState {
    Blank,
    Loaded,
    Verified,
    Fault,
}

#[derive(Clone)]
struct FlashMapState {
    base_addr: u64,
    bank_len: u64,
    image_bytes: u64,
    sector_state: SectorState,
    completed_stage: u8, // 0=idle, 1=parse, 2=erase, 3=program, 4=verify, 5=reset
    failed_stage: Option<u8>,
}

impl Default for FlashMapState {
    fn default() -> Self {
        Self {
            base_addr: 0,
            bank_len: 65_536,
            image_bytes: 0,
            sector_state: SectorState::Blank,
            completed_stage: 0,
            failed_stage: None,
        }
    }
}

/// SEGGER J-Flash / Renesas RFP–inspired visual Flash Memory Sector Map + 5-Stage Pipeline Stepper.
#[derive(Clone)]
pub struct FlashMemoryMap {
    area: gtk4::DrawingArea,
    state: Rc<RefCell<FlashMapState>>,
}

impl FlashMemoryMap {
    pub fn new() -> Self {
        let area = gtk4::DrawingArea::builder()
            .content_height(108)
            .hexpand(true)
            .build();
        let state = Rc::new(RefCell::new(FlashMapState::default()));
        let s_ref = Rc::clone(&state);
        area.set_draw_func(move |_da, cr, w, h| {
            draw_flash_map(cr, f64::from(w), f64::from(h), &s_ref.borrow());
        });
        Self { area, state }
    }

    pub fn widget(&self) -> &gtk4::DrawingArea {
        &self.area
    }

    pub fn set_window(&self, base_addr: u64, bank_len: u64) {
        let mut st = self.state.borrow_mut();
        st.base_addr = base_addr;
        st.bank_len = bank_len.max(4096);
        drop(st);
        self.area.queue_draw();
    }

    pub fn update_from_result(&self, res: &FlashOpResult, base_addr: u64, bank_len: u64) {
        let mut st = self.state.borrow_mut();
        st.base_addr = base_addr;
        st.bank_len = bank_len.max(4096);
        if let Some(info) = &res.image_info {
            st.image_bytes = info.payload_bytes as u64;
        } else if res.bytes_processed > 0 {
            st.image_bytes = res.bytes_processed as u64;
        }

        match res.op {
            FlashOpKind::Inspect => {
                st.sector_state = if res.ok {
                    SectorState::Loaded
                } else {
                    SectorState::Fault
                };
                st.completed_stage = if res.ok { 1 } else { 0 };
                st.failed_stage = if res.ok { None } else { Some(1) };
            }
            FlashOpKind::Erase => {
                st.sector_state = if res.ok {
                    SectorState::Blank
                } else {
                    SectorState::Fault
                };
                st.completed_stage = if res.ok { 2 } else { 1 };
                st.failed_stage = if res.ok { None } else { Some(2) };
            }
            FlashOpKind::Write => {
                st.sector_state = if res.ok {
                    SectorState::Verified
                } else {
                    SectorState::Fault
                };
                st.completed_stage = if res.ok { 5 } else { 3 };
                st.failed_stage = if res.ok { None } else { Some(3) };
            }
            FlashOpKind::Verify => {
                st.sector_state = if res.ok {
                    SectorState::Verified
                } else {
                    SectorState::Fault
                };
                st.completed_stage = if res.ok { 4 } else { 3 };
                st.failed_stage = if res.ok { None } else { Some(4) };
            }
            FlashOpKind::BlankCheck | FlashOpKind::Readback => {
                if !res.ok {
                    st.sector_state = SectorState::Fault;
                    st.failed_stage = Some(4);
                } else {
                    st.failed_stage = None;
                }
            }
        }
        drop(st);
        self.area.queue_draw();
    }
}

fn draw_flash_map(cr: &cairo::Context, w: f64, h: f64, st: &FlashMapState) {
    let dark = adw::StyleManager::default().is_dark();
    let (bg, border, empty_cell, fg, muted) = if dark {
        (
            (0.035, 0.043, 0.059),
            (0.141, 0.169, 0.220, 1.0),
            (0.118, 0.145, 0.192),
            (0.902, 0.929, 0.953, 0.95),
            (0.545, 0.592, 0.659, 0.85),
        )
    } else {
        (
            (0.975, 0.984, 0.994),
            (0.816, 0.851, 0.902, 1.0),
            (0.870, 0.895, 0.930),
            (0.067, 0.094, 0.153, 0.95),
            (0.380, 0.435, 0.510, 0.88),
        )
    };

    cr.set_source_rgb(bg.0, bg.1, bg.2);
    rounded_rect(cr, 0.0, 0.0, w, h, 8.0);
    let _ = cr.fill();
    cr.set_source_rgba(border.0, border.1, border.2, border.3);
    cr.set_line_width(1.0);
    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 8.0);
    let _ = cr.stroke();

    let pad = 12.0;
    let inner_w = (w - pad * 2.0).max(120.0);

    // Header row: Sector Map title + footprint summary
    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.0);
    cr.set_source_rgba(muted.0, muted.1, muted.2, 0.92);
    cr.move_to(pad, 19.0);
    let _ = cr.show_text(&format!(
        "FLASH BANK SECTOR MAP · 0x{:08X} – 0x{:08X}",
        st.base_addr,
        st.base_addr.saturating_add(st.bank_len.saturating_sub(1))
    ));

    let pct = ((st.image_bytes as f64 / st.bank_len.max(1) as f64) * 100.0).clamp(0.0, 100.0);
    let usage = if st.image_bytes > 0 {
        format!("{} / {} B ({pct:.1}%)", st.image_bytes, st.bank_len)
    } else {
        format!("0 / {} B (BLANK)", st.bank_len)
    };
    cr.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.0);
    cr.set_source_rgba(fg.0, fg.1, fg.2, 0.92);
    if let Ok(ext) = cr.text_extents(&usage) {
        cr.move_to((w - pad - ext.width()).max(pad + 260.0), 19.0);
        let _ = cr.show_text(&usage);
    }

    // 32-Sector Visual Grid Bar
    let sectors = 32usize;
    let gap = 3.0;
    let cell_w = ((inner_w - gap * (sectors - 1) as f64) / sectors as f64).max(4.0);
    let used_cells = if st.image_bytes == 0 || st.sector_state == SectorState::Blank {
        0
    } else {
        ((st.image_bytes as f64 / st.bank_len.max(1) as f64) * sectors as f64)
            .ceil()
            .clamp(1.0, sectors as f64) as usize
    };
    let active_col = match st.sector_state {
        SectorState::Blank => empty_cell,
        SectorState::Loaded => (0.220, 0.741, 0.973),
        SectorState::Verified => (0.247, 0.725, 0.314),
        SectorState::Fault => (0.973, 0.3176, 0.286),
    };

    let sy = 29.0;
    let sh = 24.0;
    for i in 0..sectors {
        let sx = pad + (i as f64) * (cell_w + gap);
        if i < used_cells {
            cr.set_source_rgba(active_col.0, active_col.1, active_col.2, 0.35);
            rounded_rect(cr, sx, sy, cell_w, sh, 2.5);
            let _ = cr.fill();
            cr.set_source_rgb(active_col.0, active_col.1, active_col.2);
            cr.rectangle(sx, sy, cell_w, 3.0);
            let _ = cr.fill();
        } else {
            cr.set_source_rgb(empty_cell.0, empty_cell.1, empty_cell.2);
            rounded_rect(cr, sx, sy, cell_w, sh, 2.5);
            let _ = cr.fill();
        }
    }

    // Bottom 5-Stage Flash Pipeline Stepper
    let stages: [(u8, &str); 5] = [
        (1, "1. PARSE"),
        (2, "2. ERASE"),
        (3, "3. PROGRAM"),
        (4, "4. VERIFY"),
        (5, "5. RESET"),
    ];
    let py = 66.0;
    let ph = 26.0;
    let step_gap = 8.0;
    let pill_w = (inner_w - step_gap * 4.0) / 5.0;

    for (idx, (num, lbl)) in stages.iter().enumerate() {
        let px = pad + (idx as f64) * (pill_w + step_gap);
        let (fill_rgba, stroke_rgba, text_rgba) = if st.failed_stage == Some(*num) {
            (
                (0.973, 0.3176, 0.286, 0.22),
                (0.973, 0.3176, 0.286, 0.78),
                (0.973, 0.3176, 0.286, 1.0),
            )
        } else if st.completed_stage >= *num {
            (
                (0.247, 0.725, 0.314, 0.18),
                (0.247, 0.725, 0.314, 0.65),
                (0.247, 0.725, 0.314, 1.0),
            )
        } else {
            (
                (empty_cell.0, empty_cell.1, empty_cell.2, 0.55),
                (border.0, border.1, border.2, 0.85),
                (muted.0, muted.1, muted.2, 0.75),
            )
        };

        cr.set_source_rgba(fill_rgba.0, fill_rgba.1, fill_rgba.2, fill_rgba.3);
        rounded_rect(cr, px, py, pill_w, ph, 5.0);
        let _ = cr.fill();
        cr.set_source_rgba(stroke_rgba.0, stroke_rgba.1, stroke_rgba.2, stroke_rgba.3);
        cr.set_line_width(1.0);
        rounded_rect(cr, px + 0.5, py + 0.5, pill_w - 1.0, ph - 1.0, 5.0);
        let _ = cr.stroke();

        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(11.0);
        cr.set_source_rgba(text_rgba.0, text_rgba.1, text_rgba.2, text_rgba.3);
        if let Ok(ext) = cr.text_extents(lbl) {
            cr.move_to(px + (pill_w - ext.width()) * 0.5, py + 17.0);
            let _ = cr.show_text(lbl);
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
