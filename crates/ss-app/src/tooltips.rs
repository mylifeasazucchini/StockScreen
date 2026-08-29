//! Tooltip content (plan.md §5.4) — plain-language investor education, loaded
//! from `config/tooltips.toml`. Pure data; improving the copy = editing TOML.

use std::collections::HashMap;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Tooltip {
    #[serde(default)]
    pub what: String,
    #[serde(default)]
    pub good: String,
    #[serde(default)]
    pub caveat: String,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Default, Clone)]
pub struct Tooltips {
    map: HashMap<String, Tooltip>,
}

impl Tooltips {
    pub fn from_toml(toml_str: &str) -> Result<Self, toml::de::Error> {
        let map: HashMap<String, Tooltip> = toml::from_str(toml_str)?;
        Ok(Self { map })
    }

    /// Look up a tooltip by metric/gate/flag id (e.g. "ev_ebit", "fscore").
    pub fn get(&self, id: &str) -> Option<&Tooltip> {
        self.map.get(id)
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Render a "?" affordance + tooltip if a tooltip exists for `id`.
    pub fn help_ui(&self, ui: &mut egui::Ui, id: &str) {
        if let Some(t) = self.get(id) {
            // Stable Id per metric so the hover tooltip survives relayout/resize.
            ui.push_id(("help", id), |ui| {
                ui.small_button("?").on_hover_text(format!(
                    "{}\n\nWhat good looks like: {}\n\nWhen it doesn't apply: {}\n\n{}",
                    t.what, t.good, t.caveat, t.source
                ));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_tooltips_file() {
        let t = Tooltips::from_toml(include_str!("../../../config/tooltips.toml")).unwrap();
        assert!(!t.is_empty());
        assert!(t.get("ev_ebit").unwrap().what.contains("EBIT"));
        assert!(t.get("fscore").unwrap().good.contains("5"));
        // every scoring metric + gate has an entry
        for id in [
            "ev_ebit",
            "ev_ebitda",
            "pe",
            "pb",
            "ps",
            "fcf_yield",
            "div_yield",
            "div_fcf_coverage",
            "earnings_yield",
            "roic",
            "roe",
            "gross_profitability",
            "ptbv",
            "fcf_consistency",
            "interest_coverage",
            "altman_z",
            "fscore",
            "rev_decline_years",
            "roic_median_5y",
            "margin_trend_slope",
            "score",
            "convergence",
        ] {
            assert!(t.get(id).is_some(), "missing tooltip for {id}");
        }
    }
}
