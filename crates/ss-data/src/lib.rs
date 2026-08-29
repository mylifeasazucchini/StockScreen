//! ss-data — ingestion and normalization of external financial data.
//!
//! Providers (plan.md §4.1): SEC EDGAR company-facts XBRL (US fundamentals),
//! Yahoo Finance chart API (prices, all venues), Nasdaq Nordic endpoints
//! (symbol lists), ESEF iXBRL filings (Nordic fundamentals), and Frankfurter
//! (ECB FX rates). Each is isolated behind a provider trait so a source can be
//! swapped without touching the rest of the app (risks R1/R3).
//!
//! Everything lands in M2 (US) and M7 (Nordics). Nothing implemented yet.

#[cfg(test)]
mod tests {
    #[test]
    fn scaffolding_compiles() {}
}
