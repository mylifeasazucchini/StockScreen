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
