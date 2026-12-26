use crate::app::WorkerCommand;
use crate::views::{clear_listbox, diff_css, make_badge, make_plain_row, set_badge_style};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use sigprobe_core::baseline::{BaselineDiffReport, GoldenBaseline, compare_against_baseline};
use sigprobe_core::model::BenchSnapshot;
use sigprobe_core::report::export_baseline_diff_markdown;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;

const SOAK_CYCLE_PRESETS: &[u32] = &[10, 25, 50, 100, 0];

pub type BaselineSetter = Rc<dyn Fn(GoldenBaseline)>;
pub type BaselineLoader = Rc<dyn Fn(BaselineSetter)>;

#[derive(Clone)]
pub struct LabPage {
    root: gtk4::ScrolledWindow,
    soak_progress: gtk4::ProgressBar,
    soak_status_lbl: gtk4::Label,
    soak_start_btn: gtk4::Button,
    soak_stop_btn: gtk4::Button,
    soak_list: gtk4::ListBox,
    last_soak_fp: Rc<RefCell<String>>,
    baseline_state: Rc<RefCell<Option<GoldenBaseline>>>,
    baseline_badge: gtk4::Label,
    baseline_meta_lbl: gtk4::Label,
    diff_list: gtk4::ListBox,
    last_diff_fp: Rc<RefCell<String>>,
    latest_snap: Rc<RefCell<Option<BenchSnapshot>>>,
    latest_diff: Rc<RefCell<Option<BaselineDiffReport>>>,
}

impl LabPage {
    pub fn new(
        cmd_tx: Sender<WorkerCommand>,
        on_save_baseline: Rc<dyn Fn(String)>,
        on_load_baseline: BaselineLoader,
        on_export_diff_md: Rc<dyn Fn(String)>,
        on_toast: Rc<dyn Fn(&str)>,
    ) -> Self {
        let outer = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .homogeneous(true)
            .spacing(20)
            .margin_top(18)
            .margin_bottom(24)
            .margin_start(22)
            .margin_end(22)
            .build();

        // =====================================================================
        // LEFT COLUMN: Multi-Device Soak & Stress Runner
        // =====================================================================
        let left_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .build();

        let soak_hdr_btns = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(6)
            .valign(gtk4::Align::Center)
            .build();
        let soak_start_btn = gtk4::Button::builder().label("Start Soak").build();
        soak_start_btn.add_css_class("suggested-action");
        let soak_stop_btn = gtk4::Button::builder()
            .label("Stop")
            .sensitive(false)
            .build();
        soak_hdr_btns.append(&soak_start_btn);
        soak_hdr_btns.append(&soak_stop_btn);

        let soak_cfg_group = adw::PreferencesGroup::builder()
            .title("Multi-Device Soak Runner")
            .description("Measure signal stability, p95 latency, and drop-out flaps across every attached board")
            .header_suffix(&soak_hdr_btns)
            .build();

        let cycles_model = gtk4::StringList::new(&[
            "10 cycles",
            "25 cycles",
            "50 cycles",
            "100 cycles",
            "Continuous (until stopped)",
        ]);
        let cycles_row = adw::ComboRow::builder()
            .title("Cycle Target")
            .model(&cycles_model)
            .selected(0)
            .build();
        soak_cfg_group.add(&cycles_row);

        let tx_start = cmd_tx.clone();
        let cr_ref = cycles_row.clone();
        let toast_start = Rc::clone(&on_toast);
        soak_start_btn.connect_clicked(move |_| {
            let cycles = SOAK_CYCLE_PRESETS
                .get(cr_ref.selected() as usize)
                .copied()
                .unwrap_or(10);
            let _ = tx_start.send(WorkerCommand::StartSoak(cycles));
            toast_start(if cycles == 0 {
                "Continuous multi-device soak started"
            } else {
                "Multi-device soak started"
            });
        });

        let tx_stop = cmd_tx;
        let toast_stop = Rc::clone(&on_toast);
        soak_stop_btn.connect_clicked(move |_| {
            let _ = tx_stop.send(WorkerCommand::StopSoak);
            toast_stop("Soak stopped");
        });

        let soak_prog_card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(8)
            .build();
        soak_prog_card.add_css_class("card");
        soak_prog_card.add_css_class("sigprobe-card");

        let soak_progress = gtk4::ProgressBar::builder().build();
        let soak_status_lbl = gtk4::Label::builder()
            .label(
                "Idle — click Start Soak to run stability stress test across all active channels",
            )
            .xalign(0.0)
            .wrap(true)
            .build();
        soak_status_lbl.add_css_class("caption");
        soak_status_lbl.add_css_class("dim-label");
        soak_prog_card.append(&soak_progress);
        soak_prog_card.append(&soak_status_lbl);

        let soak_results_group = adw::PreferencesGroup::builder()
            .title("Channel Stability Metrics")
            .build();
        let soak_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        soak_list.add_css_class("boxed-list");
        soak_results_group.add(&soak_list);

        left_col.append(&soak_cfg_group);
        left_col.append(&soak_prog_card);
        left_col.append(&soak_results_group);

        // =====================================================================
        // RIGHT COLUMN: Golden Baseline & Regression Diff
        // =====================================================================
        let right_col = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(16)
            .build();

        let baseline_badge = make_badge("NO BASELINE", "badge-neutral");
        baseline_badge.set_valign(gtk4::Align::Center);

        let base_cfg_group = adw::PreferencesGroup::builder()
            .title("Golden Baseline &amp; Regression Diff")
            .description("Capture a known-good bench snapshot and detect signal drops, rail drift, or TAP/UART regressions")
            .header_suffix(&baseline_badge)
            .build();

        let name_row = adw::EntryRow::builder()
            .title("Baseline Name")
            .text("Lab Golden")
            .build();
        base_cfg_group.add(&name_row);

        let base_actions = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .build();

        let capture_btn = gtk4::Button::builder().label("Capture Baseline").build();
        let linked_io = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .build();
        linked_io.add_css_class("linked");
        let save_btn = gtk4::Button::builder().label("Save JSON…").build();
        let load_btn = gtk4::Button::builder().label("Load JSON…").build();
        let export_diff_btn = gtk4::Button::builder().label("Export Diff MD…").build();
        linked_io.append(&save_btn);
        linked_io.append(&load_btn);
        linked_io.append(&export_diff_btn);

        base_actions.append(&capture_btn);
        base_actions.append(&linked_io);

        let baseline_meta_lbl = gtk4::Label::builder()
            .label("No baseline active — click Capture Baseline to lock current board readings as reference.")
            .xalign(0.0)
            .wrap(true)
            .build();
        baseline_meta_lbl.add_css_class("caption");
        baseline_meta_lbl.add_css_class("dim-label");

        let diff_group = adw::PreferencesGroup::builder()
            .title("Live Comparison")
            .build();
        let diff_list = gtk4::ListBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .build();
        diff_list.add_css_class("boxed-list");
        let init_diff = make_plain_row(
            "Awaiting baseline snapshot",
            "Capture a baseline from Live Hardware or Simulator to compare every connected device in real time.",
        );
        diff_list.append(&init_diff);
        diff_group.add(&diff_list);

        right_col.append(&base_cfg_group);
        right_col.append(&base_actions);
        right_col.append(&baseline_meta_lbl);
        right_col.append(&diff_group);

        outer.append(&left_col);
        outer.append(&right_col);

        let clamp = adw::Clamp::builder()
            .maximum_size(1540)
            .tightening_threshold(1200)
            .child(&outer)
            .build();

        let root = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&clamp)
            .build();

        let baseline_state: Rc<RefCell<Option<GoldenBaseline>>> = Rc::new(RefCell::new(None));
        let latest_snap: Rc<RefCell<Option<BenchSnapshot>>> = Rc::new(RefCell::new(None));
        let latest_diff: Rc<RefCell<Option<BaselineDiffReport>>> = Rc::new(RefCell::new(None));
        let last_diff_fp = Rc::new(RefCell::new(String::new()));

        let page = Self {
            root,
            soak_progress,
            soak_status_lbl,
            soak_start_btn,
            soak_stop_btn,
            soak_list,
            last_soak_fp: Rc::new(RefCell::new(String::new())),
            baseline_state,
            baseline_badge,
            baseline_meta_lbl,
            diff_list,
            last_diff_fp,
            latest_snap,
            latest_diff,
        };

        let p_cap = page.clone();
        let nr_ref = name_row.clone();
        let toast_cap = Rc::clone(&on_toast);
        capture_btn.connect_clicked(move |_| {
            let snap_opt = p_cap.latest_snap.borrow().clone();
            let Some(snap) = snap_opt else {
                toast_cap("Waiting for hardware snapshot");
                return;
            };
            let label = nr_ref.text().trim().to_string();
            let name = if label.is_empty() {
                "Lab Golden".to_string()
            } else {
                label
            };
            let base = GoldenBaseline::capture(name, &snap);
            let n = base.devices.len();
            *p_cap.baseline_state.borrow_mut() = Some(base);
            p_cap.last_diff_fp.borrow_mut().clear();
            p_cap.refresh_baseline_diff(&snap);
            toast_cap(&format!("Captured baseline ({n} active device(s))"));
        });

        let p_save = page.clone();
        let toast_save = Rc::clone(&on_toast);
        save_btn.connect_clicked(move |_| {
            let base_opt = p_save.baseline_state.borrow().clone();
            if let Some(base) = base_opt {
                if let Ok(json) = serde_json::to_string_pretty(&base) {
                    on_save_baseline(json);
                }
            } else {
                toast_save("Capture or load a baseline first");
            }
        });

        let p_load = page.clone();
        let toast_load = Rc::clone(&on_toast);
        load_btn.connect_clicked(move |_| {
            let p_inner = p_load.clone();
            let t_inner = Rc::clone(&toast_load);
            let setter: BaselineSetter = Rc::new(move |base| {
                let count = base.devices.len();
                let bname = base.name.clone();
                *p_inner.baseline_state.borrow_mut() = Some(base);
                p_inner.last_diff_fp.borrow_mut().clear();
                if let Some(snap) = p_inner.latest_snap.borrow().clone() {
                    p_inner.refresh_baseline_diff(&snap);
                }
                t_inner(&format!("Loaded '{bname}' ({count} device(s))"));
            });
            on_load_baseline(setter);
        });

        let p_exp = page.clone();
        let toast_exp = Rc::clone(&on_toast);
        export_diff_btn.connect_clicked(move |_| {
            let diff_opt = p_exp.latest_diff.borrow().clone();
            if let Some(diff) = diff_opt {
                on_export_diff_md(export_baseline_diff_markdown(&diff));
            } else {
                toast_exp("Capture or load a baseline first");
            }
        });

        page
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.root
    }

    pub fn update(&self, snap: &BenchSnapshot) {
        *self.latest_snap.borrow_mut() = Some(snap.clone());
        self.refresh_soak(snap);
        self.refresh_baseline_diff(snap);
    }

    fn refresh_soak(&self, snap: &BenchSnapshot) {
        let s = &snap.soak;
        self.soak_start_btn.set_sensitive(!s.running);
        self.soak_stop_btn.set_sensitive(s.running);

        if s.running {
            if s.target_cycles > 0 {
                let frac =
                    (f64::from(s.completed_cycles) / f64::from(s.target_cycles)).clamp(0.0, 1.0);
                self.soak_progress.set_fraction(frac);
                self.soak_status_lbl.set_label(&format!(
                    "Running cycle {} / {} ({:.0}%) across {} channel(s)…",
                    s.completed_cycles,
                    s.target_cycles,
                    frac * 100.0,
                    snap.devices.len()
                ));
            } else {
                self.soak_progress.pulse();
                self.soak_status_lbl.set_label(&format!(
                    "Continuous soak active — {} cycles completed",
                    s.completed_cycles
                ));
            }
        } else if s.completed_cycles > 0 {
            self.soak_progress.set_fraction(1.0);
            self.soak_status_lbl.set_label(&format!(
                "Completed {} soak cycle(s) across {} channel(s)",
                s.completed_cycles,
                s.devices.len()
            ));
        }

        let fp = if s.devices.is_empty() {
            format!(
                "idle|{}",
                snap.devices
                    .iter()
                    .map(|d| format!("{}:{:?}:{}", d.device_id, d.state, d.display_label()))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        } else {
            s.devices
                .iter()
                .map(|d| {
                    format!(
                        "{}:{}:{}:{}:{}:{}:{:.1}",
                        d.device_id,
                        d.cycles,
                        d.pass_cycles,
                        d.degraded_cycles,
                        d.fail_cycles,
                        d.min_signal,
                        d.avg_signal
                    )
                })
                .collect::<Vec<_>>()
                .join("|")
        };

        if *self.last_soak_fp.borrow() == fp {
            return;
        }
        *self.last_soak_fp.borrow_mut() = fp;

        clear_listbox(&self.soak_list);
        if s.devices.is_empty() {
            // Show current bench channels ready for soak instead of a hollow empty box
            for dev in &snap.devices {
                let row = make_plain_row(
                    &format!("{} [{}]", dev.display_label(), dev.kind.short_name()),
                    &format!(
                        "{} · Current signal {}% · Ready for soak",
                        dev.adapter_name, dev.metrics.signal_strength_pct
                    ),
                );
                let badge = make_badge("READY", "badge-neutral");
                badge.set_valign(gtk4::Align::Center);
                row.add_suffix(&badge);
                self.soak_list.append(&row);
            }
            return;
        }

        for d in &s.devices {
            let row = make_plain_row(
                &format!("{} [{}]", d.label, d.kind.short_name()),
                &format!(
                    "Pass {} · Degr {} · Fail {}  |  Min/Avg/Max {}% / {:.1}% / {}%  |  p95 {:.1} ms  |  Flaps {}",
                    d.pass_cycles,
                    d.degraded_cycles,
                    d.fail_cycles,
                    d.min_signal,
                    d.avg_signal,
                    d.max_signal,
                    d.p95_latency_ms,
                    d.max_flaps
                ),
            );
            let css = if d.fail_cycles > 0 {
                "badge-err"
            } else if d.degraded_cycles > 0 {
                "badge-warn"
            } else {
                "badge-ok"
            };
            let badge = make_badge(&format!("{:.0}% avg", d.avg_signal), css);
            badge.set_valign(gtk4::Align::Center);
            row.add_suffix(&badge);
            self.soak_list.append(&row);
        }
    }

    fn refresh_baseline_diff(&self, snap: &BenchSnapshot) {
        let base_opt = self.baseline_state.borrow().clone();
        let Some(base) = base_opt else {
            return;
        };
        let diff = compare_against_baseline(&base, snap);

        if diff.has_regressions() {
            set_badge_style(&self.baseline_badge, "REGRESSION", "badge-err");
        } else {
            set_badge_style(&self.baseline_badge, "ALL MATCH", "badge-ok");
        }

        self.baseline_meta_lbl.set_label(&format!(
            "Comparing live bench ({} active) against '{}' ({} devices, captured {})",
            snap.connected_count(),
            base.name,
            base.devices.len(),
            base.captured_at.format("%H:%M:%S UTC")
        ));

        let fp: String = diff
            .entries
            .iter()
            .map(|e| {
                format!(
                    "{}:{:?}:{}:{:?}:{}",
                    e.device_id,
                    e.verdict,
                    e.signal_delta,
                    e.voltage_delta_mv,
                    e.notes.join(";")
                )
            })
            .collect::<Vec<_>>()
            .join("|");

        *self.latest_diff.borrow_mut() = Some(diff.clone());
        if *self.last_diff_fp.borrow() == fp {
            return;
        }
        *self.last_diff_fp.borrow_mut() = fp;

        clear_listbox(&self.diff_list);
        if diff.entries.is_empty() {
            let row = make_plain_row(
                "No active devices to compare",
                "Connect hardware or select a Simulator profile, then capture a baseline.",
            );
            self.diff_list.append(&row);
            return;
        }

        for e in &diff.entries {
            let v_str = e
                .voltage_delta_mv
                .map(|v| format!(" · Rail {v:+} mV"))
                .unwrap_or_default();
            let c_str = e
                .clock_delta_khz
                .map(|v| format!(" · Clk {v:+} kHz"))
                .unwrap_or_default();
            let row = make_plain_row(
                &format!("{} [{}]", e.label, e.kind.short_name()),
                &format!(
                    "Signal {:+}%{v_str}{c_str}\n{}",
                    e.signal_delta,
                    e.notes.join(" · ")
                ),
            );
            row.set_subtitle_lines(3);
            let badge = make_badge(e.verdict.label(), diff_css(e.verdict));
            badge.set_valign(gtk4::Align::Center);
            row.add_suffix(&badge);
            self.diff_list.append(&row);
        }
    }
}
