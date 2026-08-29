//! StockScreen — egui/eframe desktop GUI (plan.md §5.3).
//!
//! Thin shell over ss-core/ss-db. Data is loaded once into memory at startup;
//! "Start Screener" runs the pure engine locally (no network).

use std::collections::HashMap;

use eframe::egui;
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

#[derive(Clone, Copy, PartialEq)]
enum View {
    Setup,
    Results,
    Detail,
}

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
    sector: String,
    convergence: usize,
    total: usize,
    score: f64,
    ev_ebit: Option<f64>,
    fcf_yield: Option<f64>,
    roic: Option<f64>,
    fscore: Option<f64>,
    failed: Vec<String>,
}

struct App {
    metrics: MetricsConfig,
    presets: Vec<(String, ScreenPreset)>,
    tooltips: Tooltips,
    snapshots: Vec<CompanySnapshot>,
    sectors: Vec<(String, usize)>,

    // setup state
    sector: Option<String>,
    selected: Vec<bool>,

    // results
    runs: Vec<PresetRun>,
    conv: HashMap<String, usize>,
    rows: Vec<RowView>,
    sort: SortKey,
    sort_desc: bool,

    view: View,
    detail: Option<String>,
    error: Option<String>,
}

impl App {
    fn new(config_dir: &str, db_path: &str) -> Self {
        let mut error = None;

        // Config
        let metrics = load_metrics_config(&read(&format!("{config_dir}/metrics.toml")))
            .map_err(|e| format!("metrics.toml: {e}"));
        let presets = PRESET_NAMES
            .iter()
            .map(|n| {
                load_preset(&read(&format!("{config_dir}/screens/{n}.toml")))
                    .map(|p| (n.to_string(), p))
                    .map_err(|e| format!("{n}: {e}"))
            })
            .collect::<Result<Vec<_>, _>>();
        let tooltips = Tooltips::from_toml(&read(&format!("{config_dir}/tooltips.toml")))
            .map_err(|e| format!("tooltips.toml: {e}"));

        // Warehouse (loaded once into memory; connection dropped)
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
                (
                    load_metrics_config("").unwrap_or_else(|_| MetricsConfig {
                        archetypes: HashMap::new(),
                        metrics: vec![],
                        weights: HashMap::new(),
                        goodwill: ss_core::config::GoodwillConfig {
                            exclude_pb_above_share: 0.4,
                        },
                    }),
                    vec![],
                    Tooltips::default(),
                )
            }
        };

        let selected = vec![true; presets.len()];

        Self {
            metrics,
            presets,
            tooltips,
            snapshots,
            sectors,
            sector: None,
            selected,
            runs: vec![],
            conv: HashMap::new(),
            rows: vec![],
            sort: SortKey::Score,
            sort_desc: true,
            view: View::Setup,
            detail: None,
            error,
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
        self.view = View::Results;
    }

    fn build_rows(&self) -> Vec<RowView> {
        // Use the first run as the primary source of scores + metrics.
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
                    sector: r.gics_sector.clone(),
                    convergence: *self.conv.get(&r.ticker).unwrap_or(&0),
                    total,
                    score: r.score,
                    ev_ebit: metric("ev_ebit"),
                    fcf_yield: metric("fcf_yield"),
                    roic: metric("roic"),
                    fscore: gate("fscore"),
                    failed: r.failed_gates.iter().map(|g| g.gate.clone()).collect(),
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
            if desc { ord.reverse() } else { ord }.then_with(|| a.ticker.cmp(&b.ticker))
        });
    }
}

fn opt_cmp(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

fn tint_color(pct: Option<f64>) -> egui::Color32 {
    match pct {
        None => egui::Color32::GRAY,
        Some(p) if p >= 66.0 => egui::Color32::from_rgb(90, 200, 120),
        Some(p) if p >= 33.0 => egui::Color32::from_rgb(235, 185, 60),
        Some(_) => egui::Color32::from_rgb(235, 90, 90),
    }
}

fn read(p: &str) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("read {p}: {e}"))
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let config_dir = arg_val(&args, "--config").unwrap_or_else(|| "config".to_string());
    let db = arg_val(&args, "--db").unwrap_or_else(|| "data/us.sqlite".to_string());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1180.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native(
        "StockScreen",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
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

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("topbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("StockScreen");
                ui.separator();
                ui.label("deep-value screener · invest & forget");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("{} companies loaded", self.snapshots.len()));
                });
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(err) = self.error.clone() {
                ui.colored_label(egui::Color32::from_rgb(235, 90, 90), err);
                ui.separator();
            }
            match self.view {
                View::Setup => self.ui_setup(ui),
                View::Results => self.ui_results(ui),
                View::Detail => self.ui_detail(ui),
            }
        });
    }
}

impl App {
    fn ui_setup(&mut self, ui: &mut egui::Ui) {
        ui.heading("Set up your screen");
        ui.add_space(8.0);

        egui::Grid::new("setup")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                ui.label("Region");
                ui.label(egui::RichText::new("USA (Nordics in v2)").weak());
                ui.end_row();

                ui.label("Sector");
                let all_label = format!("All sectors ({})", self.snapshots.len());
                egui::ComboBox::from_id_salt("sector")
                    .selected_text(self.sector.clone().unwrap_or_else(|| all_label.clone()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.sector, None, all_label);
                        for (s, n) in &self.sectors {
                            let label = format!("{s} ({n})");
                            ui.selectable_value(&mut self.sector, Some(s.clone()), label);
                        }
                    });
                ui.end_row();
            });

        ui.add_space(8.0);
        ui.label("Screen presets (convergence shows how many you pass):");
        for i in 0..self.presets.len() {
            let (name, preset) = &self.presets[i];
            let pretty = match name.as_str() {
                "invest_and_forget_v1" => "Invest & Forget (flagship)",
                "classic_deep_value" => "Classic Deep Value",
                "quality_compounder" => "Quality Compounder",
                "dividend_income" => "Dividend Income",
                _ => name.as_str(),
            };
            let mut checked = self.selected[i];
            ui.checkbox(&mut checked, pretty);
            self.selected[i] = checked;
            if let Some(d) = &preset.description {
                ui.label(egui::RichText::new(d).weak().small());
            }
        }

        ui.add_space(12.0);
        if ui
            .button(egui::RichText::new("▶  Start Screener").size(16.0))
            .clicked()
        {
            self.run_screen();
        }
    }

    fn ui_results(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("← Setup").clicked() {
                self.view = View::Setup;
            }
            ui.heading(format!(
                "Results — {} passed / {} screened",
                self.rows.iter().filter(|r| r.convergence > 0).count(),
                self.rows.len()
            ));
        });
        ui.add_space(4.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("results")
                .striped(true)
                .num_columns(8)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    // Header
                    for (label, key) in [
                        ("Ticker", None),
                        ("Sector", None),
                        ("Conv", Some(SortKey::Convergence)),
                        ("Score", Some(SortKey::Score)),
                        ("EV/EBIT", Some(SortKey::EvEbit)),
                        ("FCF yld", Some(SortKey::FcfYield)),
                        ("ROIC", Some(SortKey::Roic)),
                        ("F-Score", Some(SortKey::Fscore)),
                    ] {
                        let text = match key {
                            Some(k) if self.sort == k => {
                                let arrow = if self.sort_desc { "↓" } else { "↑" };
                                format!("{label}{arrow}")
                            }
                            _ => label.to_string(),
                        };
                        if ui
                            .add(egui::Button::new(egui::RichText::new(text).strong()).frame(false))
                            .clicked()
                        {
                            if let Some(k) = key {
                                if self.sort == k {
                                    self.sort_desc = !self.sort_desc;
                                } else {
                                    self.sort = k;
                                    self.sort_desc = true;
                                }
                                self.sort_rows();
                            }
                        }
                    }
                    ui.end_row();

                    for row in &self.rows {
                        let selected = self.detail.as_deref() == Some(row.ticker.as_str());
                        let conv = format!("{}/{}", row.convergence, row.total);
                        let failed_note = if row.failed.is_empty() {
                            String::new()
                        } else {
                            format!("  ⚠ {}", row.failed.join(","))
                        };
                        let score = format!("{:>4.1}", row.score);
                        let ev = fmt_ratio(row.ev_ebit);
                        let fcf = fmt_pct(row.fcf_yield);
                        let roic = fmt_pct(row.roic);
                        let fs = row
                            .fscore
                            .map(|v| format!("{v:.0}"))
                            .unwrap_or_else(|| "—".into());

                        let resp =
                            ui.selectable_label(selected, format!("{}{}", row.ticker, failed_note));
                        if resp.clicked() {
                            self.detail = Some(row.ticker.clone());
                            self.view = View::Detail;
                        }
                        ui.colored_label(tint_color(None), &row.sector);
                        ui.colored_label(conv_color(row.convergence, row.total), conv);
                        ui.monospace(score);
                        ui.colored_label(tint_color(row.ev_ebit), ev);
                        ui.colored_label(tint_color(row.fcf_yield), fcf);
                        ui.colored_label(tint_color(row.roic), roic);
                        ui.monospace(fs);
                        ui.end_row();
                    }
                });
        });
    }

    fn ui_detail(&mut self, ui: &mut egui::Ui) {
        let Some(ticker) = self.detail.clone() else {
            self.view = View::Results;
            return;
        };
        ui.horizontal(|ui| {
            if ui.button("← Results").clicked() {
                self.view = View::Results;
            }
            ui.heading(&ticker);
            self.tooltips.help_ui(ui, "convergence");
        });

        // Gather this company's result from each run for the gate checklist.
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

        // Primary result for metric panel.
        let primary = self
            .runs
            .first()
            .and_then(|r| backend::result_for(r, &ticker));

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Presets").strong());
            for (name, passed, failed) in &passes {
                let (mark, color) = if *passed {
                    ("✓", egui::Color32::from_rgb(90, 200, 120))
                } else {
                    ("✗", egui::Color32::from_rgb(235, 90, 90))
                };
                ui.horizontal(|ui| {
                    ui.colored_label(color, mark);
                    ui.label(name);
                    if !failed.is_empty() {
                        ui.label(
                            egui::RichText::new(format!("(failed: {})", failed.join(", ")))
                                .weak()
                                .small(),
                        );
                    }
                });
            }

            if let Some(r) = primary {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Metrics vs sector").strong());
                ui.label(
                    egui::RichText::new("percentile = how this company ranks within its sector (0 = worst, 100 = best)")
                        .weak()
                        .small(),
                );
                for m in &r.metric_percentiles {
                    ui.horizontal(|ui| {
                        let label = m.metric.clone();
                        ui.label(&label);
                        self.tooltips.help_ui(ui, &m.metric);
                        match (m.value, m.percentile, m.applied) {
                            (Some(v), Some(p), true) => {
                                ui.monospace(format!("{v:.2}"));
                                let color = tint_color(Some(p));
                                let (rect, _) =
                                    ui.allocate_exact_size(egui::vec2(120.0, 12.0), egui::Sense::hover());
                                ui.painter().rect_filled(rect, 3.0, egui::Color32::from_gray(40));
                                let w = 120.0_f32 * (p as f32 / 100.0);
                                let fill = egui::Rect::from_min_size(
                                    rect.min,
                                    egui::vec2(w, 12.0),
                                );
                                ui.painter().rect_filled(fill, 3.0, color);
                                ui.label(format!("{p:.0}%"));
                            }
                            (None, _, _) => {
                                ui.monospace("—");
                                if let Some(reason) = &m.excluded_reason {
                                    ui.label(egui::RichText::new(reason).weak().small());
                                }
                            }
                            _ => {
                                ui.monospace("—");
                            }
                        }
                    });
                }

                ui.add_space(8.0);
                ui.label(egui::RichText::new("Quality gates").strong());
                for (g, v) in &r.gate_metrics {
                    ui.horizontal(|ui| {
                        ui.label(g);
                        self.tooltips.help_ui(ui, g);
                        match v {
                            Some(x) => ui.monospace(format!("{x:.2}")),
                            None => ui.monospace("—"),
                        };
                    });
                }
            }
        });
    }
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

fn conv_color(passes: usize, total: usize) -> egui::Color32 {
    let ratio = passes as f64 / total.max(1) as f64;
    if ratio >= 0.75 {
        egui::Color32::from_rgb(90, 200, 120)
    } else if ratio >= 0.5 {
        egui::Color32::from_rgb(235, 185, 60)
    } else {
        egui::Color32::from_rgb(200, 200, 200)
    }
}

fn fmt_ratio(v: Option<f64>) -> String {
    v.map(|x| format!("{x:.1}")).unwrap_or_else(|| "—".into())
}
fn fmt_pct(v: Option<f64>) -> String {
    v.map(|x| format!("{:.1}%", x * 100.0))
        .unwrap_or_else(|| "—".into())
}
