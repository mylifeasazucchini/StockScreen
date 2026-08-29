//! End-to-end: fixture SQLite → `load_snapshots` → `run_screen` → ranked output
//! (plan.md M4 task 19). Proves the DB→engine wiring on a small fixture.

use rusqlite::Connection;
use ss_core::config::{load_metrics_config, load_preset};
use ss_core::model::{Company, FundamentalsAnnual, PriceBar};
use ss_core::screen::run_screen;

fn metrics() -> ss_core::config::MetricsConfig {
    load_metrics_config(include_str!("../../../config/metrics.toml")).unwrap()
}
fn flagship() -> ss_core::config::ScreenPreset {
    load_preset(include_str!(
        "../../../config/screens/invest_and_forget_v1.toml"
    ))
    .unwrap()
}

fn base_year(fy: i32, revenue: f64, fcf: f64, dividends: f64) -> FundamentalsAnnual {
    FundamentalsAnnual {
        fiscal_year: fy,
        source: "test".into(),
        revenue: Some(revenue),
        gross_profit: Some(revenue * 0.4),
        ebit: Some(200.0),
        ebitda: Some(250.0),
        net_income: Some(150.0),
        ocf: Some(180.0),
        capex: Some(50.0),
        fcf: Some(fcf),
        dividends_paid: Some(dividends),
        total_assets: Some(1000.0),
        total_equity: Some(500.0),
        total_debt: Some(300.0),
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
}

fn insert_company(
    conn: &Connection,
    ticker: &str,
    sector: &str,
    years: Vec<FundamentalsAnnual>,
    price: f64,
) {
    let c = Company {
        ticker: ticker.to_string(),
        exchange: "US".to_string(),
        country: "US".to_string(),
        name: ticker.to_string(),
        isin: None,
        cik: None,
        currency: "USD".to_string(),
        gics_sector: Some(sector.to_string()),
        gics_industry_group: None,
        gics_industry: None,
    };
    let id = ss_db::write::insert_company(conn, &c).unwrap();
    for f in &years {
        ss_db::write::upsert_fundamentals(conn, id, f).unwrap();
    }
    for fy in years.iter().map(|f| f.fiscal_year) {
        let bar = PriceBar {
            date: format!("{fy}-12-31"),
            close: price,
            adj_close: Some(price),
            currency: "USD".to_string(),
        };
        ss_db::write::insert_price(conn, id, &bar).unwrap();
    }
}

#[test]
fn db_to_screen_end_to_end() {
    let mut conn = Connection::open_in_memory().unwrap();
    ss_db::migrate(&mut conn).unwrap();

    // GOOD: improving cheap dividend payer.
    let good_years: Vec<FundamentalsAnnual> = (2015..=2024)
        .map(|fy| {
            let i = (fy - 2015) as f64;
            let mut f = base_year(fy, 2000.0, 130.0, 100.0 + i);
            f.total_debt = Some(500.0 - i * 20.0);
            f.gross_profit = Some(600.0 + i * 20.0);
            f
        })
        .collect();
    insert_company(&conn, "GOOD", "Industrials", good_years, 30.0);

    // BAD: declining revenue, negative FCF.
    let bad_years: Vec<FundamentalsAnnual> = (2015..=2024)
        .map(|fy| {
            let i = (fy - 2015) as f64;
            base_year(fy, 2000.0 - i * 100.0, -50.0, 0.0)
        })
        .collect();
    insert_company(&conn, "BAD", "Industrials", bad_years, 30.0);

    let snapshots = ss_db::query::load_snapshots(&conn).unwrap();
    assert_eq!(snapshots.len(), 2);

    let results = run_screen(&metrics(), &flagship(), &snapshots);
    assert_eq!(results.len(), 2);
    let good = results.iter().find(|r| r.ticker == "GOOD").unwrap();
    let bad = results.iter().find(|r| r.ticker == "BAD").unwrap();
    assert!(good.passed, "GOOD failed: {:?}", good.failed_gates);
    assert!(!bad.passed);
    assert_eq!(results[0].ticker, "GOOD", "passing company ranks first");
}
