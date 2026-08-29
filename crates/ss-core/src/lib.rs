//! ss-core — the pure domain of StockScreen.
//!
//! Everything here is deterministic, side-effect-free logic:
//! financial metric definitions (plan.md §3.1), hard screen gates and the
//! sector-relative composite score (§3.4), and the per-sector metric
//! applicability matrix (§3.3).
//!
//! Hard rule (plan.md §5.1): this crate depends on nothing but `std`
//! (plus `serde` for domain-type serialization). No I/O, no DB, no network.
//! That keeps the screener math unit-testable forever.
//!
//! Modules land in M3 (plan.md §6, tasks 12–17). Nothing is implemented yet.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn scaffolding_compiles() {
        assert_eq!(super::VERSION, "0.1.0");
    }
}
