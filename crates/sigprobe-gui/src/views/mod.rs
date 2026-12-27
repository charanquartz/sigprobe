pub mod agent_view;
pub mod flash_view;
pub mod lab_view;
pub mod logs_view;
pub mod overview;
pub mod settings_view;
pub mod target_detail;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::baseline::DiffVerdict;
use sigprobe_core::model::{CheckSeverity, ConnectionState, TargetKind};

pub fn make_badge(text: &str, css_class: &str) -> gtk4::Label {
    let lbl = gtk4::Label::builder().label(text).build();
    lbl.add_css_class("state-badge");
    lbl.add_css_class("numeric");
    lbl.add_css_class(css_class);
    lbl
}

pub fn set_badge_style(lbl: &gtk4::Label, text: &str, css_class: &str) {
    if lbl.text() != text {
        lbl.set_label(text);
    }
    for cls in [
        "badge-ok",
        "badge-warn",
        "badge-err",
        "badge-info",
        "badge-violet",
        "badge-neutral",
    ] {
        lbl.remove_css_class(cls);
    }
    lbl.add_css_class(css_class);
}

pub fn set_value_tone(lbl: &gtk4::Label, tone_class: &str) {
    for cls in [
        "val-ok",
        "val-warn",
        "val-err",
        "val-cyan",
        "val-emerald",
        "val-violet",
        "val-amber",
        "val-muted",
    ] {
        lbl.remove_css_class(cls);
    }
    if !tone_class.is_empty() {
        lbl.add_css_class(tone_class);
    }
}

pub fn target_value_tone(kind: TargetKind) -> &'static str {
    match kind {
        TargetKind::Jtag => "val-cyan",
        TargetKind::Cheetah => "val-emerald",
        TargetKind::Renesas => "val-violet",
    }
}

pub fn target_swatch_css(kind: TargetKind) -> &'static str {
    match kind {
        TargetKind::Jtag => "swatch-jtag",
        TargetKind::Cheetah => "swatch-cheetah",
        TargetKind::Renesas => "swatch-renesas",
    }
}

pub fn make_status_dot(css_class: &str) -> gtk4::Box {
    let dot = gtk4::Box::builder()
        .width_request(7)
        .height_request(7)
        .valign(gtk4::Align::Center)
        .halign(gtk4::Align::Center)
        .build();
    dot.add_css_class("status-dot");
    dot.add_css_class(css_class);
    dot
}

pub fn set_dot_style(dot: &gtk4::Box, css_class: &str) {
    for cls in ["dot-ok", "dot-warn", "dot-err", "dot-info", "dot-neutral"] {
        dot.remove_css_class(cls);
    }
    dot.add_css_class(css_class);
}

pub fn state_dot_css(state: ConnectionState) -> &'static str {
    match state {
        ConnectionState::Connected => "dot-ok",
        ConnectionState::Degraded | ConnectionState::PermissionDenied => "dot-warn",
        ConnectionState::Disconnected => "dot-neutral",
    }
}

pub fn state_css(state: ConnectionState) -> &'static str {
    match state {
        ConnectionState::Connected => "badge-ok",
        ConnectionState::Degraded | ConnectionState::PermissionDenied => "badge-warn",
        ConnectionState::Disconnected => "badge-neutral",
    }
}

pub fn severity_css(sev: CheckSeverity) -> &'static str {
    match sev {
        CheckSeverity::Pass => "badge-ok",
        CheckSeverity::Info => "badge-info",
        CheckSeverity::Skipped => "badge-neutral",
        CheckSeverity::Warn => "badge-warn",
        CheckSeverity::Fail => "badge-err",
    }
}

pub fn severity_row_css(sev: CheckSeverity) -> &'static str {
    match sev {
        CheckSeverity::Pass => "sev-row-pass",
        CheckSeverity::Info => "sev-row-info",
        CheckSeverity::Warn => "sev-row-warn",
        CheckSeverity::Fail => "sev-row-fail",
        CheckSeverity::Skipped => "sev-row-neutral",
    }
}

pub fn diff_css(verdict: DiffVerdict) -> &'static str {
    match verdict {
        DiffVerdict::Match => "badge-ok",
        DiffVerdict::Improved => "badge-info",
        DiffVerdict::Added => "badge-info",
        DiffVerdict::Regressed | DiffVerdict::Missing => "badge-err",
    }
}

pub fn target_accent(kind: TargetKind) -> (f64, f64, f64) {
    match kind {
        TargetKind::Jtag => (0.220, 0.741, 0.973), // Oscilloscope Cyan (#38bdf8)
        TargetKind::Cheetah => (0.247, 0.725, 0.314), // Signal Green (#3fb950)
        TargetKind::Renesas => (0.655, 0.545, 0.980), // Probe Violet (#a78bfa)
    }
}

pub fn target_icon(kind: TargetKind) -> &'static str {
    match kind {
        TargetKind::Jtag => "network-wired-symbolic",
        TargetKind::Cheetah => "media-flash-symbolic",
        TargetKind::Renesas => "computer-symbolic",
    }
}

pub fn clear_listbox(list: &gtk4::ListBox) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}

/// Splits an adapter string like `"SEGGER J-Link PLUS (1366:0101)"` into a human-readable
/// sans-serif product name (`"SEGGER J-Link PLUS"`) and an optional hex `VID:PID` tag (`"1366:0101"`).
pub fn split_adapter_vid_pid(raw: &str) -> (&str, Option<&str>) {
    let trimmed = raw.trim();
    if let Some(open_idx) = trimmed.rfind(" (")
        && trimmed.ends_with(')')
    {
        let inside = &trimmed[open_idx + 2..trimmed.len() - 1];
        if inside.contains(':')
            && inside
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '*')
        {
            return (trimmed[..open_idx].trim(), Some(inside));
        }
    }
    (trimmed, None)
}

/// Updates a paired `(sans-serif name label, monospace VID:PID pill)` from an adapter string.
pub fn set_adapter_labels(name_lbl: &gtk4::Label, vid_lbl: &gtk4::Label, raw: &str) {
    let (name, vid_pid) = split_adapter_vid_pid(raw);
    if name_lbl.text() != name {
        name_lbl.set_label(name);
    }
    match vid_pid {
        Some(vp) => {
            if vid_lbl.text() != vp {
                vid_lbl.set_label(vp);
            }
            vid_lbl.set_visible(true);
        }
        None => {
            vid_lbl.set_visible(false);
        }
    }
}

/// Creates a crisp uppercase section header label with optional right-side accessory widget.
pub fn make_section_header(title: &str, suffix: Option<&impl IsA<gtk4::Widget>>) -> gtk4::Box {
    let hdr = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();
    let lbl = gtk4::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .valign(gtk4::Align::Center)
        .build();
    lbl.add_css_class("section-kicker");
    hdr.append(&lbl);
    if let Some(w) = suffix {
        hdr.append(w);
    }
    hdr
}

/// Creates a clean stacked inspector field (micro uppercase label above full-width widget).
/// Eliminates AdwComboRow right-side truncation for long probe/family names.
pub fn make_stacked_field(label: &str, control: &impl IsA<gtk4::Widget>) -> gtk4::Box {
    let box_ = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(4)
        .hexpand(true)
        .build();
    let lbl = gtk4::Label::builder().label(label).xalign(0.0).build();
    lbl.add_css_class("field-label");
    box_.append(&lbl);
    box_.append(control);
    box_
}

/// Creates an `adw::ActionRow` with `use_markup(false)` applied BEFORE setting title/subtitle
/// so dynamic strings containing `&`, `<`, or `>` never trigger Pango markup warnings.
pub fn make_plain_row(title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(title);
    if !subtitle.is_empty() {
        row.set_subtitle(subtitle);
    }
    row
}

/// Builds a compact hairline-separated horizontal telemetry strip.
pub fn make_metric_strip(items: &[(&str, &str)]) -> (gtk4::Box, Vec<gtk4::Label>) {
    let strip = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(0)
        .build();
    strip.add_css_class("metric-strip");

    let mut labels = Vec::with_capacity(items.len());
    let size_group = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
    for (idx, (caption, initial)) in items.iter().enumerate() {
        if idx > 0 {
            let sep = gtk4::Separator::new(gtk4::Orientation::Vertical);
            sep.set_margin_top(7);
            sep.set_margin_bottom(7);
            strip.append(&sep);
        }
        let cell = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        cell.add_css_class("metric-cell");
        size_group.add_widget(&cell);

        let cap = gtk4::Label::builder()
            .label(*caption)
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .width_chars(1)
            .build();
        cap.add_css_class("metric-caption");

        let val = gtk4::Label::builder()
            .label(*initial)
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .width_chars(1)
            .build();
        val.add_css_class("metric-value");
        val.add_css_class("numeric");

        cell.append(&cap);
        cell.append(&val);
        strip.append(&cell);
        labels.push(val);
    }
    (strip, labels)
}
