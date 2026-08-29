# StockScreen

A local-first, deep-value stock screener for "invest and forget" quality-value companies. Rust workspace + SQLite warehouse + egui desktop GUI. Zero-budget data: SEC EDGAR (fundamentals), Yahoo Finance (prices), Frankfurter/ECB (FX). No API keys, no paid feeds, no data leaving your machine.

> **This is a research/education tool, not investment advice.** The screen is a starting point for your own reading, not a buy list. Metrics are computed from as-filed public data which can be restated, incomplete, or wrong; sector percentile ranking is a heuristic, not a valuation. Do your own diligence; nothing here is a recommendation to buy or sell anything.

## What it does

1. Ingests fundamentals (~15+ years of 10-K history per company) for a universe (currently S&P 500, 341 tickers) from SEC EDGAR, plus daily prices from Yahoo.
2. Computes 20 metrics per company — value (EV/EBIT, FCF yield, P/B, earnings yield…), quality (ROIC, F-Score, Altman Z″, margin trend, FCF consistency…), and dividend discipline.
3. Scores each metric as a **percentile within the company's GICS sector** — not against absolute thresholds — then combines into a composite per preset.
4. Runs **four presets at once** with a convergence view (how many presets a company passes):
   - **Invest & Forget** (flagship: quality gates + value + `cuts_only` dividend discipline)
   - **Classic Deep Value** (Graham-style cheapness)
   - **Quality Compounder** (ROIC/margin-trend emphasis)
   - **Dividend Income** (yield + payout ≤ 80% of FCF)
5. Hard quality gates on the flagship preset (FCF consistency ≥ 0.7, F-Score ≥ 5, Altman Z″ ≥ 1.1, interest coverage ≥ 3, market-cap floor $200m) — all adjustable in TOML.
6. Every metric, gate, and flag carries a **"?" tooltip** (what it is / what good looks like / when it doesn't apply / source) — the app is its own investing glossary.

Banks and REITs are included with **limited metric support** (marked in the UI): EV/EBIT is excluded for financials, P/B for asset-light tech, etc. — see the applicability matrix in `config/metrics.toml`.

## Layout

```
crates/
  ss-core   — pure domain (no I/O): metric engine, config, screen pipeline
  ss-data   — providers: EDGAR companyfacts normalizer, Yahoo prices, Frankfurter FX
  ss-db     — SQLite warehouse: migrations, ingest library, health report, queries, CLIs
  ss-app    — egui GUI (rail → summary → results table → detail panel)
config/     — all thresholds/gates/weights as TOML; tooltips as data
```

## Build & run

```bash
# requirements: rust toolchain (rustup), sqlite (bundled via rusqlite)
cargo build --release

# 1) one-time ingest (S&P 500; ~20 min, resumable, polite to EDGAR)
cargo run -p ss-db --bin ingest -- --db data/us.sqlite --universe config/universes/sp500.tsv

# 2) optional sector enrichment (GICS mapping)
cargo run -p ss-db --bin screen -- --db data/us.sqlite --config config --sectors config/universes/sp500_sectors.tsv

# 3) GUI
cargo run -p ss-app -- --db data/us.sqlite --config config
```

Inside the app: pick sector + presets in the left rail → **Start Screener** (instant, offline — screening never touches the network). Click a row for the detail panel (metric percentiles vs sector, gate checklist, tooltips). **Refresh data** (bottom left) re-runs the ingest in the background with live progress and cancellation.

## Testing

```bash
./scripts/ci.sh   # fmt --check + clippy -D warnings + cargo test --workspace
```

40 tests: hand-computed metric golden tests, F-Score/Z″ vs published worked examples, EDGAR normalization fixtures, ingest library (progress/cancel/resume), health report, end-to-end DB→screen, GUI backend.

## Key formulas (plain language + arithmetic)

- **FCF yield** = free cash flow ÷ market cap. "For every $100 of company, how many dollars of spendable cash did it produce?"
- **EV/EBIT** = (market cap + debt − cash) ÷ operating profit. A cheaper multiple means you pay less per dollar of operating profit.
- **ROIC** = NOPAT ÷ invested capital. How efficiently the business turns capital into profit. Sector-relative, because a supermarket and a software firm carry naturally different capital needs.
- **Piotroski F-Score** (0–9) counts nine yes/no health signals across profitability, leverage, and operating efficiency. ≥ 7 is strong, ≤ 3 is weak.
- **Altman Z″** (manufacturing-removed variant) combines profitability, leverage, and liquidity into a bankruptcy-risk score. Above ~2.6 is safe-ish, below ~1.1 is distress territory.
- **FCF consistency** = fraction of the last 10 years with positive free cash flow.
- **Percentile scoring**: each metric is ranked within the company's GICS **sector** (0 = worst in sector, 100 = best), then weighted per preset into a 0–100 composite.

Full metric definitions, applicability rules, and thresholds: `config/metrics.toml`, `config/screens/*.toml`, `plan.md` §3. Tooltip copy: `config/tooltips.toml`.

## Data sources & attribution

| Source | Use | Notes |
|---|---|---|
| SEC EDGAR (`data.sec.gov`) | Annual fundamentals (XBRL companyfacts) | Free, keyless. As-filed data, incl. restated history. SEC requires a descriptive User-Agent. |
| Yahoo Finance (unofficial chart API) | Daily prices | ~15-min delayed; unofficial endpoint — isolated behind a provider trait so it can be swapped. |
| Frankfurter (ECB) | FX rates | For Nordic currencies in the v2 region work. |

"Refresh data" never runs automatically — you decide when to hit EDGAR/Yahoo.

## Roadmap

- **Now (M6)** — USA-only app: full ingest QA, error surfaces, README (this file).
- **Next (M7)** — Nordics (FI/NO/SE/DK) via ESEF iXBRL filings + Nasdaq Nordic symbols + Yahoo prices.
- **v2 backlog (M8)** — Windows build, watchlist, liquidity filter, backtesting, GUI screen editor, theme overlays.

See `HANDOVER.md` for the full session history and architecture notes.

## License / status

Personal research tool. Data belongs to its sources (SEC public records; Yahoo ToS applies to its unofficial API — use politely).