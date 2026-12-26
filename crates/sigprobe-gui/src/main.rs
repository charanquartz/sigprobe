mod app;
mod views;
mod widgets;

use crate::app::{WorkerCommand, spawn_bench_worker};
use crate::views::logs_view::LogsPage;
use crate::views::overview::OverviewPage;
use crate::views::target_detail::TargetDetailPage;
use crate::views::{set_badge_style, state_css};
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::model::{BenchSnapshot, FaultProfile, ProbeConfig, TargetKind};
use sigprobe_core::report::{export_json, export_markdown};
use std::cell::RefCell;
use std::fs;
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "in.cqrtz.SigProbe";

/// Restrained native Libadwaita CSS using theme tokens — adapts to both Light and Dark GNOME.
const APP_CSS: &str = r#"
.sigprobe-card {
    padding: 14px 16px;
}

.kpi-box {
    background-color: alpha(@window_fg_color, 0.04);
    border: 1px solid alpha(@window_fg_color, 0.08);
    border-radius: 8px;
    padding: 8px 12px;
}

.pin-row {
    background-color: alpha(@window_fg_color, 0.035);
    border: 1px solid alpha(@window_fg_color, 0.09);
    border-radius: 8px;
    padding: 7px 10px;
}

.pin-row-fault {
    border-color: alpha(@error_color, 0.75);
    background-color: alpha(@error_color, 0.10);
}

.pin-index {
    font-family: monospace;
    font-weight: 700;
    font-size: 11px;
    padding: 3px 6px;
    border-radius: 5px;
    background-color: alpha(@window_fg_color, 0.09);
}

.pin-index-one {
    background-color: alpha(@accent_bg_color, 0.25);
    color: @accent_color;
}

.state-badge {
    font-size: 11px;
    font-weight: 700;
    padding: 2px 8px;
    border-radius: 6px;
}

.badge-ok {
    background-color: alpha(@success_color, 0.16);
    color: @success_color;
}

.badge-warn {
    background-color: alpha(@warning_color, 0.18);
    color: @warning_color;
}

.badge-err {
    background-color: alpha(@error_color, 0.16);
    color: @error_color;
}

.badge-info {
    background-color: alpha(@accent_color, 0.16);
    color: @accent_color;
}

.badge-neutral {
    background-color: alpha(@window_fg_color, 0.09);
    color: alpha(@window_fg_color, 0.72);
}
"#;

fn main() -> glib::ExitCode {
    let application = adw::Application::builder().application_id(APP_ID).build();

    application.connect_startup(|app| {
        // Follow system GNOME light/dark theme cleanly
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::Default);

        if let Some(display) = gdk::Display::default() {
            let provider = gtk4::CssProvider::new();
            provider.load_from_string(APP_CSS);
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        // Standard keyboard accelerators
        app.set_accels_for_action("win.probe", &["<Primary>r"]);
        app.set_accels_for_action("win.toggle-pause", &["<Primary>p"]);
        app.set_accels_for_action("win.export-md", &["<Primary>e"]);
        app.set_accels_for_action("win.export-json", &["<Primary><Shift>e"]);
        app.set_accels_for_action("win.nav-0", &["<Primary>1"]);
        app.set_accels_for_action("win.nav-1", &["<Primary>2"]);
        app.set_accels_for_action("win.nav-2", &["<Primary>3"]);
        app.set_accels_for_action("win.nav-3", &["<Primary>4"]);
        app.set_accels_for_action("win.nav-4", &["<Primary>5"]);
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

    let (cmd_tx, snap_rx) = spawn_bench_worker();
    let latest_snap: Rc<RefCell<Option<BenchSnapshot>>> = Rc::new(RefCell::new(None));
    let config_state: Rc<RefCell<ProbeConfig>> = Rc::new(RefCell::new(ProbeConfig::default()));

    let toast_overlay = adw::ToastOverlay::new();
    let stack = gtk4::Stack::builder()
        .transition_type(gtk4::StackTransitionType::Crossfade)
        .transition_duration(110)
        .build();

    let sidebar_list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::Single)
        .build();
    sidebar_list.add_css_class("navigation-sidebar");

    let (row_overview, badge_overview) =
        make_nav_row("view-grid-symbolic", "Overview", "Bench status", "—");
    let (row_jtag, badge_jtag) =
        make_nav_row("network-wired-symbolic", "JTAG / SWD", "TAP & VTref", "0%");
    let (row_cheetah, badge_cheetah) =
        make_nav_row("media-flash-symbolic", "Cheetah SPI", "Total Phase", "0%");
    let (row_renesas, badge_renesas) =
        make_nav_row("computer-symbolic", "Renesas Board", "E2 & SCIF", "0%");
    let (row_logs, badge_logs) =
        make_nav_row("utilities-terminal-symbolic", "Logs & Setup", "Export & udev", "0");

    let nav_rows = [
        row_overview.clone(),
        row_jtag.clone(),
        row_cheetah.clone(),
        row_renesas.clone(),
        row_logs.clone(),
    ];
    for row in &nav_rows {
        sidebar_list.append(row);
    }
    sidebar_list.select_row(Some(&row_overview));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("SigProbe")
        .default_width(1200)
        .default_height(780)
        .build();

    // Native GTK4 FileDialog exporters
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
            &format!("sigprobe-{}.json", chrono::Utc::now().format("%Y%m%d-%H%M%S")),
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

    let tx_reset = cmd_tx.clone();
    let toast_reset = toast_overlay.clone();
    let on_reset_flaps: Rc<dyn Fn()> = Rc::new(move || {
        let _ = tx_reset.send(WorkerCommand::ResetFlaps);
        toast_reset.add_toast(adw::Toast::new("Disconnect flap counters reset"));
    });

    let toast_copy = toast_overlay.clone();
    let on_copied_udev: Rc<dyn Fn()> = Rc::new(move || {
        toast_copy.add_toast(adw::Toast::new("Copied 99-sigprobe.rules to clipboard"));
    });

    let tx_cfg = cmd_tx.clone();
    let on_config_changed: Rc<dyn Fn(ProbeConfig)> = Rc::new(move |cfg| {
        let _ = tx_cfg.send(WorkerCommand::UpdateConfig(cfg));
    });

    let sidebar_jump = sidebar_list.clone();
    let r_jtag = row_jtag.clone();
    let r_cheetah = row_cheetah.clone();
    let r_renesas = row_renesas.clone();
    let on_select_target: Rc<dyn Fn(TargetKind)> = Rc::new(move |kind| match kind {
        TargetKind::Jtag => sidebar_jump.select_row(Some(&r_jtag)),
        TargetKind::Cheetah => sidebar_jump.select_row(Some(&r_cheetah)),
        TargetKind::Renesas => sidebar_jump.select_row(Some(&r_renesas)),
    });

    let overview_page = OverviewPage::new(on_select_target);
    let jtag_page = TargetDetailPage::new(
        TargetKind::Jtag,
        Rc::clone(&config_state),
        Rc::clone(&on_config_changed),
    );
    let cheetah_page = TargetDetailPage::new(
        TargetKind::Cheetah,
        Rc::clone(&config_state),
        Rc::clone(&on_config_changed),
    );
    let renesas_page = TargetDetailPage::new(
        TargetKind::Renesas,
        Rc::clone(&config_state),
        Rc::clone(&on_config_changed),
    );
    let logs_page = LogsPage::new(
        Rc::clone(&on_export_json),
        Rc::clone(&on_export_md),
        on_reset_flaps,
        on_copied_udev,
    );

    stack.add_named(overview_page.widget(), Some("overview"));
    stack.add_named(jtag_page.widget(), Some("jtag"));
    stack.add_named(cheetah_page.widget(), Some("cheetah"));
    stack.add_named(renesas_page.widget(), Some("renesas"));
    stack.add_named(logs_page.widget(), Some("logs"));
    stack.set_visible_child_name("overview");

    let stack_nav = stack.clone();
    sidebar_list.connect_row_selected(move |_, row_opt| {
        if let Some(row) = row_opt {
            let name = match row.index() {
                0 => "overview",
                1 => "jtag",
                2 => "cheetah",
                3 => "renesas",
                4 => "logs",
                _ => "overview",
            };
            stack_nav.set_visible_child_name(name);
        }
    });

    // Primary menu (Theme + About)
    let menu = gio::Menu::new();
    let theme_section = gio::Menu::new();
    theme_section.append(Some("System Theme"), Some("win.theme-system"));
    theme_section.append(Some("Dark Theme"), Some("win.theme-dark"));
    theme_section.append(Some("Light Theme"), Some("win.theme-light"));
    menu.append_section(Some("Appearance"), &theme_section);

    let app_section = gio::Menu::new();
    app_section.append(Some("Export Markdown…"), Some("win.export-md"));
    app_section.append(Some("Export JSON…"), Some("win.export-json"));
    app_section.append(Some("About SigProbe"), Some("win.about"));
    menu.append_section(None, &app_section);

    let menu_btn = gtk4::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .tooltip_text("Main Menu")
        .build();

    let sidebar_header = adw::HeaderBar::new();
    sidebar_header.set_title_widget(Some(&adw::WindowTitle::new("SigProbe", "Hardware Debugger")));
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

    // Content header bar
    let content_header = adw::HeaderBar::new();
    let mode_labels: Vec<&str> = FaultProfile::ALL.iter().map(|m| m.label()).collect();
    let mode_dropdown = gtk4::DropDown::from_strings(&mode_labels);
    mode_dropdown.set_tooltip_text(Some("Select live hardware or simulated fault scenario"));
    let tx_mode = cmd_tx.clone();
    mode_dropdown.connect_selected_notify(move |dd| {
        if let Some(&profile) = FaultProfile::ALL.get(dd.selected() as usize) {
            let _ = tx_mode.send(WorkerCommand::SetMode(profile));
        }
    });
    content_header.set_title_widget(Some(&mode_dropdown));

    let probe_btn = gtk4::Button::builder()
        .icon_name("view-refresh-symbolic")
        .label("Probe")
        .tooltip_text("Run active probe (Ctrl+R)")
        .action_name("win.probe")
        .build();
    probe_btn.add_css_class("suggested-action");

    let pause_btn = gtk4::ToggleButton::builder()
        .icon_name("media-playback-pause-symbolic")
        .tooltip_text("Pause / Resume polling (Ctrl+P)")
        .build();
    let tx_pause = cmd_tx.clone();
    pause_btn.connect_toggled(move |btn| {
        let paused = btn.is_active();
        btn.set_icon_name(if paused {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        });
        let _ = tx_pause.send(WorkerCommand::SetPaused(paused));
    });

    let export_btn = gtk4::Button::builder()
        .icon_name("document-save-symbolic")
        .tooltip_text("Export Markdown Report (Ctrl+E)")
        .action_name("win.export-md")
        .build();

    content_header.pack_end(&probe_btn);
    content_header.pack_end(&pause_btn);
    content_header.pack_end(&export_btn);

    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_top_bar(&content_header);
    content_toolbar.set_content(Some(&stack));
    let content_page = adw::NavigationPage::builder()
        .title("Diagnostics")
        .child(&content_toolbar)
        .build();

    let split_view = adw::NavigationSplitView::builder()
        .sidebar(&sidebar_page)
        .content(&content_page)
        .min_sidebar_width(230.0)
        .max_sidebar_width(275.0)
        .build();

    toast_overlay.set_child(Some(&split_view));
    window.set_content(Some(&toast_overlay));

    // Register window-level GActions for shortcuts and menu items
    register_window_actions(
        &window,
        &toast_overlay,
        &cmd_tx,
        &pause_btn,
        &sidebar_list,
        &nav_rows,
        on_export_md,
        on_export_json,
    );

    // Poll background worker snapshots on the GTK main loop
    let rx_cell = Rc::new(RefCell::new(snap_rx));
    let latest_for_timer = Rc::clone(&latest_snap);

    glib::timeout_add_local(Duration::from_millis(160), move || {
        let mut newest: Option<BenchSnapshot> = None;
        if let Ok(rx) = rx_cell.try_borrow() {
            while let Ok(snap) = rx.try_recv() {
                newest = Some(snap);
            }
        }
        if let Some(snap) = newest {
            overview_page.update(&snap);
            jtag_page.update(&snap.jtag);
            cheetah_page.update(&snap.cheetah);
            renesas_page.update(&snap.renesas);
            logs_page.update(&snap);

            set_badge_style(
                &badge_overview,
                &format!("{}%", snap.overall_health_pct()),
                "badge-info",
            );
            set_badge_style(
                &badge_jtag,
                &format!("{}%", snap.jtag.metrics.signal_strength_pct),
                state_css(snap.jtag.state),
            );
            set_badge_style(
                &badge_cheetah,
                &format!("{}%", snap.cheetah.metrics.signal_strength_pct),
                state_css(snap.cheetah.state),
            );
            set_badge_style(
                &badge_renesas,
                &format!("{}%", snap.renesas.metrics.signal_strength_pct),
                state_css(snap.renesas.state),
            );
            set_badge_style(&badge_logs, &snap.logs.len().to_string(), "badge-neutral");

            *latest_for_timer.borrow_mut() = Some(snap);
        }
        glib::ControlFlow::Continue
    });

    window.present();
}

#[allow(clippy::too_many_arguments)]
fn register_window_actions(
    window: &adw::ApplicationWindow,
    toast_overlay: &adw::ToastOverlay,
    cmd_tx: &std::sync::mpsc::Sender<WorkerCommand>,
    pause_btn: &gtk4::ToggleButton,
    sidebar_list: &gtk4::ListBox,
    nav_rows: &[gtk4::ListBoxRow; 5],
    on_export_md: Rc<dyn Fn()>,
    on_export_json: Rc<dyn Fn()>,
) {
    let act_probe = gio::SimpleAction::new("probe", None);
    let tx = cmd_tx.clone();
    let toast = toast_overlay.clone();
    act_probe.connect_activate(move |_, _| {
        let _ = tx.send(WorkerCommand::RunActiveProbe);
        toast.add_toast(adw::Toast::new("Active probe started"));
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

    for (idx, row) in nav_rows.iter().enumerate() {
        let act = gio::SimpleAction::new(&format!("nav-{idx}"), None);
        let sb = sidebar_list.clone();
        let r = row.clone();
        act.connect_activate(move |_, _| sb.select_row(Some(&r)));
        window.add_action(&act);
    }

    for (name, scheme) in [
        ("theme-system", adw::ColorScheme::Default),
        ("theme-dark", adw::ColorScheme::ForceDark),
        ("theme-light", adw::ColorScheme::ForceLight),
    ] {
        let act = gio::SimpleAction::new(name, None);
        act.connect_activate(move |_, _| {
            adw::StyleManager::default().set_color_scheme(scheme);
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
                .comments("Linux hardware diagnostic tool for JTAG, Total Phase Cheetah SPI, and Renesas boards. Development in progress.")
                .license_type(gtk4::License::MitX11)
                .build();
            dialog.present(Some(&w));
        }
    });
    window.add_action(&act_about);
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

fn make_nav_row(
    icon_name: &str,
    title: &str,
    subtitle: &str,
    badge_text: &str,
) -> (gtk4::ListBoxRow, gtk4::Label) {
    let hbox = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(10)
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(6)
        .margin_end(6)
        .build();

    let icon = gtk4::Image::builder()
        .icon_name(icon_name)
        .pixel_size(16)
        .valign(gtk4::Align::Center)
        .build();

    let vbox = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(1)
        .hexpand(true)
        .build();
    let t = gtk4::Label::builder().label(title).xalign(0.0).build();
    t.add_css_class("heading");
    let s = gtk4::Label::builder().label(subtitle).xalign(0.0).build();
    s.add_css_class("caption");
    s.add_css_class("dim-label");
    vbox.append(&t);
    vbox.append(&s);

    let badge = gtk4::Label::builder().label(badge_text).build();
    badge.add_css_class("state-badge");
    badge.add_css_class("numeric");
    badge.add_css_class("badge-neutral");
    badge.set_valign(gtk4::Align::Center);

    hbox.append(&icon);
    hbox.append(&vbox);
    hbox.append(&badge);

    let row = gtk4::ListBoxRow::builder().child(&hbox).build();
    (row, badge)
}
