# QA Pass — US Screen (M6 task 26, 2026-08-29)

**Method:** full warehouse (341/341 companies, prices current to 2026-08-27), all four presets, then a hand-picked separation test: do names a value investor would *want* to find appear, and do classic value-trap candidates get excluded from the flagship?

**Environment:** S&P 500 universe (341 tickers after the XOM CIK-succession fix), GICS sector enrichment applied, FY2025 filings where available.

## Pass counts (selectivity)

| Preset | Passed / 341 | Selectivity role |
|---|---|---|
| invest_and_forget_v1 (flagship) | **25** (7.3%) | hard quality gates + value — the strictest |
| classic_deep_value | 153 (44.9%) | pure cheapness — deliberately loose, value-trap-prone by design |
| quality_compounder | 32 (9.4%) | quality gates, less value emphasis |
| dividend_income | 122 (35.8%) | yield + payout discipline |

The flagship's hard gates (FCF consistency ≥ 0.7, F-Score ≥ 5, Altman Z″ ≥ 1.1, interest coverage ≥ 3) cut the universe to 7.3% — appropriately strict for an "invest and forget" list. The convergence view (multiple presets at once) is where the "best of the best" live.

## Separation test

Cohorts chosen by hand (these are *test probes*, not recommendations):

**Quality-value cohort** (names commonly cited as quality-at-reasonable-price):
| Ticker | Flagship | DeepValue | QualityComp | DivIncome |
|---|---|---|---|---|
| ACN | 87 ✓ | 96 ✓ | — | 94 ✓ |
| CMI | 57 ✓ | — | 63 ✓ | — |
| KO | 29 ✓ | — | 58 ✓ | — |
| GWW | — | — | 76 ✓ | — |
| MSI | — | — | 67 ✓ | — |
| BSX | — | — | 67 ✓ | — |
| ROK | — | — | 58 ✓ | — |

**Value-trap cohort** (deteriorating fundamentals, dividend cuts, or secular decline):
| Ticker | Flagship | DeepValue | QualityComp | DivIncome |
|---|---|---|---|---|
| INTC | — | — | — | — |
| CVS | — | — | — | — |
| GM | — | — | — | — |
| F | — | — | — | — |
| VZ | — | 89 ✓ | — | — |
| IBM | — | — | — | 81 ✓ |
| MO | — | — | 81 ✓ | 93 ✓ |

**Verdict: the flagship screen separates well.** Every trap probe is excluded from the flagship. The quality cohort appears where expected (ACN passes 3/4 presets; the others surface in the quality preset).

**Honest caveats (findings, not bugs):**
1. **VZ passes classic_deep_value (89).** Correct behavior — that preset is *deliberately* pure Graham-style cheapness with no quality gates. It's the value-trap-prone screen by design; the plan's answer is the flagship + convergence view, not changing this preset.
2. **MO and IBM pass dividend_income / quality_compounder.** MO's F-Score/FCF are currently fine even though revenue is secularly declining — the screen measures financial health, not business-model durability. This is the known limit of quantitative screens and belongs in README guidance ("a starting point, not a buy list").
3. **KO passes the flagship at 29 (rank ~14/25).** It passes the gates but scores low on value (expensive vs sector) — percentile composites working as intended.

## Data coverage verified

- 341/341 companies with fundamentals (0 missing).
- 341/341 with prices; latest price date 2026-08-27 (2 days old at QA time).
- XOM fixed: successor CIK 2115436 (no history) → historical CIK 34088; now 20 years of fundamentals, FY2006–FY2025.

## Reproduce

```bash
cargo run -p ss-db --bin screen -- --db data/us.sqlite --config config --sectors config/universes/sp500_sectors.tsv
```

**Not investment advice.** The cohorts above are QA probes for testing discriminative power, not endorsements or condemnations of any company.