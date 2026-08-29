//! Screen orchestration for the GUI — run the selected presets and compute the
//! convergence view. Kept egui-free so it's unit-testable (plan.md §5.1).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ss_core::config::{MetricsConfig, ScreenPreset};
use ss_core::screen::{run_screen, CompanySnapshot, ScreenResult};
use ss_db::ingest::{IngestReport, Progress};

/// One preset's ranked results.
pub struct PresetRun {
    pub name: String,
    pub results: Vec<ScreenResult>,
}

/// Shared handle for a background refresh: the GUI polls `state`, the worker
/// thread pushes into it and reads `cancel`.
pub struct RefreshHandle {
    pub state: Arc<Mutex<Option<Progress>>>,
    pub report: Arc<Mutex<Option<IngestReport>>>,
    pub cancel: Arc<AtomicBool>,
}

impl RefreshHandle {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(None)),
            report: Arc::new(Mutex::new(None)),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Latest progress, if any.
    pub fn progress(&self) -> Option<Progress> {
        self.state.lock().ok().and_then(|g| g.clone())
    }

    /// Final report once the job finished (consumed once).
    pub fn take_report(&self) -> Option<IngestReport> {
        self.report.lock().ok().and_then(|mut g| g.take())
    }

    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Default for RefreshHandle {
    fn default() -> Self {
        Self::new()
    }
}

/// Spawn a background ingest thread. Returns immediately.
pub fn spawn_refresh(db_path: &str, universe_path: &str, fetch_prices: bool) -> RefreshHandle {
    let handle = RefreshHandle::new();
    let state = Arc::clone(&handle.state);
    let report_slot = Arc::clone(&handle.report);
    let cancel = Arc::clone(&handle.cancel);

    let db_path = db_path.to_string();
    let universe_path = universe_path.to_string();

    std::thread::spawn(move || {
        let universe = load_universe(&universe_path);
        let edgar = match ss_data::edgar::EdgarClient::new(REFRESH_UA) {
            Ok(c) => c,
            Err(e) => {
                let _ = report_slot.lock().map(|mut g| {
                    *g = Some(IngestReport {
                        failures: vec![("(init)".into(), e.to_string())],
                        ..Default::default()
                    })
                });
                return;
            }
        };
        let yahoo = ss_data::yahoo::YahooClient::new().ok();

        let job = ss_db::ingest::IngestJob {
            db_path,
            universe,
            edgar: &edgar,
            prices: yahoo
                .as_ref()
                .map(|y| y as &dyn ss_data::yahoo::PriceProvider)
                .unwrap_or(&NullPrices),
            fetch_prices: fetch_prices && yahoo.is_some(),
            edgar_delay_ms: 220,
            price_delay_ms: 800,
        };

        let cancel_ref = &cancel;
        let state_ref = &state;
        let result = ss_db::ingest::run_ingest(
            &job,
            move |p| {
                let _ = state_ref.lock().map(|mut g| *g = Some(p.clone()));
            },
            move || cancel_ref.load(Ordering::Relaxed),
        );

        match result {
            Ok(r) => {
                let _ = report_slot.lock().map(|mut g| *g = Some(r));
            }
            Err(e) => {
                let _ = report_slot.lock().map(|mut g| {
                    *g = Some(IngestReport {
                        failures: vec![("(job)".into(), e)],
                        ..Default::default()
                    })
                });
            }
        }
    });

    handle
}

const REFRESH_UA: &str = "StockScreen Research zucc@example.com";

/// Price provider used when Yahoo init fails — returns no data so ingest
/// records a per-ticker "no price data" failure instead of crashing.
struct NullPrices;
impl ss_data::yahoo::PriceProvider for NullPrices {
    fn daily_prices(
        &self,
        _symbol: &str,
        _p1: i64,
        _p2: i64,
        _cur: &str,
    ) -> Result<Vec<ss_core::model::PriceBar>, ss_data::yahoo::YahooError> {
        Ok(vec![])
    }
}

fn load_universe(path: &str) -> Vec<ss_data::cik_map::TickerEntry> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let ticker = parts.next()?.trim().to_string();
            let cik = parts.next()?.trim().to_string();
            let name = parts.next().map(str::trim).unwrap_or_default().to_string();
            if ticker.is_empty() || cik.is_empty() {
                return None;
            }
            Some(ss_data::cik_map::TickerEntry { cik, ticker, name })
        })
        .collect()
}

/// Run every provided preset over the same company set.
pub fn run_all(
    cfg: &MetricsConfig,
    presets: &[(String, ScreenPreset)],
    companies: &[CompanySnapshot],
) -> Vec<PresetRun> {
    presets
        .iter()
        .map(|(name, p)| PresetRun {
            name: name.clone(),
            results: run_screen(cfg, p, companies),
        })
        .collect()
}

/// ticker → number of presets it passed (the convergence count).
pub fn convergence(runs: &[PresetRun]) -> HashMap<String, usize> {
    let mut m: HashMap<String, usize> = HashMap::new();
    for run in runs {
        for r in &run.results {
            if r.passed {
                *m.entry(r.ticker.clone()).or_insert(0) += 1;
            }
        }
    }
    m
}

/// Find a company's result in a run by ticker.
pub fn result_for<'a>(run: &'a PresetRun, ticker: &str) -> Option<&'a ScreenResult> {
    run.results.iter().find(|r| r.ticker == ticker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss_core::config::{load_metrics_config, load_preset};
    use ss_core::model::FundamentalsAnnual;

    fn metrics() -> MetricsConfig {
        load_metrics_config(include_str!("../../../config/metrics.toml")).unwrap()
    }
    fn preset(name: &str) -> ScreenPreset {
        let s = match name {
            "flagship" => include_str!("../../../config/screens/invest_and_forget_v1.toml"),
            "value" => include_str!("../../../config/screens/classic_deep_value.toml"),
            _ => panic!("unknown"),
        };
        load_preset(s).unwrap()
    }

    fn improving() -> Vec<FundamentalsAnnual> {
        (2015..=2024)
            .map(|fy| {
                let i = (fy - 2015) as f64;
                FundamentalsAnnual {
                    fiscal_year: fy,
                    source: "test".into(),
                    revenue: Some(2000.0),
                    gross_profit: Some(600.0 + i * 20.0),
                    ebit: Some(200.0),
                    ebitda: Some(250.0),
                    net_income: Some(150.0),
                    ocf: Some(180.0),
                    capex: Some(50.0),
                    fcf: Some(130.0),
                    dividends_paid: Some(100.0 + i),
                    total_assets: Some(1000.0),
                    total_equity: Some(500.0),
                    total_debt: Some(500.0 - i * 20.0),
                    cash: Some(100.0),
                    goodwill_intangibles: Some(0.0),
                    interest_expense: Some(20.0),
                    shares_diluted: Some(10_000_000.0),
                    current_assets: Some(400.0),
                    current_liabilities: Some(200.0),
                    retained_earnings: Some(300.0),
                    eff_tax_rate: Some(0.20),
                    ..Default::default()
                }
            })
            .collect()
    }

    fn snap(ticker: &str) -> CompanySnapshot {
        CompanySnapshot {
            ticker: ticker.into(),
            name: ticker.into(),
            gics_sector: "Industrials".into(),
            peer_key: "Industrials".into(),
            fundamentals: improving(),
            price: 30.0,
        }
    }

    #[test]
    fn convergence_counts_passes_across_presets() {
        let companies = vec![snap("GOOD"), snap("GOOD2")];
        let runs = run_all(
            &metrics(),
            &[
                ("flagship".into(), preset("flagship")),
                ("value".into(), preset("value")),
            ],
            &companies,
        );
        assert_eq!(runs.len(), 2);
        let conv = convergence(&runs);
        // both improving companies pass both presets
        assert_eq!(conv.get("GOOD"), Some(&2));
        assert_eq!(conv.get("GOOD2"), Some(&2));
    }
}
