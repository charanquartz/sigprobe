mod app;
mod views;
mod widgets;

use crate::app::{WorkerCommand, WorkerEvent, spawn_bench_worker};
use crate::views::agent_view::AgentPage;
use crate::views::flash_view::FlashPage;
use crate::views::lab_view::{BaselineLoader, LabPage};
use crate::views::logs_view::LogsPage;
use crate::views::overview::OverviewPage;
use crate::views::settings_view::SettingsPage;
use crate::views::target_detail::TargetDetailPage;
use crate::views::{make_status_dot, set_dot_style, state_dot_css};
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::baseline::GoldenBaseline;
use sigprobe_core::model::{
    BenchSnapshot, ConnectionState, FaultProfile, ProbeConfig, TargetKind, ThemeMode,
};
use sigprobe_core::report::{export_csv, export_json, export_markdown};
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "in.cqrtz.SigProbe";
const EMBEDDED_ICON_SVG: &str = include_str!("../../../assets/in.cqrtz.SigProbe.svg");

/// Precision Instrument Graphite stylesheet (inspired by Saleae Logic 2, Linear, Zed):
/// - Strict tonal elevation hierarchy (#090b0f well -> #0e1116 canvas -> #12161d chrome -> #171c24 panel)
/// - Monochrome chrome; color is strictly earned by real hardware telemetry, status, and waveforms
/// - Crisp 1px structural hairlines (no noisy rainbow borders or flat SaaS boxes)
const APP_CSS: &str = r#"
:root {
    --accent-bg-color: #2f81f7;
    --accent-fg-color: #ffffff;
    --accent-color: #58a6ff;
    --success-bg-color: #2ea043;
    --warning-bg-color: #d29922;
    --error-bg-color: #f85149;
}

window.sigprobe-dark {
    --window-bg-color: #0e1116;
    --window-fg-color: #e6edf3;
    --view-bg-color: #0e1116;
    --view-fg-color: #e6edf3;
    --headerbar-bg-color: #12161d;
    --headerbar-fg-color: #e6edf3;
    --headerbar-backdrop-color: #101319;
    --headerbar-border-color: #222936;
    --sidebar-bg-color: #12161d;
    --sidebar-fg-color: #e6edf3;
    --sidebar-backdrop-color: #101319;
    --sidebar-border-color: #222936;
    --card-bg-color: #161b23;
    --card-fg-color: #e6edf3;
    --popover-bg-color: #1c222d;
    --popover-fg-color: #e6edf3;
    --dialog-bg-color: #161b23;
    --dialog-fg-color: #e6edf3;
    --accent-bg-color: #2f81f7;
    --accent-fg-color: #ffffff;
    --accent-color: #58a6ff;
}

window.sigprobe-light {
    --window-bg-color: #f4f6f9;
    --window-fg-color: #111827;
    --view-bg-color: #f4f6f9;
    --view-fg-color: #111827;
    --headerbar-bg-color: #ebeff5;
    --headerbar-fg-color: #111827;
    --headerbar-backdrop-color: #e6ebf2;
    --headerbar-border-color: #d2dae6;
    --sidebar-bg-color: #ebeff5;
    --sidebar-fg-color: #111827;
    --sidebar-backdrop-color: #e6ebf2;
    --sidebar-border-color: #d2dae6;
    --card-bg-color: #ffffff;
    --card-fg-color: #111827;
    --popover-bg-color: #ffffff;
    --popover-fg-color: #111827;
    --dialog-bg-color: #ffffff;
    --dialog-fg-color: #111827;
    --accent-bg-color: #2563eb;
    --accent-fg-color: #ffffff;
    --accent-color: #1d4ed8;
}

/* Override Ubuntu Yaru orange on switches, primary buttons, progress bars */
switch:checked {
    background-color: var(--accent-bg-color);
}

/* =========================================================================
 * Unified 4-Tier Button & Status System (Linear / Zed / Saleae inspired)
 * - Rounded rects (7px / 6px) = clickable actions; pills (999px) = status
 * - Strict optical height rhythm: 32px standard, 26px compact, 24px chip
 * - Scope carefully to exclude windowcontrols, stackswitcher, and spinbutton
 * ========================================================================= */

button {
    border-radius: 7px;
    font-weight: 600;
    font-size: 12.5px;
    min-height: 32px;
    padding: 0 12px;
    background-color: #1c222d;
    background-image: none;
    border: 1px solid #2d3647;
    color: #dbe4ef;
    box-shadow: none;
    transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

button:hover {
    background-color: #252d3c;
    border-color: #414f68;
    color: #f0f6fc;
}

button:active {
    background-color: #161b23;
    border-color: #4a5a75;
}

button:focus-visible {
    outline: 2px solid alpha(#58a6ff, 0.65);
    outline-offset: 1px;
}

button:disabled {
    opacity: 0.45;
}

window.sigprobe-light button {
    background-color: #ffffff;
    border: 1px solid #cbd5e1;
    color: #1e293b;
}

window.sigprobe-light button:hover {
    background-color: #f1f5f9;
    border-color: #94a3b8;
    color: #0f172a;
}

window.sigprobe-light button:active {
    background-color: #e2e8f0;
    border-color: #64748b;
}

/* Primary filled action */
button.suggested-action {
    background-color: var(--accent-bg-color);
    border: 1px solid alpha(#79c0ff, 0.30);
    color: var(--accent-fg-color);
    font-weight: 600;
    padding: 0 14px;
}

button.suggested-action:hover {
    background-color: #4493ff;
    border-color: alpha(#a5d6ff, 0.45);
}

button.suggested-action:active {
    background-color: #1f6feb;
}

window.sigprobe-light button.suggested-action {
    background-color: #2563eb;
    border-color: #1d4ed8;
    color: #ffffff;
}

window.sigprobe-light button.suggested-action:hover {
    background-color: #1d4ed8;
    border-color: #1e40af;
    color: #ffffff;
}

window.sigprobe-light button.suggested-action:active {
    background-color: #1e40af;
    color: #ffffff;
}

/* Solid destructive action */
button.destructive-action {
    background-color: #c93c37;
    border: 1px solid alpha(#ff7b72, 0.32);
    color: #ffffff;
    font-weight: 600;
    padding: 0 14px;
}

button.destructive-action:hover {
    background-color: #e5534b;
    border-color: alpha(#ffa198, 0.45);
}

button.destructive-action:active {
    background-color: #b62324;
}

window.sigprobe-light button.destructive-action {
    background-color: #cf222e;
    border-color: #a40e26;
    color: #ffffff;
}

window.sigprobe-light button.destructive-action:hover {
    background-color: #a40e26;
    border-color: #82071e;
    color: #ffffff;
}

/* Ghost / flat icon and inline buttons */
button.flat,
window.sigprobe-light button.flat,
headerbar button.flat,
window.sigprobe-light headerbar button.flat,
headerbar menubutton > button,
window.sigprobe-light headerbar menubutton > button,
headerbar button.image-button.toggle,
window.sigprobe-light headerbar button.image-button.toggle {
    background-color: transparent;
    border: 1px solid transparent;
    color: alpha(@window_fg_color, 0.78);
    padding: 0 8px;
}

button.flat:hover,
window.sigprobe-light button.flat:hover,
headerbar button.flat:hover,
window.sigprobe-light headerbar button.flat:hover,
headerbar menubutton > button:hover,
window.sigprobe-light headerbar menubutton > button:hover,
headerbar button.image-button.toggle:hover,
window.sigprobe-light headerbar button.image-button.toggle:hover {
    background-color: alpha(@window_fg_color, 0.08);
    border-color: transparent;
    color: var(--window-fg-color);
}

button.flat:active,
window.sigprobe-light button.flat:active,
headerbar button.flat:active,
window.sigprobe-light headerbar button.flat:active,
headerbar button.image-button.toggle:checked,
window.sigprobe-light headerbar button.image-button.toggle:checked {
    background-color: alpha(@window_fg_color, 0.14);
    border-color: alpha(@window_fg_color, 0.10);
    color: var(--window-fg-color);
}

/* Keep Libadwaita toast dismiss button flush inside dark toast pill */
toast button,
toast button.flat,
window.sigprobe-light toast button,
window.sigprobe-light toast button.flat {
    background-color: transparent;
    border: none;
    color: #e6edf3;
    min-height: 24px;
    min-width: 24px;
    padding: 0 4px;
    border-radius: 999px;
}

toast button:hover,
toast button.flat:hover,
window.sigprobe-light toast button:hover,
window.sigprobe-light toast button.flat:hover {
    background-color: alpha(#ffffff, 0.16);
    border: none;
    color: #ffffff;
}

/* Keep mode dropdown in headerbar styled as a crisp bordered control */
headerbar dropdown > button.toggle {
    background-color: #1c222d;
    border: 1px solid #2d3647;
    color: #dbe4ef;
    padding: 0 10px;
}

headerbar dropdown > button.toggle:hover {
    background-color: #252d3c;
    border-color: #414f68;
}

window.sigprobe-light headerbar dropdown > button.toggle {
    background-color: #ffffff;
    border: 1px solid #cbd5e1;
    color: #1e293b;
}

window.sigprobe-light headerbar dropdown > button.toggle:hover {
    background-color: #f1f5f9;
    border-color: #94a3b8;
}

/* Native circular window controls: keep outer button transparent so Adwaita's
 * inner `> image` renders a true 24×24 circle (no oval pill, double ring, or clipping). */
headerbar windowcontrols,
window.sigprobe-light headerbar windowcontrols {
    margin-left: 8px;
    margin-right: 4px;
    border-spacing: 0;
}

headerbar windowcontrols > button,
window.sigprobe-light headerbar windowcontrols > button {
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    padding: 0;
    margin: 0 3px;
    min-height: 24px;
    min-width: 24px;
    color: alpha(@window_fg_color, 0.78);
}

headerbar windowcontrols > button:hover,
headerbar windowcontrols > button:active,
window.sigprobe-light headerbar windowcontrols > button:hover,
window.sigprobe-light headerbar windowcontrols > button:active {
    background-color: transparent;
    border: none;
    box-shadow: none;
}

headerbar windowcontrols > button > image,
window.sigprobe-light headerbar windowcontrols > button > image {
    background-color: alpha(@window_fg_color, 0.08);
    border-radius: 999px;
    padding: 0;
    min-width: 24px;
    min-height: 24px;
    transition: background-color 120ms ease, color 120ms ease;
}

headerbar windowcontrols > button:hover > image,
window.sigprobe-light headerbar windowcontrols > button:hover > image {
    background-color: alpha(@window_fg_color, 0.16);
    color: var(--window-fg-color);
}

headerbar windowcontrols > button:active > image,
window.sigprobe-light headerbar windowcontrols > button:active > image {
    background-color: alpha(@window_fg_color, 0.22);
}

headerbar windowcontrols > button.close:hover > image,
window.sigprobe-light headerbar windowcontrols > button.close:hover > image {
    background-color: #e5534b;
    color: #ffffff;
}

/* Clean embedded spinbutton stepper buttons (no double border inside spinbutton) */
spinbutton > button,
window.sigprobe-light spinbutton > button {
    min-height: 26px;
    min-width: 28px;
    padding: 0;
    border: none;
    border-left: 1px solid alpha(@window_fg_color, 0.12);
    border-radius: 0;
    background-color: transparent;
    color: alpha(@window_fg_color, 0.80);
}

spinbutton > button:hover,
window.sigprobe-light spinbutton > button:hover {
    background-color: alpha(@window_fg_color, 0.08);
    color: var(--window-fg-color);
}

/* MenuButton wrapper stays transparent; style the inner togglebutton */
menubutton {
    background-color: transparent;
    border: none;
    padding: 0;
    box-shadow: none;
}

/* Seamless linked button groups (collapse shared 1px dividers) */
.linked > button {
    border-radius: 0;
    margin-left: -1px;
}

.linked > button:first-child {
    border-top-left-radius: 7px;
    border-bottom-left-radius: 7px;
    margin-left: 0;
}

.linked > button:last-child {
    border-top-right-radius: 7px;
    border-bottom-right-radius: 7px;
}

.linked > button:only-child {
    border-radius: 7px;
    margin-left: 0;
}

/* Row / card compact secondary button (Read, Try, Get, Browse, Sample, Hash Gate) */
button.btn-compact,
menubutton.btn-compact > button {
    min-height: 26px;
    padding: 0 10px;
    font-size: 12px;
    font-weight: 600;
    border-radius: 6px;
    background-color: #1c222d;
    border: 1px solid #2d3647;
    color: #cbd5e1;
}

button.btn-compact:hover,
menubutton.btn-compact > button:hover {
    background-color: #252d3c;
    border-color: #414f68;
    color: #f0f6fc;
}

window.sigprobe-light button.btn-compact,
window.sigprobe-light menubutton.btn-compact > button {
    background-color: #ffffff;
    border: 1px solid #cbd5e1;
    color: #334155;
}

window.sigprobe-light button.btn-compact:hover,
window.sigprobe-light menubutton.btn-compact > button:hover {
    background-color: #f1f5f9;
    border-color: #94a3b8;
    color: #0f172a;
}

/* Active Hash Gate state (subtle amber indicator when expected hash is armed) */
menubutton.btn-hash-active > button {
    background-color: alpha(#d29922, 0.14);
    border: 1px solid alpha(#e3b341, 0.42);
    color: #e3b341;
}

window.sigprobe-light menubutton.btn-hash-active > button {
    background-color: alpha(#9a6700, 0.10);
    border: 1px solid alpha(#9a6700, 0.36);
    color: #9a6700;
}

/* Calm status pill for Settings Auto-save (distinguished from 7px action buttons) */
.autosave-pill {
    min-height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    background-color: alpha(#2ea043, 0.10);
    border: 1px solid alpha(#3fb950, 0.28);
    color: #56d364;
    font-size: 12px;
    font-weight: 600;
    transition: background-color 180ms ease, border-color 180ms ease;
}

.autosave-pill.is-fresh {
    background-color: alpha(#2ea043, 0.22);
    border-color: alpha(#3fb950, 0.55);
}

window.sigprobe-light .autosave-pill {
    background-color: alpha(#1a7f37, 0.08);
    border-color: alpha(#1a7f37, 0.26);
    color: #1a7f37;
}

window.sigprobe-light .autosave-pill.is-fresh {
    background-color: alpha(#1a7f37, 0.16);
    border-color: alpha(#1a7f37, 0.48);
}

/* Subtle danger-zone card in Settings Backup & Reset */
.panel-danger {
    background-color: alpha(#f85149, 0.05);
    border: 1px solid alpha(#f85149, 0.28);
    border-radius: 10px;
    padding: 14px 16px;
}

window.sigprobe-light .panel-danger {
    background-color: alpha(#cf222e, 0.04);
    border: 1px solid alpha(#cf222e, 0.25);
}

/* Settings sidebar row polish */
.settings-nav row {
    padding: 4px 2px;
}

.settings-nav row:selected {
    background-color: #1c2330;
    box-shadow: inset 2px 0 0 0 #58a6ff;
}

window.sigprobe-light .settings-nav row:selected {
    background-color: #dce6f5;
    box-shadow: inset 2px 0 0 0 #2563eb;
}

/* Dropdown inner button matches standard button rhythm */
dropdown > button {
    min-height: 32px;
    border-radius: 7px;
    font-weight: 500;
}

/* Keep headerbar controls optically crisp at 30px height */
headerbar button.btn-probe,
headerbar button.cmd-chip,
headerbar button.flat,
headerbar button.image-button.toggle,
headerbar menubutton > button,
headerbar dropdown > button {
    min-height: 30px;
}

/* Keep entry clear/peek buttons flush inside text entries */
entry button,
window.sigprobe-light entry button {
    min-height: 22px;
    min-width: 22px;
    padding: 0 4px;
    border: none;
    background-color: transparent;
    color: alpha(@window_fg_color, 0.65);
}

progressbar > trough {
    background-color: #1e2531;
    border-radius: 999px;
    min-height: 5px;
}

window.sigprobe-light progressbar > trough {
    background-color: #dde4ee;
}

progressbar > trough > progress {
    background-color: var(--accent-bg-color);
    border-radius: 999px;
    min-height: 5px;
}

/* Headerbar & Toolbar refinement */
headerbar {
    min-height: 44px;
    box-shadow: inset 0 -1px 0 var(--headerbar-border-color);
}

.brand-title {
    font-size: 14px;
    font-weight: 700;
    letter-spacing: -0.2px;
}

.brand-ver {
    font-family: monospace;
    font-size: 11px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 5px;
    background-color: alpha(@window_fg_color, 0.07);
    color: alpha(@window_fg_color, 0.62);
}

.page-crumb {
    font-size: 14px;
    font-weight: 700;
    letter-spacing: -0.1px;
}

button.btn-probe {
    background-color: alpha(#2f81f7, 0.14);
    border: 1px solid alpha(#58a6ff, 0.36);
    color: #79c0ff;
    font-weight: 600;
}

button.btn-probe:hover {
    background-color: alpha(#2f81f7, 0.24);
    border-color: #58a6ff;
    color: #a5d6ff;
}

button.btn-probe:active {
    background-color: alpha(#2f81f7, 0.30);
}

window.sigprobe-light button.btn-probe {
    background-color: alpha(#2563eb, 0.08);
    border: 1px solid alpha(#2563eb, 0.30);
    color: #1d4ed8;
}

window.sigprobe-light button.btn-probe:hover {
    background-color: alpha(#2563eb, 0.15);
    border-color: alpha(#2563eb, 0.48);
    color: #1e40af;
}

button.btn-erase-caution,
menubutton.btn-erase-caution > button {
    background-color: alpha(#f85149, 0.11);
    border: 1px solid alpha(#f85149, 0.36);
    color: #ff7b72;
    font-weight: 600;
}

button.btn-erase-caution:hover,
menubutton.btn-erase-caution > button:hover {
    background-color: alpha(#f85149, 0.22);
    border-color: #f85149;
    color: #ffa198;
}

window.sigprobe-light button.btn-erase-caution,
window.sigprobe-light menubutton.btn-erase-caution > button {
    background-color: alpha(#cf222e, 0.08);
    border-color: alpha(#cf222e, 0.32);
    color: #cf222e;
}

window.sigprobe-light button.btn-erase-caution:hover,
window.sigprobe-light menubutton.btn-erase-caution > button:hover {
    background-color: alpha(#cf222e, 0.14);
    border-color: #cf222e;
    color: #a40e26;
}

/* Grouped precision sidebar (Linear / Zed inspired — single-line, quiet monochrome) */
.navigation-sidebar {
    background-color: transparent;
    padding-top: 6px;
    padding-bottom: 10px;
}

.navigation-sidebar row {
    border-radius: 7px;
    margin: 1px 8px;
    padding: 0;
    min-height: 32px;
    outline: none;
}

.navigation-sidebar row:focus-visible {
    outline: 1px solid alpha(#58a6ff, 0.65);
    outline-offset: -1px;
}

.navigation-sidebar row.nav-section-row {
    min-height: 22px;
    margin-top: 10px;
    margin-bottom: 2px;
    background-color: transparent;
}

.navigation-sidebar row.nav-section-row:hover {
    background-color: transparent;
}

.nav-section-label {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.7px;
    color: alpha(@window_fg_color, 0.44);
}

.navigation-sidebar row:selected {
    background-color: #1c2330;
    box-shadow: inset 2px 0 0 0 #58a6ff;
}

window.sigprobe-light .navigation-sidebar row:selected {
    background-color: #dce6f5;
    box-shadow: inset 2px 0 0 0 #2563eb;
}

.nav-icon {
    color: alpha(@window_fg_color, 0.54);
}

.navigation-sidebar row:selected .nav-icon {
    color: var(--window-fg-color);
}

.nav-label {
    font-size: 13px;
    font-weight: 500;
    color: alpha(@window_fg_color, 0.80);
}

.navigation-sidebar row:selected .nav-label {
    font-weight: 600;
    color: var(--window-fg-color);
}

.nav-stat {
    font-size: 11.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: alpha(@window_fg_color, 0.58);
}

/* Structural panels, cards, and boxed lists */
window.sigprobe-dark .card,
window.sigprobe-dark list.boxed-list {
    background-color: #161b23;
    border: 1px solid #242b38;
    box-shadow: none;
}

window.sigprobe-light .card,
window.sigprobe-light list.boxed-list {
    border: 1px solid #d4dce8;
    box-shadow: none;
}

.panel-surface {
    background-color: #161b23;
    border: 1px solid #242b38;
    border-radius: 10px;
    padding: 14px 16px;
}

window.sigprobe-light .panel-surface {
    background-color: #ffffff;
    border: 1px solid #d4dce8;
}

.channel-card {
    background-color: #161b23;
    border: 1px solid #242b38;
    border-radius: 10px;
    padding: 11px 14px;
    transition: border-color 140ms ease, background-color 140ms ease;
}

.channel-card:hover {
    background-color: #1a202a;
    border-color: #364154;
}

window.sigprobe-light .channel-card {
    background-color: #ffffff;
    border: 1px solid #d4dce8;
}

window.sigprobe-light .channel-card:hover {
    background-color: #f8fafc;
    border-color: #94a3b8;
}

/* Subtle 3px protocol swatch dot (NOT a giant pastel box or card roof) */
.proto-swatch {
    border-radius: 999px;
    min-width: 8px;
    min-height: 8px;
}
.swatch-jtag    { background-color: #38bdf8; }
.swatch-cheetah { background-color: #3fb950; }
.swatch-renesas { background-color: #a78bfa; }

/* Sleek inline empty/notice strip (replaces chunky AdwBanner) */
.notice-strip {
    background-color: #141922;
    border: 1px solid #253044;
    border-radius: 9px;
    padding: 8px 14px;
}

window.sigprobe-light .notice-strip {
    background-color: #eef4fc;
    border: 1px solid #c4d7f2;
}

/* Section kickers & stacked field labels (11px minimum readable floor) */
.section-kicker {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.65px;
    color: alpha(@window_fg_color, 0.60);
}

.field-label {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.5px;
    color: alpha(@window_fg_color, 0.58);
}

.vid-chip {
    font-family: monospace;
    font-size: 11px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
    background-color: alpha(@window_fg_color, 0.06);
    color: alpha(@window_fg_color, 0.62);
}

/* Compact parameter toolbar */
.param-bar {
    background-color: #141921;
    border: 1px solid #232a36;
    border-radius: 9px;
    padding: 7px 12px;
}

window.sigprobe-light .param-bar {
    background-color: #eef2f7;
    border: 1px solid #d4dce8;
}

/* Segmented tab switcher polish */
stackswitcher.sigprobe-tabs {
    background-color: #12161d;
    border: 1px solid #242b38;
    border-radius: 8px;
    padding: 2px;
}

window.sigprobe-light stackswitcher.sigprobe-tabs {
    background-color: #e6ecf4;
    border: 1px solid #cfd8e5;
}

stackswitcher.sigprobe-tabs > button,
stackswitcher.sigprobe-tabs > togglebutton {
    border-radius: 6px;
    min-height: 28px;
    padding: 0 12px;
    font-size: 12.5px;
    font-weight: 600;
    background-color: transparent;
    border: none;
    box-shadow: none;
    color: alpha(@window_fg_color, 0.62);
}

stackswitcher.sigprobe-tabs > button:hover,
stackswitcher.sigprobe-tabs > togglebutton:hover {
    background-color: alpha(@window_fg_color, 0.06);
    color: var(--window-fg-color);
}

stackswitcher.sigprobe-tabs > button:checked,
stackswitcher.sigprobe-tabs > togglebutton:checked {
    background-color: #212836;
    color: var(--window-fg-color);
}

window.sigprobe-light stackswitcher.sigprobe-tabs > button:checked,
window.sigprobe-light stackswitcher.sigprobe-tabs > togglebutton:checked {
    background-color: #ffffff;
    color: #111827;
    box-shadow: 0 1px 2px alpha(#0f172a, 0.08);
}

/* Hairline telemetry strip */
.metric-strip {
    background-color: #131820;
    border: 1px solid #232a36;
    border-radius: 9px;
}

window.sigprobe-light .metric-strip {
    background-color: #ffffff;
    border: 1px solid #d4dce8;
}

.metric-cell {
    padding: 9px 14px;
}

paned.sigprobe-split > separator {
    background-color: transparent;
    background-image: none;
    min-width: 1px;
    transition: background-color 140ms ease;
}

paned.sigprobe-split > separator:hover {
    background-color: alpha(#58a6ff, 0.35);
}

.metric-caption {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.5px;
    color: alpha(@window_fg_color, 0.54);
}

.metric-value {
    font-family: monospace;
    font-size: 15px;
    font-weight: 700;
}

/* Card inline 3-column tabular spec grid */
.card-specs {
    background-color: #11151c;
    border: 1px solid #1f2633;
    border-radius: 7px;
    padding: 6px 10px;
}

window.sigprobe-light .card-specs {
    background-color: #f6f8fb;
    border: 1px solid #e2e8f0;
}

.spec-k {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.45px;
    color: alpha(@window_fg_color, 0.50);
}

.spec-v {
    font-family: monospace;
    font-size: 12.5px;
    font-weight: 600;
    color: alpha(@window_fg_color, 0.90);
}

/* Earned semantic telemetry value tones */
.val-ok      { color: #3fb950; }
.val-warn    { color: #e3b341; }
.val-err     { color: #ff7b72; }
.val-cyan    { color: #58a6ff; }
.val-emerald { color: #3fb950; }
.val-violet  { color: #bc8cff; }
.val-amber   { color: #e3b341; }
.val-muted   { color: alpha(@window_fg_color, 0.48); }

window.sigprobe-light .val-ok      { color: #1a7f37; }
window.sigprobe-light .val-warn    { color: #9a6700; }
window.sigprobe-light .val-err     { color: #cf222e; }
window.sigprobe-light .val-cyan    { color: #0969da; }
window.sigprobe-light .val-emerald { color: #1a7f37; }
window.sigprobe-light .val-violet  { color: #8250df; }
window.sigprobe-light .val-amber   { color: #9a6700; }

/* Left severity accent on diagnostic check & log rows */
.sev-row-pass    { box-shadow: inset 3px 0 0 0 #2ea043; }
.sev-row-info    { box-shadow: inset 3px 0 0 0 #388bfd; }
.sev-row-warn    { box-shadow: inset 3px 0 0 0 #d29922; }
.sev-row-fail    { box-shadow: inset 3px 0 0 0 #f85149; }
.sev-row-neutral { box-shadow: inset 3px 0 0 0 alpha(@window_fg_color, 0.16); }

/* Hardware Pinout IDC Shroud & Pin Table */
.idc-shroud {
    background-color: #11151c;
    border: 1px solid #232a36;
    border-radius: 10px;
    padding: 12px 14px;
}

window.sigprobe-light .idc-shroud {
    background-color: #ffffff;
    border: 1px solid #d4dce8;
}

.pin-row {
    background-color: #161b23;
    border: 1px solid #232a36;
    border-radius: 7px;
    padding: 6px 10px;
}

window.sigprobe-light .pin-row {
    background-color: #f8fafc;
    border: 1px solid #dce3ee;
}

.pin-row-fault {
    border-color: alpha(#f85149, 0.72);
    background-color: alpha(#f85149, 0.10);
}

.pin-index {
    font-family: monospace;
    font-weight: 700;
    font-size: 11px;
    padding: 2px 6px;
    border-radius: 5px;
    background-color: alpha(@window_fg_color, 0.08);
    color: alpha(@window_fg_color, 0.78);
}

.pin-index-one {
    background-color: alpha(#e3b341, 0.22);
    color: #e3b341;
    border: 1px solid alpha(#e3b341, 0.45);
}

.pin-volt {
    color: #e3b341;
    font-weight: 600;
}

window.sigprobe-light .pin-volt {
    color: #9a6700;
}

/* Deep recessed instrument terminal frame (#090b0f) */
.terminal-frame {
    background-color: #090b0f;
    border: 1px solid #232a36;
    border-radius: 10px;
}

window.sigprobe-light .terminal-frame {
    background-color: #ffffff;
    border: 1px solid #cfd8e5;
}

.terminal-header {
    background-color: #131820;
    border-bottom: 1px solid #222936;
    border-top-left-radius: 9px;
    border-top-right-radius: 9px;
    padding: 8px 12px;
}

window.sigprobe-light .terminal-header {
    background-color: #eef2f7;
    border-bottom: 1px solid #d4dce8;
}

.terminal-prompt-bar {
    background-color: #11151c;
    border-top: 1px solid #222936;
    border-bottom-left-radius: 9px;
    border-bottom-right-radius: 9px;
    padding: 8px 12px;
}

window.sigprobe-light .terminal-prompt-bar {
    background-color: #f4f7fb;
    border-top: 1px solid #d4dce8;
}

.console-view {
    background-color: #090b0f;
    color: #d6e0ec;
    font-size: 12px;
}

.console-view text {
    background-color: #090b0f;
    color: #d6e0ec;
}

window.sigprobe-light .console-view,
window.sigprobe-light .console-view text {
    background-color: #fbfcfe;
    color: #111827;
}

.code-well {
    border: 1px solid #232a36;
    border-radius: 9px;
}

window.sigprobe-light .code-well {
    border: 1px solid #cfd8e5;
}

/* Preset / shortcut chip (strictly for terminal presets, RPC presets & Ctrl+K) */
button.cmd-chip {
    background-color: #161b24;
    border: 1px solid #2a3344;
    color: #a9b8cc;
    border-radius: 6px;
    padding: 0 9px;
    min-height: 24px;
    font-size: 11.5px;
    font-weight: 500;
}

button.cmd-chip:hover {
    background-color: #212938;
    border-color: #41506b;
    color: #e6edf3;
}

window.sigprobe-light button.cmd-chip {
    background-color: #f8fafc;
    border: 1px solid #cbd5e1;
    color: #334155;
}

window.sigprobe-light button.cmd-chip:hover {
    background-color: #e2e8f0;
    border-color: #94a3b8;
    color: #0f172a;
}

/* Bottom status bar */
.status-bar {
    padding: 5px 14px;
    min-height: 28px;
    border-top: 1px solid #222936;
    background-color: #10141b;
}

window.sigprobe-light .status-bar {
    border-top: 1px solid #d2dae6;
    background-color: #e9eef5;
}

/* Glowing live dots */
.status-dot {
    border-radius: 999px;
    min-width: 7px;
    min-height: 7px;
}

.dot-ok {
    background-color: #3fb950;
    box-shadow: 0 0 6px alpha(#3fb950, 0.55);
}

.dot-warn {
    background-color: #e3b341;
    box-shadow: 0 0 6px alpha(#e3b341, 0.50);
}

.dot-err {
    background-color: #f85149;
    box-shadow: 0 0 6px alpha(#f85149, 0.55);
}

.dot-info {
    background-color: #58a6ff;
    box-shadow: 0 0 6px alpha(#58a6ff, 0.55);
}

.dot-neutral {
    background-color: alpha(@window_fg_color, 0.24);
}

/* Crisp compact telemetry badges (11px minimum floor) */
.state-badge {
    font-family: monospace;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.35px;
    padding: 2px 7px;
    border-radius: 5px;
}

/* Structured diagnostic check row */
.check-card-row {
    padding: 9px 12px;
}

.check-meta-tag {
    font-size: 11px;
    color: alpha(@window_fg_color, 0.52);
}

.check-kv-grid {
    background-color: alpha(@window_fg_color, 0.03);
    border-radius: 6px;
    padding: 5px 9px;
}

.check-kv-label {
    font-size: 11px;
    font-weight: 600;
    color: alpha(@window_fg_color, 0.52);
}

.check-kv-val {
    font-family: monospace;
    font-size: 11.5px;
    font-weight: 600;
    color: alpha(@window_fg_color, 0.90);
}

.badge-ok {
    background-color: alpha(#2ea043, 0.16);
    border: 1px solid alpha(#3fb950, 0.34);
    color: #3fb950;
}

.badge-warn {
    background-color: alpha(#d29922, 0.16);
    border: 1px solid alpha(#e3b341, 0.34);
    color: #e3b341;
}

.badge-err {
    background-color: alpha(#f85149, 0.16);
    border: 1px solid alpha(#ff7b72, 0.34);
    color: #ff7b72;
}

.badge-info {
    background-color: alpha(#388bfd, 0.16);
    border: 1px solid alpha(#58a6ff, 0.34);
    color: #79c0ff;
}

.badge-violet {
    background-color: alpha(#a371f7, 0.16);
    border: 1px solid alpha(#bc8cff, 0.34);
    color: #d2a8ff;
}

.badge-neutral {
    background-color: alpha(@window_fg_color, 0.06);
    border: 1px solid alpha(@window_fg_color, 0.13);
    color: alpha(@window_fg_color, 0.58);
}

window.sigprobe-light .badge-ok     { color: #1a7f37; }
window.sigprobe-light .badge-warn   { color: #9a6700; }
window.sigprobe-light .badge-err    { color: #cf222e; }
window.sigprobe-light .badge-info   { color: #0969da; }
window.sigprobe-light .badge-violet { color: #8250df; }

/* Compact switch rows inside inspector panels */
.compact-switch-row {
    padding: 5px 0;
}
"#;

/// Installs both the custom SVG icon and a matching XDG `.desktop` entry into `~/.local/share`
/// so GNOME Shell / Ubuntu Dock resolves `in.cqrtz.SigProbe` to the custom icon.
fn install_and_register_app_icon(display: &gdk::Display) {
    let base_data = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
            PathBuf::from(home).join(".local/share")
        });

    let icon_root = base_data.join("icons");
    let svg_dir = icon_root.join("hicolor/scalable/apps");
    let svg_path = svg_dir.join(format!("{APP_ID}.svg"));
    if fs::create_dir_all(&svg_dir).is_ok() {
        let needs_write = fs::read_to_string(&svg_path)
            .map(|existing| existing != EMBEDDED_ICON_SVG)
            .unwrap_or(true);
        if needs_write {
            let _ = fs::write(&svg_path, EMBEDDED_ICON_SVG);
        }
    }

    let apps_dir = base_data.join("applications");
    let desktop_path = apps_dir.join(format!("{APP_ID}.desktop"));
    let exec_bin = std::env::current_exe()
        .ok()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "sigprobe".into());
    let desktop_body = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=SigProbe\n\
         GenericName=Hardware Signal & Board Debugger\n\
         Comment=Native Linux workbench for JTAG, Cheetah SPI, and Renesas boards\n\
         Exec={exec_bin}\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         Categories=Development;Electronics;HardwareSettings;System;\n\
         StartupNotify=true\n\
         StartupWMClass={APP_ID}\n"
    );
    if fs::create_dir_all(&apps_dir).is_ok() {
        let needs_write = fs::read_to_string(&desktop_path)
            .map(|existing| existing != desktop_body)
            .unwrap_or(true);
        if needs_write {
            let _ = fs::write(&desktop_path, desktop_body);
        }
    }

    let theme = gtk4::IconTheme::for_display(display);
    theme.add_search_path(&icon_root);
    gtk4::Window::set_default_icon_name(APP_ID);
}

fn main() -> glib::ExitCode {
    let mut flags = gio::ApplicationFlags::FLAGS_NONE;
    if std::env::var_os("SIGPROBE_CAPTURE_SCREENSHOTS").is_some() {
        flags |= gio::ApplicationFlags::NON_UNIQUE;
    }
    let application = adw::Application::builder()
        .application_id(APP_ID)
        .flags(flags)
        .build();

    application.connect_startup(|app| {
        if let Some(display) = gdk::Display::default() {
            install_and_register_app_icon(&display);
            let provider = gtk4::CssProvider::new();
            provider.load_from_string(APP_CSS);
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        app.set_accels_for_action("win.palette", &["<Primary>k"]);
        app.set_accels_for_action("win.probe", &["<Primary>r"]);
        app.set_accels_for_action("win.toggle-pause", &["<Primary>p"]);
        app.set_accels_for_action("win.export-md", &["<Primary>e"]);
        app.set_accels_for_action("win.export-json", &["<Primary><Shift>e"]);
        app.set_accels_for_action("win.export-csv", &["<Primary><Alt>e"]);
        app.set_accels_for_action("win.nav-0", &["<Primary>1"]);
        app.set_accels_for_action("win.nav-1", &["<Primary>2"]);
        app.set_accels_for_action("win.nav-2", &["<Primary>3"]);
        app.set_accels_for_action("win.nav-3", &["<Primary>4"]);
        app.set_accels_for_action("win.nav-4", &["<Primary>5"]);
        app.set_accels_for_action("win.nav-5", &["<Primary>6"]);
        app.set_accels_for_action("win.nav-6", &["<Primary>7"]);
        app.set_accels_for_action("win.nav-7", &["<Primary>8"]);
        app.set_accels_for_action("win.nav-8", &["<Primary>9"]);
        app.set_accels_for_action("app.quit", &["<Primary>q"]);

        let quit = gio::SimpleAction::new("quit", None);
        let app_weak = app.downgrade();
        quit.connect_activate(move |_, _| {
            if let Some(a) = app_weak.upgrade() {
                a.quit();
            }
        });
        app.add_action(&quit);
    });

    application.connect_activate(build_ui);
    application.run()
}

fn build_ui(app: &adw::Application) {
    if let Some(existing) = app.active_window() {
        existing.present();
        return;
    }

    // Load config and apply persisted Theme AFTER AdwApplication::startup initializes Libadwaita.
    let (cmd_tx, evt_rx, initial_cfg) = spawn_bench_worker();
    let style_mgr = adw::StyleManager::default();
    let win_theme_slot: Rc<RefCell<Option<adw::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    let wt_slot = Rc::clone(&win_theme_slot);
    let apply_theme: Rc<dyn Fn(ThemeMode)> = Rc::new(move |tm: ThemeMode| {
        let scheme = match tm {
            ThemeMode::Dark => adw::ColorScheme::ForceDark,
            ThemeMode::Light => adw::ColorScheme::ForceLight,
            ThemeMode::System => adw::ColorScheme::Default,
        };
        let mgr = adw::StyleManager::default();
        mgr.set_color_scheme(scheme);
        if let Some(w) = wt_slot.borrow().as_ref() {
            if mgr.is_dark() {
                w.remove_css_class("sigprobe-light");
                w.add_css_class("sigprobe-dark");
            } else {
                w.remove_css_class("sigprobe-dark");
                w.add_css_class("sigprobe-light");
            }
        }
    });
    apply_theme(initial_cfg.theme_mode);

    let init_default_mode = initial_cfg.default_mode;
    let init_paused = initial_cfg.start_paused;
    let latest_snap: Rc<RefCell<Option<BenchSnapshot>>> = Rc::new(RefCell::new(None));
    let config_state: Rc<RefCell<ProbeConfig>> = Rc::new(RefCell::new(initial_cfg));

    let toast_overlay = adw::ToastOverlay::new();
    let toast_ref = toast_overlay.clone();
    let toast_cfg = Rc::clone(&config_state);
    let on_toast: Rc<dyn Fn(&str)> = Rc::new(move |msg: &str| {
        if toast_cfg.borrow().show_toasts {
            toast_ref.add_toast(adw::Toast::new(msg));
        }
    });

    let stack = gtk4::Stack::builder()
        .transition_type(gtk4::StackTransitionType::Crossfade)
        .transition_duration(90)
        .build();

    let sidebar_list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::Single)
        .build();
    sidebar_list.add_css_class("navigation-sidebar");

    // Grouped single-line precision navigation rows (Linear / Zed inspired)
    let (row_overview, stat_overview, dot_overview) =
        make_nav_row("view-grid-symbolic", "Overview", "0/3");
    let (row_jtag, stat_jtag, dot_jtag) = make_nav_row("network-wired-symbolic", "JTAG / SWD", "—");
    let (row_cheetah, stat_cheetah, dot_cheetah) =
        make_nav_row("media-flash-symbolic", "Cheetah SPI", "—");
    let (row_renesas, stat_renesas, dot_renesas) =
        make_nav_row("computer-symbolic", "Renesas Board", "—");
    let (row_flash, stat_flash, dot_flash) =
        make_nav_row("drive-harddisk-solidstate-symbolic", "Flash Programmer", "");
    let (row_agent, stat_agent, dot_agent) =
        make_nav_row("system-run-symbolic", "Agent Hub", "MCP");
    let (row_lab, stat_lab, dot_lab) =
        make_nav_row("applications-science-symbolic", "Bench Lab", "");
    let (row_logs, stat_logs, dot_logs) =
        make_nav_row("utilities-terminal-symbolic", "Logs & Setup", "0");
    let (row_settings, _stat_settings, _dot_settings) =
        make_nav_row("preferences-system-symbolic", "Settings", "");

    sidebar_list.append(&make_nav_section("WORKSPACE"));
    sidebar_list.append(&row_overview);
    sidebar_list.append(&make_nav_section("CHANNELS"));
    sidebar_list.append(&row_jtag);
    sidebar_list.append(&row_cheetah);
    sidebar_list.append(&row_renesas);
    sidebar_list.append(&make_nav_section("INSTRUMENTS"));
    sidebar_list.append(&row_flash);
    sidebar_list.append(&row_lab);
    sidebar_list.append(&make_nav_section("AUTOMATION"));
    sidebar_list.append(&row_agent);
    sidebar_list.append(&make_nav_section("SYSTEM"));
    sidebar_list.append(&row_logs);
    sidebar_list.append(&row_settings);
    sidebar_list.select_row(Some(&row_overview));

    let nav_rows = [
        row_overview.clone(),
        row_jtag.clone(),
        row_cheetah.clone(),
        row_renesas.clone(),
        row_flash.clone(),
        row_agent.clone(),
        row_lab.clone(),
        row_logs.clone(),
        row_settings.clone(),
    ];

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("SigProbe")
        .icon_name(APP_ID)
        .default_width(1440)
        .default_height(900)
        .build();

    let sync_window_theme = |w: &adw::ApplicationWindow, dark: bool| {
        if dark {
            w.remove_css_class("sigprobe-light");
            w.add_css_class("sigprobe-dark");
        } else {
            w.remove_css_class("sigprobe-dark");
            w.add_css_class("sigprobe-light");
        }
    };
    sync_window_theme(&window, style_mgr.is_dark());
    *win_theme_slot.borrow_mut() = Some(window.clone());
    let win_theme_weak = window.downgrade();
    style_mgr.connect_dark_notify(move |mgr| {
        if let Some(w) = win_theme_weak.upgrade() {
            sync_window_theme(&w, mgr.is_dark());
        }
    });

    let win_for_json = window.clone();
    let snap_for_json = Rc::clone(&latest_snap);
    let toast_for_json = toast_overlay.clone();
    let on_export_json: Rc<dyn Fn()> = Rc::new(move || {
        let Some(snap) = snap_for_json.borrow().clone() else {
            return;
        };
        let Ok(payload) = export_json(&snap) else {
            return;
        };
        open_save_dialog(
            &win_for_json,
            &toast_for_json,
            "Export Diagnostic JSON",
            &format!(
                "sigprobe-{}.json",
                chrono::Utc::now().format("%Y%m%d-%H%M%S")
            ),
            payload,
        );
    });

    let win_for_md = window.clone();
    let snap_for_md = Rc::clone(&latest_snap);
    let toast_for_md = toast_overlay.clone();
    let on_export_md: Rc<dyn Fn()> = Rc::new(move || {
        let Some(snap) = snap_for_md.borrow().clone() else {
            return;
        };
        let payload = export_markdown(&snap);
        open_save_dialog(
            &win_for_md,
            &toast_for_md,
            "Export Diagnostic Markdown",
            &format!("sigprobe-{}.md", chrono::Utc::now().format("%Y%m%d-%H%M%S")),
            payload,
        );
    });

    let win_for_csv = window.clone();
    let snap_for_csv = Rc::clone(&latest_snap);
    let toast_for_csv = toast_overlay.clone();
    let on_export_csv: Rc<dyn Fn()> = Rc::new(move || {
        let Some(snap) = snap_for_csv.borrow().clone() else {
            return;
        };
        let payload = export_csv(&snap);
        open_save_dialog(
            &win_for_csv,
            &toast_for_csv,
            "Export Telemetry CSV",
            &format!(
                "sigprobe-{}.csv",
                chrono::Utc::now().format("%Y%m%d-%H%M%S")
            ),
            payload,
        );
    });

    let win_for_base_save = window.clone();
    let toast_for_base_save = toast_overlay.clone();
    let on_save_baseline: Rc<dyn Fn(String)> = Rc::new(move |payload| {
        open_save_dialog(
            &win_for_base_save,
            &toast_for_base_save,
            "Save Golden Baseline JSON",
            &format!(
                "sigprobe-baseline-{}.json",
                chrono::Utc::now().format("%Y%m%d-%H%M%S")
            ),
            payload,
        );
    });

    let win_for_base_load = window.clone();
    let toast_for_base_load = toast_overlay.clone();
    let on_load_baseline: BaselineLoader = Rc::new(move |setter| {
        let dialog = gtk4::FileDialog::builder()
            .title("Load Golden Baseline JSON")
            .build();
        let toast = toast_for_base_load.clone();
        dialog.open(
            Some(&win_for_base_load),
            gio::Cancellable::NONE,
            move |res| {
                if let Ok(file) = res
                    && let Some(path) = file.path()
                {
                    match fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|raw| {
                            serde_json::from_str::<GoldenBaseline>(&raw).map_err(|e| e.to_string())
                        }) {
                        Ok(base) => setter(base),
                        Err(e) => {
                            toast.add_toast(adw::Toast::new(&format!("Baseline load error: {e}")))
                        }
                    }
                }
            },
        );
    });

    let win_for_diff_md = window.clone();
    let toast_for_diff_md = toast_overlay.clone();
    let on_export_diff_md: Rc<dyn Fn(String)> = Rc::new(move |payload| {
        open_save_dialog(
            &win_for_diff_md,
            &toast_for_diff_md,
            "Export Baseline Diff Markdown",
            &format!(
                "sigprobe-diff-{}.md",
                chrono::Utc::now().format("%Y%m%d-%H%M%S")
            ),
            payload,
        );
    });

    let tx_reset = cmd_tx.clone();
    let toast_reset = Rc::clone(&on_toast);
    let on_reset_flaps: Rc<dyn Fn()> = Rc::new(move || {
        let _ = tx_reset.send(WorkerCommand::ResetFlaps);
        toast_reset("Disconnect flap counters reset");
    });

    type ConfigSyncFn = Rc<dyn Fn(&ProbeConfig)>;
    let tx_cfg = cmd_tx.clone();
    let sync_views_slot: Rc<RefCell<Option<ConfigSyncFn>>> = Rc::new(RefCell::new(None));
    let sv_cb = Rc::clone(&sync_views_slot);
    let on_config_changed: Rc<dyn Fn(ProbeConfig)> = Rc::new(move |cfg| {
        if let Some(sync) = sv_cb.borrow().as_ref() {
            sync(&cfg);
        }
        let _ = tx_cfg.send(WorkerCommand::UpdateConfig(Box::new(cfg)));
    });

    let jtag_page = TargetDetailPage::new(
        TargetKind::Jtag,
        cmd_tx.clone(),
        Rc::clone(&config_state),
        Rc::clone(&on_config_changed),
        Rc::clone(&on_toast),
    );
    let cheetah_page = TargetDetailPage::new(
        TargetKind::Cheetah,
        cmd_tx.clone(),
        Rc::clone(&config_state),
        Rc::clone(&on_config_changed),
        Rc::clone(&on_toast),
    );
    let renesas_page = TargetDetailPage::new(
        TargetKind::Renesas,
        cmd_tx.clone(),
        Rc::clone(&config_state),
        Rc::clone(&on_config_changed),
        Rc::clone(&on_toast),
    );

    let mode_labels: Vec<&str> = FaultProfile::ALL.iter().map(|m| m.label()).collect();
    let mode_dropdown = gtk4::DropDown::from_strings(&mode_labels);
    if let Some(pos) = FaultProfile::ALL
        .iter()
        .position(|&m| m == init_default_mode)
    {
        mode_dropdown.set_selected(pos as u32);
    }
    mode_dropdown.set_tooltip_text(Some(
        "Select live hardware or simulated multi-board / fault profile",
    ));
    let tx_mode = cmd_tx.clone();
    let sf_mode = stat_flash.clone();
    let df_mode = dot_flash.clone();
    mode_dropdown.connect_selected_notify(move |dd| {
        if let Some(&profile) = FaultProfile::ALL.get(dd.selected() as usize) {
            sf_mode.set_label("");
            set_dot_style(&df_mode, "dot-neutral");
            let _ = tx_mode.send(WorkerCommand::SetMode(profile));
        }
    });

    let sidebar_jump = sidebar_list.clone();
    let r_jtag = row_jtag.clone();
    let r_cheetah = row_cheetah.clone();
    let r_renesas = row_renesas.clone();
    let jp_jump = jtag_page.clone();
    let cp_jump = cheetah_page.clone();
    let rp_jump = renesas_page.clone();
    let on_inspect_device: Rc<dyn Fn(TargetKind, usize)> = Rc::new(move |kind, slot| match kind {
        TargetKind::Jtag => {
            jp_jump.select_slot(slot);
            sidebar_jump.select_row(Some(&r_jtag));
        }
        TargetKind::Cheetah => {
            cp_jump.select_slot(slot);
            sidebar_jump.select_row(Some(&r_cheetah));
        }
        TargetKind::Renesas => {
            rp_jump.select_slot(slot);
            sidebar_jump.select_row(Some(&r_renesas));
        }
    });

    let dd_demo = mode_dropdown.clone();
    let on_launch_fleet_demo: Rc<dyn Fn()> = Rc::new(move || {
        dd_demo.set_selected(1); // SimMultiBoardFleet
    });

    let overview_page = OverviewPage::new(
        cmd_tx.clone(),
        on_inspect_device,
        on_launch_fleet_demo,
        Rc::clone(&on_toast),
    );
    let flash_page = FlashPage::new(
        &window,
        cmd_tx.clone(),
        Rc::clone(&config_state),
        Rc::clone(&on_toast),
    );
    let agent_page = AgentPage::new(
        &window,
        cmd_tx.clone(),
        Rc::clone(&config_state),
        Rc::clone(&on_toast),
    );
    let lab_page = LabPage::new(
        cmd_tx.clone(),
        on_save_baseline,
        on_load_baseline,
        on_export_diff_md,
        Rc::clone(&on_toast),
    );
    let logs_page = LogsPage::new(
        cmd_tx.clone(),
        Rc::clone(&config_state),
        Rc::clone(&on_config_changed),
        Rc::clone(&on_export_json),
        Rc::clone(&on_export_md),
        Rc::clone(&on_export_csv),
        on_reset_flaps,
        Rc::clone(&on_toast),
    );
    let sb_to_logs = sidebar_list.clone();
    let rl_to_logs = row_logs.clone();
    let on_open_logs_setup: Rc<dyn Fn()> = Rc::new(move || {
        sb_to_logs.select_row(Some(&rl_to_logs));
    });
    let settings_page = SettingsPage::new(
        &window,
        cmd_tx.clone(),
        Rc::clone(&config_state),
        Rc::clone(&on_config_changed),
        Rc::clone(&apply_theme),
        on_open_logs_setup,
        Rc::clone(&on_toast),
    );

    stack.add_named(overview_page.widget(), Some("overview"));
    stack.add_named(jtag_page.widget(), Some("jtag"));
    stack.add_named(cheetah_page.widget(), Some("cheetah"));
    stack.add_named(renesas_page.widget(), Some("renesas"));
    stack.add_named(flash_page.widget(), Some("flash"));
    stack.add_named(agent_page.widget(), Some("agent"));
    stack.add_named(lab_page.widget(), Some("lab"));
    stack.add_named(logs_page.widget(), Some("logs"));
    stack.add_named(settings_page.widget(), Some("settings"));
    stack.set_visible_child_name("overview");

    let sync_all_views: Rc<dyn Fn(&ProbeConfig)> = {
        let j = jtag_page.clone();
        let c = cheetah_page.clone();
        let r = renesas_page.clone();
        let f = flash_page.clone();
        let a = agent_page.clone();
        let l = logs_page.clone();
        let s = settings_page.clone();
        let th = Rc::clone(&apply_theme);
        Rc::new(move |cfg: &ProbeConfig| {
            th(cfg.theme_mode);
            j.sync_from_config(cfg);
            c.sync_from_config(cfg);
            r.sync_from_config(cfg);
            f.sync_from_config(cfg);
            a.sync_from_config(cfg);
            l.sync_from_config(cfg);
            s.sync_from_config(cfg);
        })
    };
    *sync_views_slot.borrow_mut() = Some(Rc::clone(&sync_all_views));

    // Current view breadcrumb in content header
    let page_crumb = gtk4::Label::builder()
        .label("Fleet Overview")
        .xalign(0.0)
        .margin_start(6)
        .build();
    page_crumb.add_css_class("page-crumb");

    let stack_nav = stack.clone();
    let crumb_nav = page_crumb.clone();
    let r_ov = row_overview.clone();
    let r_jt = row_jtag.clone();
    let r_ch = row_cheetah.clone();
    let r_rn = row_renesas.clone();
    let r_fl = row_flash.clone();
    let r_ag = row_agent.clone();
    let r_lb = row_lab.clone();
    let r_lg = row_logs.clone();
    let r_st = row_settings.clone();
    sidebar_list.connect_row_selected(move |_, row_opt| {
        if let Some(row) = row_opt {
            let (name, title) = if row == &r_ov {
                ("overview", "Fleet Overview")
            } else if row == &r_jt {
                ("jtag", "JTAG / SWD")
            } else if row == &r_ch {
                ("cheetah", "Cheetah SPI")
            } else if row == &r_rn {
                ("renesas", "Renesas Board")
            } else if row == &r_fl {
                ("flash", "Flash Programmer")
            } else if row == &r_ag {
                ("agent", "Agent Hub")
            } else if row == &r_lb {
                ("lab", "Bench Lab")
            } else if row == &r_lg {
                ("logs", "Logs & Setup")
            } else if row == &r_st {
                ("settings", "Settings")
            } else {
                return;
            };
            stack_nav.set_visible_child_name(name);
            crumb_nav.set_label(title);
        }
    });

    // Primary Menu
    let menu = gio::Menu::new();
    let theme_section = gio::Menu::new();
    theme_section.append(Some("Dark Theme"), Some("win.theme-dark"));
    theme_section.append(Some("Light Theme"), Some("win.theme-light"));
    theme_section.append(Some("System Theme"), Some("win.theme-system"));
    menu.append_section(Some("Appearance"), &theme_section);

    let app_section = gio::Menu::new();
    app_section.append(Some("Export Markdown…"), Some("win.export-md"));
    app_section.append(Some("Export JSON…"), Some("win.export-json"));
    app_section.append(Some("Export CSV…"), Some("win.export-csv"));
    app_section.append(Some("About SigProbe"), Some("win.about"));
    menu.append_section(None, &app_section);

    let menu_btn = gtk4::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .tooltip_text("Main Menu")
        .valign(gtk4::Align::Center)
        .build();

    // Left-aligned brand lockup in sidebar header
    let brand_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .margin_start(6)
        .valign(gtk4::Align::Center)
        .build();
    let brand_icon = gtk4::Image::builder()
        .icon_name(APP_ID)
        .pixel_size(20)
        .build();
    let brand_lbl = gtk4::Label::builder().label("SigProbe").build();
    brand_lbl.add_css_class("brand-title");
    let brand_ver = gtk4::Label::builder()
        .label(concat!("v", env!("CARGO_PKG_VERSION")))
        .valign(gtk4::Align::Center)
        .build();
    brand_ver.add_css_class("brand-ver");
    brand_box.append(&brand_icon);
    brand_box.append(&brand_lbl);
    brand_box.append(&brand_ver);

    let sidebar_header = adw::HeaderBar::new();
    sidebar_header.set_show_title(false);
    sidebar_header.pack_start(&brand_box);
    sidebar_header.pack_end(&menu_btn);

    let sidebar_scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&sidebar_list)
        .build();
    let sidebar_toolbar = adw::ToolbarView::new();
    sidebar_toolbar.add_top_bar(&sidebar_header);
    sidebar_toolbar.set_content(Some(&sidebar_scroll));
    let sidebar_page = adw::NavigationPage::builder()
        .title("SigProbe")
        .child(&sidebar_toolbar)
        .build();

    // Balanced Content Header Bar: View Crumb + Mode Selector on left, Actions on right
    let content_header = adw::HeaderBar::new();
    content_header.set_show_title(false);

    let left_bar = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(10)
        .valign(gtk4::Align::Center)
        .build();
    let crumb_sep = gtk4::Separator::new(gtk4::Orientation::Vertical);
    crumb_sep.set_margin_top(6);
    crumb_sep.set_margin_bottom(6);
    left_bar.append(&page_crumb);
    left_bar.append(&crumb_sep);
    left_bar.append(&mode_dropdown);
    content_header.pack_start(&left_bar);

    let probe_content = adw::ButtonContent::builder()
        .icon_name("view-refresh-symbolic")
        .label("Probe")
        .build();
    let probe_btn = gtk4::Button::builder()
        .child(&probe_content)
        .tooltip_text("Run active hardware probe (Ctrl+R)")
        .action_name("win.probe")
        .valign(gtk4::Align::Center)
        .build();
    probe_btn.add_css_class("btn-probe");

    let paused_state = Rc::new(std::cell::Cell::new(init_paused));
    let pause_btn = gtk4::ToggleButton::builder()
        .icon_name(if init_paused {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        })
        .active(init_paused)
        .tooltip_text("Pause / Resume polling (Ctrl+P)")
        .valign(gtk4::Align::Center)
        .build();

    let export_btn = gtk4::Button::builder()
        .icon_name("document-save-symbolic")
        .tooltip_text("Export Markdown Report (Ctrl+E)")
        .action_name("win.export-md")
        .valign(gtk4::Align::Center)
        .build();
    export_btn.add_css_class("flat");

    let palette_content = adw::ButtonContent::builder()
        .icon_name("system-search-symbolic")
        .label("Ctrl+K")
        .build();
    let palette_btn = gtk4::Button::builder()
        .child(&palette_content)
        .tooltip_text("Quick Command Palette (Ctrl+K)")
        .action_name("win.palette")
        .valign(gtk4::Align::Center)
        .build();
    palette_btn.add_css_class("cmd-chip");

    content_header.pack_end(&probe_btn);
    content_header.pack_end(&pause_btn);
    content_header.pack_end(&export_btn);
    content_header.pack_end(&palette_btn);

    // Bottom Instrument Telemetry Status Bar
    let status_bar = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(9)
        .build();
    status_bar.add_css_class("status-bar");
    let status_dot = make_status_dot("dot-neutral");
    let status_mode_badge = crate::views::make_badge("LIVE", "badge-neutral");
    status_mode_badge.set_valign(gtk4::Align::Center);
    let status_left = gtk4::Label::builder()
        .label("Initializing hardware engine…")
        .xalign(0.0)
        .hexpand(true)
        .build();
    status_left.add_css_class("caption");
    status_left.add_css_class("monospace");
    status_left.add_css_class("dim-label");

    let status_right = gtk4::Label::builder()
        .label("Ctrl+K Palette  ·  Ctrl+R Probe  ·  Ctrl+P Pause  ·  Ctrl+1–9 Views")
        .build();
    status_right.add_css_class("caption");
    status_right.add_css_class("dim-label");

    status_bar.append(&status_dot);
    status_bar.append(&status_mode_badge);
    status_bar.append(&status_left);
    status_bar.append(&status_right);

    let tx_pause = cmd_tx.clone();
    let ps_toggle = Rc::clone(&paused_state);
    let sd_pause = status_dot.clone();
    let sb_pause = status_mode_badge.clone();
    pause_btn.connect_toggled(move |btn| {
        let paused = btn.is_active();
        ps_toggle.set(paused);
        btn.set_icon_name(if paused {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        });
        if paused {
            crate::views::set_badge_style(&sb_pause, "PAUSED", "badge-warn");
            set_dot_style(&sd_pause, "dot-warn");
        }
        let _ = tx_pause.send(WorkerCommand::SetPaused(paused));
    });

    // Place ToastOverlay ONLY around the content stack so toasts float cleanly ABOVE the status bar
    toast_overlay.set_child(Some(&stack));

    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_top_bar(&content_header);
    content_toolbar.set_content(Some(&toast_overlay));
    content_toolbar.add_bottom_bar(&status_bar);
    let content_page = adw::NavigationPage::builder()
        .title("Diagnostics")
        .child(&content_toolbar)
        .build();

    let split_view = adw::NavigationSplitView::builder()
        .sidebar(&sidebar_page)
        .content(&content_page)
        .min_sidebar_width(226.0)
        .max_sidebar_width(248.0)
        .build();

    window.set_content(Some(&split_view));

    register_window_actions(
        &window,
        &toast_overlay,
        &cmd_tx,
        &pause_btn,
        &mode_dropdown,
        &sidebar_list,
        &nav_rows,
        Rc::clone(&config_state),
        Rc::clone(&on_config_changed),
        Rc::clone(&apply_theme),
        on_export_md,
        on_export_json,
        on_export_csv,
    );

    let rx_cell = Rc::new(RefCell::new(evt_rx));
    let latest_for_timer = Rc::clone(&latest_snap);

    let jtag_for_shots = jtag_page.clone();
    let cheetah_for_shots = cheetah_page.clone();
    let flash_for_shots = flash_page.clone();
    let agent_for_shots = agent_page.clone();
    let settings_for_shots = settings_page.clone();
    let nav_for_shots = nav_rows.clone();
    let sb_for_shots = sidebar_list.clone();
    let dd_for_shots = mode_dropdown.clone();
    let tx_for_shots = cmd_tx.clone();
    let win_for_shots = window.clone();

    let agent_for_palette = agent_page.clone();
    let act_copy_mcp = gio::SimpleAction::new("copy-mcp-config", None);
    let toast_mcp = toast_overlay.clone();
    act_copy_mcp.connect_activate(move |_, _| {
        let _ = agent_for_palette.copy_config_to_clipboard();
        toast_mcp.add_toast(adw::Toast::new("Copied MCP config snippet"));
    });
    window.add_action(&act_copy_mcp);

    glib::timeout_add_local(Duration::from_millis(120), move || {
        let mut newest: Option<BenchSnapshot> = None;
        let mut tool_outputs = Vec::new();
        let mut flash_results = Vec::new();
        let mut agent_results = Vec::new();
        let mut agent_rpcs = Vec::new();
        let mut agent_tasks: Option<Vec<sigprobe_core::mcp::McpTaskSnapshot>> = None;
        let mut http_status: Option<(bool, String, String)> = None;
        let mut notices = Vec::new();
        let mut synced_cfg: Option<ProbeConfig> = None;
        if let Ok(rx) = rx_cell.try_borrow() {
            while let Ok(evt) = rx.try_recv() {
                match evt {
                    WorkerEvent::Snapshot(snap) => newest = Some(*snap),
                    WorkerEvent::ToolOutput {
                        target,
                        heading,
                        output,
                        ok,
                    } => tool_outputs.push((target, heading, output, ok)),
                    WorkerEvent::FlashResult(res) => flash_results.push(*res),
                    WorkerEvent::AgentToolResult {
                        tool,
                        ok,
                        summary,
                        payload_json,
                    } => agent_results.push((tool, ok, summary, payload_json)),
                    WorkerEvent::AgentRpcResult {
                        channel,
                        ok,
                        summary,
                        payload_json,
                    } => agent_rpcs.push((channel, ok, summary, payload_json)),
                    WorkerEvent::AgentTasksSnapshot(t) => agent_tasks = Some(t),
                    WorkerEvent::McpHttpStatus {
                        running,
                        url,
                        message,
                    } => http_status = Some((running, url, message)),
                    WorkerEvent::MaintenanceNotice(msg) => notices.push(msg),
                    WorkerEvent::ConfigSynced(cfg) => synced_cfg = Some(*cfg),
                }
            }
        }

        if let Some(cfg) = synced_cfg {
            *config_state.borrow_mut() = cfg.clone();
            sync_all_views(&cfg);
        }

        for msg in notices {
            toast_overlay.add_toast(adw::Toast::new(&msg));
        }

        for (target, heading, output, ok) in tool_outputs {
            match target {
                TargetKind::Jtag => jtag_page.append_tool_output(&heading, &output, ok),
                TargetKind::Cheetah => cheetah_page.append_tool_output(&heading, &output, ok),
                TargetKind::Renesas => renesas_page.append_tool_output(&heading, &output, ok),
            }
        }

        for fres in flash_results {
            flash_page.apply_flash_result(&fres);
            stat_flash.set_label(if fres.ok { "Pass" } else { "Fail" });
            set_dot_style(&dot_flash, if fres.ok { "dot-ok" } else { "dot-err" });
        }

        for (tool, ok, summary, payload_json) in agent_results {
            agent_page.apply_tool_result(&tool, ok, &summary, &payload_json);
            stat_agent.set_label(if ok { "OK" } else { "Err" });
            set_dot_style(&dot_agent, if ok { "dot-ok" } else { "dot-warn" });
        }

        for (channel, ok, summary, payload_json) in agent_rpcs {
            agent_page.apply_rpc_result(&channel, ok, &summary, &payload_json);
        }

        if let Some(tasks) = agent_tasks {
            agent_page.update_tasks(&tasks);
        }

        if let Some((running, url, message)) = http_status {
            agent_page.update_http_status(running, &url, &message);
        }

        if let Some(snap) = newest {
            let jtags = snap.devices_of(TargetKind::Jtag);
            let cheetahs = snap.devices_of(TargetKind::Cheetah);
            let renesas = snap.devices_of(TargetKind::Renesas);

            overview_page.update(&snap);
            jtag_page.update_devices(&jtags);
            cheetah_page.update_devices(&cheetahs);
            renesas_page.update_devices(&renesas);
            flash_page.update_snapshot(&snap);
            agent_page.update_snapshot(&snap);
            lab_page.update(&snap);
            logs_page.update(&snap);
            settings_page.update_snapshot(&snap);

            let connected = snap.connected_count();
            stat_overview.set_label(&format!("{connected}/{}", snap.devices.len()));
            set_dot_style(
                &dot_overview,
                if connected == 0 {
                    "dot-neutral"
                } else if snap.overall_health_pct() >= 75 {
                    "dot-ok"
                } else {
                    "dot-warn"
                },
            );

            update_target_nav_indicator(&stat_jtag, &dot_jtag, &jtags);
            update_target_nav_indicator(&stat_cheetah, &dot_cheetah, &cheetahs);
            update_target_nav_indicator(&stat_renesas, &dot_renesas, &renesas);

            if snap.soak.running {
                stat_lab.set_label(&format!("#{}", snap.soak.completed_cycles));
                set_dot_style(&dot_lab, "dot-info");
            } else if snap.soak.completed_cycles > 0 {
                stat_lab.set_label("done");
                set_dot_style(&dot_lab, "dot-ok");
            } else {
                stat_lab.set_label("");
                set_dot_style(&dot_lab, "dot-neutral");
            }

            stat_logs.set_label(&snap.logs.len().to_string());
            set_dot_style(&dot_logs, "dot-neutral");

            let (fails, warns) = snap.total_faults();
            if paused_state.get() && !snap.soak.running {
                crate::views::set_badge_style(&status_mode_badge, "PAUSED", "badge-warn");
                set_dot_style(&status_dot, "dot-warn");
            } else if snap.mode.is_simulated() {
                crate::views::set_badge_style(&status_mode_badge, "SIM", "badge-violet");
                set_dot_style(&status_dot, "dot-info");
            } else if connected > 0 {
                crate::views::set_badge_style(&status_mode_badge, "LIVE", "badge-ok");
                set_dot_style(&status_dot, "dot-ok");
            } else {
                crate::views::set_badge_style(&status_mode_badge, "LIVE", "badge-neutral");
                set_dot_style(&status_dot, "dot-neutral");
            }
            let interval_s = snap.config.poll_interval_ms as f64 / 1000.0;
            status_left.set_label(&format!(
                "{}  │  Connected {}/{}  │  Health {}%  │  {}F / {}W  │  Scan {} ms (every {:.1}s)",
                snap.mode.label(),
                connected,
                snap.devices.len(),
                snap.overall_health_pct(),
                fails,
                warns,
                snap.poll_duration_ms,
                interval_s
            ));

            *latest_for_timer.borrow_mut() = Some(snap);
        }
        glib::ControlFlow::Continue
    });

    window.present();

    if let Ok(out_dir) = std::env::var("SIGPROBE_CAPTURE_SCREENSHOTS")
        && !out_dir.trim().is_empty()
    {
        schedule_screenshot_tour(
            PathBuf::from(out_dir),
            win_for_shots,
            dd_for_shots,
            sb_for_shots,
            nav_for_shots,
            jtag_for_shots,
            cheetah_for_shots,
            flash_for_shots,
            agent_for_shots,
            settings_for_shots,
            tx_for_shots,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn schedule_screenshot_tour(
    out_dir: PathBuf,
    window: adw::ApplicationWindow,
    mode_dropdown: gtk4::DropDown,
    sidebar_list: gtk4::ListBox,
    nav_rows: [gtk4::ListBoxRow; 9],
    jtag_page: TargetDetailPage,
    cheetah_page: TargetDetailPage,
    flash_page: FlashPage,
    agent_page: AgentPage,
    settings_page: SettingsPage,
    cmd_tx: std::sync::mpsc::Sender<WorkerCommand>,
) {
    let _ = fs::create_dir_all(&out_dir);
    let step = Rc::new(std::cell::Cell::new(0u32));
    let palette_dlg: Rc<RefCell<Option<adw::Dialog>>> = Rc::new(RefCell::new(None));

    glib::timeout_add_local(Duration::from_millis(380), move || {
        let s = step.get();
        step.set(s + 1);
        match s {
            0 => {
                // Capture 10: Live Hardware Overview first
                sidebar_list.select_row(Some(&nav_rows[0]));
            }
            1 => {
                save_window_png(&window, &out_dir.join("10-live-hardware-overview.png"));
                mode_dropdown.set_selected(1); // Sim: 6-Board Lab Fleet
            }
            3 => {
                let _ = cmd_tx.send(WorkerCommand::RunActiveProbe);
            }
            5 => {
                save_window_png(&window, &out_dir.join("01-fleet-overview.png"));
                sidebar_list.select_row(Some(&nav_rows[1]));
                jtag_page.set_tab("telemetry");
            }
            6 => {
                save_window_png(&window, &out_dir.join("02-jtag-telemetry.png"));
                jtag_page.set_tab("logic");
            }
            7 => {
                save_window_png(&window, &out_dir.join("03-jtag-logic-analyzer.png"));
                jtag_page.set_tab("pinout");
            }
            8 => {
                save_window_png(&window, &out_dir.join("04-jtag-pinout-pcb.png"));
                sidebar_list.select_row(Some(&nav_rows[2]));
                cheetah_page.set_tab("logic");
            }
            9 => {
                save_window_png(&window, &out_dir.join("05-cheetah-spi-logic.png"));
                sidebar_list.select_row(Some(&nav_rows[3]));
            }
            10 => {
                save_window_png(&window, &out_dir.join("06-renesas-uart-health.png"));
                sidebar_list.select_row(Some(&nav_rows[4]));
                flash_page.trigger_demo_sample();
            }
            11 => {
                flash_page.trigger_demo_write();
            }
            13 => {
                save_window_png(&window, &out_dir.join("07-flash-programmer.png"));
                sidebar_list.select_row(Some(&nav_rows[5]));
                agent_page.set_tab("setup");
            }
            14 => {
                save_window_png(&window, &out_dir.join("11-agent-hub-setup.png"));
                agent_page.trigger_demo_diagnose();
            }
            16 => {
                save_window_png(&window, &out_dir.join("12-agent-hub-sandbox.png"));
                agent_page.set_tab("resources");
            }
            17 => {
                save_window_png(&window, &out_dir.join("13-agent-hub-resources.png"));
                agent_page.trigger_demo_resource_read();
            }
            19 => {
                agent_page.trigger_demo_discover();
            }
            20 => {
                save_window_png(&window, &out_dir.join("14-agent-hub-protocol.png"));
                agent_page.set_tab("activity");
                agent_page.refresh_audit_log();
            }
            21 => {
                save_window_png(&window, &out_dir.join("15-agent-hub-activity.png"));
                sidebar_list.select_row(Some(&nav_rows[8]));
                settings_page.set_category("retention");
            }
            22 => {
                save_window_png(&window, &out_dir.join("16-settings.png"));
                settings_page.set_category("backup");
            }
            24 => {
                save_window_png(&window, &out_dir.join("17-settings-backup.png"));
                sidebar_list.select_row(Some(&nav_rows[6]));
                let _ = cmd_tx.send(WorkerCommand::StartSoak(10));
            }
            28 => {
                let _ = cmd_tx.send(WorkerCommand::StopSoak);
                save_window_png(&window, &out_dir.join("08-bench-lab-soak.png"));
                sidebar_list.select_row(Some(&nav_rows[0]));
                let dlg = open_command_palette(&window, &mode_dropdown);
                *palette_dlg.borrow_mut() = Some(dlg);
            }
            30 => {
                save_window_png(&window, &out_dir.join("09-command-palette.png"));
                if let Some(d) = palette_dlg.borrow_mut().take() {
                    d.close();
                }
                window.close();
                return glib::ControlFlow::Break;
            }
            _ => {}
        }
        glib::ControlFlow::Continue
    });
}

fn save_window_png(window: &adw::ApplicationWindow, path: &std::path::Path) {
    let paintable = gtk4::WidgetPaintable::new(Some(window));
    let snapshot = gtk4::Snapshot::new();
    let w = f64::from(window.width().max(1));
    let h = f64::from(window.height().max(1));
    paintable.snapshot(&snapshot, w, h);
    if let Some(node) = snapshot.to_node()
        && let Some(renderer) = window.renderer()
    {
        let texture = renderer.render_texture(&node, None);
        let _ = texture.save_to_png(path);
    }
}

fn update_target_nav_indicator(
    stat: &gtk4::Label,
    dot: &gtk4::Box,
    devs: &[&sigprobe_core::model::TargetSnapshot],
) {
    let total = devs.len();
    let active = devs.iter().filter(|d| d.state.is_present()).count();
    let worst_state = devs
        .iter()
        .map(|d| d.state)
        .max_by_key(|s| match s {
            ConnectionState::Connected => 0,
            ConnectionState::Degraded => 1,
            ConnectionState::PermissionDenied => 2,
            ConnectionState::Disconnected => 3,
        })
        .unwrap_or(ConnectionState::Disconnected);

    // Show clean online count (e.g. "2/2" or "1/1", "—" when none) instead of repeating Signal %
    let text = if active == 0 {
        "—".into()
    } else {
        format!("{active}/{total}")
    };
    if stat.text() != text {
        stat.set_label(&text);
    }
    set_dot_style(dot, state_dot_css(worst_state));
}

#[allow(clippy::too_many_arguments)]
fn register_window_actions(
    window: &adw::ApplicationWindow,
    toast_overlay: &adw::ToastOverlay,
    cmd_tx: &std::sync::mpsc::Sender<WorkerCommand>,
    pause_btn: &gtk4::ToggleButton,
    mode_dropdown: &gtk4::DropDown,
    sidebar_list: &gtk4::ListBox,
    nav_rows: &[gtk4::ListBoxRow; 9],
    config_state: Rc<RefCell<ProbeConfig>>,
    on_config_changed: Rc<dyn Fn(ProbeConfig)>,
    on_apply_theme: Rc<dyn Fn(ThemeMode)>,
    on_export_md: Rc<dyn Fn()>,
    on_export_json: Rc<dyn Fn()>,
    on_export_csv: Rc<dyn Fn()>,
) {
    let act_palette = gio::SimpleAction::new("palette", None);
    let win_p = window.downgrade();
    let dd_p = mode_dropdown.clone();
    act_palette.connect_activate(move |_, _| {
        if let Some(w) = win_p.upgrade() {
            let _ = open_command_palette(&w, &dd_p);
        }
    });
    window.add_action(&act_palette);

    let act_probe = gio::SimpleAction::new("probe", None);
    let tx = cmd_tx.clone();
    let toast = toast_overlay.clone();
    act_probe.connect_activate(move |_, _| {
        let _ = tx.send(WorkerCommand::RunActiveProbe);
        toast.add_toast(adw::Toast::new("Active probe started across all devices"));
    });
    window.add_action(&act_probe);

    let act_pause = gio::SimpleAction::new("toggle-pause", None);
    let pb = pause_btn.clone();
    act_pause.connect_activate(move |_, _| {
        pb.set_active(!pb.is_active());
    });
    window.add_action(&act_pause);

    let act_md = gio::SimpleAction::new("export-md", None);
    act_md.connect_activate(move |_, _| on_export_md());
    window.add_action(&act_md);

    let act_json = gio::SimpleAction::new("export-json", None);
    act_json.connect_activate(move |_, _| on_export_json());
    window.add_action(&act_json);

    let act_csv = gio::SimpleAction::new("export-csv", None);
    act_csv.connect_activate(move |_, _| on_export_csv());
    window.add_action(&act_csv);

    for (idx, row) in nav_rows.iter().enumerate() {
        let act = gio::SimpleAction::new(&format!("nav-{idx}"), None);
        let sb = sidebar_list.clone();
        let r = row.clone();
        act.connect_activate(move |_, _| sb.select_row(Some(&r)));
        window.add_action(&act);
    }

    for (name, tm) in [
        ("theme-system", ThemeMode::System),
        ("theme-dark", ThemeMode::Dark),
        ("theme-light", ThemeMode::Light),
    ] {
        let act = gio::SimpleAction::new(name, None);
        let cs = Rc::clone(&config_state);
        let cb = Rc::clone(&on_config_changed);
        let th = Rc::clone(&on_apply_theme);
        act.connect_activate(move |_, _| {
            let mut cfg = cs.borrow().clone();
            cfg.theme_mode = tm;
            *cs.borrow_mut() = cfg.clone();
            th(tm);
            cb(cfg);
        });
        window.add_action(&act);
    }

    let act_about = gio::SimpleAction::new("about", None);
    let win_weak = window.downgrade();
    act_about.connect_activate(move |_, _| {
        if let Some(w) = win_weak.upgrade() {
            let dialog = adw::AboutDialog::builder()
                .application_name("SigProbe")
                .application_icon(APP_ID)
                .version(env!("CARGO_PKG_VERSION"))
                .developer_name("Charan Velusamy")
                .comments("Native Linux hardware diagnostics & Renesas JTAG flasher for JTAG/SWD, Total Phase Cheetah SPI, and Renesas boards.")
                .license_type(gtk4::License::MitX11)
                .build();
            dialog.present(Some(&w));
        }
    });
    window.add_action(&act_about);
}

fn open_command_palette(
    window: &adw::ApplicationWindow,
    mode_dropdown: &gtk4::DropDown,
) -> adw::Dialog {
    let dialog = adw::Dialog::builder()
        .title("Command Palette")
        .content_width(480)
        .content_height(420)
        .build();

    let vbox = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .margin_top(14)
        .margin_bottom(14)
        .margin_start(14)
        .margin_end(14)
        .build();

    let search = gtk4::SearchEntry::builder()
        .placeholder_text("Jump to view, simulator mode, or hardware action…")
        .hexpand(true)
        .build();

    let list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::Single)
        .build();
    list.add_css_class("boxed-list");

    enum PaletteAction {
        WinAction(&'static str),
        Mode(u32),
    }

    let entries: Vec<(&'static str, &'static str, PaletteAction)> = vec![
        (
            "Run Active Hardware Probe",
            "Ctrl+R",
            PaletteAction::WinAction("win.probe"),
        ),
        (
            "Toggle Pause / Resume Polling",
            "Ctrl+P",
            PaletteAction::WinAction("win.toggle-pause"),
        ),
        (
            "View: Fleet Overview",
            "Ctrl+1",
            PaletteAction::WinAction("win.nav-0"),
        ),
        (
            "View: JTAG / SWD",
            "Ctrl+2",
            PaletteAction::WinAction("win.nav-1"),
        ),
        (
            "View: Cheetah SPI",
            "Ctrl+3",
            PaletteAction::WinAction("win.nav-2"),
        ),
        (
            "View: Renesas Board",
            "Ctrl+4",
            PaletteAction::WinAction("win.nav-3"),
        ),
        (
            "View: Flash Programmer",
            "Ctrl+5",
            PaletteAction::WinAction("win.nav-4"),
        ),
        (
            "View: Agent Hub (MCP & Sandbox)",
            "Ctrl+6",
            PaletteAction::WinAction("win.nav-5"),
        ),
        (
            "View: Bench Lab",
            "Ctrl+7",
            PaletteAction::WinAction("win.nav-6"),
        ),
        (
            "View: Logs & Setup",
            "Ctrl+8",
            PaletteAction::WinAction("win.nav-7"),
        ),
        (
            "View: Settings",
            "Ctrl+9",
            PaletteAction::WinAction("win.nav-8"),
        ),
        (
            "Copy MCP Client Config JSON",
            "Agent",
            PaletteAction::WinAction("win.copy-mcp-config"),
        ),
        (
            "Mode: Live Hardware",
            "USB / OpenOCD",
            PaletteAction::Mode(0),
        ),
        (
            "Mode: Sim: 6-Board Lab Fleet",
            "Simulator",
            PaletteAction::Mode(1),
        ),
        (
            "Mode: Sim: Weak JTAG Clock",
            "Fault Sim",
            PaletteAction::Mode(3),
        ),
        (
            "Mode: Sim: Floating VTref",
            "Fault Sim",
            PaletteAction::Mode(4),
        ),
        (
            "Mode: Sim: Cheetah MISO Stuck",
            "Fault Sim",
            PaletteAction::Mode(6),
        ),
        (
            "Mode: Sim: Renesas UART Fault",
            "Fault Sim",
            PaletteAction::Mode(7),
        ),
        (
            "Export Diagnostic Markdown…",
            "Ctrl+E",
            PaletteAction::WinAction("win.export-md"),
        ),
        (
            "Export Diagnostic JSON…",
            "Ctrl+Shift+E",
            PaletteAction::WinAction("win.export-json"),
        ),
        (
            "Export Telemetry CSV…",
            "Ctrl+Alt+E",
            PaletteAction::WinAction("win.export-csv"),
        ),
        (
            "Theme: Dark Graphite",
            "Appearance",
            PaletteAction::WinAction("win.theme-dark"),
        ),
        (
            "Theme: Daylight Light",
            "Appearance",
            PaletteAction::WinAction("win.theme-light"),
        ),
    ];

    let row_meta: Rc<Vec<(&'static str, gtk4::ListBoxRow)>> = Rc::new(
        entries
            .iter()
            .map(|(title, hint, _)| {
                let hbox = gtk4::Box::builder()
                    .orientation(gtk4::Orientation::Horizontal)
                    .spacing(10)
                    .margin_top(7)
                    .margin_bottom(7)
                    .margin_start(10)
                    .margin_end(10)
                    .build();
                let t = gtk4::Label::builder()
                    .label(*title)
                    .xalign(0.0)
                    .hexpand(true)
                    .build();
                let h = crate::views::make_badge(hint, "badge-neutral");
                hbox.append(&t);
                hbox.append(&h);
                let r = gtk4::ListBoxRow::builder().child(&hbox).build();
                list.append(&r);
                (*title, r)
            })
            .collect(),
    );

    let actions_rc = Rc::new(entries);
    let win_run = window.clone();
    let dd_run = mode_dropdown.clone();
    let dlg_run = dialog.clone();
    let acts_row = Rc::clone(&actions_rc);
    list.connect_row_activated(move |_, row| {
        let idx = row.index() as usize;
        if let Some((_, _, act)) = acts_row.get(idx) {
            match act {
                PaletteAction::WinAction(name) => {
                    let _ = gtk4::prelude::WidgetExt::activate_action(&win_run, name, None);
                }
                PaletteAction::Mode(m) => dd_run.set_selected(*m),
            }
        }
        dlg_run.close();
    });

    let meta_flt = Rc::clone(&row_meta);
    let list_flt = list.clone();
    search.connect_search_changed(move |entry| {
        let q = entry.text().trim().to_ascii_lowercase();
        let mut first_vis = None;
        for (title, row) in meta_flt.iter() {
            let show = q.is_empty() || title.to_ascii_lowercase().contains(&q);
            row.set_visible(show);
            if show && first_vis.is_none() {
                first_vis = Some(row.clone());
            }
        }
        if let Some(r) = first_vis {
            list_flt.select_row(Some(&r));
        }
    });

    let list_ent = list.clone();
    search.connect_activate(move |_| {
        if let Some(row) = list_ent.selected_row() {
            row.emit_activate();
        }
    });

    if let Some((_, first)) = row_meta.first() {
        list.select_row(Some(first));
    }

    let scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vexpand(true)
        .child(&list)
        .build();

    vbox.append(&search);
    vbox.append(&scroll);
    dialog.set_child(Some(&vbox));
    dialog.present(Some(window));
    search.grab_focus();
    dialog
}

fn open_save_dialog(
    window: &adw::ApplicationWindow,
    toast_overlay: &adw::ToastOverlay,
    title: &str,
    default_name: &str,
    payload: String,
) {
    let dialog = gtk4::FileDialog::builder()
        .title(title)
        .initial_name(default_name)
        .build();
    let toast = toast_overlay.clone();
    dialog.save(Some(window), gio::Cancellable::NONE, move |res| {
        if let Ok(file) = res
            && let Some(path) = file.path()
        {
            match fs::write(&path, &payload) {
                Ok(()) => toast.add_toast(adw::Toast::new(&format!(
                    "Saved {}",
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("report")
                ))),
                Err(e) => toast.add_toast(adw::Toast::new(&format!("Write failed: {e}"))),
            }
        }
    });
}

fn make_nav_section(title: &str) -> gtk4::ListBoxRow {
    let lbl = gtk4::Label::builder()
        .label(title)
        .xalign(0.0)
        .margin_start(10)
        .margin_top(2)
        .margin_bottom(2)
        .build();
    lbl.add_css_class("nav-section-label");
    let row = gtk4::ListBoxRow::builder()
        .child(&lbl)
        .selectable(false)
        .activatable(false)
        .build();
    row.add_css_class("nav-section-row");
    row
}

fn make_nav_row(
    icon_name: &str,
    title: &str,
    initial_stat: &str,
) -> (gtk4::ListBoxRow, gtk4::Label, gtk4::Box) {
    let hbox = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(9)
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(10)
        .margin_end(9)
        .build();

    let icon = gtk4::Image::builder()
        .icon_name(icon_name)
        .pixel_size(15)
        .valign(gtk4::Align::Center)
        .build();
    icon.add_css_class("nav-icon");

    let t = gtk4::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .build();
    t.add_css_class("nav-label");

    let stat = gtk4::Label::builder()
        .label(initial_stat)
        .valign(gtk4::Align::Center)
        .build();
    stat.add_css_class("nav-stat");
    stat.add_css_class("numeric");

    let dot = make_status_dot("dot-neutral");

    hbox.append(&icon);
    hbox.append(&t);
    hbox.append(&stat);
    hbox.append(&dot);

    let row = gtk4::ListBoxRow::builder().child(&hbox).build();
    (row, stat, dot)
}
