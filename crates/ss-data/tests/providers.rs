//! Offline provider tests against recorded fixtures (no network).

use serde_json::Value;

// ---- Frankfurter ----

#[test]
fn frankfurter_parses_rates() {
    let v: Value =
        serde_json::from_str(include_str!("fixtures/frankfurter_2024-12-31.json")).unwrap();
    let rates = ss_data::frankfurter::parse_rates(&v);
    let by = |q: &str| rates.iter().find(|r| r.quote == q).unwrap().rate;
    assert_eq!(by("USD"), 1.0389);
    assert_eq!(by("SEK"), 11.459);
    assert_eq!(by("NOK"), 11.795);
    assert_eq!(by("DKK"), 7.4578);
    assert!(rates
        .iter()
        .all(|r| r.base == "EUR" && r.date == "2024-12-31"));
}

// ---- Yahoo ----

#[test]
fn yahoo_parses_chart() {
    let v: Value = serde_json::from_str(include_str!("fixtures/yahoo_neste_2m.json")).unwrap();
    let bars = ss_data::yahoo::parse_chart(&v, "EUR").unwrap();
    assert!(!bars.is_empty());
    assert!(bars.iter().all(|b| b.close > 0.0));
    assert!(bars.iter().all(|b| b.currency == "EUR"));
    // dates should be non-empty and increasing
    let dates: Vec<&str> = bars.iter().map(|b| b.date.as_str()).collect();
    assert!(dates.iter().all(|d| !d.is_empty()));
    assert!(dates.windows(2).all(|w| w[0] <= w[1]));
}

// ---- CIK mapping ----

#[test]
fn cik_map_loads_and_inverts() {
    let v: Value = serde_json::from_str(
        r#"{
            "0": {"cik_str": 320193, "ticker": "AAPL", "title": "Apple Inc."},
            "1": {"cik_str": 19617, "ticker": "JPM", "title": "JPMorgan Chase & Co."}
        }"#,
    )
    .unwrap();
    let m = ss_data::cik_map::load_ticker_map(&v);
    assert_eq!(m["AAPL"].cik, "320193");
    assert_eq!(m["JPM"].name, "JPMorgan Chase & Co.");

    let rev = ss_data::cik_map::cik_to_ticker(&m);
    assert_eq!(rev["320193"], "AAPL");
    assert_eq!(rev["19617"], "JPM");
}
