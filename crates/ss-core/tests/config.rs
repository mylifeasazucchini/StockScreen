//! Config parsing tests — load the real TOML files and check the applicability
//! matrix resolves as the plan specifies (plan.md §3.3).

use ss_core::config::{load_metrics_config, load_preset, Applicability, Direction};

fn metrics() -> ss_core::config::MetricsConfig {
    load_metrics_config(include_str!("../../../config/metrics.toml")).unwrap()
}

#[test]
fn metrics_config_parses() {
    let cfg = metrics();
    assert_eq!(cfg.archetypes.len(), 5);
    assert_eq!(cfg.metrics.len(), 13);
    assert!(cfg.goodwill.exclude_pb_above_share > 0.0);
}

#[test]
fn archetype_mapping() {
    let cfg = metrics();
    assert_eq!(
        cfg.archetype_for_sector("Information Technology"),
        Some("tech")
    );
    assert_eq!(cfg.archetype_for_sector("Financials"), Some("financials"));
    assert_eq!(cfg.archetype_for_sector("Energy"), Some("cyclical"));
    assert_eq!(cfg.archetype_for_sector("Real Estate"), Some("real_estate"));
    assert_eq!(cfg.archetype_for_sector("Bogus"), None);
}

#[test]
fn applicability_matrix() {
    let cfg = metrics();
    // EV/EBIT applies to industrials, excluded for financials & REITs
    assert_eq!(
        cfg.applicability("cyclical", "ev_ebit"),
        Applicability::Apply
    );
    assert_eq!(
        cfg.applicability("financials", "ev_ebit"),
        Applicability::Excluded
    );
    assert_eq!(
        cfg.applicability("real_estate", "ev_ebit"),
        Applicability::Excluded
    );
    // P/B primary for financials/REITs, excluded for asset-light tech
    assert_eq!(
        cfg.applicability("financials", "pb"),
        Applicability::Primary
    );
    assert_eq!(cfg.applicability("tech", "pb"), Applicability::Excluded);
    // P/TBV primary only for financials/REITs
    assert_eq!(
        cfg.applicability("financials", "ptbv"),
        Applicability::Primary
    );
    assert_eq!(
        cfg.applicability("cyclical", "ptbv"),
        Applicability::Excluded
    );
    // Unknown metric → excluded
    assert_eq!(
        cfg.applicability("cyclical", "nope"),
        Applicability::Excluded
    );
}

#[test]
fn directions() {
    let cfg = metrics();
    assert_eq!(cfg.direction("ev_ebit"), Some(Direction::LowerIsBetter));
    assert_eq!(cfg.direction("fcf_yield"), Some(Direction::HigherIsBetter));
    assert_eq!(cfg.direction("nope"), None);
}

#[test]
fn usable_metrics_for_financials_excludes_ev_and_roic() {
    let cfg = metrics();
    let usable = cfg.usable_metrics("financials");
    assert!(!usable.contains(&"ev_ebit"));
    assert!(!usable.contains(&"roic"));
    assert!(!usable.contains(&"gross_profitability"));
    assert!(usable.contains(&"pb"));
    assert!(usable.contains(&"ptbv"));
    assert!(usable.contains(&"roe"));
}

#[test]
fn presets_parse() {
    let presets = [
        (
            "invest_and_forget_v1",
            include_str!("../../../config/screens/invest_and_forget_v1.toml"),
        ),
        (
            "classic_deep_value",
            include_str!("../../../config/screens/classic_deep_value.toml"),
        ),
        (
            "quality_compounder",
            include_str!("../../../config/screens/quality_compounder.toml"),
        ),
        (
            "dividend_income",
            include_str!("../../../config/screens/dividend_income.toml"),
        ),
    ];
    for (name, toml_str) in presets {
        let p = load_preset(toml_str).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!p.name.is_empty());
        assert!(!p.weights.is_empty());
    }
}

#[test]
fn flagship_gate_values() {
    let p = load_preset(include_str!(
        "../../../config/screens/invest_and_forget_v1.toml"
    ))
    .unwrap();
    let g = &p.gates;
    assert_eq!(g.fcf_consistency, Some(0.7));
    assert_eq!(g.fscore_min, Some(5.0));
    assert_eq!(g.altman_z_min, Some(1.1));
    assert_eq!(
        g.dividend_mode,
        Some(ss_core::config::DividendMode::CutsOnly)
    );
    assert_eq!(p.peer.min_peers, 8);
    // weights sum to 1.0
    let sum: f64 = p.weights.values().sum();
    assert!((sum - 1.0).abs() < 1e-9, "weights sum {sum}");
}
