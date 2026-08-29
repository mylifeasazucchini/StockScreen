//! SEC EDGAR provider — company-facts XBRL normalization.
//!
//! The hard-won EDGAR semantics (documented in docs/data_findings.md):
//!   * `fy` is the *filing's* fiscal year, NOT the value's year. A single 10-K
//!     carries the annual value PLUS comparative prior years PLUS quarterly
//!     breakdowns, all stamped with the same `fy`.
//!   * The reliable signals are: **duration** (annual ≈ 360+ days vs quarterly
//!     ≈ 90) for income/cash-flow concepts, and **form == "10-K"** for
//!     balance-sheet (instant) concepts.
//!   * The true fiscal year is the calendar year of the `end` date.
//!   * Restatements: the same `end` date appears across filings; the last
//!     occurrence (latest filing) wins.

use std::collections::HashMap;

use chrono::NaiveDate;
use serde_json::Value;
use ss_core::model::FundamentalsAnnual;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EdgarError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("missing field in companyfacts payload: {0}")]
    Missing(String),
}

/// A normalized company: metadata plus one `FundamentalsAnnual` per fiscal year.
#[derive(Debug, Clone)]
pub struct NormalizedCompany {
    pub cik: String,
    pub name: String,
    pub tickers: Vec<String>,
    pub fundamentals: Vec<FundamentalsAnnual>,
}

/// Canonical field → candidate us-gaap tags, in priority order.
///
/// For a given fiscal year, the FIRST tag that has a value wins, which naturally
/// stitches tag migrations (e.g. `Revenues` → `RevenueFromContractWithCustomer...`
/// in FY2019). See docs/data_findings.md.
const FIELD_TAGS: &[(&str, &[&str])] = &[
    (
        "revenue",
        &[
            "Revenues",
            "RevenueFromContractWithCustomerExcludingAssessedTax",
            "RevenuesNetOfInterestExpense",
        ],
    ),
    ("gross_profit", &["GrossProfit"]),
    ("ebit", &["OperatingIncomeLoss"]),
    ("dna", &["DepreciationDepletionAndAmortization"]),
    ("net_income", &["NetIncomeLoss"]),
    ("ocf", &["NetCashProvidedByUsedInOperatingActivities"]),
    ("capex", &["PaymentsToAcquirePropertyPlantAndEquipment"]),
    ("dividends_paid", &["PaymentsOfDividends"]),
    ("total_assets", &["Assets"]),
    ("total_equity", &["StockholdersEquity"]),
    ("cash", &["CashAndCashEquivalentsAtCarryingValue"]),
    ("goodwill", &["Goodwill"]),
    ("interest_expense", &["InterestExpense"]),
    (
        "shares_diluted",
        &["WeightedAverageNumberOfDilutedSharesOutstanding"],
    ),
    ("current_assets", &["AssetsCurrent"]),
    ("current_liabilities", &["LiabilitiesCurrent"]),
    ("retained_earnings", &["RetainedEarningsAccumulatedDeficit"]),
    (
        "lt_debt_noncurrent",
        &["LongTermDebtNoncurrent", "LongTermDebt"],
    ),
    ("lt_debt_current", &["LongTermDebtCurrent"]),
];

/// Number of days between two `YYYY-MM-DD` dates (0 if either is unparseable).
fn span_days(start: &str, end: &str) -> i64 {
    match (
        NaiveDate::parse_from_str(start, "%Y-%m-%d"),
        NaiveDate::parse_from_str(end, "%Y-%m-%d"),
    ) {
        (Ok(a), Ok(b)) => (b - a).num_days(),
        _ => 0,
    }
}

/// Extract annual values for one us-gaap tag, keyed by fiscal year (from `end`).
fn annual_by_fy(tag_entry: &Value, unit_prefs: &[&str]) -> HashMap<i32, f64> {
    let mut out = HashMap::new();
    let Some(units) = tag_entry.get("units").and_then(Value::as_object) else {
        return out;
    };
    let unit_key = unit_prefs
        .iter()
        .find(|u| units.contains_key(**u))
        .map(|s| s.to_string())
        .or_else(|| units.keys().next().cloned());
    let Some(uk) = unit_key else { return out };
    let Some(vals) = units.get(&uk).and_then(Value::as_array) else {
        return out;
    };

    for v in vals {
        // Duration concept: has a non-null `start`. Instant (balance sheet): start is null.
        let is_duration = v.get("start").and_then(Value::as_str).is_some();

        let annual = if is_duration {
            match (
                v.get("start").and_then(Value::as_str),
                v.get("end").and_then(Value::as_str),
            ) {
                (Some(s), Some(e)) => span_days(s, e) >= 350,
                _ => false,
            }
        } else {
            // Instant concept: annual snapshot comes from an annual filing.
            matches!(
                v.get("form").and_then(Value::as_str),
                Some("10-K") | Some("10-K/A")
            )
        };
        if !annual {
            continue;
        }
        let (Some(end), Some(val)) = (
            v.get("end").and_then(Value::as_str),
            v.get("val").and_then(Value::as_f64),
        ) else {
            continue;
        };
        if let Ok(fy) = end[..4].parse::<i32>() {
            out.insert(fy, val); // later entry wins => latest restatement wins
        }
    }
    out
}

/// Normalize a full EDGAR `companyfacts` JSON payload into per-year fundamentals.
pub fn normalize_companyfacts(json: &Value) -> Result<NormalizedCompany, EdgarError> {
    let cik = match json.get("cik") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let name = json
        .get("entityName")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let tickers = json
        .get("tickers")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let us = json
        .get("facts")
        .and_then(|f| f.get("us-gaap"))
        .and_then(Value::as_object)
        .ok_or_else(|| EdgarError::Missing("facts.us-gaap".into()))?;

    // field -> (fiscal_year -> value), applying tag priority/migration.
    let mut fields: HashMap<&'static str, HashMap<i32, f64>> = HashMap::new();
    for (field, tags) in FIELD_TAGS {
        let mut merged: HashMap<i32, f64> = HashMap::new();
        for tag in *tags {
            let Some(entry) = us.get(*tag) else { continue };
            let prefs: &[&str] = if *field == "shares_diluted" {
                &["shares"]
            } else {
                &["USD"]
            };
            for (fy, val) in annual_by_fy(entry, prefs) {
                merged.entry(fy).or_insert(val); // first (highest-priority) tag wins per year
            }
        }
        fields.insert(field, merged);
    }

    // Union of all fiscal years across fields.
    let years: std::collections::BTreeSet<i32> =
        fields.values().flat_map(|m| m.keys().copied()).collect();

    let mut fundamentals = Vec::with_capacity(years.len());
    for fy in years {
        let get = |f: &str| fields.get(f).and_then(|m| m.get(&fy)).copied();

        let ebit = get("ebit");
        let ebitda = match (ebit, get("dna")) {
            (Some(e), Some(d)) => Some(e + d),
            _ => None,
        };
        let fcf = match (get("ocf"), get("capex")) {
            (Some(o), Some(c)) => Some(o - c),
            _ => None,
        };
        let total_debt = match (get("lt_debt_noncurrent"), get("lt_debt_current")) {
            (Some(a), Some(b)) => Some(a + b),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        let revenue = get("revenue");
        let total_equity = get("total_equity");

        // Data-quality flags (plan.md §3.5): never silently drop bad data.
        let mut dq_flags = Vec::new();
        if matches!(revenue, Some(r) if r <= 0.0) {
            dq_flags.push("revenue_nonpositive".to_string());
        }
        if matches!(total_equity, Some(e) if e < 0.0) {
            dq_flags.push("negative_equity".to_string());
        }
        if ebitda.is_none() && ebit.is_some() {
            dq_flags.push("ebitda_missing_dna".to_string());
        }

        fundamentals.push(FundamentalsAnnual {
            fiscal_year: fy,
            fiscal_period_end: None, // populated in task 8 (needs per-year `end` tracking)
            source: "edgar".into(),
            revenue,
            gross_profit: get("gross_profit"),
            ebit,
            ebitda,
            net_income: get("net_income"),
            ocf: get("ocf"),
            capex: get("capex"),
            fcf,
            dividends_paid: get("dividends_paid"),
            total_assets: get("total_assets"),
            total_equity,
            total_debt,
            cash: get("cash"),
            goodwill_intangibles: get("goodwill"),
            interest_expense: get("interest_expense"),
            shares_diluted: get("shares_diluted"),
            current_assets: get("current_assets"),
            current_liabilities: get("current_liabilities"),
            retained_earnings: get("retained_earnings"),
            eff_tax_rate: None,
            dq_flags,
        });
    }
    fundamentals.sort_by_key(|f| f.fiscal_year);

    Ok(NormalizedCompany {
        cik,
        name,
        tickers,
        fundamentals,
    })
}

/// A source of normalized fundamentals.
pub trait FundamentalsProvider {
    fn fetch_fundamentals(&self, cik: &str) -> Result<NormalizedCompany, EdgarError>;
}

/// Blocking HTTP client for `data.sec.gov`.
pub struct EdgarClient {
    client: reqwest::blocking::Client,
}

impl EdgarClient {
    /// `user_agent` MUST be `Name email@domain.com` or EDGAR returns 403.
    pub fn new(user_agent: &str) -> Result<Self, EdgarError> {
        let client = reqwest::blocking::Client::builder()
            .user_agent(user_agent)
            .gzip(true)
            .build()?;
        Ok(Self { client })
    }

    /// Fetch the raw companyfacts JSON for a CIK (zero-padded to 10 digits).
    pub fn fetch_companyfacts_json(&self, cik: &str) -> Result<Value, EdgarError> {
        let url = format!("https://data.sec.gov/api/xbrl/companyfacts/CIK{cik:0>10}.json");
        let resp = self.client.get(&url).send()?;
        if !resp.status().is_success() {
            return Err(EdgarError::Http(resp.error_for_status().unwrap_err()));
        }
        Ok(resp.json()?)
    }
}

impl FundamentalsProvider for EdgarClient {
    fn fetch_fundamentals(&self, cik: &str) -> Result<NormalizedCompany, EdgarError> {
        let json = self.fetch_companyfacts_json(cik)?;
        normalize_companyfacts(&json)
    }
}
