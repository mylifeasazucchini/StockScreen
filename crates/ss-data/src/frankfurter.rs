//! Frankfurter FX provider — ECB reference rates (free, keyless).
//! plan.md §4.1. Base currency is EUR; we convert toward SEK/NOK/DKK/USD.

use ss_core::model::FxRate;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FxError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
}

pub struct FrankfurterClient {
    client: reqwest::blocking::Client,
}

impl FrankfurterClient {
    pub fn new() -> Result<Self, FxError> {
        Ok(Self {
            client: reqwest::blocking::Client::builder().build()?,
        })
    }

    /// Fetch EUR-based rates for `date` (YYYY-MM-DD) toward `quotes`.
    pub fn rates(&self, date: &str, quotes: &[&str]) -> Result<Vec<FxRate>, FxError> {
        let to = quotes.join(",");
        let url = format!("https://api.frankfurter.app/{date}?from=EUR&to={to}");
        let resp = self.client.get(&url).send()?;
        let v: serde_json::Value = resp.error_for_status()?.json()?;
        Ok(parse_rates(&v))
    }
}

/// Parse a Frankfurter response (`{"base":"EUR","date":"...","rates":{...}}`)
/// into one `FxRate` per quote currency.
pub fn parse_rates(v: &serde_json::Value) -> Vec<FxRate> {
    let base = v
        .get("base")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("EUR")
        .to_string();
    let date = v
        .get("date")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    let Some(rates) = v.get("rates").and_then(serde_json::Value::as_object) else {
        return Vec::new();
    };
    rates
        .iter()
        .filter_map(|(quote, rate)| {
            rate.as_f64().map(|r| FxRate {
                date: date.clone(),
                base: base.clone(),
                quote: quote.clone(),
                rate: r,
            })
        })
        .collect()
}
