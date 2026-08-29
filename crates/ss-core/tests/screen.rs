//! Pipeline tests: gates, ranking, convergence, and goodwill exclusion.
//! Deterministic golden assertions on synthetic companies (no insta snapshots —
//! explicit expected values are easier to audit).

use ss_core::config::{load_metrics_config, load_preset, MetricsConfig, ScreenPreset};
use ss_core::model::FundamentalsAnnual;
use ss_core::screen::{run_screen, CompanySnapshot};

fn metrics() -> MetricsConfig {
    load_metrics_config(include_str!("../../../config/metrics.toml")).unwrap()
}

fn preset(name: &str) -> ScreenPreset {
    let s = match name {
        "invest_and_forget_v1" => include_str!("../../../config/screens/invest_and_forget_v1.toml"),
        "classic_deep_value" => include_str!("../../../config/screens/classic_deep_value.toml"),
        "quality_compounder" => include_str!("../../../config/screens/quality_compounder.toml"),
        "dividend_income" => include_str!("../../../config/screens/dividend_income.toml"),
        _ => panic!("unknown preset"),
    };
    load_preset(s).unwrap()
}

/// A healthy base year (same round numbers as the metrics golden tests).
fn base() -> FundamentalsAnnual {
    FundamentalsAnnual {
        source: "test".into(),
        revenue: Some(2000.0),
        gross_profit: Some(800.0),
        ebit: Some(200.0),
        ebitda: Some(250.0),
        net_income: Some(150.0),
        ocf: Some(180.0),
        capex: Some(50.0),
        fcf: Some(130.0),
        dividends_paid: Some(100.0),
        total_assets: Some(1000.0),
        total_equity: Some(500.0),
        total_debt: Some(300.0),
        cash: Some(100.0),
        goodwill_intangibles: Some(0.0),
        interest_expense: Some(20.0),
        shares_diluted: Some(10_000_000.0), // ~$300M mcap at price 30
        current_assets: Some(400.0),
        current_liabilities: Some(200.0),
        retained_earnings: Some(300.0),
        eff_tax_rate: Some(0.20),
        ..Default::default()
    }
}

/// A company whose fundamentals improve every year (debt falls, margins rise,
/// buybacks, growing dividend) — passes the flagship F-Score ≥ 5 gate.
fn improving() -> Vec<FundamentalsAnnual> {
    (2015..=2024)
        .map(|fy| {
            let i = (fy - 2015) as f64;
            let mut f = base();
            f.fiscal_year = fy;
            f.total_debt = Some(500.0 - i * 20.0);
            f.gross_profit = Some(600.0 + i * 20.0);
            f.shares_diluted = Some(11_000_000.0 - i * 100_000.0); // buybacks
            f.dividends_paid = Some(100.0 + i * 1.0);
            f
        })
        .collect()
}

/// A company burning cash with declining revenue every year — fails FCF
/// consistency and revenue-decline gates.
fn declining() -> Vec<FundamentalsAnnual> {
    (2015..=2024)
        .map(|fy| {
            let i = (fy - 2015) as f64;
            let mut f = base();
            f.fiscal_year = fy;
            f.fcf = Some(-50.0);
            f.revenue = Some(2000.0 - i * 100.0);
            f.dividends_paid = Some(0.0);
            f
        })
        .collect()
}

fn snap(ticker: &str, price: f64, years: Vec<FundamentalsAnnual>) -> CompanySnapshot {
    CompanySnapshot {
        ticker: ticker.to_string(),
        name: ticker.to_string(),
        gics_sector: "Industrials".to_string(),
        peer_key: "Industrials".to_string(),
        fundamentals: years,
        price,
    }
}

#[test]
fn flagship_passes_improving_fails_declining() {
    let companies = vec![
        snap("GOOD", 30.0, improving()),
        snap("BAD", 30.0, declining()),
    ];
    let results = run_screen(&metrics(), &preset("invest_and_forget_v1"), &companies);

    let good = results.iter().find(|r| r.ticker == "GOOD").unwrap();
    let bad = results.iter().find(|r| r.ticker == "BAD").unwrap();
    assert!(good.passed, "GOOD failed: {:?}", good.failed_gates);
    assert!(!bad.passed);
    assert!(
        bad.failed_gates.iter().any(|g| g.gate == "fcf_consistency"),
        "BAD should fail fcf_consistency: {:?}",
        bad.failed_gates
    );
    // GOOD ranks first (passing, then by score).
    assert_eq!(results[0].ticker, "GOOD");
}

#[test]
fn cheaper_company_scores_higher() {
    // Identical improving fundamentals; CHEAP trades at 30, RICH at 200.
    let companies = vec![
        snap("CHEAP", 30.0, improving()),
        snap("RICH", 200.0, improving()),
    ];
    let results = run_screen(&metrics(), &preset("invest_and_forget_v1"), &companies);
    let cheap = results.iter().find(|r| r.ticker == "CHEAP").unwrap();
    let rich = results.iter().find(|r| r.ticker == "RICH").unwrap();
    assert!(
        cheap.score > rich.score,
        "{} vs {}",
        cheap.score,
        rich.score
    );
    assert_eq!(results[0].ticker, "CHEAP");
}

#[test]
fn convergence_counts_presets() {
    let companies = vec![
        snap("GOOD", 30.0, improving()),
        snap("BAD", 30.0, declining()),
    ];
    let names = [
        "invest_and_forget_v1",
        "classic_deep_value",
        "quality_compounder",
        "dividend_income",
    ];
    let mut good_passes = 0;
    let mut bad_passes = 0;
    for n in names {
        let r = run_screen(&metrics(), &preset(n), &companies);
        if r.iter().find(|x| x.ticker == "GOOD").unwrap().passed {
            good_passes += 1;
        }
        if r.iter().find(|x| x.ticker == "BAD").unwrap().passed {
            bad_passes += 1;
        }
    }
    // GOOD is a cheap, improving dividend payer → passes several value/dividend presets.
    assert!(good_passes >= 2, "GOOD passed {good_passes} presets");
    // BAD (declining revenue, negative FCF) must pass strictly fewer than GOOD.
    assert!(
        good_passes > bad_passes,
        "GOOD={good_passes} vs BAD={bad_passes}"
    );
}

#[test]
fn goodwill_excludes_pb() {
    let mut years = improving();
    // Inflate goodwill to >40% of assets.
    for f in &mut years {
        f.goodwill_intangibles = Some(600.0); // 600/1000 = 60%
    }
    let companies = vec![snap("GWW", 30.0, years)];
    let results = run_screen(&metrics(), &preset("invest_and_forget_v1"), &companies);
    let pb = results[0]
        .metric_percentiles
        .iter()
        .find(|m| m.metric == "pb")
        .unwrap();
    assert!(!pb.applied);
    assert_eq!(
        pb.excluded_reason.as_deref(),
        Some("goodwill > 40% of assets")
    );
}

#[test]
fn dividend_cut_fails_flagship() {
    let mut years = improving();
    // Cut the dividend in the final year.
    years.last_mut().unwrap().dividends_paid = Some(50.0);
    let companies = vec![snap("CUTTER", 30.0, years)];
    let results = run_screen(&metrics(), &preset("invest_and_forget_v1"), &companies);
    assert!(!results[0].passed);
    assert!(results[0].failed_gates.iter().any(|g| g.gate == "dividend"));
}
