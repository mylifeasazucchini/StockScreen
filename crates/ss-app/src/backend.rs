//! Screen orchestration for the GUI — run the selected presets and compute the
//! convergence view. Kept egui-free so it's unit-testable (plan.md §5.1).

use std::collections::HashMap;

use ss_core::config::{MetricsConfig, ScreenPreset};
use ss_core::screen::{run_screen, CompanySnapshot, ScreenResult};

/// One preset's ranked results.
pub struct PresetRun {
    pub name: String,
    pub results: Vec<ScreenResult>,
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
