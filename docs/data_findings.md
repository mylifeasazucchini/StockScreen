# M1 Data Spike Findings — 2026-08-29

Live verification of the zero-budget data stack (plan.md §4). All checks run against
the real endpoints, not mocks. Verdict: **the plan holds. US + Nordics are both viable
for free, with two known engineering costs confirmed below.**

## 1. SEC EDGAR — US fundamentals (the anchor)

| Check | Result |
|---|---|
| `companyfacts` (per-CIK XBRL) | ✅ keyless, full statement history. AAPL = 503 distinct us-gaap tags |
| `frames` API bulk pull (§4.4 "clever bit") | ✅ **2,677 rows** for `Revenues/USD/CY2023`; **6,428 rows** for `Assets/USD/CY2023Q4I` — one concept across *all* filers in one request |
| `company_tickers.json` (CIK→ticker) | ✅ **10,391 entries** — but ONLY with a proper User-Agent (`Name email@domain.com`) **and no `Accept-Encoding: gzip`** on the `/files/` host. Both are required; gzip + bare UA → 403 |

**Canonical field coverage** — all 17 canonical fields (plan §4.3) are present as
us-gaap tags for AAPL: Revenues, GrossProfit, OperatingIncomeLoss (EBIT proxy),
NetIncomeLoss, NetCashProvidedByUsedInOperatingActivities (OCF),
PaymentsToAcquirePropertyPlantAndEquipment (capex), PaymentsOfDividends, Assets,
StockholdersEquity, CashAndCashEquivalentsAtCarryingValue, Goodwill, InterestExpense,
WeightedAverageNumberOfDilutedSharesOutstanding, AssetsCurrent, LiabilitiesCurrent,
RetainedEarningsAccumulatedDeficit.

### Confirmed: tag migration is real (not theoretical)
AAPL's `Revenues` tag spans only **2015–2018**; from 2019 onward the value moves to
`RevenueFromContractWithCustomerExcludingAssessedTax`. To build a 10y series I must
**stitch multiple tags over time**. This makes plan M2 task 8 (GAAP tag mapping table)
mandatory, and it will bite on more than revenue — expect it for cash-flow and
debt tags too.

### Critical: `fy` is NOT the value's year (EDGAR companyfacts semantics)
This is the single most important ingestion gotcha, discovered during M2 TDD:
- The `fy` field is the **filing's** fiscal year. A single 10-K carries its annual
  value **plus** comparative prior years **plus** quarterly breakdowns — all stamped
  with the same `fy`. Example: AAPL's FY2018 10-K `Revenues` has 11 entries all
  `fy=2018`, `fp=FY`, `form=10-K`, spanning end-dates 2016→2018.
- `fp == "FY"` means "from an annual filing", **not** "is an annual value" (the
  quarterly breakdown values also carry `fp=FY`).
- The **reliable** signals are:
  1. **Duration concepts** (income/cash-flow): annual iff `end − start ≥ 350 days`.
  2. **Instant concepts** (balance sheet): annual iff `form ∈ {10-K, 10-K/A}`.
  3. **Fiscal year = calendar year of `end`.** This is the cross-company convention
     used everywhere (plan.md §4.3 note 5); a company's own FY label is not used.
  4. **Restatements**: same `end` date across filings → last occurrence (latest
     filing) wins. This means "latest restated" numbers, not point-in-time — fine
     for a going-forward screener (plan C7).
- This also resolved the earlier "AAPL revenue reads 365.8B not 383.3B" confusion:
  that was `fy`-based misreading. With `end`-based extraction, FY2023 revenue is
  correctly **383,285M** (matches headline net sales).

### Note: `companyfacts` has no ticker
`companyfacts` returns `cik` (integer), `entityName`, `facts` — **no ticker**. The
CIK→ticker join comes from `company_tickets.json` (task 10), not from this endpoint.

### companyfacts vs frames (ingestion strategy note)
Both endpoints are viable for the full-market ingest:
- **companyfacts** (implemented in M2): 1 request/company → full history + name +
  point-in-time semantics; ~4,000 requests for the US market; needs the extraction
  rules above.
- **frames** (verified, §4.4): ~25 concepts × ~16 years ≈ 400 requests, clean annual
  rows, but calendar-frame-aligned and no ticker.
Decision: normalize via `companyfacts` (self-contained, richer per-company model);
frames remains the fallback bulk path. This is documented so task 11 can pick the
cheaper path if rate limits bite.

### Confirmed: two fields have no single tag → derive
- **EBITDA** = `OperatingIncomeLoss` + `DepreciationDepletionAndAmortization` (and
  amortization of intangibles where split out). No single us-gaap EBITDA tag.
- **Total debt** = `LongTermDebtNoncurrent` + current-portion (`LongTermDebt` or the
  `...Current` variant). Exact current-maturity tags to confirm in M2.

## 2. Yahoo Finance chart API — prices (all venues)

| Symbol | Venue | Closes (10y daily) | Range |
|---|---|---|---|
| NESTE.HE | Helsinki | 2,513 | 2016-08-29 .. 2026-08-28 |
| ERIC-B.ST | Stockholm | 2,515 | 2016-08-29 .. 2026-08-28 |
| EQNR.OL | Oslo | 2,512 | 2016-08-29 .. 2026-08-28 |
| NOVO-B.CO | Copenhagen | 2,502 | 2016-08-29 .. 2026-08-28 |

✅ Full 10-year daily history on all four Nordic venues + US, keyless. Unofficial
endpoint → stays behind a provider trait (risk R3).

## 3. Decision gate (plan M1 task 6)

**US path: solid.** EDGAR gives everything for free with two hard rules:
1. User-Agent MUST be `Name email@domain.com` (else 403).
2. `/files/` host does NOT accept `Accept-Encoding: gzip`.

**Nordic path: prices confirmed.** Fundamentals still pending the M7 ESEF spike, but
nothing here blocks the M2–M6 US-first sequence.

## 4. Open items carried into M2
- Confirm current-maturity-of-LT-debt tags for the "total debt" derivation.
- Build the tag-stitching table (per-tag date ranges) — the confirmed hard part of
  EDGAR ingestion.
- Frankfurter FX endpoint not yet spiked (trivial, but do it in M2 task 9).

## 5. M2 task 11 run results (2026-08-29, S&P 500 universe)
- **335/341 ingested ok, 1 failed (XOM), 5 skipped (smoke-test dups).** ~708s.
- Warehouse: 340 companies, 6,119 fundamentals rows (FY 2006–2026), 915,056 daily
  price rows. Zero companies with empty fundamentals.
- **XOM failure = CIK succession, not a bug.** `company_tickers.json` maps ticker
  `XOM` → CIK 2115436 ("ExxonMobil Holdings Corp", the entity from Exxon's 2025
  reincorporation), which has only 4 quarterly `10-Q` filings and **no annual 10-K
  yet**. Full history lives at the historical CIK 34088 (45 × 10-K). The normalizer
  correctly returned "no annual fundamentals" — honest refusal over silent wrongness.
  Fix (follow-up): resolve CIK succession — when a CIK has no annual history, fall
  back to the former CIK via EDGAR's submissions/former-name records. Expected to
  affect a handful of reincorporated/merged names over the full US universe.
