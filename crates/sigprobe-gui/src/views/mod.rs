pub mod flash_view;
pub mod lab_view;
pub mod logs_view;
pub mod overview;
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
        "badge-neutral",
    ] {
        lbl.remove_css_class(cls);
    }
    lbl.add_css_class(css_class);
}

pub fn make_status_dot(css_class: &str) -> gtk4::Box {
    let dot = gtk4::Box::builder()
        .width_request(8)
        .height_request(8)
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
        TargetKind::Jtag => (0.21, 0.52, 0.89),
        TargetKind::Cheetah => (0.18, 0.76, 0.49),
        TargetKind::Renesas => (0.58, 0.36, 0.84),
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

/// Builds a sleek hairline-separated horizontal metric strip (no clunky nested boxes).
pub fn make_metric_strip(items: &[(&str, &str)]) -> (gtk4::Box, Vec<gtk4::Label>) {
    let strip = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(0)
        .build();
    strip.add_css_class("metric-strip");

    let mut labels = Vec::with_capacity(items.len());
    for (idx, (caption, initial)) in items.iter().enumerate() {
        if idx > 0 {
            let sep = gtk4::Separator::new(gtk4::Orientation::Vertical);
            sep.set_margin_top(8);
            sep.set_margin_bottom(8);
            strip.append(&sep);
        }
        let cell = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        cell.add_css_class("metric-cell");

        let cap = gtk4::Label::builder().label(*caption).xalign(0.0).build();
        cap.add_css_class("caption");
        cap.add_css_class("dim-label");

        let val = gtk4::Label::builder()
            .label(*initial)
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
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
