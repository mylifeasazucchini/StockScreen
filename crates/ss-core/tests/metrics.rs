//! Golden tests for the metric engine — hand-computed values on synthetic,
//! round-number inputs so every assertion is independently verifiable.

use ss_core::metrics::{compute, Ctx};
use ss_core::model::FundamentalsAnnual;

fn approx(a: f64, b: f64) {
    assert!(
        (a - b).abs() < 1e-9,
        "expected {b}, got {a} (diff {})",
        (a - b).abs()
    );
}

/// A healthy company: revenue 2000, ebit 200, net income 150, assets 1000,
/// equity 500, debt 300, cash 100, shares 100, price 50.
fn healthy(fy: i32) -> FundamentalsAnnual {
    FundamentalsAnnual {
        fiscal_year: fy,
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
        shares_diluted: Some(100.0),
        current_assets: Some(400.0),
        current_liabilities: Some(200.0),
        retained_earnings: Some(300.0),
        eff_tax_rate: Some(0.20),
        ..Default::default()
    }
}

fn val(id: &str, fy: &FundamentalsAnnual, history: &[FundamentalsAnnual], price: f64) -> f64 {
    let ctx = Ctx {
        latest: fy,
        history,
        price,
    };
    compute(id, &ctx)
        .value
        .unwrap_or_else(|| panic!("{id} returned None"))
}

#[test]
fn valuation_metrics() {
    let f = healthy(2023);
    let h = vec![healthy(2022), f.clone()];
    let price = 50.0;
    // market cap = 50*100 = 5000; EV = 5000+300-100 = 5200
    approx(val("ev_ebit", &f, &h, price), 5200.0 / 200.0); // 26.0
    approx(val("ev_ebitda", &f, &h, price), 5200.0 / 250.0); // 20.8
    approx(val("pe", &f, &h, price), 5000.0 / 150.0); // 33.333
    approx(val("pb", &f, &h, price), 5000.0 / 500.0); // 10.0
    approx(val("ps", &f, &h, price), 5000.0 / 2000.0); // 2.5
    approx(val("fcf_yield", &f, &h, price), 130.0 / 5000.0); // 0.026
    approx(val("div_yield", &f, &h, price), 100.0 / 5000.0); // 0.02
    approx(val("div_fcf_coverage", &f, &h, price), 100.0 / 130.0); // 0.7692
    approx(val("earnings_yield", &f, &h, price), 200.0 / 5200.0); // 0.03846
}

#[test]
fn quality_metrics() {
    let f = healthy(2023);
    let h = vec![healthy(2022), f.clone()];
    let price = 50.0;
    // NOPAT = 200*(1-0.2)=160; invested = 500+300-100=700
    approx(val("roic", &f, &h, price), 160.0 / 700.0);
    approx(val("roe", &f, &h, price), 150.0 / 500.0); // 0.3
    approx(val("gross_profitability", &f, &h, price), 800.0 / 1000.0); // 0.8
    approx(val("ptbv", &f, &h, price), 5000.0 / 500.0); // 10.0 (no goodwill)
    approx(val("interest_coverage", &f, &h, price), 200.0 / 20.0); // 10.0
    approx(val("debt_ebitda", &f, &h, price), 300.0 / 250.0); // 1.2
    approx(val("net_debt_ebitda", &f, &h, price), 200.0 / 250.0); // 0.8
}

#[test]
fn altman_z_prime_prime() {
    let f = healthy(2023);
    let h = vec![healthy(2022), f.clone()];
    let price = 50.0;
    // X1=(400-200)/1000=0.2, X2=300/1000=0.3, X3=200/1000=0.2, X4=500/(1000-500)=1.0
    let expected = 6.56 * 0.2 + 3.26 * 0.3 + 6.72 * 0.2 + 1.05 * 1.0; // 4.684
    approx(val("altman_z", &f, &h, price), expected);
}

#[test]
fn fscore_perfect_improvement_is_nine() {
    // Prior year worse on every dimension => latest scores all 9 points.
    let mut prior = healthy(2022);
    prior.net_income = Some(-10.0);
    prior.ocf = Some(-5.0);
    prior.total_assets = Some(800.0); // ROA_prior = -10/800 < 0
    prior.total_debt = Some(400.0); // debt decreased
    prior.current_assets = Some(300.0);
    prior.current_liabilities = Some(200.0); // cr_prior = 1.5 < 2.0
    prior.shares_diluted = Some(120.0); // dilution prior
    prior.gross_profit = Some(300.0); // gm_prior = 0.3 < 0.4
    prior.revenue = Some(1000.0); // turnover_prior = 1000/800 = 1.25 < 2.0
    let latest = healthy(2023);
    let h = vec![prior, latest.clone()];
    approx(val("fscore", &latest, &h, 50.0), 9.0);
}

#[test]
fn fscore_perfect_deterioration_is_zero() {
    // Latest worse on every dimension => 0 points.
    let mut latest = healthy(2023);
    latest.net_income = Some(-10.0);
    latest.ocf = Some(-20.0); // worse than net income, so "OCF > NI" also fails
    latest.total_debt = Some(500.0); // debt increased vs prior 300
    latest.current_assets = Some(300.0); // cr drops to 1.5
    latest.shares_diluted = Some(150.0); // dilution
    latest.gross_profit = Some(600.0); // gm 0.3 < prior 0.4
    latest.revenue = Some(1500.0); // turnover drops

    let prior = healthy(2022);
    let h = vec![prior, latest.clone()];
    approx(val("fscore", &latest, &h, 50.0), 0.0);
}

#[test]
fn undefined_metrics_return_none() {
    // P/E on a loss, P/B on negative equity → None, not a number.
    let mut loss = healthy(2023);
    loss.net_income = Some(-100.0);
    loss.total_equity = Some(-50.0);
    let h = vec![loss.clone()];
    let ctx = Ctx {
        latest: &loss,
        history: &h,
        price: 50.0,
    };
    assert_eq!(compute("pe", &ctx).value, None);
    assert_eq!(compute("pb", &ctx).value, None);
    assert_eq!(compute("roe", &ctx).value, None);
    // FCF yield is still defined (negative is meaningful)
    assert!(compute("fcf_yield", &ctx).value.is_some());
}

#[test]
fn consistency_metrics() {
    // 3 years: FCF positive 2 of 3; revenue declining once; rising margins.
    let mut y1 = healthy(2021);
    y1.fcf = Some(100.0);
    y1.revenue = Some(1000.0);
    y1.gross_profit = Some(300.0);
    let mut y2 = healthy(2022);
    y2.fcf = Some(-50.0);
    y2.revenue = Some(900.0); // decline
    y2.gross_profit = Some(360.0); // margin up
    let y3 = healthy(2023);
    let h = vec![y1, y2, y3.clone()];
    let ctx = Ctx {
        latest: &y3,
        history: &h,
        price: 50.0,
    };
    // fcf consistency = 2/3
    let mv = compute("fcf_consistency", &ctx);
    approx(mv.value.unwrap(), 2.0 / 3.0);
    assert_eq!(mv.window_years, Some(3));
    // revenue declined in 1 of 2 year-over-year transitions
    approx(compute("rev_decline_years", &ctx).value.unwrap(), 1.0);
    // margin slope positive (margins 0.3, 0.4, 0.4)
    assert!(compute("margin_trend_slope", &ctx).value.unwrap() > 0.0);
    // roic median over 5y window (all 3 years healthy => 160/700)
    approx(
        compute("roic_median_5y", &ctx).value.unwrap(),
        160.0 / 700.0,
    );
}
