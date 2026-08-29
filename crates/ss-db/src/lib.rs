//! ss-db — the local SQLite warehouse.
//!
//! Schema (plan.md §5.2): `company`, `fundamentals_annual`, `price_daily`,
//! `fx_rates`, `metric_cache`, `screen_runs`, `ingest_watermarks`.
//!
//! `migrate` runs the schema; `write` provides ingest-time persistence; `query`
//! loads data into the shapes the screen engine consumes.

pub mod health;
pub mod ingest;
pub mod migrate;
pub mod query;
pub mod write;

pub use migrate::migrate;
