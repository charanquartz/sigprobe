pub mod logs_view;
pub mod overview;
pub mod target_detail;

use gtk4::prelude::*;
use sigprobe_core::model::{CheckSeverity, ConnectionState};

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
    for cls in ["badge-ok", "badge-warn", "badge-err", "badge-info", "badge-neutral"] {
        lbl.remove_css_class(cls);
    }
    lbl.add_css_class(css_class);
}

pub fn state_css(state: ConnectionState) -> &'static str {
    match state {
        ConnectionState::Connected => "badge-ok",
        ConnectionState::Degraded | ConnectionState::PermissionDenied => "badge-warn",
        ConnectionState::Disconnected => "badge-err",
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

pub fn clear_listbox(list: &gtk4::ListBox) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}
