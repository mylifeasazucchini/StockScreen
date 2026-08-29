//! ss-data — ingestion and normalization of external financial data.
//!
//! Providers (plan.md §4.1): SEC EDGAR company-facts XBRL (US fundamentals),
//! Yahoo Finance chart API (prices, all venues), Nasdaq Nordic endpoints
//! (symbol lists), ESEF iXBRL filings (Nordic fundamentals), and Frankfurter
//! (ECB FX rates). Each is isolated behind a provider trait so a source can be
//! swapped without touching the rest of the app (risks R1/R3).

pub mod cik_map;
pub mod edgar;
pub mod frankfurter;
pub mod yahoo;

pub use edgar::{EdgarClient, FundamentalsProvider, NormalizedCompany};
pub use frankfurter::{FrankfurterClient, FxError};
pub use yahoo::{YahooClient, YahooError};
