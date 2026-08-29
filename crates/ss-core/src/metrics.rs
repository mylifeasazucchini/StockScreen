//! Financial metric computations (plan.md §3.1).
//!
//! Every metric is a pure function of a company's latest fiscal year, its
//! history, and the current price. No I/O. Hand-computed golden tests live in
//! `tests/metrics.rs`.
//!
//! Conventions:
//!   * Money values are in the reporting currency; ratios are unitless.
//!   * `None` means "not computable / does not apply" (e.g. P/E on a loss, P/B on
//!     negative equity), NOT "zero". The missing-data policy (§3.5) treats these
//!     as N/A rather than silently ranking them.

use crate::model::FundamentalsAnnual;

/// Default effective tax rate when a company-specific rate isn't available (US).
pub const DEFAULT_TAX_RATE: f64 = 0.21;

/// A computed metric value.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricValue {
    pub id: String,
    pub value: Option<f64>,
    /// Number of years the value is based on (set for consistency metrics).
    pub window_years: Option<i32>,
}

/// Valuation context: the company's latest year, full (ascending) history, and
/// current share price.
pub struct Ctx<'a> {
    pub latest: &'a FundamentalsAnnual,
    pub history: &'a [FundamentalsAnnual],
    pub price: f64,
}

impl Ctx<'_> {
    fn market_cap(&self) -> Option<f64> {
        let shares = self.latest.shares_diluted?;
        if shares <= 0.0 || self.price <= 0.0 {
            return None;
        }
        Some(self.price * shares)
    }

    fn ev(&self) -> Option<f64> {
        let mcap = self.market_cap()?;
        let debt = self.latest.total_debt.unwrap_or(0.0);
        let cash = self.latest.cash.unwrap_or(0.0);
        Some(mcap + debt - cash)
    }
}

/// Compute a metric by id. `value = None` when the metric can't be computed.
pub fn compute(id: &str, ctx: &Ctx) -> MetricValue {
    MetricValue {
        id: id.to_string(),
        value: compute_value(id, ctx),
        window_years: window_years(id, ctx),
    }
}

fn compute_value(id: &str, ctx: &Ctx) -> Option<f64> {
    match id {
        // ---- Valuation ----
        "ev_ebit" => ratio(ctx.ev()?, ctx.latest.ebit?),
        "ev_ebitda" => ratio(ctx.ev()?, ctx.latest.ebitda?),
        "pe" => ratio(ctx.market_cap()?, ctx.latest.net_income?),
        "pb" => ratio(ctx.market_cap()?, ctx.latest.total_equity?),
        "ps" => ratio(ctx.market_cap()?, ctx.latest.revenue?),
        "fcf_yield" => ratio(ctx.latest.fcf?, ctx.market_cap()?),
        "div_yield" => ratio(ctx.latest.dividends_paid?, ctx.market_cap()?),
        "div_fcf_coverage" => ratio(ctx.latest.dividends_paid?, ctx.latest.fcf?),
        "earnings_yield" => ratio(ctx.latest.ebit?, ctx.ev()?),
        // ---- Quality / returns ----
        "roic" => roic(ctx.latest),
        "roe" => ratio(ctx.latest.net_income?, ctx.latest.total_equity?),
        "gross_profitability" => ratio(ctx.latest.gross_profit?, ctx.latest.total_assets?),
        "ptbv" => ptbv(ctx),
        // ---- Financial health ----
        "interest_coverage" => ratio(ctx.latest.ebit?, ctx.latest.interest_expense?),
        "debt_ebitda" => ratio(ctx.latest.total_debt?, ctx.latest.ebitda?),
        "net_debt_ebitda" => net_debt_ebitda(ctx.latest),
        // ---- Piotroski F-Score & Altman Z'' ----
        "fscore" => fscore(ctx.latest, ctx.history),
        "altman_z" => altman_z(ctx.latest),
        // ---- Consistency / trend ----
        "fcf_consistency" => fcf_consistency(ctx.history),
        "rev_decline_years" => rev_decline_years(ctx.history),
        "roic_median_5y" => roic_median_5y(ctx.history),
        "margin_trend_slope" => margin_trend_slope(ctx.history),
        "debt_trajectory" => debt_trajectory(ctx.history),
        _ => None,
    }
}

/// How many years a consistency metric is based on (None for point metrics).
fn window_years(id: &str, ctx: &Ctx) -> Option<i32> {
    match id {
        "fcf_consistency" => {
            let n = ctx.history.iter().filter(|f| f.fcf.is_some()).count() as i32;
            (n > 0).then_some(n)
        }
        "rev_decline_years" => {
            let n = ctx.history.iter().filter(|f| f.revenue.is_some()).count() as i32;
            (n >= 2).then_some(n)
        }
        "roic_median_5y" => {
            let n = ctx
                .history
                .iter()
                .rev()
                .take(5)
                .filter(|f| roic(f).is_some())
                .count() as i32;
            (n > 0).then_some(n)
        }
        "margin_trend_slope" => {
            let n = ctx
                .history
                .iter()
                .rev()
                .take(5)
                .filter(|f| gross_margin(f).is_finite())
                .count() as i32;
            (n >= 2).then_some(n)
        }
        _ => None,
    }
}

/// Divide `num` by `den`; `None` when undefined (denominator <= 0).
fn ratio(num: f64, den: f64) -> Option<f64> {
    if den <= 0.0 {
        None
    } else {
        Some(num / den)
    }
}

fn roic(f: &FundamentalsAnnual) -> Option<f64> {
    let ebit = f.ebit?;
    let tax = f.eff_tax_rate.unwrap_or(DEFAULT_TAX_RATE);
    let nopat = ebit * (1.0 - tax);
    let invested =
        f.total_equity.unwrap_or(0.0) + f.total_debt.unwrap_or(0.0) - f.cash.unwrap_or(0.0);
    if invested <= 0.0 {
        None
    } else {
        Some(nopat / invested)
    }
}

fn ptbv(ctx: &Ctx) -> Option<f64> {
    let mcap = ctx.market_cap()?;
    let tangible = ctx.latest.total_equity? - ctx.latest.goodwill_intangibles.unwrap_or(0.0);
    if tangible <= 0.0 {
        None
    } else {
        Some(mcap / tangible)
    }
}

fn net_debt_ebitda(f: &FundamentalsAnnual) -> Option<f64> {
    let ebitda = f.ebitda?;
    if ebitda <= 0.0 {
        return None;
    }
    let net_debt = f.total_debt.unwrap_or(0.0) - f.cash.unwrap_or(0.0);
    Some(net_debt / ebitda)
}

/// Piotroski F-Score (0–9). Returns `None` when the prior year is missing.
fn fscore(latest: &FundamentalsAnnual, history: &[FundamentalsAnnual]) -> Option<f64> {
    let prior = history
        .iter()
        .rev()
        .find(|f| f.fiscal_year < latest.fiscal_year)?;
    let mut s = 0;

    if latest.net_income.unwrap_or(0.0) > 0.0 {
        s += 1;
    }
    if latest.ocf.unwrap_or(0.0) > 0.0 {
        s += 1;
    }
    if roa(latest) > roa(prior) {
        s += 1;
    }
    if latest.ocf.unwrap_or(0.0) > latest.net_income.unwrap_or(f64::MIN) {
        s += 1;
    }
    if latest.total_debt.unwrap_or(f64::MAX) < prior.total_debt.unwrap_or(f64::MAX) {
        s += 1;
    }
    if current_ratio(latest) > current_ratio(prior) {
        s += 1;
    }
    if latest.shares_diluted.unwrap_or(f64::MAX) <= prior.shares_diluted.unwrap_or(f64::MAX) {
        s += 1;
    }
    if gross_margin(latest) > gross_margin(prior) {
        s += 1;
    }
    if asset_turnover(latest) > asset_turnover(prior) {
        s += 1;
    }

    Some(s as f64)
}

fn roa(f: &FundamentalsAnnual) -> f64 {
    match (f.net_income, f.total_assets) {
        (Some(ni), Some(ta)) if ta > 0.0 => ni / ta,
        _ => f64::NEG_INFINITY,
    }
}

fn current_ratio(f: &FundamentalsAnnual) -> f64 {
    match (f.current_assets, f.current_liabilities) {
        (Some(a), Some(l)) if l > 0.0 => a / l,
        _ => f64::NEG_INFINITY,
    }
}

fn gross_margin(f: &FundamentalsAnnual) -> f64 {
    match (f.gross_profit, f.revenue) {
        (Some(gp), Some(r)) if r > 0.0 => gp / r,
        _ => f64::NEG_INFINITY,
    }
}

fn asset_turnover(f: &FundamentalsAnnual) -> f64 {
    match (f.revenue, f.total_assets) {
        (Some(r), Some(ta)) if ta > 0.0 => r / ta,
        _ => f64::NEG_INFINITY,
    }
}

/// Altman Z''-score (EMU / non-manufacturer variant; plan.md §3.1).
/// Z'' = 6.56·X1 + 3.26·X2 + 6.72·X3 + 1.05·X4, where X4 uses book equity.
fn altman_z(f: &FundamentalsAnnual) -> Option<f64> {
    let ta = f.total_assets?;
    if ta <= 0.0 {
        return None;
    }
    let wc = f.current_assets.unwrap_or(0.0) - f.current_liabilities.unwrap_or(0.0);
    let x1 = wc / ta;
    let x2 = f.retained_earnings.unwrap_or(0.0) / ta;
    let x3 = f.ebit.unwrap_or(0.0) / ta;
    let tl = ta - f.total_equity.unwrap_or(0.0); // total liabilities = assets − equity
    if tl <= 0.0 {
        return None;
    }
    let x4 = f.total_equity.unwrap_or(0.0) / tl;
    let z = 6.56 * x1 + 3.26 * x2 + 6.72 * x3 + 1.05 * x4;
    if z.is_nan() {
        None
    } else {
        Some(z)
    }
}

// ---- Consistency / trend ----

fn fcf_consistency(history: &[FundamentalsAnnual]) -> Option<f64> {
    let years: Vec<&FundamentalsAnnual> = history.iter().filter(|f| f.fcf.is_some()).collect();
    if years.is_empty() {
        return None;
    }
    let positive = years.iter().filter(|f| f.fcf.unwrap() > 0.0).count();
    Some(positive as f64 / years.len() as f64)
}

fn rev_decline_years(history: &[FundamentalsAnnual]) -> Option<f64> {
    let revs: Vec<(i32, f64)> = history
        .iter()
        .filter_map(|f| f.revenue.map(|r| (f.fiscal_year, r)))
        .collect();
    if revs.len() < 2 {
        return None;
    }
    let declines = revs.windows(2).filter(|w| w[1].1 < w[0].1).count();
    Some(declines as f64)
}

fn roic_median_5y(history: &[FundamentalsAnnual]) -> Option<f64> {
    let recent: Vec<f64> = history.iter().rev().take(5).filter_map(roic).collect();
    if recent.is_empty() {
        None
    } else {
        Some(median(&recent))
    }
}

/// Least-squares slope of gross margin over the last ≤5 years.
fn margin_trend_slope(history: &[FundamentalsAnnual]) -> Option<f64> {
    let pts: Vec<(f64, f64)> = history
        .iter()
        .rev()
        .take(5)
        .filter_map(|f| {
            let m = gross_margin(f);
            if m.is_finite() {
                Some((f.fiscal_year as f64, m))
            } else {
                None
            }
        })
        .collect();
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f64;
    let sx: f64 = pts.iter().map(|p| p.0).sum();
    let sy: f64 = pts.iter().map(|p| p.1).sum();
    let sxx: f64 = pts.iter().map(|p| p.0 * p.0).sum();
    let sxy: f64 = pts.iter().map(|p| p.0 * p.1).sum();
    let denom = n * sxx - sx * sx;
    if denom == 0.0 {
        None
    } else {
        Some((n * sxy - sx * sy) / denom)
    }
}

fn debt_trajectory(history: &[FundamentalsAnnual]) -> Option<f64> {
    let latest = history.last()?;
    let now = net_debt_ebitda(latest)?;
    let five_ago = history
        .iter()
        .rev()
        .find(|f| f.fiscal_year <= latest.fiscal_year - 4)
        .and_then(net_debt_ebitda)?;
    Some(now - five_ago)
}

fn median(xs: &[f64]) -> f64 {
    let mut v = xs.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}
