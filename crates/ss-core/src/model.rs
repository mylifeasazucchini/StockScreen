//! Canonical domain types shared across the workspace.
//!
//! These mirror the SQLite warehouse schema (plan.md §5.2) and are produced by
//! `ss-data` (ingestion/normalization) and consumed by `ss-db` (persistence)
//! and `ss-core` (the metric engine in M3).
//!
//! `f64` fields are `Option` because any line item may be absent for a given
//! company/year — the missing-data policy (plan.md §3.5) handles that explicitly.

use serde::{Deserialize, Serialize};

/// A listing-level entity (a company on one exchange).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Company {
    pub ticker: String,
    pub exchange: String,
    pub country: String,
    pub name: String,
    pub isin: Option<String>,
    pub cik: Option<String>,
    pub currency: String,
    pub gics_sector: Option<String>,
    pub gics_industry_group: Option<String>,
    pub gics_industry: Option<String>,
}

/// One fiscal year of normalized fundamentals for a company.
///
/// Money values are in the company's reporting currency. `fiscal_year` is the
/// calendar year of the fiscal period *end* (plan.md §4.3 note 5 — a consistent,
/// cross-company convention rather than each company's own FY label).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FundamentalsAnnual {
    pub fiscal_year: i32,
    pub fiscal_period_end: Option<String>,
    pub source: String,
    pub revenue: Option<f64>,
    pub gross_profit: Option<f64>,
    pub ebit: Option<f64>,
    pub ebitda: Option<f64>,
    pub net_income: Option<f64>,
    pub ocf: Option<f64>,
    pub capex: Option<f64>,
    pub fcf: Option<f64>,
    pub dividends_paid: Option<f64>,
    pub total_assets: Option<f64>,
    pub total_equity: Option<f64>,
    pub total_debt: Option<f64>,
    pub cash: Option<f64>,
    pub goodwill_intangibles: Option<f64>,
    pub interest_expense: Option<f64>,
    pub shares_diluted: Option<f64>,
    pub current_assets: Option<f64>,
    pub current_liabilities: Option<f64>,
    pub retained_earnings: Option<f64>,
    pub eff_tax_rate: Option<f64>,
    pub dq_flags: Vec<String>,
}

/// One daily price bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceBar {
    pub date: String,
    pub close: f64,
    pub adj_close: Option<f64>,
    pub currency: String,
}

/// One FX rate observation (base currency → quote currency).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FxRate {
    pub date: String,
    pub base: String,
    pub quote: String,
    pub rate: f64,
}
