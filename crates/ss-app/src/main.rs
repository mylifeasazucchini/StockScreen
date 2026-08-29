//! StockScreen — egui/eframe desktop GUI (plan.md §5.3).
//!
//! Layout: a persistent left rail (filters + presets) → main results area →
//! right slide-over detail panel. Data is loaded once into memory; "Start
//! Screener" runs the pure engine locally (no network).

use std::collections::HashMap;

use eframe::egui;
use egui_extras::{Column, TableBuilder};
use rusqlite::Connection;
use ss_app::backend::{self, PresetRun};
use ss_app::tooltips::Tooltips;
use ss_core::config::{load_metrics_config, load_preset, MetricsConfig, ScreenPreset};
use ss_core::screen::CompanySnapshot;

const PRESET_NAMES: &[&str] = &[
    "invest_and_forget_v1",
    "classic_deep_value",
    "quality_compounder",
    "dividend_income",
];

// ── Palette ────────────────────────────────────────────────────────────────
const BG: egui::Color32 = egui::Color32::from_rgb(15, 17, 21);
const RAIL: egui::Color32 = egui::Color32::from_rgb(20, 23, 28);
const SURFACE: egui::Color32 = egui::Color32::from_rgb(26, 29, 35);
const SURFACE_2: egui::Color32 = egui::Color32::from_rgb(33, 37, 44);
const BORDER: egui::Color32 = egui::Color32::from_rgb(42, 47, 56);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(233, 188, 92); // warm gold
const ACCENT_TEXT: egui::Color32 = egui::Color32::from_rgb(24, 18, 6);
const TEXT: egui::Color32 = egui::Color32::from_rgb(226, 230, 236);
const MUTED: egui::Color32 = egui::Color32::from_rgb(138, 146, 158);
const GOOD: egui::Color32 = egui::Color32::from_rgb(84, 196, 126);
const AMBER: egui::Color32 = egui::Color32::from_rgb(226, 178, 62);
const BAD: egui::Color32 = egui::Color32::from_rgb(226, 94, 94);

fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.window_stroke = egui::Stroke::new(1.0, BORDER);
    v.faint_bg_color = SURFACE;
    v.extreme_bg_color = BORDER;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = egui::Stroke::new(1.0, ACCENT);
    v.override_text_color = Some(TEXT);
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_fill = SURFACE;
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    v.widgets.hovered.weak_bg_fill = SURFACE_2;
    v.widgets.hovered.bg_fill = SURFACE_2;
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, egui::Color32::WHITE);
    v.widgets.active.weak_bg_fill = SURFACE_2;
    v.widgets.active.bg_fill = SURFACE_2;
    ctx.set_visuals(v);
}

// ── Model ──────────────────────────────────────────────────────────────────
#[derive(Clone, Copy, PartialEq)]
enum SortKey {
    Score,
    Convergence,
    EvEbit,
    FcfYield,
    Roic,
    Fscore,
}

struct RowView {
    ticker: String,
    name: String,
    convergence: usize,
    total: usize,
    score: f64,
    ev_ebit: Option<f64>,
    fcf_yield: Option<f64>,
    roic: Option<f64>,
    fscore: Option<f64>,
}

struct App {
    metrics: MetricsConfig,
    presets: Vec<(String, ScreenPreset)>,
    tooltips: Tooltips,
    snapshots: Vec<CompanySnapshot>,
    names: HashMap<String, String>,
    sectors: Vec<(String, usize)>,

    sector: Option<String>,
    selected: Vec<bool>,

    runs: Vec<PresetRun>,
    conv: HashMap<String, usize>,
    rows: Vec<RowView>,
    sort: SortKey,
    sort_desc: bool,
    has_run: bool,

    detail: Option<String>,
    error: Option<String>,

    // Task 24: data refresh + health
    db_path: String,
    universe_path: String,
    health: Option<ss_db::health::HealthReport>,
    refresh: Option<backend::RefreshHandle>,
    /// Last completed refresh summary (shown in the rail).
    refresh_note: Option<String>,
    /// Search filter over the results table.
    search: String,
}

impl App {
    fn new(config_dir: &str, db_path: &str) -> Self {
        let mut error = None;
        let mut warnings: Vec<String> = Vec::new();

        // Task 27: panic-free config loading — unreadable files degrade to
        // defaults with a visible error instead of `panic!`.
        let metrics = load_metrics_config(&read_lossy(
            &format!("{config_dir}/metrics.toml"),
            &mut warnings,
        ))
        .map_err(|e| format!("metrics.toml: {e}"));
        let presets = PRESET_NAMES
            .iter()
            .map(|n| {
                load_preset(&read_lossy(
                    &format!("{config_dir}/screens/{n}.toml"),
                    &mut warnings,
                ))
                .map(|p| (n.to_string(), p))
                .map_err(|e| format!("{n}: {e}"))
            })
            .collect::<Result<Vec<_>, _>>();
        let tooltips = Tooltips::from_toml(&read_lossy(
            &format!("{config_dir}/tooltips.toml"),
            &mut warnings,
        ))
        .map_err(|e| format!("tooltips.toml: {e}"));

        let (snapshots, sectors) = match Connection::open(db_path) {
            Ok(conn) => match (
                ss_db::query::load_snapshots(&conn),
                ss_db::query::load_sectors(&conn),
            ) {
                (Ok(s), Ok(sec)) => (s, sec),
                (Err(e), _) | (_, Err(e)) => {
                    error = Some(format!("load warehouse: {e}"));
                    (vec![], vec![])
                }
            },
            Err(e) => {
                error = Some(format!(
                    "open {db_path}: {e}\n\nRun the ingest first:\n  cargo run -p ss-db --bin ingest -- --db data/us.sqlite --universe config/universes/sp500.tsv\n  cargo run -p ss-db --bin screen -- --db data/us.sqlite --config config --sectors config/universes/sp500_sectors.tsv"
                ));
                (vec![], vec![])
            }
        };

        let (metrics, presets, tooltips) = match (metrics, presets, tooltips) {
            (Ok(m), Ok(p), Ok(t)) => (m, p, t),
            (m, p, t) => {
                for r in [m.err(), p.err(), t.err()].into_iter().flatten() {
                    if error.is_none() {
                        error = Some(r);
                    }
                }
                if !warnings.is_empty() && error.is_none() {
                    error = Some(format!("config warnings:\n{}", warnings.join("\n")));
                }
                (
                    MetricsConfig {
                        archetypes: HashMap::new(),
                        metrics: vec![],
                        weights: HashMap::new(),
                        goodwill: ss_core::config::GoodwillConfig {
                            exclude_pb_above_share: 0.4,
                        },
                    },
                    vec![],
                    Tooltips::default(),
                )
            }
        };

        let names: HashMap<String, String> = snapshots
            .iter()
            .map(|c| (c.ticker.clone(), c.name.clone()))
            .collect();

        // Task 24: compute initial health from the DB (best effort).
        let health = Connection::open(db_path)
            .ok()
            .and_then(|conn| ss_db::health::health_report(&conn, now_unix()).ok());

        Self {
            metrics,
            presets,
            tooltips,
            snapshots,
            names,
            sectors,
            sector: None,
            selected: vec![true; PRESET_NAMES.len()],
            runs: vec![],
            conv: HashMap::new(),
            rows: vec![],
            sort: SortKey::Score,
            sort_desc: true,
            has_run: false,
            detail: None,
            error,
            db_path: db_path.to_string(),
            universe_path: format!("{config_dir}/universes/sp500.tsv"),
            health,
            refresh: None,
            refresh_note: None,
            search: String::new(),
        }
    }

    fn run_screen(&mut self) {
        let companies: Vec<CompanySnapshot> = self
            .snapshots
            .iter()
            .filter(|c| match &self.sector {
                Some(s) => &c.gics_sector == s,
                None => true,
            })
            .cloned()
            .collect();

        let selected_presets: Vec<(String, ScreenPreset)> = self
            .presets
            .iter()
            .enumerate()
            .filter(|(i, _)| self.selected[*i])
            .map(|(_, pair)| pair)
            .cloned()
            .collect();

        self.runs = backend::run_all(&self.metrics, &selected_presets, &companies);
        self.conv = backend::convergence(&self.runs);
        self.rows = self.build_rows();
        self.sort_rows();
        self.has_run = true;
    }

    fn build_rows(&self) -> Vec<RowView> {
        let Some(primary) = self.runs.first() else {
            return vec![];
        };
        let total = self.runs.len();
        primary
            .results
            .iter()
            .map(|r| {
                let metric = |id: &str| {
                    r.metric_percentiles
                        .iter()
                        .find(|m| m.metric == id)
                        .and_then(|m| m.value)
                };
                let gate = |id: &str| {
                    r.gate_metrics
                        .iter()
                        .find(|(g, _)| g == id)
                        .and_then(|(_, v)| *v)
                };
                RowView {
                    ticker: r.ticker.clone(),
                    name: self
                        .names
                        .get(&r.ticker)
                        .cloned()
                        .unwrap_or_else(|| r.ticker.clone()),
                    convergence: *self.conv.get(&r.ticker).unwrap_or(&0),
                    total,
                    score: r.score,
                    ev_ebit: metric("ev_ebit"),
                    fcf_yield: metric("fcf_yield"),
                    roic: metric("roic"),
                    fscore: gate("fscore"),
                }
            })
            .collect()
    }

    fn sort_rows(&mut self) {
        let (k, desc) = (self.sort, self.sort_desc);
        self.rows.sort_by(|a, b| {
            let ord = match k {
                SortKey::Score => a
                    .score
                    .partial_cmp(&b.score)
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortKey::Convergence => a.convergence.cmp(&b.convergence),
                SortKey::EvEbit => opt_cmp(a.ev_ebit, b.ev_ebit),
                SortKey::FcfYield => opt_cmp(a.fcf_yield, b.fcf_yield),
                SortKey::Roic => opt_cmp(a.roic, b.roic),
                SortKey::Fscore => opt_cmp(a.fscore, b.fscore),
            };
            (if desc { ord.reverse() } else { ord }).then_with(|| a.ticker.cmp(&b.ticker))
        });
    }

    fn snapshot_for(&self, ticker: &str) -> Option<&CompanySnapshot> {
        self.snapshots.iter().find(|c| c.ticker == ticker)
    }

    /// Task 24: kick off a background refresh (skips already-ingested companies).
    fn start_refresh(&mut self) {
        if self.refresh.is_some() {
            return; // already running
        }
        self.refresh_note = None;
        self.refresh = Some(backend::spawn_refresh(
            &self.db_path,
            &self.universe_path,
            true,
        ));
    }

    /// Task 24: called every frame — consume finished refresh reports, reload data.
    fn poll_refresh(&mut self) {
        let Some(r) = &self.refresh else { return };
        let Some(report) = r.take_report() else {
            return;
        };

        // Refresh finished (ok, failed, or errored) — reload + recompute health.
        let note = if report.cancelled {
            format!(
                "refresh cancelled at {} — ok={} failed={} skipped={}",
                report.done_count(),
                report.ok,
                report.failed,
                report.skipped
            )
        } else if report.ok + report.skipped > 0 {
            format!(
                "refresh done — ok={} failed={} skipped={} ({:.0}s)",
                report.ok, report.failed, report.skipped, report.elapsed_secs
            )
        } else if let Some((who, err)) = report.failures.first() {
            format!("refresh failed: {who} {err}")
        } else {
            "refresh finished".into()
        };
        self.refresh_note = Some(note);
        self.refresh = None;

        self.reload_from_db();
    }

    /// Reload snapshots/sectors/health from the warehouse (post-refresh).
    fn reload_from_db(&mut self) {
        let Ok(conn) = Connection::open(&self.db_path) else {
            return;
        };
        match (
            ss_db::query::load_snapshots(&conn),
            ss_db::query::load_sectors(&conn),
        ) {
            (Ok(s), Ok(sec)) => {
                self.snapshots = s;
                self.sectors = sec;
                self.names = self
                    .snapshots
                    .iter()
                    .map(|c| (c.ticker.clone(), c.name.clone()))
                    .collect();
                self.health = ss_db::health::health_report(&conn, now_unix()).ok();
            }
            (Err(e), _) | (_, Err(e)) => {
                self.error = Some(format!("reload after refresh: {e}"));
            }
        }
        // Results are stale relative to new data — force a re-run.
        if self.has_run {
            self.run_screen();
        }
    }

    fn preset_pass_counts(&self) -> Vec<(String, usize, usize)> {
        self.runs
            .iter()
            .map(|r| {
                let passed = r.results.iter().filter(|x| x.passed).count();
                (pretty_preset(&r.name), passed, r.results.len())
            })
            .collect()
    }
}

// ── Helpers ────────────────────────────────────────────────────────────────
fn opt_cmp(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

fn tint(pct: Option<f64>) -> egui::Color32 {
    match pct {
        None => MUTED,
        Some(p) if p >= 66.0 => GOOD,
        Some(p) if p >= 33.0 => AMBER,
        Some(_) => BAD,
    }
}

fn conv_color(passes: usize, total: usize) -> egui::Color32 {
    let r = passes as f64 / total.max(1) as f64;
    if r >= 0.75 {
        GOOD
    } else if r >= 0.5 {
        AMBER
    } else {
        MUTED
    }
}

/// A small rounded pill/badge with centered text.
fn pill(ui: &mut egui::Ui, text: &str, bg: egui::Color32, fg: egui::Color32) {
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(egui::CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).color(fg).strong());
        });
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(SURFACE)
        .corner_radius(egui::CornerRadius::same(10))
        .stroke(egui::Stroke::new(1.0, BORDER))
        .inner_margin(egui::Margin::same(16))
        .show(ui, add);
}

fn pretty_preset(name: &str) -> String {
    match name {
        "invest_and_forget_v1" => "Invest & Forget".into(),
        "classic_deep_value" => "Classic Deep Value".into(),
        "quality_compounder" => "Quality Compounder".into(),
        "dividend_income" => "Dividend Income".into(),
        _ => name.into(),
    }
}

fn fmt_ratio(v: Option<f64>) -> String {
    v.map(|x| format!("{x:.1}")).unwrap_or_else(|| "—".into())
}
fn fmt_pct(v: Option<f64>) -> String {
    v.map(|x| format!("{:.1}%", x * 100.0))
        .unwrap_or_else(|| "—".into())
}
fn fmt_cap(v: f64) -> String {
    if v >= 1e12 {
        format!("${:.2}T", v / 1e12)
    } else if v >= 1e9 {
        format!("${:.1}B", v / 1e9)
    } else {
        format!("${:.0}M", v / 1e6)
    }
}

/// Task 27: like `read` but never panics — pushes a message into `warnings`
/// and returns an empty string so TOML parsing produces a precise error.
fn read_lossy(p: &str, warnings: &mut Vec<String>) -> String {
    match std::fs::read_to_string(p) {
        Ok(s) => s,
        Err(e) => {
            warnings.push(format!("{p}: {e}"));
            String::new()
        }
    }
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ── Entry ──────────────────────────────────────────────────────────────────
fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let config_dir = arg_val(&args, "--config").unwrap_or_else(|| "config".to_string());
    let db = arg_val(&args, "--db").unwrap_or_else(|| "data/us.sqlite".to_string());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "StockScreen",
        options,
        Box::new(move |cc| {
            apply_theme(&cc.egui_ctx);
            Ok(Box::new(App::new(&config_dir, &db)))
        }),
    )
}

fn arg_val(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

// ── App shell ──────────────────────────────────────────────────────────────
impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Task 24: consume any finished refresh before drawing.
        self.poll_refresh();

        egui::Panel::left("rail")
            .exact_size(264.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(RAIL)
                    .inner_margin(egui::Margin::same(20)),
            )
            .show(ui, |ui| self.ui_rail(ui));

        if self.detail.is_some() {
            egui::Panel::right("detail")
                .exact_size(560.0)
                .frame(
                    egui::Frame::NONE
                        .fill(SURFACE)
                        .inner_margin(egui::Margin::same(20)),
                )
                .show(ui, |ui| self.ui_detail(ui));
        }

        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(err) = self.error.clone() {
                egui::Frame::NONE
                    .fill(SURFACE)
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.colored_label(BAD, err);
                    });
                ui.add_space(12.0);
            }
            self.ui_main(ui);
        });
    }
}

// ── Left rail ──────────────────────────────────────────────────────────────
impl App {
    fn ui_rail(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            // Brand
            ui.label(
                egui::RichText::new("STOCKSCREEN")
                    .size(19.0)
                    .strong()
                    .color(ACCENT),
            );
            ui.label(
                egui::RichText::new("deep-value · invest & forget")
                    .size(11.5)
                    .color(MUTED),
            );
            ui.add_space(24.0);

            ui.separator();
            ui.add_space(12.0);

            // Region
            ui.label(egui::RichText::new("REGION").size(10.5).color(MUTED));
            ui.label(egui::RichText::new("USA").strong());
            ui.label(
                egui::RichText::new("Nordics coming in v2")
                    .size(11.0)
                    .color(MUTED),
            );
            ui.add_space(16.0);

            // Sector
            ui.label(egui::RichText::new("SECTOR").size(10.5).color(MUTED));
            let all_label = format!("All sectors ({})", self.snapshots.len());
            egui::ComboBox::from_id_salt("sector")
                .width(ui.available_width())
                .selected_text(self.sector.clone().unwrap_or_else(|| all_label.clone()))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.sector, None, all_label);
                    for (s, n) in &self.sectors {
                        ui.selectable_value(
                            &mut self.sector,
                            Some(s.clone()),
                            format!("{s} ({n})"),
                        );
                    }
                });
            ui.add_space(20.0);

            // Presets
            ui.label(
                egui::RichText::new("SCREEN PRESETS")
                    .size(10.5)
                    .color(MUTED),
            );
            ui.add_space(2.0);
            for i in 0..self.presets.len() {
                let (name, preset) = &self.presets[i];
                let pretty = pretty_preset(name);
                let mut checked = self.selected[i];
                ui.checkbox(&mut checked, &pretty);
                self.selected[i] = checked;
                if let Some(d) = &preset.description {
                    ui.label(egui::RichText::new(d).size(11.0).color(MUTED));
                }
                ui.add_space(6.0);
            }

            // Start (pinned to bottom)
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                ui.add_space(8.0);

                // Task 24: Refresh data + live progress
                if let Some(r) = &self.refresh {
                    // Refresh running: show progress + cancel
                    let p = r.progress();
                    let frac = p
                        .as_ref()
                        .map(|p| p.done as f32 / p.total.max(1) as f32)
                        .unwrap_or(0.0);
                    let label = p
                        .as_ref()
                        .map(|p| {
                            format!("{}/{} · {} ok · {} failed", p.done, p.total, p.ok, p.failed)
                        })
                        .unwrap_or_else(|| "starting...".into());
                    ui.label(
                        egui::RichText::new(format!("Refreshing: {label}"))
                            .size(11.5)
                            .color(ACCENT),
                    );
                    let bar = egui::ProgressBar::new(frac).text(label.clone());
                    ui.add(bar);
                    if ui
                        .button(egui::RichText::new("Cancel refresh").size(12.0))
                        .clicked()
                    {
                        r.request_cancel();
                    }
                } else {
                    let btn = egui::Button::new(
                        egui::RichText::new("Refresh data")
                            .size(12.5)
                            .color(TEXT)
                            .strong(),
                    )
                    .fill(SURFACE_2)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius::same(8))
                    .min_size(egui::vec2(ui.available_width(), 32.0));
                    if ui.add(btn).clicked() {
                        self.start_refresh();
                    }
                    // Data freshness note (from health)
                    if let Some(h) = &self.health {
                        let (color, note) = match h.price_age_days {
                            Some(a) if a <= 7 => (GOOD, h.headline()),
                            Some(a) if a <= 30 => (AMBER, h.headline()),
                            Some(_) => (BAD, h.headline()),
                            None => (MUTED, "no price data".into()),
                        };
                        ui.label(
                            egui::RichText::new(format!("prices: {note}"))
                                .size(10.5)
                                .color(color),
                        );
                    }
                    if let Some(note) = &self.refresh_note {
                        ui.label(egui::RichText::new(note).size(10.5).color(MUTED));
                    }
                }

                ui.add_space(10.0);
                let btn = egui::Button::new(
                    egui::RichText::new("Start Screener")
                        .size(15.0)
                        .strong()
                        .color(ACCENT_TEXT),
                )
                .fill(ACCENT)
                .corner_radius(egui::CornerRadius::same(8))
                .min_size(egui::vec2(ui.available_width(), 42.0));
                if ui.add(btn).clicked() {
                    self.run_screen();
                }
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(format!("{} companies loaded", self.snapshots.len()))
                        .size(11.0)
                        .color(MUTED),
                );
            });
        });
    }
}

// ── Main area ──────────────────────────────────────────────────────────────
impl App {
    fn ui_main(&mut self, ui: &mut egui::Ui) {
        if !self.has_run {
            self.ui_empty_state(ui);
            return;
        }

        egui::Frame::NONE
            .inner_margin(egui::Margin::same(24))
            .show(ui, |ui| {
                self.ui_summary(ui);
                ui.add_space(12.0);
                self.ui_table_toolbar(ui);
                ui.add_space(6.0);
                self.ui_table(ui);
            });
    }

    /// Task 24 + UX: search box + row count, sits between summary and table.
    fn ui_table_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let visible = self.visible_rows().len();
            ui.label(
                egui::RichText::new(format!("{} rows", visible))
                    .size(11.5)
                    .color(MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let search = egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Filter by ticker or name...")
                    .desired_width(220.0);
                ui.add(search);
            });
        });
    }

    /// Rows after the search filter is applied (case-insensitive, substring).
    fn visible_rows(&self) -> Vec<usize> {
        if self.search.trim().is_empty() {
            return (0..self.rows.len()).collect();
        }
        let q = self.search.trim().to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.ticker.to_lowercase().contains(&q) || r.name.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn ui_empty_state(&mut self, ui: &mut egui::Ui) {
        ui.centered_and_justified(|ui| {
            ui.add_space(80.0);
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("StockScreen")
                        .size(26.0)
                        .strong()
                        .color(ACCENT),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Screen for deep-value, invest-and-forget companies")
                        .size(15.0)
                        .color(MUTED),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(
                        "Pick a sector and presets on the left, then Start Screener.",
                    )
                    .size(14.0)
                    .color(MUTED),
                );

                // Task 24: data health card in the empty state
                if let Some(h) = &self.health {
                    ui.add_space(18.0);
                    card(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Data health")
                                .strong()
                                .size(13.0)
                                .color(ACCENT),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("companies").size(12.0).color(MUTED));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{}", h.companies))
                                            .monospace()
                                            .strong(),
                                    );
                                },
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("with fundamentals")
                                    .size(12.0)
                                    .color(MUTED),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{}", h.with_fundamentals))
                                            .monospace()
                                            .strong(),
                                    );
                                },
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("with prices").size(12.0).color(MUTED));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{}", h.with_prices))
                                            .monospace()
                                            .strong(),
                                    );
                                },
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("prices as of").size(12.0).color(MUTED));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let (color, text) = match h.price_age_days {
                                        Some(a) if a <= 7 => (GOOD, h.headline()),
                                        Some(a) if a <= 30 => (AMBER, h.headline()),
                                        Some(_) => (BAD, h.headline()),
                                        None => (MUTED, "no price data".into()),
                                    };
                                    ui.label(
                                        egui::RichText::new(text).monospace().strong().color(color),
                                    );
                                },
                            );
                        });
                        if h.stale_fundamentals > 0 {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("stale fundamentals (>3y)")
                                        .size(11.5)
                                        .color(AMBER),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{}",
                                                h.stale_fundamentals
                                            ))
                                            .monospace()
                                            .color(AMBER),
                                        );
                                    },
                                );
                            });
                        }
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(
                                "use Refresh data (bottom left) to update the warehouse",
                            )
                            .size(10.5)
                            .color(MUTED),
                        );
                    });
                }
            });
        });
    }

    fn ui_summary(&mut self, ui: &mut egui::Ui) {
        let passing = self.rows.iter().filter(|r| r.convergence > 0).count();
        let total = self.rows.len();

        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{passing}"))
                            .size(34.0)
                            .strong()
                            .color(ACCENT),
                    );
                    ui.label(
                        egui::RichText::new("companies pass")
                            .size(12.0)
                            .color(MUTED),
                    );
                });
                ui.add_space(24.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(format!("{total}")).size(24.0).strong());
                    ui.label(egui::RichText::new("screened").size(12.0).color(MUTED));
                });
                ui.add_space(24.0);
                ui.separator();
                ui.add_space(16.0);
                for (name, passed, _) in self.preset_pass_counts() {
                    let c = if passed > 0 { GOOD } else { MUTED };
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(name).size(12.5).color(MUTED));
                        ui.label(
                            egui::RichText::new(format!("{passed}"))
                                .size(13.0)
                                .strong()
                                .color(c),
                        );
                        ui.add_space(12.0);
                    });
                }
            });
        });
    }

    fn ui_table(&mut self, ui: &mut egui::Ui) {
        let mut open_detail: Option<String> = None;
        let mut resort: Option<(SortKey, bool)> = None;

        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(40.0)) // rank (fixed)
            .column(Column::remainder().at_least(160.0)) // name — fills remaining width
            .column(Column::initial(56.0)) // convergence
            .column(Column::initial(66.0)) // score
            .column(Column::initial(80.0)) // ev/ebit
            .column(Column::initial(80.0)) // fcf yield
            .column(Column::initial(80.0)) // roic
            .column(Column::initial(70.0)) // f-score
            .header(28.0, |mut h| {
                for (label, key, tip) in [
                    ("#", None, None),
                    ("Company", None, None),
                    ("Conv", Some(SortKey::Convergence), Some("convergence")),
                    ("Score", Some(SortKey::Score), Some("score")),
                    ("EV/EBIT", Some(SortKey::EvEbit), Some("ev_ebit")),
                    ("FCF yld", Some(SortKey::FcfYield), Some("fcf_yield")),
                    ("ROIC", Some(SortKey::Roic), Some("roic")),
                    ("F-Score", Some(SortKey::Fscore), Some("fscore")),
                ] {
                    h.col(|ui| {
                        ui.horizontal(|ui| {
                            let resp = ui.add(
                                egui::Button::new(
                                    egui::RichText::new(label).size(12.0).color(MUTED),
                                )
                                .frame(false),
                            );
                            if resp.clicked() {
                                if let Some(k) = key {
                                    let desc = if self.sort == k {
                                        !self.sort_desc
                                    } else {
                                        true
                                    };
                                    resort = Some((k, desc));
                                }
                            }
                            if let Some(k) = key {
                                if self.sort == k {
                                    sort_triangle(ui, self.sort_desc);
                                }
                            }
                            if let Some(tip) = tip {
                                self.tooltips.help_ui(ui, tip);
                            }
                        });
                    });
                }
            })
            .body(|body| {
                let visible = self.visible_rows();
                body.rows(38.0, visible.len(), |mut row| {
                    let i = visible[row.index()];
                    let r = &self.rows[i];
                    let selected = self.detail.as_deref() == Some(r.ticker.as_str());
                    row.set_selected(selected);

                    row.col(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{}", i + 1))
                                .size(12.0)
                                .color(MUTED),
                        );
                    });
                    row.col(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&r.ticker).strong().size(14.0));
                            ui.label(egui::RichText::new(&r.name).size(11.0).color(MUTED));
                        });
                    });
                    row.col(|ui| {
                        pill(
                            ui,
                            &format!("{}/{}", r.convergence, r.total),
                            conv_bg(r.convergence, r.total),
                            conv_fg(r.convergence, r.total),
                        );
                    });
                    row.col(|ui| {
                        let sc = format!("{:.0}", r.score);
                        let (bg, fg) = score_badge(r.score);
                        pill(ui, &sc, bg, fg);
                    });
                    row.col(|ui| right_num(ui, &fmt_ratio(r.ev_ebit), tint(r.ev_ebit)));
                    row.col(|ui| right_num(ui, &fmt_pct(r.fcf_yield), tint(r.fcf_yield)));
                    row.col(|ui| right_num(ui, &fmt_pct(r.roic), tint(r.roic)));
                    row.col(|ui| {
                        right_num(
                            ui,
                            &r.fscore
                                .map(|v| format!("{v:.0}"))
                                .unwrap_or_else(|| "—".into()),
                            r.fscore.map(|_| TEXT).unwrap_or(MUTED),
                        );
                    });

                    if row.response().clicked() {
                        open_detail = Some(r.ticker.clone());
                    }
                });
            });

        if let Some((k, desc)) = resort {
            self.sort = k;
            self.sort_desc = desc;
            self.sort_rows();
        }
        if let Some(t) = open_detail {
            self.detail = Some(t);
        }
    }
}

/// Draw a small filled triangle (up/down) for the sort indicator — painter-based,
/// so it renders regardless of which glyphs the font includes.
fn sort_triangle(ui: &mut egui::Ui, desc: bool) {
    let s = 8.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(s, s), egui::Sense::hover());
    let c = rect.center();
    let points = if desc {
        vec![
            egui::pos2(c.x - s * 0.5, c.y - s * 0.35),
            egui::pos2(c.x + s * 0.5, c.y - s * 0.35),
            egui::pos2(c.x, c.y + s * 0.4),
        ]
    } else {
        vec![
            egui::pos2(c.x - s * 0.5, c.y + s * 0.35),
            egui::pos2(c.x + s * 0.5, c.y + s * 0.35),
            egui::pos2(c.x, c.y - s * 0.4),
        ]
    };
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        TEXT,
        egui::Stroke::NONE,
    ));
}

/// Painter-drawn status marks (check / cross) — the bundled fonts lack the
/// `✓`/`✗`/`✕` glyphs, so text versions render as tofu boxes.
fn check_mark(ui: &mut egui::Ui, ok: bool) {
    let s = 9.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(s, s), egui::Sense::hover());
    let c = rect.center();
    let color = if ok { GOOD } else { BAD };
    let stroke = egui::Stroke::new(1.6, color);
    let p = ui.painter();
    if ok {
        p.add(egui::Shape::line_segment(
            [
                egui::pos2(c.x - s * 0.36, c.y + 0.02 * s),
                egui::pos2(c.x - s * 0.08, c.y + s * 0.30),
            ],
            stroke,
        ));
        p.add(egui::Shape::line_segment(
            [
                egui::pos2(c.x - s * 0.08, c.y + s * 0.30),
                egui::pos2(c.x + s * 0.40, c.y - s * 0.28),
            ],
            stroke,
        ));
    } else {
        p.add(egui::Shape::line_segment(
            [
                egui::pos2(c.x - s * 0.30, c.y - s * 0.30),
                egui::pos2(c.x + s * 0.30, c.y + s * 0.30),
            ],
            stroke,
        ));
        p.add(egui::Shape::line_segment(
            [
                egui::pos2(c.x + s * 0.30, c.y - s * 0.30),
                egui::pos2(c.x - s * 0.30, c.y + s * 0.30),
            ],
            stroke,
        ));
    }
}

/// Painter-drawn close (✕) button for the detail panel header.
fn close_mark(ui: &mut egui::Ui) -> bool {
    let s = 11.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(s, s), egui::Sense::click());
    let c = rect.center();
    let color = if resp.hovered() { TEXT } else { MUTED };
    let stroke = egui::Stroke::new(1.6, color);
    let p = ui.painter();
    let k = s * 0.32;
    p.add(egui::Shape::line_segment(
        [egui::pos2(c.x - k, c.y - k), egui::pos2(c.x + k, c.y + k)],
        stroke,
    ));
    p.add(egui::Shape::line_segment(
        [egui::pos2(c.x + k, c.y - k), egui::pos2(c.x - k, c.y + k)],
        stroke,
    ));
    resp.clicked()
}

fn right_num(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.label(
            egui::RichText::new(text)
                .monospace()
                .size(12.5)
                .color(color),
        );
    });
}

fn conv_bg(passes: usize, _total: usize) -> egui::Color32 {
    if passes >= 3 {
        egui::Color32::from_rgb(32, 74, 48)
    } else if passes == 2 {
        egui::Color32::from_rgb(70, 58, 30)
    } else {
        SURFACE_2
    }
}
fn conv_fg(passes: usize, total: usize) -> egui::Color32 {
    conv_color(passes, total)
}
fn score_badge(score: f64) -> (egui::Color32, egui::Color32) {
    if score >= 70.0 {
        (egui::Color32::from_rgb(32, 74, 48), GOOD)
    } else if score >= 40.0 {
        (egui::Color32::from_rgb(70, 58, 30), AMBER)
    } else {
        (SURFACE_2, MUTED)
    }
}

// ── Detail panel ───────────────────────────────────────────────────────────
impl App {
    fn ui_detail(&mut self, ui: &mut egui::Ui) {
        let Some(ticker) = self.detail.clone() else {
            return;
        };

        egui::ScrollArea::vertical().show(ui, |ui| {
            // Header
            ui.horizontal(|ui| {
                if close_mark(ui) {
                    self.detail = None;
                }
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(&ticker).size(24.0).strong());
                    if let Some(s) = self.snapshot_for(&ticker) {
                        ui.label(
                            egui::RichText::new(format!("{} · {}", s.name, s.gics_sector))
                                .size(13.0)
                                .color(MUTED),
                        );
                        if let Some(latest) = s.fundamentals.last() {
                            if let Some(sh) = latest.shares_diluted {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "${:.2} · {}",
                                        s.price,
                                        fmt_cap(s.price * sh)
                                    ))
                                    .size(13.0)
                                    .color(MUTED),
                                );
                            }
                        }
                    }
                });
            });
            ui.add_space(12.0);

            // Preset pass/fail
            let mut passes: Vec<(String, bool, Vec<String>)> = Vec::new();
            for run in &self.runs {
                if let Some(r) = backend::result_for(run, &ticker) {
                    passes.push((
                        pretty_preset(&run.name),
                        r.passed,
                        r.failed_gates.iter().map(|g| g.gate.clone()).collect(),
                    ));
                }
            }
            card(ui, |ui| {
                ui.label(egui::RichText::new("Presets").strong().size(13.0));
                ui.add_space(4.0);
                for (name, passed, failed) in &passes {
                    ui.horizontal(|ui| {
                        check_mark(ui, *passed);
                        ui.label(name);
                        if !failed.is_empty() {
                            ui.label(
                                egui::RichText::new(format!("· {}", failed.join(", ")))
                                    .size(11.0)
                                    .color(MUTED),
                            );
                        }
                    });
                }
            });

            // Metrics
            let primary = self
                .runs
                .first()
                .and_then(|r| backend::result_for(r, &ticker));
            if let Some(r) = primary {
                ui.add_space(10.0);
                card(ui, |ui| {
                    ui.label(egui::RichText::new("Metrics vs sector").strong().size(13.0));
                    ui.label(
                        egui::RichText::new("percentile = rank within sector (0 worst · 100 best)")
                            .size(11.0)
                            .color(MUTED),
                    );
                    ui.add_space(6.0);
                    for m in &r.metric_percentiles {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&m.metric).size(12.5));
                            self.tooltips.help_ui(ui, &m.metric);
                            if let (Some(v), Some(p), true) = (m.value, m.percentile, m.applied) {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(format!("{v:.2}")).monospace(),
                                        );
                                    },
                                );
                                bar(ui, p, 110.0);
                                ui.label(
                                    egui::RichText::new(format!("{p:.0}%"))
                                        .size(11.5)
                                        .color(tint(Some(p))),
                                );
                            } else {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(egui::RichText::new("—").color(MUTED));
                                    },
                                );
                                if let Some(reason) = &m.excluded_reason {
                                    ui.label(egui::RichText::new(reason).size(11.0).color(MUTED));
                                }
                            }
                        });
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("Quality gates").strong().size(13.0));
                    ui.add_space(4.0);
                    for (g, v) in &r.gate_metrics {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(g).size(12.5));
                            self.tooltips.help_ui(ui, g);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(
                                            v.map(|x| format!("{x:.2}"))
                                                .unwrap_or_else(|| "—".into()),
                                        )
                                        .monospace(),
                                    );
                                },
                            );
                        });
                    }
                });
            }
        });
    }
}

fn bar(ui: &mut egui::Ui, pct: f64, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 10.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(3), SURFACE_2);
    let w = width * (pct / 100.0).clamp(0.0, 1.0) as f32;
    let fill = egui::Rect::from_min_size(rect.min, egui::vec2(w, 10.0));
    ui.painter()
        .rect_filled(fill, egui::CornerRadius::same(3), tint(Some(pct)));
}
