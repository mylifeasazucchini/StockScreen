//! ss-db — the local SQLite warehouse.
//!
//! Schema (plan.md §5.2): `company`, `fundamentals_annual`, `price_daily`,
//! `fx_rates`, `metric_cache`, `screen_runs`, `ingest_watermarks`.
//!
//! Repositories (M4) will layer query helpers over this. For M0, only the
//! migration runner exists.

pub mod migrate;

pub use migrate::migrate;
