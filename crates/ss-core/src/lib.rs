//! ss-core — the pure domain of StockScreen.
//!
//! Everything here is deterministic, side-effect-free logic:
//! canonical domain types (`model`), financial metric definitions (plan.md §3.1),
//! hard screen gates and the sector-relative composite score (§3.4), and the
//! per-sector metric applicability matrix (§3.3).
//!
//! Hard rule (plan.md §5.1): this crate depends on nothing but `std` + `serde` +
//! `toml` (config deserialization). No network, no DB, no filesystem.

pub mod config;
pub mod metrics;
pub mod model;
pub mod screen;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn scaffolding_compiles() {
        assert_eq!(super::VERSION, "0.1.0");
    }
}
