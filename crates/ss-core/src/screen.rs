//! The full screen pipeline: gates → sector-relative percentiles → composite
//! score → ranked results (plan.md §3.4, §3.6).
//!
//! Pure and deterministic: no I/O. `run_screen` takes parsed config + company
//! snapshots and returns ranked `ScreenResult`s.

use std::collections::HashMap;

use crate::config::{Applicability, Direction, DividendMode, Gates, MetricsConfig, ScreenPreset};
use crate::metrics::{self, Ctx};
use crate::model::FundamentalsAnnual;

/// A company to be screened: identity, sector, full fundamentals history, and
/// current price.
#[derive(Debug, Clone)]
pub struct CompanySnapshot {
    pub ticker: String,
    pub name: String,
    pub gics_sector: String,
    /// Peer-group key for percentile ranking (industry group, or sector as
    /// fallback — plan.md C2).
    pub peer_key: String,
    pub fundamentals: Vec<FundamentalsAnnual>,
    pub price: f64,
}

/// Why a gate failed.
#[derive(Debug, Clone, PartialEq)]
pub struct GateFailure {
    pub gate: String,
    pub reason: String,
}

/// A metric's value and its sector-relative percentile.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricPercentile {
    pub metric: String,
    pub value: Option<f64>,
    /// 0–100 within the peer group; `None` if not computable/excluded.
    pub percentile: Option<f64>,
    pub applied: bool,
    pub excluded_reason: Option<String>,
}

/// One company's screen outcome.
#[derive(Debug, Clone)]
pub struct ScreenResult {
    pub ticker: String,
    pub gics_sector: String,
    pub archetype: String,
    pub passed: bool,
    pub failed_gates: Vec<GateFailure>,
    /// 0–100 composite score (renormalized over applicable metrics).
    pub score: f64,
    pub metric_percentiles: Vec<MetricPercentile>,
    /// Gate-only metrics (F-Score, Z'', interest coverage, …) — not part of the
    /// composite, but surfaced so the UI can show them.
    pub gate_metrics: Vec<(String, Option<f64>)>,
}

/// Metrics computed for gate evaluation only (not in `config/metrics.toml`,
/// which holds the 13 *scoring* metrics). plan.md §3.1.
const GATE_METRICS: &[&str] = &[
    "fcf_consistency",
    "interest_coverage",
    "altman_z",
    "fscore",
    "rev_decline_years",
    "roic_median_5y",
    "margin_trend_slope",
];

/// Run one preset over a set of companies, returning results sorted by score
/// (descending), passing companies first.
pub fn run_screen(
    cfg: &MetricsConfig,
    preset: &ScreenPreset,
    companies: &[CompanySnapshot],
) -> Vec<ScreenResult> {
    // 1. Compute every metric for every company (value only, pre-applicability).
    let mut computed: Vec<HashMap<String, Option<f64>>> = Vec::with_capacity(companies.len());
    let mut archetypes: Vec<String> = Vec::with_capacity(companies.len());
    for c in companies {
        let latest = match c.fundamentals.last() {
            Some(f) => f,
            None => {
                computed.push(HashMap::new());
                archetypes.push(String::new());
                continue;
            }
        };
        let ctx = Ctx {
            latest,
            history: &c.fundamentals,
            price: c.price,
        };
        let mut vals = HashMap::new();
        for m in &cfg.metrics {
            vals.insert(m.id.clone(), metrics::compute(&m.id, &ctx).value);
        }
        for &m in GATE_METRICS {
            vals.insert(m.to_string(), metrics::compute(m, &ctx).value);
        }
        computed.push(vals);
        archetypes.push(
            cfg.archetype_for_sector(&c.gics_sector)
                .unwrap_or("cyclical")
                .to_string(),
        );
    }

    // 2. Group companies by peer_key for percentile computation.
    let peer_groups: Vec<String> = companies.iter().map(|c| c.peer_key.clone()).collect();
    let group_ids: Vec<usize> = {
        let mut uniq: Vec<String> = Vec::new();
        let mut ids = Vec::with_capacity(companies.len());
        for g in &peer_groups {
            if let Some(pos) = uniq.iter().position(|u| u == g) {
                ids.push(pos);
            } else {
                uniq.push(g.clone());
                ids.push(uniq.len() - 1);
            }
        }
        ids
    };

    // 3. Per (group, metric) percentile ranks.
    let mut results = Vec::with_capacity(companies.len());
    for (i, c) in companies.iter().enumerate() {
        let archetype = archetypes[i].clone();
        let vals = &computed[i];
        let mut percentiles: Vec<MetricPercentile> = Vec::new();

        for m in &cfg.metrics {
            let applicable = match cfg.applicability(&archetype, &m.id) {
                Applicability::Excluded => {
                    // Excluded at the matrix level.
                    percentiles.push(MetricPercentile {
                        metric: m.id.clone(),
                        value: vals.get(&m.id).copied().flatten(),
                        percentile: None,
                        applied: false,
                        excluded_reason: Some(format!("excluded for {archetype}")),
                    });
                    continue;
                }
                _ => true,
            };

            // Goodwill auto-exclusion: P/B when goodwill > 40% of assets.
            let goodwill_excluded = m.id == "pb" && goodwill_heavy(c);
            if !applicable || goodwill_excluded {
                percentiles.push(MetricPercentile {
                    metric: m.id.clone(),
                    value: vals.get(&m.id).copied().flatten(),
                    percentile: None,
                    applied: false,
                    excluded_reason: if goodwill_excluded {
                        Some("goodwill > 40% of assets".to_string())
                    } else {
                        Some("not applicable".to_string())
                    },
                });
                continue;
            }

            // Percentile within this company's peer group.
            let higher_is_better = m.direction == Direction::HigherIsBetter;
            let group: Vec<f64> = (0..companies.len())
                .filter(|&j| group_ids[j] == group_ids[i])
                .filter_map(|j| {
                    if j == i {
                        return None; // exclude self from peer comparison
                    }
                    computed[j].get(&m.id).copied().flatten()
                })
                .collect();
            let value = vals.get(&m.id).copied().flatten();
            let percentile = value
                .and_then(|v| percentile_rank(v, &group, higher_is_better))
                .map(|p| p * 100.0);

            percentiles.push(MetricPercentile {
                metric: m.id.clone(),
                value,
                percentile,
                applied: true,
                excluded_reason: None,
            });
        }

        // 4. Gates.
        let failed_gates = evaluate_gates(&preset.gates, &archetype, c, vals);

        // 5. Composite score (renormalize weights over metrics with a percentile).
        let pct_map: HashMap<&str, f64> = percentiles
            .iter()
            .filter_map(|p| p.percentile.map(|v| (p.metric.as_str(), v)))
            .collect();
        let score = composite_score(&pct_map, &preset.weights);

        results.push(ScreenResult {
            ticker: c.ticker.clone(),
            gics_sector: c.gics_sector.clone(),
            archetype,
            passed: failed_gates.is_empty(),
            failed_gates,
            score,
            metric_percentiles: percentiles,
            gate_metrics: GATE_METRICS
                .iter()
                .map(|&m| (m.to_string(), vals.get(m).copied().flatten()))
                .collect(),
        });
    }

    // Sort: passing first, then by score desc, then ticker.
    results.sort_by(|a, b| {
        b.passed
            .cmp(&a.passed)
            .then(b.score.partial_cmp(&a.score).unwrap())
            .then(a.ticker.cmp(&b.ticker))
    });
    results
}

fn goodwill_heavy(c: &CompanySnapshot) -> bool {
    match c.fundamentals.last() {
        Some(f) => match (f.goodwill_intangibles, f.total_assets) {
            (Some(g), Some(ta)) if ta > 0.0 => g / ta > 0.40,
            _ => false,
        },
        None => false,
    }
}

/// Percentile rank of `v` among `peers` (0 = worst, 1 = best).
fn percentile_rank(v: f64, peers: &[f64], higher_is_better: bool) -> Option<f64> {
    if peers.is_empty() {
        return None; // no peers -> can't rank
    }
    let worse = peers
        .iter()
        .filter(|&&x| if higher_is_better { x < v } else { x > v })
        .count();
    Some(worse as f64 / peers.len() as f64)
}

fn composite_score(percentiles: &HashMap<&str, f64>, weights: &HashMap<String, f64>) -> f64 {
    let mut total_w = 0.0;
    let mut total = 0.0;
    for (m, w) in weights {
        if let Some(p) = percentiles.get(m.as_str()) {
            total += w * p;
            total_w += w;
        }
    }
    if total_w == 0.0 {
        0.0
    } else {
        total / total_w
    }
}

fn evaluate_gates(
    gates: &Gates,
    archetype: &str,
    c: &CompanySnapshot,
    vals: &HashMap<String, Option<f64>>,
) -> Vec<GateFailure> {
    let mut failures = Vec::new();
    let latest = c.fundamentals.last();
    let val = |m: &str| vals.get(m).copied().flatten();

    // History length
    if let Some(min_years) = gates.min_history_years {
        if c.fundamentals.len() < min_years as usize {
            failures.push(GateFailure {
                gate: "min_history_years".into(),
                reason: format!("{} < {min_years} fiscal years", c.fundamentals.len()),
            });
        }
    }
    // FCF consistency
    if let Some(t) = gates.fcf_consistency {
        match val("fcf_consistency") {
            Some(v) if v < t => failures.push(GateFailure {
                gate: "fcf_consistency".into(),
                reason: format!("{:.2} < {t}", v),
            }),
            None => failures.push(GateFailure {
                gate: "fcf_consistency".into(),
                reason: "insufficient data".into(),
            }),
            _ => {}
        }
    }
    // Interest coverage (skip for financials)
    if archetype != "financials" {
        if let Some(t) = gates.interest_coverage_min {
            match val("interest_coverage") {
                Some(v) if v < t => failures.push(GateFailure {
                    gate: "interest_coverage".into(),
                    reason: format!("{:.1} < {t}", v),
                }),
                None => failures.push(GateFailure {
                    gate: "interest_coverage".into(),
                    reason: "insufficient data (no interest expense)".into(),
                }),
                _ => {}
            }
        }
    }
    // Altman Z''
    if let Some(t) = gates.altman_z_min {
        match val("altman_z") {
            Some(v) if v < t => failures.push(GateFailure {
                gate: "altman_z".into(),
                reason: format!("{:.2} < {t}", v),
            }),
            None => failures.push(GateFailure {
                gate: "altman_z".into(),
                reason: "insufficient data".into(),
            }),
            _ => {}
        }
    }
    // Piotroski F-Score
    if let Some(t) = gates.fscore_min {
        match val("fscore") {
            Some(v) if v < t => failures.push(GateFailure {
                gate: "fscore".into(),
                reason: format!("{:.0} < {t}", v),
            }),
            None => failures.push(GateFailure {
                gate: "fscore".into(),
                reason: "insufficient data".into(),
            }),
            _ => {}
        }
    }
    // Market cap floor
    if let Some(floor) = gates.market_cap_floor_usd {
        let mcap = latest
            .and_then(|f| f.shares_diluted)
            .map(|s| s * c.price)
            .unwrap_or(0.0);
        if mcap < floor {
            failures.push(GateFailure {
                gate: "market_cap_floor".into(),
                reason: format!("${:.0}m < ${:.0}m", mcap / 1e6, floor / 1e6),
            });
        }
    }
    // Revenue decline years
    if let Some(max) = gates.rev_decline_years_max {
        if let Some(v) = val("rev_decline_years") {
            if v > max {
                failures.push(GateFailure {
                    gate: "rev_decline_years".into(),
                    reason: format!("{:.0} > {max}", v),
                });
            }
        }
    }
    // ROIC median (quality compounder preset)
    if let Some(t) = gates.roic_median_min {
        match val("roic_median_5y") {
            Some(v) if v < t => failures.push(GateFailure {
                gate: "roic_median".into(),
                reason: format!("{:.3} < {t}", v),
            }),
            None => failures.push(GateFailure {
                gate: "roic_median".into(),
                reason: "insufficient data".into(),
            }),
            _ => {}
        }
    }
    // Margin trend slope
    if let Some(t) = gates.margin_trend_slope_min {
        match val("margin_trend_slope") {
            Some(v) if v < t => failures.push(GateFailure {
                gate: "margin_trend_slope".into(),
                reason: format!("{:.5} < {t}", v),
            }),
            None => failures.push(GateFailure {
                gate: "margin_trend_slope".into(),
                reason: "insufficient data".into(),
            }),
            _ => {}
        }
    }
    // Payout ceiling
    if let Some(max) = gates.payout_max {
        if let Some(v) = val("div_fcf_coverage") {
            if v > max {
                failures.push(GateFailure {
                    gate: "payout_max".into(),
                    reason: format!("{:.2} > {max}", v),
                });
            }
        }
    }
    // Dividend discipline
    if let Some(mode) = gates.dividend_mode {
        if let Some(f) = dividend_failure(mode, &c.fundamentals) {
            failures.push(f);
        }
    }

    failures
}

fn dividend_failure(mode: DividendMode, history: &[FundamentalsAnnual]) -> Option<GateFailure> {
    let divs: Vec<(i32, f64)> = history
        .iter()
        .filter_map(|f| f.dividends_paid.map(|d| (f.fiscal_year, d)))
        .collect();
    match mode {
        DividendMode::Off => None,
        DividendMode::CutsOnly => {
            let cut = divs.windows(2).any(|w| w[0].1 > 0.0 && w[1].1 < w[0].1);
            if cut {
                Some(GateFailure {
                    gate: "dividend".into(),
                    reason: "dividend cut".into(),
                })
            } else {
                None
            }
        }
        DividendMode::StrictContinuity => {
            let broken = divs.is_empty()
                || divs.iter().any(|&(_, d)| d <= 0.0)
                || divs.windows(2).any(|w| w[1].1 < w[0].1);
            if broken {
                Some(GateFailure {
                    gate: "dividend".into(),
                    reason: "dividend not continuous".into(),
                })
            } else {
                None
            }
        }
    }
}
