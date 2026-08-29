//! ss-db — the local SQLite warehouse.
//!
//! Schema (plan.md §5.2): `company`, `fundamentals_annual`, `price_daily`,
//! `fx_rates`, `metric_cache`, `screen_runs`, `ingest_watermarks`.
//!
//! Migrations + repositories land in M3/M4. Nothing implemented yet.

#[cfg(test)]
mod tests {
    #[test]
    fn scaffolding_compiles() {}
}
