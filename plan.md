# StockScreen — Deep Value Screener (plan.md)

**Goal:** A local-first, Rust-based desktop app that screens USA + Nordics (FI/NO/SE/DK) for deep-value, "invest and forget" quality-value stocks — multi-metric, sector-relative, with 3–10 year consistency checks — and shows each passing company's metric profile against its sector.

**Status:** Plan only. No code written. Repo is currently empty.
**Budget constraint (user, 2026-08-29):** ≤ $5–10/month. Prefer free. Willing to drop countries if it keeps it free.

---

## 0. TL;DR decisions (recommended)

| Decision | Choice | Why |
|---|---|---|
| Language | Rust, Cargo workspace | Your requirement |
| GUI | **egui/eframe** (v1) | Single static binary, no webview deps, immediate-mode is great for data-dense tables, Windows port in v2 is nearly free |
| Storage | SQLite (single file) + raw provider JSON retained | Simple, portable, queryable; JSON payload kept so metrics can be re-derived without re-fetching |
| Data | **Zero/low budget:** SEC EDGAR company-facts XBRL (free, verified live 2026-08-29) for all US fundamentals; **Nasdaq Nordic's own endpoints + ESEF XBRL filings** (free) for Nordics — confirmed feasible but heavier engineering, scope-dropped in v1 if spike fails; Yahoo Finance chart API (free, keyless, verified live for NESTE.HE) for price history all venues. Paid vendor (EODHD ~$100/mo) documented as the "later upgrade" path, not the plan | Your budget call |
| Sector taxonomy | GICS sector + industry group (hand-maintained mapping file for Nordics; EDGAR SIC→GICS for US) | No free vendor hands you clean GICS for all 5 venues — see C1, C9 |
| Scoring | Percentile ranks **within sector peer set**, weighted composite + hard quality gates; **four screen presets run together** with a convergence view | Handles "metric X doesn't apply cleanly / sector trends differ" natively — see §3; multiple angles = best-of-the-best signal, see §3.6 |
| Refresh model | Local warehouse refreshed on demand/background; **screening always runs locally** | Clicking "Start Screener" never triggers live API calls and a 30s wait. See C3 |

---

## 1. Corrections & drawbacks — read before anything else

**C1. "AI" is not a sector — you need a real taxonomy.**
Standard taxonomies (GICS, ICB) have sectors like Information Technology, Health Care, Consumer Staples. "AI" is a *theme* spread across semis, software, industrials, and no free data source gives clean per-company "AI" membership. Plan: GICS sector + industry group, with a **hand-curated mapping file** (`config/sector_map.toml`, ~2–3 days of one-off work to cover ~1,500 Nordic + ~4,000 US liquid names — LLM-assisted bulk mapping + manual spot-check, stored in-repo). Theme overlays ("AI") remain a v2 idea.

**C2. Sector-relative comparison has a sample-size problem in the Nordics.**
"Helsinki, Industrials" might be 6 companies; a percentile vs. 5 peers is noisy. Fix: the peer set is the **same GICS industry group pooled across all currently selected markets** (e.g. Industrials across FI+NO+SE+DK+US ≈ hundreds of companies), with a minimum-peer threshold (default 8). Below threshold, fall back to sector-level, then flag "thin peer set". This forces **FX normalization** (SEK/NOK/DKK/EUR vs USD) and **IFRS vs US-GAAP line-item differences** — both handled in the normalization layer (§4.2/§5.2), but real work, not free.

**C3. "Press Start Screener → app pulls latest numbers" — don't pull on click.**
Pulling 3–10y fundamentals for a whole sector per click means dozens of API calls, rate limits, long waits, and re-hitting free endpoints needlessly. Correct model: a **local warehouse** (SQLite) refreshed in the background or on an explicit "Refresh data" action; "Start Screener" runs the screen against the warehouse in milliseconds and shows a "data is N days old" staleness chip. Also makes the app work offline.

**C4. Deep value ≠ invest-and-forget without quality gates — the value-trap problem.**
Pure cheapness (low P/E, low P/B) systematically surfaces companies that are cheap because they're dying. Since your motto is buy-and-hold, the screener must be **cheapness AND quality AND consistency**: hard gates (positive FCF in ≥7 of last 10y, interest coverage, Altman Z'' floor, Piotroski F-Score floor) before any "cheapness points" are counted. This is the core of §3.4.

**C5. Financials (banks, insurers, REITs) break the standard metric set.**
EV/EBIT, ROIC, Debt/EBITDA are meaningless for banks; REITs need P/FFO. Plan handles this with a **per-sector metric applicability matrix** (§3.3). **Resolved (user): banks/REITs are IN for v1 as "limited support"** (P/E + P/TBV primary, P/B secondary, ROE stability, dividend gates still apply) — they screen with a reduced metric set and are visibly marked "limited metric support" in results.

**C6→C6′ (budget version). The data problem is now an engineering problem, not a money problem.**
With ≤$10/mo: paid vendors (EODHD, FMP) are out. The zero-budget stack is:
- **US fundamentals:** SEC EDGAR company-facts XBRL API — free, no API key, full statement history for ~8,000+ filers. **Verified live 2026-08-29** (AAPL companyfacts = 3.7MB of every XBRL fact since ~2009, direct from 10-K filings — this is better data than most paid vendors' restated histories). Requires a User-Agent header with contact email and ~10 req/s politeness limit. This is the anchor of the plan.
- **Nordic fundamentals:** no free key-based API exists. Two viable free routes:
  (a) **Nasdaq Nordic's own public endpoints** — the site's data is served from JSON/XHR endpoints (reverse-engineered by community tools e.g. `nasdaqnordic_query`), covering FI/SE/NO/DK company lists + price history. Verified reachable 2026-08-29 (serves HTML/JSON for company-view; specific data endpoints need browser-devtools inspection at M1 time — they exist but their shape isn't documented). Provides company lists and prices; **not full multi-year financial statements** — fundamentals would still come from (b).
  (b) **ESEF Inline XBRL filings** at filings.xbrl.org (free repository, EU-mandated) — every EU-regulated issuer files machine-readable annual reports since FY2021. This gives true IFRS statements, but each filing is an iXBRL document you must parse and normalize yourself (the `xbrl-filings-api` Python package demonstrates the route; there are ~3,400 filings indexed, Nordic issuers included). This is the real v1 engineering cost for Nordics: ~1–2 weeks of parser work, not a $100/mo bill.
- **Prices (all venues):** Yahoo Finance chart API — free, keyless, **verified live 2026-08-29** for HEL ticker NESTE.HE (251 daily closes returned). Used for market caps (shares × price) and FX-normalized valuation metrics. Unofficial — plan treats it as "works today, wrap it behind a provider trait so it's swappable".
- **Rejected as dead:** Stooq (now behind a JS proof-of-work wall — verified 2026-08-29). **Rejected as too-limited:** Alpha Vantage (25 req/day — one sector ingest would take a week; only usable as a US fallback if EDGAR ever breaks), Twelve Data free tier (800 credits/day but Nordic fundamentals unclear at free tier — not load-bearing).

**C7. Survivorship & restatement bias.**
Vendor-free data is (a) for companies that still exist — dead delisted value stocks are invisible; (b) for EDGAR, *point-in-time as-filed* — actually better than paid vendors here. EDGAR frames API gives you as-originally-filed numbers. Fine for a going-forward screener; still not a backtester (delisted Nordics are simply absent from ESEF coverage).

**C8. Nordic small caps are illiquid.**
Screen will surface tiny hard-to-trade names. Configurable min market-cap filter, defaulting sensibly (e.g. €200m); v2 adds min average daily value traded.

**C9 (new). Free data ≠ free lunch — honest cost is engineering time.**
You're trading ~$100/mo for roughly +1–2 weeks of parser/normalization work concentrated in M2 (ESEF iXBRL parsing, Nasdaq Nordic endpoint reverse-engineering, GICS mapping). That's the right trade if you enjoy the build; it's the wrong trade if you'd rather ship the screener next month. Plan is structured so US-only works end-to-end first (M1–M6), and Nordic ingestion slots in at M7 without rearchitecting anything — the provider trait is the seam.

Also: this app screens; it is not investment advice, and scraping/redistributing data outside your machine has ToS implications — keep it personal.

---

## 2. What the app does (v1 scope)

1. User opens app → picks **region** (USA / Nordics / both) → picks **sector** (GICS, with industry-group refine) → presses **Start Screener**.
2. App runs **every enabled screen preset** (default: all four — see §3.6) over the local warehouse: hard gates → sector-relative composite value score → ranked list with a convergence column showing how many presets each company passed.
3. List: ticker, name, country, convergence (e.g. 3/4), composite score (per selected preset), headline metrics (EV/EBIT, FCF yield, ROIC, F-Score…), each colored vs. sector median, staleness chip, pass/fail gate summary.
4. Click row → **detail view**: 10-year sparklines (revenue, FCF, ROIC, debt), each metric as stock vs. sector median, which gates lit, which metrics were excluded for this sector and why, data-quality flags.
5. Back → list; pick another company. Changing region/sector re-runs locally.
6. "Refresh data" button + optional background refresh (politeness-limited).

**v1 region phasing (budget-driven):** USA ships first (cleanest free data). Nordics are M7. UI lets you toggle either region; the Nordic toggle shows "data not yet ingested" until M7 lands.

Out of scope v1: portfolio tracking, backtesting, alerts, Windows (v2), themes like "AI" (v2), portfolio watchlist.

---

## 3. Metric engine spec (the heart of the app)

### 3.1 Metric library (canonical, computed from normalized fundamentals + price)

All metrics computed per fiscal year from warehouse; "current" = latest completed FY unless noted.

**Valuation (need price):**
- `EV/EBIT`, `EV/EBITDA` — EV = market cap + total debt − cash (& ST investments where reported)
- `P/E (trailing FY)`, `P/B`, `P/S`
- `FCF yield` = FCF / market cap (FCF = OCF − capex)
- `Dividend yield`; `Dividend/FCF coverage`
- `Earnings yield (Greenblatt)` = EBIT/EV

**Quality / returns:**
- `ROIC` = NOPAT (EBIT × (1 − eff. tax rate)) / invested capital
- `ROE` (negative-equity guard → N/A)
- `Gross profitability` (Novy-Marx) = gross profit / total assets
- `Piotroski F-Score` (0–9; implement exactly per spec, with IFRS line-item mapping)
- `Altman Z''` (non-manufacturer/EMU variant — right choice for services & Nordics): 6.56·X1 + 3.26·X2 + 6.72·X3 + 1.05·X4, with X4 = book equity / total liabilities (Z'' uses book, not market, equity)
- `Interest coverage` = EBIT / interest expense
- `Debt/EBITDA`, `Net debt/EBITDA`

**Consistency / trend (the 3–10y lens):**
- `FCF consistency` = share of last 10 FYs (min 5 available) with FCF > 0
- `Revenue decline years` count (gates use count, not CAGR — deep value wants stability, not growth)
- `ROIC median (5y)` + `ROIC < WACC proxy` flag (v1: static per-country rate, 8–9%; v2: real WACC)
- `Margin trend slope` (gross & operating, 5y, least-squares sign) — separates "cheap and improving" from "cheap and melting"
- `Debt trajectory` = net debt/EBITDA now vs 5y ago

**Financials/REIT template (separate set):** P/TBV, P/E, dividend yield + payout vs net income, ROE stability. EDGAR XBRL carries the needed US bank fields (equity, provisions, etc.); ESEF may or may not surface bank-specific tags — verify in M7 spike; if absent, mark sector "limited support" and rely on P/E + P/TBV.

### 3.2 History requirement
Warehouse stores ≥10 FYs where available (EDGAR XBRL typically goes back to ~2009 for US names; ESEF starts ~FY2021, so Nordic history is shorter at first — flag `window_years` everywhere and degrade gracefully; min window 5y or gate fails as "insufficient history").

### 3.3 Sector applicability matrix (`config/metrics.toml`)

| Metric | Energy/Materials/Industrials/Cyclical | Staples/Healthcare/Comm/Utilities | Tech (asset-light) | Financials | Real Estate |
|---|---|---|---|---|---|
| EV/EBIT, EV/EBITDA | apply | apply | apply | **excluded** | excluded |
| P/E | apply | apply | apply (flag high-gw) | apply | secondary |
| P/B | secondary (heavy-gw flag) | secondary | **excluded** | **primary** | **primary** |
| FCF yield | apply | apply | apply | excluded | excluded |
| ROIC / gross prof. | apply | apply | apply | excluded | excluded |
| Debt/EBITDA | apply | apply | apply (flag) | excluded | excluded |
| P/TBV | excluded | excluded | excluded | **primary** | **primary** |

Plus a **goodwill flag**: goodwill+intangibles > 40% of assets → P/B auto-excluded per-company with a UI-explained reason.

### 3.4 Scoring = gates, then sector-relative percentiles

**Stage 1 — hard gates (all must pass):**
- FCF consistency ≥ 0.7 (≥7 of 10y positive; min 5y window)
- Interest coverage ≥ 3.0 (ex-Financials)
- Altman Z'' ≥ 1.1 (1.1–2.6 = grey zone, allowed but flagged)
- Equity > 0
- F-Score ≥ 5
- Market cap ≥ configurable floor (default €/$200m)
- Sufficient history (≥5 FYs)
- Revenue declined in ≥6 of last 8y → reject ("melting ice cube")
- **Dividend discipline (Q4 resolved, refined after user follow-up — the gate punishes *cuts*, not *absence*):** three configurable modes in the preset TOML:
  - `cuts_only` (default for flagship): fail only if dividends were paid and then cut vs. prior year ("dividend cut in FY20XX"). Zero-dividend compounders (Berkshire-style retain-and-reinvest) **pass**, with a "never paid a dividend" info flag. Rationale: a cut signals trouble; never starting one is a legitimate capital-allocation choice.
  - `strict_continuity`: paid every FY, never below prior year — the strict reading; excludes all zero-dividend names.
  - `off`: no dividend gate (used by `classic_deep_value` and `quality_compounder`).
  Availability note: `dividends_paid` comes from the cash-flow statement — present for essentially all EDGAR filers; for ESEF filers occasionally absent/merged → handled per §3.5: flagged, and in `cuts_only` mode the gate **abstains** (cannot fail) rather than rejecting, since absence of a paid dividend is not evidence of a cut. `dividends_paid = 0` across all years also abstains in `cuts_only` mode. A real cut (paid FY X, lower FY X+1) always fails. In `strict_continuity`, missing data → "insufficient data" rejection per §3.5.

**Stage 2 — composite value score:**
Per applicable metric, percentile within sector peer set (same GICS industry group pooled across selected markets; min 8 members → fallback to sector → flag). Directionality: lower EV/EBIT → higher percentile; higher ROIC → higher percentile. Composite = weighted mean (defaults: EV/EBIT 25%, FCF yield 20%, ROIC 20%, P/B 10%, gross profitability 10%, dividend/FCF coverage 15%), renormalized over applicable metrics. Output: 0–100 score + per-metric percentiles (the detail view just renders this).

Screen configs: `config/screens/*.toml` — one file per preset (§3.6). Duplicate/tweak in TOML; GUI editor is v2.

### 3.5 Missing data policy (when a source lacks a column)
Four layers, in order:
1. **dq_flag** recorded when a canonical line item is absent (e.g. some IFRS filers don't split interest expense) — flag text names the missing field, visible in detail view.
2. Metric marked N/A with `excluded_reason` — shown greyed in the UI, never silently dropped.
3. Composite weights renormalize over remaining applicable metrics, so scores stay comparable across companies with different data completeness.
4. If a **gate's** input is missing → the company is **rejected** with reason "insufficient data (<field>)" rather than waved through. For buy-and-forget screening, missing data is a signal, not noise.
Nordic ESEF companies will trip layers 1–3 often in early years (short history, missing statement splits); US EDGAR companies rarely.

### 3.6 Screen presets (multiple, shipped together)
Presets are first-class TOML files sharing one metric library — cheap because everything above is already config:
- `invest_and_forget_v1` — flagship: all §3.4 gates, dividend mode `cuts_only` (default), balanced weights
- `classic_deep_value` — Graham-flavored: cheapness-heavy weights (EV/EBIT, P/B), quality gates relaxed (F-Score ≥ 5 kept, Z'' grey zone tolerated, no dividend gate)
- `quality_compounder` — ROIC + gross-profitability weighted; gates require ROIC median ≥ WACC proxy and margin trend slope ≥ 0; valuation secondary
- `dividend_income` — dividend yield scored, payout ≤ 80% of FCF gate, `cuts_only` dividend mode, moderate valuation weights

The results view runs **all enabled presets at once** and shows a Convergence column (e.g. "3/4") — a company passing several differently-angled screens is the "best of the best" signal. Preset checkboxes on the setup screen; detail view shows per-preset gate outcomes. All four ship enabled; edit `config/screens/*.toml` to change.

**Adjustability principle (user request): every numeric threshold, gate value, weight, market-cap floor, and preset is a plain TOML value with a documented default — nothing is hardcoded.** The collapsible "Advanced thresholds" panel in the setup window exposes the same values in the GUI (floor, gates, weights, dividend mode), writing back to TOML. Defaults live in `config/`, user overrides live in `config/overrides/` (gitignored) so upstream default updates never clobber user tweaks. Q2 resolved in this spirit: the €/$200m cap floor is just the default value of one such knob.

---

## 4. Data layer (zero-budget architecture)

### 4.1 Providers (v1)
| Provider | Role | Cost | Notes |
|---|---|---|---|
| **SEC EDGAR data.sec.gov** (companyfacts, frames) | US fundamentals (annual/quarterly XBRL facts, ~8,000+ filers, ≥10y history) | free | No API key; requires User-Agent with contact email; ~10 req/s politeness limit; `frames` API can bulk-fetch one concept across all companies — key to building the warehouse efficiently |
| **Yahoo Finance chart API** | Daily prices + FX pairs (via `query1.finance.yahoo.com`), all venues incl. HEL/STO/OSE/CPH | free | Keyless, verified working 2026-08-29. Unofficial — isolate behind a provider trait |
| **Nasdaq Nordic public endpoints** | Company/instrument lists + static metadata for HEL/STO/OSE/CPH | free | JSON/XHR endpoints reverse-engineered from the site; endpoint discovery is an M7 spike task |
| **ESEF iXBRL filings** (filings.xbrl.org) | Nordic annual financial statements (IFRS) | free | iXBRL parsing + normalization work; `xbrl-filings-api` (Python) shows feasibility; Rust: use an XBRL/iXBRL parser or shell out to `arelle` |
| Frankfurter (ECB-backed FX API) | FX rates SEK/NOK/DKK/EUR/USD | free | Keyless, ECB daily reference rates — simpler than scraping Yahoo for FX |
| Rejected: Stooq | — | — | JS proof-of-work wall, verified 2026-08-29 |
| Rejected for v1: Alpha Vantage | fallback only | free | 25 req/day — too slow for bulk warehouse building |
| Documented-not-planned: EODHD/FMP | upgrade path | paid | If you ever change the budget rule, this is the M1 replacement — the provider trait makes it a drop-in |

### 4.2 Venues & identifiers
- US: NYSE/NASDAQ/AMEX (EDGAR covers all SEC filers)
- Nordics: HEL, STO, OSE, CPH
- Key on ISIN (Nordic ticker collisions across venues are real); EDGAR keyed on CIK, mapped to ISIN/ticker via the SEC's own company_tickers.json + a hand-curated Nordic symbol list

### 4.3 Normalization pipeline (per provider → canonical schema)
1. Fetch raw → store verbatim JSON/XML (`raw` column) — never lose the original
2. Map to canonical fields (revenue, ebit, ebitda, net_income, gross_profit, ocf, capex, dividends_paid, total_assets, total_equity, total_debt, cash, goodwill, interest_expense, shares_diluted, current_assets/liabilities, retained_earnings…)
3. IFRS→GAAP adjustments recorded as flags, not silent edits (IFRS-16 leases inflate EBITDA → store `lease_adjusted` where derivable); exclude companies with unreconcilable statements + dq_flags
4. FX: store reporting currency + daily FX (Frankfurter); all cross-country aggregation (peer percentiles, medians) computed in USD at fiscal-period-end; per-company display in local currency. Sanity check: shares × price ≈ market cap within 25%, else dq_flag
5. Fiscal-year alignment: non-Dec FY ends → align on fiscal-year label, not calendar year

### 4.4 EDGAR-specific ingestion strategy (the clever bit)
Don't fetch 8,000 companies one at a time. EDGAR's **frames API** returns one XBRL concept (e.g. `Revenues`, `OperatingIncomeLoss`, `StockholdersEquity`) across **all** companies for a given year — ~30 concept pulls builds the entire US annual warehouse. Backed by company_tickers.json for symbol/CIK mapping and the submissions API for fiscal-year metadata. Cache aggressively (these are immutable historical facts — fetch once, ever).

### 4.5 Refresh model
- `Refresh data` (manual) or scheduled background job: incremental — new filings since last watermark (EDGAR submissions API has an RSS/recent-filings feed), Yahoo prices appended daily, FX appended daily
- Token-bucket politeness (EDGAR ~10 req/s max, Yahoo ~1 req/s), resumable per-symbol checkpoint, all failures logged to a visible "data health" view — never silent

### 4.6 Freshness (how recent is "latest"?)
- **EDGAR (US fundamentals):** as-filed XBRL appears the moment the 10-K lands on EDGAR (most December-FY companies: Feb–Mar); the refresh watermark picks it up on the next pass. US fundamentals are effectively current, one refresh-cycle at most stale.
- **Yahoo prices:** ~15-min delayed intraday, full history daily — fresh enough for market caps.
- **Frankfurter FX:** ECB reference rates, updated ~daily at 16:00 CET.
- **ESEF (Nordic fundamentals):** the laggard — annual filings appear only once published (up to ~3 months after FY end), and iXBRL coverage only exists since FY2021. Nordic metric windows are shorter and can lag the US by months; the UI shows this honestly rather than pretending uniform freshness.
- Results screen carries one staleness chip per data domain (fundamentals vs prices), not a fake single timestamp.

---

## 5. Architecture

### 5.1 Cargo workspace
```
/home/zucc/Dev/StockScreen/
├── Cargo.toml                  # workspace
├── plan.md
├── config/
│   ├── metrics.toml            # metric defs + applicability matrix + weights
│   ├── screens/invest_and_forget_v1.toml
│   ├── regions.toml            # region → exchange codes, currency, cap floor
│   └── sector_map.toml         # hand-curated ticker → GICS mapping
├── crates/
│   ├── ss-core/                # pure domain: metrics, gates, scoring. NO I/O
│   ├── ss-data/                # providers (edgar, yahoo, nasdaq-nordic, esef), normalize, FX, ingest jobs
│   ├── ss-db/                  # rusqlite, migrations, repositories
│   └── ss-app/                 # egui/eframe GUI, thin over ss-core queries
└── data/                       # stockscreen.sqlite (gitignored), logs
```
Deps: `eframe/egui`, `egui_plot`, `tokio` (ss-data only), `reqwest`, `serde`, `rusqlite` (bundled), `rust_decimal`, `tracing`, `thiserror`, `chrono`, `quick-xml`/`roxmltree` + `sxd-document` (iXBRL parsing, M7). Rule: `ss-app → ss-core, ss-db, ss-data`; `ss-core` depends on nothing but std/serde — screener math testable without DB or network, forever.

### 5.2 SQLite schema (core tables)
```sql
company(id PK, ticker, exchange, country, name, isin UNIQUE, cik, currency,
        gics_sector, gics_industry_group, gics_industry,
        active, first_listed, delisted_date, updated_at);

fundamentals_annual(company_id FK, fiscal_year, fiscal_period_end, source,
        revenue, gross_profit, ebit, ebitda, net_income, ocf, capex, fcf,
        dividends_paid, total_assets, total_equity, total_debt, cash,
        goodwill_intangibles, interest_expense, shares_diluted,
        current_assets, current_liabilities, retained_earnings,
        eff_tax_rate, ifrs16_flag, dq_flags,
        raw_json,
        PRIMARY KEY(company_id, fiscal_year));

price_daily(company_id FK, date, close_local, adj_close, currency_local,
        market_cap_local, PRIMARY KEY(company_id, date));

fx_rates(date, base, quote, rate, PRIMARY KEY(date, base, quote));

metric_cache(company_id FK, fiscal_year, metric, value, window_years,
        PRIMARY KEY(company_id, fiscal_year, metric));

screen_runs(id PK, screen_name, region, sector, ran_at, params_json, results_json);

ingest_watermarks(provider, kind, last_seen, updated_at, PRIMARY KEY(provider, kind));
```

### 5.3 GUI spec (egui)
- **Window 1 — Screener setup:** region toggle (USA / Nordics / All) → sector list (with count of covered companies) → optional industry-group refine → **preset checkboxes (default: all four)** → collapsible thresholds (defaults preloaded) → **Start Screener** + "Refresh data" top-right with last-updated timestamp
- **Window 2 — Results list:** table: ticker | name | country | **convergence (3/4)** | score (per selected preset) | EV/EBIT | FCF yield | ROIC | F-Score | Z'' | flags — metric cells tinted green/amber/red vs sector median; sortable; staleness chips; "N passed / M screened / thin-peer-set" summary
- **Window 3 — Detail:** header (name, venue, price, cap); metric panel (value vs sector median bar + percentile; excluded metrics greyed with reason); 10y sparklines (revenue, FCF, ROIC, net debt/EBITDA); gate checklist; dq notes; **Back** (and Esc) → results list preserved
- Dark default, dense rows, keyboard nav (↑↓ select, Enter open, Esc back)

### 5.4 Metric tooltips ("?" icons — user is new to investing)
Every metric, gate, score, and flag in the UI renders with a small "?" affordance; hover (or keyboard focus) opens an egui tooltip drawn from `config/tooltips.toml`. Per entry, in plain language:
- **What it is:** one-sentence definition + formula in words ("profit kept after paying lenders and shareholders")
- **What good looks like:** the rule of thumb the screener actually uses ("below 8 is cheap for industrials")
- **When the guidance does NOT apply:** honest caveats — e.g. P/B: "meaningless for asset-light software — their assets are people and code"; P/E: "can look cheapest right before an earnings collapse"; FCF yield: "one great year isn't a trend — check the 10y sparkline"; ROIC: "not meaningful for banks"; EV/EBIT: "ignores capex needs — capital-hungry businesses look cheaper than they are"
- **Where the number came from:** "last 10 fiscal years, as filed with the SEC" — ties into §4.6 freshness
Tooltips ship as data, so improving investor education = editing TOML, not code. M5 includes writing the initial set for all ~20 metrics + gates + flags + the convergence column.

---

## 6. Implementation plan (phases; each task ends green or visibly runs)

Est. total: ~4–5 weeks part-time (the +1 week vs. paid-data version is Nordic ingestion, deferred to M7). Commit after every task.

### M0 — Scaffold (0.5d)
1. 4 crates + workspace `Cargo.toml`; `./scripts/ci.sh` (fmt --check, clippy -D warnings, test)
2. `config/` TOMLs: metrics.toml (§3.3 matrix + weights), the four screen presets (§3.6), regions.toml, empty sector_map.toml
3. `ss-db`: migrations + schema DDL (§5.2) + idempotency test

### M1 — US data spike (1d)
4. Spike script: hit EDGAR companyfacts for 5 well-known tickers (AAPL, KO, XOM, JPM, BAC) — confirm all §4.3 canonical fields present, confirm frames API bulk-pull works for one year of `Revenues`; document findings into `docs/data_findings.md`
5. Yahoo chart API spike: confirm HEL/STO/OSE/CPH tickers return ≥10y closes; note any venue gaps
6. **Decision gate:** US path solid → proceed. (It will be — verified already, this spike is belt-and-braces.)

### M2 — ss-data: US ingestion (3–4d)
7. `FundamentalsProvider` trait + EDGAR impl: frames-API bulk concept pulls → canonical mapping (TDD against recorded EDGAR JSON fixtures, offline tests)
8. GAAP tag mapping table (Revenues vs RevenueFromContractWithCustomer etc., as-filed variations) + dq_flags; sanity checks (shares×price≈cap, revenue>0)
9. FX via Frankfurter (TDD: SEK→USD at FY-end)
10. Symbol/CIK mapping via company_tickers.json; Yahoo price ingest (provider trait, fixtures)
11. Full US ingest job (token bucket, watermark table, resumable); run for real, log row counts and gaps to `docs/data_findings.md`

### M3 — ss-core metrics (4–5d, pure TDD)
12. Types: `Fundamentals`, `Price`, `MetricId`, `MetricValue{value, window_years, applied, excluded_reason}`; hand-computed golden tests per §3.1 metric
13. F-Score and Z'' vs published worked examples
14. Consistency metrics + graceful window degradation
15. Applicability matrix engine (from TOML), incl. goodwill auto-exclusion case
16. Percentile + composite scorer (toy peer set, hand-computed; renormalization when a metric is excluded; thin-peer-set fallback)
17. Full screen pipeline (preset loading → gates → composite → ranked `ScreenResult`); snapshot test **per preset** on 40-company fixture DB (mix of pass/fail/value-trap-shaped companies); convergence-count test (a fixture company that should pass exactly 2 of 4 presets passes exactly 2)

### M4 — ss-db queries + wiring (2d)
18. Repository queries (sector peer fetch, history windows); metric_cache; screen_runs persistence
19. End-to-end test: fixture SQLite → screen run → expected ranked output

### M5 — GUI (4–5d)
20. Shell: window, region+sector pickers populated from DB, "Start Screener" → results (sub-50ms local run)
21. Results table with preset checkboxes, convergence column, metric-vs-median tinting, sorting, staleness chips
22. Detail view: metric bars, sparklines (`egui_plot`), per-preset gate checklist (which of the 4 presets passed, which gate failed), excluded-metric reasons; Back/Esc state preservation; "?" tooltips wired to `config/tooltips.toml` (§5.4)
23. Write `config/tooltips.toml`: plain-language entries for every metric, gate, flag, and score — definition, what good looks like, when guidance doesn't apply (§5.4)
24. "Refresh data" → background task with progress + data-health view
25. Settings + "Advanced thresholds" panel: adjustable cap floor, gates, weights, dividend mode — writes to `config/overrides/` (§3.6); refresh schedule, region toggles, theme; no paid key needed 🎉

### M6 — Hardening + first real screen (2–3d)
26. Full US ingest; QA pass: pick 5 known deep-value names + 5 obvious value traps by hand, verify the screen separates them across all four presets (the actual "does it work" test)
27. Error surfaces, logging, panic-free GUI contract, README with formulas + disclaimer
28. **Milestone: usable USA-only app.** Ship this to yourself and use it.

### M7 — Nordics (additive, 1.5–2wks)  ← *only after M6 milestone*
29. Spike: inspect Nasdaq Nordic network endpoints (browser devtools) for company lists + confirm ESEF iXBRL coverage of HEL/STO/OSE/CPH issuers at filings.xbrl.org
30. `NasdaqNordicProvider` (symbol lists) + `YahooNordicPriceProvider` (prices) — ingest metadata + prices for all 4 venues
31. iXBRL parser (`EsefProvider`): fetch filing ZIP → parse XBRL facts → canonical mapping; TDD against 3 real Nordic filings (e.g. one FI industrial, one SE bank, one NO energy)
32. sector_map.toml build-out: LLM-assisted bulk GICS mapping for ~1,500 Nordic names + manual spot-check of ~200
33. Wire region="Nordics" end-to-end; the M6 QA pass repeated on Nordic names
34. Remaining risk: ESEF history starts ~FY2021 → FCF-consistency gate uses available window with `window_years` flag; document this as a known Nordic limitation (v2 idea: backfill older years from filings' PDF/HTML, not planned)

### M8 — v2 backlog (not started)
Windows build, theme overlays (AI etc.), GUI screen editor, liquidity filter, backtesting infrastructure (needs delisted data — real money), more countries, portfolio watchlist, EODHD upgrade path if budget rule changes.

---

## 7. Testing strategy
- ss-core: hand-computed golden values for every metric; property tests (percentile ∈ [0,1], renormalized weights sum to 1)
- ss-data: offline via recorded HTTP fixtures (EDGAR JSON, Yahoo JSON, ESEF iXBRL samples); one opt-in `--ignored` live test per provider (manual, throttled)
- ss-db: migration + repository tests on temp DB
- Pipeline: snapshot tests (insta) on 40-company fixture DB; M6/M7 manual QA passes are the acceptance tests

## 8. Risks
- **R1** Nasdaq Nordic endpoint fragility (unofficial, site redesign could break it) → provider trait isolates it; worst case, symbol lists come from a quarterly manual CSV export
- **R2** ESEF iXBRL parsing is genuinely fiddly (per-country conventions, mixed taxonomies) → dq_flags + raw JSON retained; per-company exclusion over silent wrongness; M7 spike de-risks before committing
- **R3** Yahoo unofficial API could break → provider trait; fallback: Alpha Vantage 25/day trickle for prices (slow but real)
- **R4** IFRS/GAAP mapping subtle bugs (leases, pensions, revaluations) → dq_flags + raw payload retained for re-derivation
- **R5** egui table ergonomics for dense data → bounded risk (GUI is thin over ss-core); `egui_table` crate or Slint as fallbacks — deferred, not architecture-changing

## 9. Open questions
1. **Q1 — RESOLVED 2026-08-29:** zero/low budget confirmed; plan restructured around free sources (EDGAR + Yahoo + ESEF + Frankfurter).
2. **Q2 — RESOLVED 2026-08-29 (user):** €/$200m is the default floor; every threshold is a user-adjustable TOML/GUI knob with override files (§3.6 adjustability principle).
3. **Q3 — RESOLVED 2026-08-29 (user):** banks/REITs in, limited support (§3.3 financials template).
4. **Q4 — RESOLVED 2026-08-29 (user, refined):** dividend discipline is a gate on the flagship preset; default mode `cuts_only` — actual cuts fail, zero-dividend compounders pass with an info flag (§3.4).
5. **Q5 — RESOLVED 2026-08-29 (user):** multiple presets ship together with a convergence view (§3.6).

---

*Prepared 2026-08-29; same-day updates: zero-budget data constraint; resolved open questions (banks/REITs in as limited support; dividend gate refined to `cuts_only` default — cuts fail, zero-dividend compounders pass flagged; four screen presets with convergence view; all thresholds user-adjustable via TOML + GUI override files; "?" tooltips on every metric/gate/flag for a new investor). Live-verified during planning: EDGAR companyfacts works keyless (200, 3.7MB payload), Yahoo chart API works keyless for NESTE.HE (200, 251 closes), Nasdaq Nordic site reachable, Stooq dead (JS proof-of-work wall). Next concrete step when green-lit: M0 scaffold → M1 spike.*
