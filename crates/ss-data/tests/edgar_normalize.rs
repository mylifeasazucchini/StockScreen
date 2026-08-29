//! Offline normalization tests against a recorded real EDGAR payload.
//! The fixture is a trimmed AAPL `companyfacts` response (annual `fp=FY` values
//! for the canonical tags), so no network is needed.

use serde_json::Value;
use ss_data::edgar::normalize_companyfacts;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/aapl_companyfacts.json")).unwrap()
}

fn normalize() -> ss_data::NormalizedCompany {
    normalize_companyfacts(&fixture()).unwrap()
}

fn by_year(c: &ss_data::NormalizedCompany, fy: i32) -> &ss_core::model::FundamentalsAnnual {
    c.fundamentals
        .iter()
        .find(|f| f.fiscal_year == fy)
        .unwrap_or_else(|| panic!("no fundamentals for FY{fy}"))
}

#[test]
fn metadata_is_extracted() {
    let c = normalize();
    assert_eq!(c.cik, "320193");
    assert_eq!(c.name, "Apple Inc.");
    // companyfacts carries no ticker; the CIK→ticker mapping (company_tickers.json)
    // is applied later (task 10), so `tickers` is empty at this stage.
    assert!(c.tickers.is_empty());
}

#[test]
fn revenue_tag_migration_is_stitched() {
    // Revenues tag covers through FY2018; contract tag from FY2019 onward.
    let c = normalize();
    assert!(
        by_year(&c, 2018).revenue.is_some(),
        "FY2018 from Revenues tag"
    );
    assert!(
        by_year(&c, 2023).revenue.is_some(),
        "FY2023 from contract tag"
    );
    assert!(
        by_year(&c, 2016).revenue.is_some(),
        "FY2016 from Revenues tag"
    );
}

#[test]
fn fy2023_matches_known_aapl_as_filed_numbers() {
    let c = normalize();
    let f = by_year(&c, 2023);
    // Values below are the actual as-filed XBRL facts for AAPL FY2023 (end 2023-09-30).
    assert_eq!(f.revenue, Some(383_285_000_000.0));
    assert_eq!(f.gross_profit, Some(169_148_000_000.0));
    assert_eq!(f.net_income, Some(96_995_000_000.0));
    assert_eq!(f.ocf, Some(110_543_000_000.0));
    assert_eq!(f.capex, Some(10_959_000_000.0));
    assert_eq!(f.dividends_paid, Some(15_025_000_000.0));
    assert_eq!(f.total_assets, Some(352_583_000_000.0));
    assert_eq!(f.total_equity, Some(62_146_000_000.0));
    assert_eq!(f.shares_diluted, Some(15_812_547_000.0));
}

#[test]
fn derived_fields_are_computed() {
    let c = normalize();
    let f = by_year(&c, 2023);
    // ebitda = OperatingIncomeLoss (114,301) + D&A (11,519)
    assert_eq!(f.ebit, Some(114_301_000_000.0));
    assert_eq!(f.ebitda, Some(125_820_000_000.0));
    // fcf = ocf - capex
    assert_eq!(f.fcf, Some(99_584_000_000.0));
    // total_debt = LT noncurrent (95,281) + LT current (9,822)
    assert_eq!(f.total_debt, Some(105_103_000_000.0));
}

#[test]
fn fundamentals_are_sorted_by_year() {
    let c = normalize();
    let years: Vec<i32> = c.fundamentals.iter().map(|f| f.fiscal_year).collect();
    let mut sorted = years.clone();
    sorted.sort_unstable();
    assert_eq!(years, sorted);
    assert!(!years.is_empty());
}

#[test]
fn healthy_company_has_no_hard_dq_flags() {
    // AAPL is healthy: revenue/equity flags would be real red flags and must never
    // appear. (`ebitda_missing_dna` is allowed on early years — early EDGAR filings
    // sometimes lack a D&A tag, so that flag is honest, not a bug.)
    let c = normalize();
    for f in &c.fundamentals {
        assert!(
            !f.dq_flags
                .iter()
                .any(|x| x == "revenue_nonpositive" || x == "negative_equity"),
            "FY{} unexpectedly flagged: {:?}",
            f.fiscal_year,
            f.dq_flags
        );
    }
    // A recent, fully-tagged year should be entirely clean.
    assert!(by_year(&c, 2023).dq_flags.is_empty());
}

#[test]
fn dq_flags_trigger_on_bad_data() {
    let v: Value = serde_json::from_str(
        r#"{
            "cik": 1, "entityName": "SickCo",
            "facts": {"us-gaap": {
                "Revenues": {"units": {"USD": [{"start":"2022-01-01","end":"2022-12-31","val":-100.0,"fp":"FY","fy":2022,"form":"10-K"}]}},
                "OperatingIncomeLoss": {"units": {"USD": [{"start":"2022-01-01","end":"2022-12-31","val":10.0,"fp":"FY","fy":2022,"form":"10-K"}]}},
                "StockholdersEquity": {"units": {"USD": [{"end":"2022-12-31","val":-500.0,"fp":"FY","fy":2022,"form":"10-K"}]}}
            }}
        }"#,
    )
    .unwrap();
    let c = normalize_companyfacts(&v).unwrap();
    assert_eq!(c.fundamentals.len(), 1);
    let f = &c.fundamentals[0];
    assert!(f.dq_flags.contains(&"revenue_nonpositive".to_string()));
    assert!(f.dq_flags.contains(&"negative_equity".to_string()));
    assert!(f.dq_flags.contains(&"ebitda_missing_dna".to_string()));
}
