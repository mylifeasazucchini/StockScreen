//! CIK ↔ ticker mapping via SEC `company_tickers.json`.
//! plan.md §4.2 — EDGAR is keyed on CIK; tickers come from this free file.

use std::collections::HashMap;

/// One row of `company_tickers.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct TickerEntry {
    pub cik: String,
    pub ticker: String,
    pub name: String,
}

/// Load `company_tickers.json` (a JSON object `{ "0": {cik_str, ticker, title}, ... }`)
/// into a `ticker -> TickerEntry` map.
pub fn load_ticker_map(json: &serde_json::Value) -> HashMap<String, TickerEntry> {
    let mut out = HashMap::new();
    let Some(obj) = json.as_object() else {
        return out;
    };
    for v in obj.values() {
        // `cik_str` is a string in the live file but tolerates a bare int.
        let cik = match v.get("cik_str") {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        let Some(ticker) = v.get("ticker").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let name = v
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        out.insert(
            ticker.to_string(),
            TickerEntry {
                cik,
                ticker: ticker.to_string(),
                name,
            },
        );
    }
    out
}

/// Build the reverse `cik -> ticker` map (first ticker wins for multi-listing CIKs).
pub fn cik_to_ticker(entries: &HashMap<String, TickerEntry>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for e in entries.values() {
        out.entry(e.cik.clone()).or_insert_with(|| e.ticker.clone());
    }
    out
}
