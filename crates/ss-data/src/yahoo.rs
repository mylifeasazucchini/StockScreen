//! Yahoo Finance chart provider — daily prices, all venues (unofficial, keyless).
//! plan.md §4.1. Isolated behind a trait so it's swappable (risk R3).

use chrono::{TimeZone, Utc};
use ss_core::model::PriceBar;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum YahooError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("no chart result in Yahoo response")]
    NoResult,
}

/// A source of daily prices. Isolated so ingest can be tested offline and the
/// provider swapped (plan.md risk R3).
pub trait PriceProvider {
    fn daily_prices(
        &self,
        symbol: &str,
        period1: i64,
        period2: i64,
        currency: &str,
    ) -> Result<Vec<PriceBar>, YahooError>;
}

pub struct YahooClient {
    client: reqwest::blocking::Client,
}

impl PriceProvider for YahooClient {
    fn daily_prices(
        &self,
        symbol: &str,
        period1: i64,
        period2: i64,
        currency: &str,
    ) -> Result<Vec<PriceBar>, YahooError> {
        let url = format!(
            "https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?period1={period1}&period2={period2}&interval=1d"
        );
        let resp = self.client.get(&url).send()?;
        let v: serde_json::Value = resp.error_for_status()?.json()?;
        parse_chart(&v, currency)
    }
}

impl YahooClient {
    pub fn new() -> Result<Self, YahooError> {
        Ok(Self {
            client: reqwest::blocking::Client::builder()
                .user_agent("Mozilla/5.0")
                .build()?,
        })
    }
}

/// Parse a Yahoo chart JSON into `PriceBar`s. Nulls (non-trading days) are skipped
/// by index so timestamps stay aligned with values.
pub fn parse_chart(v: &serde_json::Value, currency: &str) -> Result<Vec<PriceBar>, YahooError> {
    let result = v
        .get("chart")
        .and_then(|c| c.get("result"))
        .and_then(serde_json::Value::as_array)
        .and_then(|a| a.first())
        .ok_or(YahooError::NoResult)?;

    let timestamps: Vec<i64> = result
        .get("timestamp")
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(serde_json::Value::as_i64).collect())
        .unwrap_or_default();

    let closes: Vec<Option<f64>> = result
        .get("indicators")
        .and_then(|i| i.get("quote"))
        .and_then(serde_json::Value::as_array)
        .and_then(|a| a.first())
        .and_then(|q| q.get("close"))
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().map(serde_json::Value::as_f64).collect())
        .unwrap_or_default();

    let adj_closes: Vec<Option<f64>> = result
        .get("indicators")
        .and_then(|i| i.get("adjclose"))
        .and_then(serde_json::Value::as_array)
        .and_then(|a| a.first())
        .and_then(|q| q.get("adjclose"))
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().map(serde_json::Value::as_f64).collect())
        .unwrap_or_default();

    let mut bars = Vec::with_capacity(timestamps.len());
    for (i, &ts) in timestamps.iter().enumerate() {
        let Some(close) = closes.get(i).copied().flatten() else {
            continue;
        };
        let date = Utc
            .timestamp_opt(ts, 0)
            .single()
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        bars.push(PriceBar {
            date,
            close,
            adj_close: adj_closes.get(i).copied().flatten(),
            currency: currency.to_string(),
        });
    }
    Ok(bars)
}
