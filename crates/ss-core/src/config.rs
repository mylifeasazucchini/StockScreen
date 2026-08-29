//! Screen configuration: the metric library (applicability matrix) and screen
//! presets, parsed from TOML. plan.md §3.3, §3.6.
//!
//! ss-core parses config from *strings* (callers read files) so the scoring
//! logic stays I/O-free.

use std::collections::HashMap;

use serde::Deserialize;

/// Metric scoring direction — drives percentile ranking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    LowerIsBetter,
    HigherIsBetter,
}

/// Per-archetype applicability of a metric (plan.md §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Applicability {
    Primary,
    Apply,
    Secondary,
    Excluded,
}

/// Dividend gate mode (plan.md §3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DividendMode {
    CutsOnly,
    StrictContinuity,
    Off,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GoodwillConfig {
    /// Above this share of total assets, P/B is auto-excluded per company.
    pub exclude_pb_above_share: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MetricDef {
    pub id: String,
    pub name: String,
    pub direction: Direction,
    pub formula: String,
    /// archetype name → applicability status.
    pub applicability: HashMap<String, Applicability>,
    #[serde(default)]
    pub flag: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MetricsConfig {
    /// archetype name → list of GICS sectors that map to it.
    pub archetypes: HashMap<String, Vec<String>>,
    #[serde(rename = "metric")]
    pub metrics: Vec<MetricDef>,
    pub weights: HashMap<String, f64>,
    pub goodwill: GoodwillConfig,
}

impl MetricsConfig {
    /// Which archetype a GICS sector belongs to.
    pub fn archetype_for_sector(&self, sector: &str) -> Option<&str> {
        self.archetypes
            .iter()
            .find(|(_, sectors)| sectors.iter().any(|s| s == sector))
            .map(|(name, _)| name.as_str())
    }

    /// Applicability of a metric for an archetype (defaults to Excluded).
    pub fn applicability(&self, archetype: &str, metric_id: &str) -> Applicability {
        self.metrics
            .iter()
            .find(|m| m.id == metric_id)
            .and_then(|m| m.applicability.get(archetype).copied())
            .unwrap_or(Applicability::Excluded)
    }

    pub fn direction(&self, metric_id: &str) -> Option<Direction> {
        self.metrics
            .iter()
            .find(|m| m.id == metric_id)
            .map(|m| m.direction)
    }

    /// Metric ids whose applicability is `apply` or `primary` (i.e. usable).
    pub fn usable_metrics(&self, archetype: &str) -> Vec<&str> {
        self.metrics
            .iter()
            .filter(|m| {
                matches!(
                    self.applicability(archetype, &m.id),
                    Applicability::Apply | Applicability::Primary | Applicability::Secondary
                )
            })
            .map(|m| m.id.as_str())
            .collect()
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct Gates {
    pub fcf_consistency: Option<f64>,
    pub min_history_years: Option<i32>,
    pub interest_coverage_min: Option<f64>,
    pub altman_z_min: Option<f64>,
    pub altman_z_safe: Option<f64>,
    pub fscore_min: Option<f64>,
    pub market_cap_floor_usd: Option<f64>,
    pub rev_decline_years_max: Option<f64>,
    pub dividend_mode: Option<DividendMode>,
    pub roic_median_min: Option<f64>,
    pub margin_trend_slope_min: Option<f64>,
    pub payout_max: Option<f64>,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct PeerConfig {
    pub min_peers: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScreenPreset {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub gates: Gates,
    pub weights: HashMap<String, f64>,
    #[serde(default)]
    pub peer: PeerConfig,
}

pub fn load_metrics_config(toml_str: &str) -> Result<MetricsConfig, toml::de::Error> {
    toml::from_str(toml_str)
}

pub fn load_preset(toml_str: &str) -> Result<ScreenPreset, toml::de::Error> {
    toml::from_str(toml_str)
}
