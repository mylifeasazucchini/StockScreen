# StockScreen — Session Handover

**Date:** 2026-08-29 · **Author:** Hermes agent (session with zucc)
**Status:** Milestones M0–M6 complete. **Usable USA-only app shipped** (Linux). Nordics (M7) is next.

This document is written so a fresh agent can pick up the project without re-deriving context. Point them at this file, `plan.md`, and `docs/data_findings.md`.

---

## 1. What this app is

A **deep-value stock screener** for "invest and forget" quality-value companies — *not* growth or trading. It screens a universe against 20 financial metrics, compares each metric against the **sector average** the company belongs to (percentile ranking, not absolute thresholds), applies hard quality gates to avoid value traps, and presents a ranked list. Four screen presets run at once with a "convergence" view (how many presets a company passes).

The user is **new to investing** → every metric/gate/flag has a plain-language "?" tooltip (what it is / what good looks like / when it doesn't apply / where the number came from).

- Regions: **USA now**, Nordics (FI/NO/SE/DK) next.
- Budget: **zero/free data only** (anything >$5–10/mo was rejected).
- GUI: **Rust + egui/eframe**, native desktop. Windows is a v2 item.

---

## 2. Architecture (4-crate Rust workspace)

```
crates/
  ss-core   — PURE domain, NO I/O (std + serde + toml only). Metric engine,
              config parsing, applicability matrix, screen pipeline.
              This is where the screener *math* lives — keep it I/O-free.
  ss-data   — data providers: EDGAR companyfacts normalizer, Yahoo prices,
              Frankfurter FX, CIK↔ticker map. Fixture-tested (offline).
  ss-db     — SQLite warehouse: migrations, write helpers, query layer,
              `ingest` CLI, `screen` CLI.
  ss-app    — egui/eframe GUI (thin shell over ss-core/ss-db), tooltips loader,
              backend orchestration (run-all-presets + convergence).
config/     — all thresholds/gates/weights as TOML. Tooltips as data.
scripts/ci.sh — canonical gate: fmt --check + clippy -D warnings + test.
docs/       — data_findings.md (source semantics), this file.
```

**Dependency rule (important):** `ss-core` depends on nothing but `std` + `serde` + `toml`. No network, no DB, no filesystem. This is what makes the screener logic unit-testable and keeps the egui→Slint/other pivot cheap (plan risk R5).

**Data flow:** `ss-data` (fetch/normalize) → `ss-db` (persist to SQLite) → `ss-core` (compute metrics + score) → `ss-app` (render). The GUI loads everything into memory once at startup and runs the screen locally — **"Start Screener" does no network I/O** (instant, offline after ingest).

---

## 3. Data stack (zero budget — all live-verified)

| Need | Source | Notes |
|---|---|---|
| US fundamentals | SEC **EDGAR** companyfacts/frames | free, keyless; as-filed XBRL → better restated history than paid vendors |
| Prices | **Yahoo** chart API | unofficial; ~15-min delayed; works for US + Nordic tickers |
| FX | **Frankfurter** (ECB) | base EUR |
| Nordics (M7) | **ESEF iXBRL** from filings.xbrl.org | EU-mandated, free; parser not yet built |

Dead ends already ruled out (see `docs/data_findings.md`): Stooq (JS proof-of-work wall), Alpha Vantage (25 req/day too slow), Twelve Data Nordic (unverified).

**Critical EDGAR semantics (persist these):**
- `fy` in companyfacts is the **filing's** fiscal year, not each value's year. Annual values have `duration >= 350 days`; use the `end` date for true fiscal year. Balance-sheet snapshots: `form == "10-K"` + `end`.
- **Tag migration is real** — e.g. AAPL revenue is `Revenues` 2015–2018 then `RevenueFromContractWithCustomerExcludingAssessedTax`. A tag-stitching table is mandatory.
- SEC requires a `Name email@domain.com` User-Agent (browser UA can 403).
- `company_tickers.json` maps ticker→CIK, but can point at a **new successor CIK** with no history (XOM → 2115436, while full history is at 34088). Documented + fix pending (CIK-succession fallback).

---

## 4. Key design decisions (made this session)

1. **Zero-budget data**, restructured the whole plan around EDGAR + Yahoo + ESEF + Frankfurter.
2. **Sector-relative scoring** — percentile rank within GICS **sector** (11 sectors), not absolute thresholds. Sub-industry was tried and rejected (peer sets too thin → noisy 100.0 scores). `peer_key` = GICS sector.
3. **Four presets**, cheap because config-driven:
   - `invest_and_forget_v1` — flagship (quality gates + value + `cuts_only` dividend)
   - `classic_deep_value` — Graham-style cheapness, dividend off
   - `quality_compounder` — ROIC/margin-trend gates
   - `dividend_income` — yield scored, payout ≤80% FCF
4. **Dividend gate = `cuts_only`** — actual dividend *cuts* fail; zero-dividend compounders pass (with an info flag). This avoids excluding compounders while still treating cuts as a warning.
5. **Applicability matrix** — 5 archetypes (cyclical / defensive / tech / financials / real_estate) mapped from GICS sector; metrics are `apply` / `primary` / `secondary` / `excluded` per archetype (e.g. EV/EBIT excluded for banks; P/B excluded for asset-light tech).
6. **Goodwill auto-exclusion** — goodwill > 40% of assets → P/B excluded for that company.
7. **Hard gates (flagship):** FCF-consistency ≥ 0.7, F-Score ≥ 5, Altman Z″ ≥ 1.1, interest coverage ≥ 3, market-cap floor **$200m** (all adjustable), revenue-decline-years cap, dividend discipline.
8. **Ingest full history** (~15+ years from one EDGAR call), apply the **10-year window at the metric layer**, not at ingestion.
9. **Everything adjustable via TOML** — thresholds, gates, weights, dividend mode, market-cap floor. User overrides go in `config/overrides/` (GUI editor not yet wired).
10. **Tooltips are data** (`config/tooltips.toml`) so improving investor education = editing TOML, not code.
11. **egui 0.36** (see API gotchas below).

---

## 5. What's done (M0–M6, all committed, CI green)

- **M0** — workspace scaffold, config TOMLs, migrations (+idempotency tests).
- **M1** — US data spike; EDGAR/Yahoo/Frankfurter verified; findings documented.
- **M2** — US ingestion: EDGAR normalizer (+fixture TDD), dq_flags, Frankfurter, Yahoo, CIK map, ingest CLI. Full S&P 500 ingest: **341/341 ok** (after the XOM CIK fix).
- **M3** — metric engine: 20 metrics + hand-computed golden tests, F-Score, Altman Z″, consistency metrics, applicability matrix, percentile + composite scorer, full pipeline (+convergence tests).
- **M4** — repository queries (`load_snapshots`, `load_sectors`), sector enrichment (Wikipedia GICS → `sp500_sectors.tsv`), `screen` CLI, end-to-end DB→screen test.
- **M5** — egui GUI + full redesign (left rail → summary → results table → detail panel), tooltips wired, background Refresh (progress + cancel), data-health view, search filter, painter-drawn glyphs. Task 25 (advanced thresholds panel) is the only M5 item left.
- **M6** — hardening: XOM CIK-succession fixed (universe row now points at historical CIK 34088; 20 years of fundamentals), full re-ingest verified 341/341 with prices current to 2026-08-27, QA pass documented in `docs/qa_us.md` (flagship separates quality-value names from trap probes), panic-free config loading (visible error surface instead of panic), README with formulas + disclaimer.

**Test count: 40** across the workspace. `./scripts/ci.sh` is green.

---

## 6. What's left (next sessions)

**M5 remainder (small):**
- Task 24 — "Refresh data" button → background ingest with progress + data-health view (currently ingest is CLI-only).
- Task 25 — "Advanced thresholds" panel: adjustable cap floor, gates, weights, dividend mode → writes to `config/overrides/`. (Overrides dir is in `.gitignore`; the load/merge path isn't built yet.)

**M6 — Hardening (next real milestone):**
- Task 26 — Full US ingest QA: pick 5 known deep-value names + 5 obvious value traps by hand; verify the screen separates them across all four presets (the actual "does it work" test).
- Task 27 — Error surfaces, logging, panic-free GUI contract, **README** with formulas + disclaimer.
- Task 28 — **Milestone: usable USA-only app** (ship it and use it).

**M7 — Nordics (only after M6):**
- Task 29 — Spike Nasdaq Nordic endpoints + ESEF coverage.
- Task 30 — `NasdaqNordicProvider` (symbol lists) + `YahooNordicPriceProvider`.
- Task 31 — iXBRL parser (`EsefProvider`) — genuinely fiddly, TDD against 3 real filings.
- Task 32 — `sector_map.toml` build-out (~1,500 Nordic names, GICS).
- Task 33–34 — Wire Nordics end-to-end; document ESEF history starts ~FY2021 (FCF-consistency gate uses available window).

**M8 — v2 backlog:** Windows build, theme overlays, GUI screen editor, liquidity filter, backtesting (needs delisted data), more countries, watchlist, EODHD upgrade if the budget rule changes.

---

## 7. Known issues / limitations (be honest about these)

- **S&P 500 universe is 341 tickers, not 503** — the Wikipedia→SEC join missed ~160 Nasdaq tickers (different URL pattern in the parse). Fix the universe generator or use a different source. Full-US (everything > $200m) is a *different*, larger universe file that hasn't been generated yet.
- ~~XOM fails ingest~~ **Fixed (M6):** universe row now points at historical CIK 34088 — 20 years of fundamentals, FY2025 included.
- **Sparklines not implemented** — `egui_plot` is in `ss-app` deps but unused. The detail panel shows percentile bars + gate checklist, no 10y sparklines yet.
- **Region is USA-only** in the UI (hardcoded "USA (Nordics in v2)").
- **Task 25 (advanced thresholds panel) still open** — `config/overrides/` mechanism not yet wired into the GUI.
- **QA caveats** (see `docs/qa_us.md`): classic_deep_value is deliberately value-trap-prone (that's the flagship's job to filter); MO/IBM pass some presets on current financial health despite secular decline — screens measure financials, not business durability.

---

## 8. How to run

```bash
# one-time ingest (S&P 500 already ingested into data/us.sqlite)
cargo run -p ss-db --bin ingest -- --db data/us.sqlite --universe config/universes/sp500.tsv

# enrich GICS sectors (already applied)
cargo run -p ss-db --bin screen -- --db data/us.sqlite --config config --sectors config/universes/sp500_sectors.tsv

# GUI
cargo run -p ss-app -- --db data/us.sqlite --config config

# test / lint / fmt (canonical gate)
./scripts/ci.sh
```

Run from the repo root (`/home/zucc/Dev/StockScreen`). Rust toolchain is via rustup; source `~/.cargo/env` if `cargo` isn't on PATH in a fresh shell.

---

## 9. egui 0.36 API gotchas (this WILL bite the next agent)

The codebase is on **egui/eframe 0.36**, whose API differs heavily from older tutorials:

- `eframe::App` trait method is **`fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame)`** — there is **no `update(ctx, frame)`** anymore.
- Panels: **`egui::Panel::left/top/right/bottom(id)`** and `egui::CentralPanel`. The old `TopBottomPanel`/`SidePanel` are gone. Panels' `.show(ui, …)` take a `&mut Ui`, not `&Context`.
- **`Frame::NONE`** (const), not `Frame::none()`.
- **`Margin::same(i8)`** takes an integer, not f32 (use `Margin::same(16)`, `Margin::symmetric(9, 3)`).
- **`Rounding` → `CornerRadius`** (`CornerRadius::same(u8)`).
- **`ctx.style()` → `ctx.style_of(Theme)`**, `ctx.set_style()` → `ctx.set_style_of(Theme, …)`.
- **egui_extras `TableRow::response()` panics unless called after at least one `row.col()`.** `set_selected()` is fine anywhere.
- **Default fonts lack `↑`/`↓` AND `▲`/`▼` glyphs** — they render as tofu boxes. Sort indicators are **painter-drawn triangles** (`sort_triangle()` in `main.rs`), not text glyphs.
- `Column::exact(w)` sets a fixed width (`range(w..=w)`) → **not resizable**. Use `Column::initial(w)` for resizable columns and one `Column::remainder()` for the flexible column.

---

## 10. File map (most useful entry points)

- `plan.md` — full original plan (decision-complete; §3 metrics/presets/gates, §4 data, §5 GUI spec, §6 milestones).
- `docs/data_findings.md` — data-source semantics + XOM finding.
- `config/metrics.toml` — metric library + applicability matrix + weights.
- `config/screens/*.toml` — the 4 presets (gates + weights).
- `config/tooltips.toml` — all "?" tooltip copy.
- `config/universes/sp500.tsv` — universe (341 tickers); `sp500_sectors.tsv` — GICS mapping.
- `crates/ss-core/src/metrics.rs` — metric formulas; `screen.rs` — pipeline; `config.rs` — config/applicability.
- `crates/ss-data/src/edgar.rs` — EDGAR normalizer (the hard part).
- `crates/ss-db/src/query.rs` — warehouse reads; `src/bin/{ingest,screen}.rs` — CLIs.
- `crates/ss-app/src/main.rs` — the whole GUI (rail/summary/table/detail); `tooltips.rs` — tooltip loader.
- `CHECKLIST.md` — milestone/task status.

---

## 11. Suggested next-session starting point

If the goal is "finish the USA app" → **M6** (task 26 QA pass, then README + error surfaces, then milestone). If the goal is "more countries" → **M7** (ESEF parser is the long pole). Either way, read §9 (egui gotchas) before touching the GUI, and keep `ss-core` I/O-free.
