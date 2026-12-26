mod app;
mod views;
mod widgets;

use crate::app::{WorkerCommand, WorkerEvent, spawn_bench_worker};
use crate::views::flash_view::FlashPage;
use crate::views::lab_view::{BaselineLoader, LabPage};
use crate::views::logs_view::LogsPage;
use crate::views::overview::OverviewPage;
use crate::views::target_detail::TargetDetailPage;
use crate::views::{make_status_dot, set_dot_style, state_dot_css};
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::baseline::GoldenBaseline;
use sigprobe_core::model::{BenchSnapshot, ConnectionState, FaultProfile, ProbeConfig, TargetKind};
use sigprobe_core::report::{export_csv, export_json, export_markdown};
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "in.cqrtz.SigProbe";
const EMBEDDED_ICON_SVG: &str = include_str!("../../../assets/in.cqrtz.SigProbe.svg");

/// Native GNOME HIG + Libadwaita stylesheet:
/// - Hairline-separated metric strips instead of box-in-box soup
/// - Explicit GNOME semantic colors (Blue #3584e4 for Info/CLK — never Yaru orange!)
/// - Subtle 8px status dots for sidebar navigation
const APP_CSS: &str = r#"
.sigprobe-card {
    padding: 14px 16px;
}

.metric-strip {
    background-color: alpha(@window_fg_color, 0.03);
    border: 1px solid alpha(@window_fg_color, 0.08);
    border-radius: 10px;
}

.metric-cell {
    padding: 9px 14px;
}

.metric-value {
    font-family: monospace;
    font-size: 15px;
    font-weight: 700;
}

.idc-shroud {
    background-color: alpha(@window_fg_color, 0.025);
    border: 1px solid alpha(@window_fg_color, 0.11);
    border-radius: 12px;
    padding: 12px 14px;
}

.pin-row {
    background-color: alpha(@window_fg_color, 0.03);
    border: 1px solid alpha(@window_fg_color, 0.075);
    border-radius: 7px;
    padding: 6px 10px;
}

.pin-row-fault {
    border-color: alpha(#e01b24, 0.72);
    background-color: alpha(#e01b24, 0.10);
}

.pin-index {
    font-family: monospace;
    font-weight: 700;
    font-size: 11px;
    padding: 2px 6px;
    border-radius: 5px;
    background-color: alpha(@window_fg_color, 0.08);
}

.pin-index-one {
    background-color: alpha(#2ec27e, 0.22);
    color: #2ec27e;
}

.console-view {
    background-color: alpha(@window_fg_color, 0.035);
    border: 1px solid alpha(@window_fg_color, 0.09);
    border-radius: 8px;
    font-size: 12px;
}

.status-bar {
    padding: 5px 14px;
    border-top: 1px solid alpha(@window_fg_color, 0.09);
    background-color: alpha(@window_fg_color, 0.02);
}

.status-dot {
    border-radius: 999px;
    min-width: 8px;
    min-height: 8px;
}

.dot-ok {
    background-color: #2ec27e;
}

.dot-warn {
    background-color: #e5a50a;
}

.dot-err {
    background-color: #e01b24;
}

.dot-info {
    background-color: #3584e4;
}

.dot-neutral {
    background-color: alpha(@window_fg_color, 0.30);
}

.state-badge {
    font-size: 11px;
    font-weight: 700;
    padding: 2px 7px;
    border-radius: 5px;
}

.badge-ok {
    background-color: alpha(#2ec27e, 0.16);
    color: #2ec27e;
}

.badge-warn {
    background-color: alpha(#e5a50a, 0.18);
    color: #e5a50a;
}

.badge-err {
    background-color: alpha(#e01b24, 0.16);
    color: #f66151;
}

.badge-info {
    background-color: alpha(#3584e4, 0.18);
    color: #62a0ea;
}

.badge-neutral {
    background-color: alpha(@window_fg_color, 0.08);
    color: alpha(@window_fg_color, 0.72);
}

.nav-stat {
    font-family: monospace;
    font-size: 11px;
    font-weight: 600;
    color: alpha(@window_fg_color, 0.65);
}
"#;

/// Installs both the custom SVG icon and a matching XDG `.desktop` entry into `~/.local/share`
/// so GNOME Shell / Ubuntu Dock resolves `in.cqrtz.SigProbe` to the custom icon instead of a generic gear.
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
    let application = adw::Application::builder().application_id(APP_ID).build();

    application.connect_startup(|app| {
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::Default);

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

    let (cmd_tx, evt_rx, initial_cfg) = spawn_bench_worker();
    let latest_snap: Rc<RefCell<Option<BenchSnapshot>>> = Rc::new(RefCell::new(None));
    let config_state: Rc<RefCell<ProbeConfig>> = Rc::new(RefCell::new(initial_cfg));

    let toast_overlay = adw::ToastOverlay::new();
    let toast_ref = toast_overlay.clone();
    let on_toast: Rc<dyn Fn(&str)> = Rc::new(move |msg: &str| {
        toast_ref.add_toast(adw::Toast::new(msg));
    });

    let stack = gtk4::Stack::builder()
        .transition_type(gtk4::StackTransitionType::Crossfade)
        .transition_duration(100)
        .build();

    let sidebar_list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::Single)
        .build();
    sidebar_list.add_css_class("navigation-sidebar");

    // Clean GNOME-native sidebar rows: subtle tabular value + 8px status dot (zero noisy pills!)
    let (row_overview, stat_overview, dot_overview) = make_nav_row(
        "view-grid-symbolic",
        "Fleet Overview",
        "All channels",
        "0/3",
    );
    let (row_jtag, stat_jtag, dot_jtag) =
        make_nav_row("network-wired-symbolic", "JTAG / SWD", "TAP & OpenOCD", "—");
    let (row_cheetah, stat_cheetah, dot_cheetah) =
        make_nav_row("media-flash-symbolic", "Cheetah SPI", "Sweep & Flash", "—");
    let (row_renesas, stat_renesas, dot_renesas) =
        make_nav_row("computer-symbolic", "Renesas Board", "E2 & SCIF", "—");
    let (row_flash, stat_flash, dot_flash) = make_nav_row(
        "drive-harddisk-solidstate-symbolic",
        "Renesas Flasher",
        "Erase · Write · CRC",
        "",
    );
    let (row_lab, stat_lab, dot_lab) = make_nav_row(
        "applications-science-symbolic",
        "Bench Lab",
        "Soak & Baseline",
        "",
    );
    let (row_logs, stat_logs, dot_logs) = make_nav_row(
        "utilities-terminal-symbolic",
        "Logs & Setup",
        "Rules & Export",
        "0",
    );

    let nav_rows = [
        row_overview.clone(),
        row_jtag.clone(),
        row_cheetah.clone(),
        row_renesas.clone(),
        row_flash.clone(),
        row_lab.clone(),
        row_logs.clone(),
    ];
    for row in &nav_rows {
        sidebar_list.append(row);
    }
    sidebar_list.select_row(Some(&row_overview));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("SigProbe")
        .icon_name(APP_ID)
        .default_width(1360)
        .default_height(840)
        .build();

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

    let tx_cfg = cmd_tx.clone();
    let on_config_changed: Rc<dyn Fn(ProbeConfig)> = Rc::new(move |cfg| {
        let _ = tx_cfg.send(WorkerCommand::UpdateConfig(cfg));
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
    mode_dropdown.set_tooltip_text(Some(
        "Select live hardware or simulated multi-board / fault profile",
    ));
    let tx_mode = cmd_tx.clone();
    mode_dropdown.connect_selected_notify(move |dd| {
        if let Some(&profile) = FaultProfile::ALL.get(dd.selected() as usize) {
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
    let flash_page = FlashPage::new(&window, cmd_tx.clone(), Rc::clone(&on_toast));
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

    stack.add_named(overview_page.widget(), Some("overview"));
    stack.add_named(jtag_page.widget(), Some("jtag"));
    stack.add_named(cheetah_page.widget(), Some("cheetah"));
    stack.add_named(renesas_page.widget(), Some("renesas"));
    stack.add_named(flash_page.widget(), Some("flash"));
    stack.add_named(lab_page.widget(), Some("lab"));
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
                4 => "flash",
                5 => "lab",
                6 => "logs",
                _ => "overview",
            };
            stack_nav.set_visible_child_name(name);
        }
    });

    // Primary Menu
    let menu = gio::Menu::new();
    let theme_section = gio::Menu::new();
    theme_section.append(Some("System Theme"), Some("win.theme-system"));
    theme_section.append(Some("Dark Theme"), Some("win.theme-dark"));
    theme_section.append(Some("Light Theme"), Some("win.theme-light"));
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
        .build();

    let sidebar_header = adw::HeaderBar::new();
    sidebar_header.set_title_widget(Some(&adw::WindowTitle::new(
        "SigProbe",
        "Hardware Workbench",
    )));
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

    // Content Header Bar (clean, calm toolbar — subtle Probe button, not screaming orange!)
    let content_header = adw::HeaderBar::new();
    content_header.set_title_widget(Some(&mode_dropdown));

    let probe_btn = gtk4::Button::builder()
        .icon_name("view-refresh-symbolic")
        .label("Probe")
        .tooltip_text("Run active hardware probe (Ctrl+R)")
        .action_name("win.probe")
        .build();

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

    // Bottom Live Status Bar
    let status_bar = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(12)
        .build();
    status_bar.add_css_class("status-bar");
    let status_left = gtk4::Label::builder()
        .label("Initializing hardware engine…")
        .xalign(0.0)
        .hexpand(true)
        .build();
    status_left.add_css_class("caption");
    status_left.add_css_class("monospace");
    status_left.add_css_class("dim-label");

    let status_right = gtk4::Label::builder()
        .label("Ctrl+R Probe · Ctrl+P Pause · Ctrl+1..7 Views")
        .build();
    status_right.add_css_class("caption");
    status_right.add_css_class("dim-label");

    status_bar.append(&status_left);
    status_bar.append(&status_right);

    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_top_bar(&content_header);
    content_toolbar.set_content(Some(&stack));
    content_toolbar.add_bottom_bar(&status_bar);
    let content_page = adw::NavigationPage::builder()
        .title("Diagnostics")
        .child(&content_toolbar)
        .build();

    let split_view = adw::NavigationSplitView::builder()
        .sidebar(&sidebar_page)
        .content(&content_page)
        .min_sidebar_width(235.0)
        .max_sidebar_width(275.0)
        .build();

    toast_overlay.set_child(Some(&split_view));
    window.set_content(Some(&toast_overlay));

    register_window_actions(
        &window,
        &toast_overlay,
        &cmd_tx,
        &pause_btn,
        &sidebar_list,
        &nav_rows,
        on_export_md,
        on_export_json,
        on_export_csv,
    );

    let rx_cell = Rc::new(RefCell::new(evt_rx));
    let latest_for_timer = Rc::clone(&latest_snap);

    glib::timeout_add_local(Duration::from_millis(120), move || {
        let mut newest: Option<BenchSnapshot> = None;
        let mut tool_outputs = Vec::new();
        let mut flash_results = Vec::new();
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
                }
            }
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
            stat_flash.set_label(if fres.ok { "OK" } else { "ERR" });
            set_dot_style(&dot_flash, if fres.ok { "dot-ok" } else { "dot-err" });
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
            lab_page.update(&snap);
            logs_page.update(&snap);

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
            status_left.set_label(&format!(
                "{}  ·  Connected {}/{}  ·  Health {}%  ·  {}F / {}W  ·  Poll {} ms",
                snap.mode.label(),
                connected,
                snap.devices.len(),
                snap.overall_health_pct(),
                fails,
                warns,
                snap.poll_duration_ms
            ));

            *latest_for_timer.borrow_mut() = Some(snap);
        }
        glib::ControlFlow::Continue
    });

    window.present();
}

fn update_target_nav_indicator(
    stat: &gtk4::Label,
    dot: &gtk4::Box,
    devs: &[&sigprobe_core::model::TargetSnapshot],
) {
    let active = devs.iter().filter(|d| d.state.is_present()).count();
    let avg = if active > 0 {
        devs.iter()
            .filter(|d| d.state.is_present())
            .map(|d| u32::from(d.metrics.signal_strength_pct))
            .sum::<u32>()
            / active as u32
    } else {
        0
    };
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

    let text = if active == 0 {
        "—".into()
    } else if active > 1 {
        format!("{active}× {avg}%")
    } else {
        format!("{avg}%")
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
    sidebar_list: &gtk4::ListBox,
    nav_rows: &[gtk4::ListBoxRow; 7],
    on_export_md: Rc<dyn Fn()>,
    on_export_json: Rc<dyn Fn()>,
    on_export_csv: Rc<dyn Fn()>,
) {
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
                .comments("Native Linux hardware diagnostics & Renesas JTAG flasher for JTAG/SWD, Total Phase Cheetah SPI, and Renesas boards.")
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
    initial_stat: &str,
) -> (gtk4::ListBoxRow, gtk4::Label, gtk4::Box) {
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

    let stat = gtk4::Label::builder()
        .label(initial_stat)
        .valign(gtk4::Align::Center)
        .build();
    stat.add_css_class("nav-stat");
    stat.add_css_class("numeric");

    let dot = make_status_dot("dot-neutral");

    hbox.append(&icon);
    hbox.append(&vbox);
    hbox.append(&stat);
    hbox.append(&dot);

    let row = gtk4::ListBoxRow::builder().child(&hbox).build();
    (row, stat, dot)
}
