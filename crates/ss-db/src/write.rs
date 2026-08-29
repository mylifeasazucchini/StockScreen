//! Warehouse write helpers used by the ingest job (plan.md M2 task 11).
//! Read/repository queries land in M4.

use rusqlite::{params, Connection, OptionalExtension};
use ss_core::model::{Company, FundamentalsAnnual, PriceBar};

/// Look up a company id by CIK (US). Returns `None` if not present.
pub fn company_id_by_cik(conn: &Connection, cik: &str) -> rusqlite::Result<Option<i64>> {
    conn.query_row("SELECT id FROM company WHERE cik = ?1", params![cik], |r| {
        r.get(0)
    })
    .optional()
}

/// Insert a company, returning its row id.
pub fn insert_company(conn: &Connection, c: &Company) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO company
         (ticker, exchange, country, name, isin, cik, currency,
          gics_sector, gics_industry_group, gics_industry)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            c.ticker,
            c.exchange,
            c.country,
            c.name,
            c.isin,
            c.cik,
            c.currency,
            c.gics_sector,
            c.gics_industry_group,
            c.gics_industry,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Whether a company already has at least one year of fundamentals (resume check).
pub fn has_fundamentals(conn: &Connection, company_id: i64) -> rusqlite::Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM fundamentals_annual WHERE company_id = ?1",
        params![company_id],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// Insert-or-replace one fiscal year of fundamentals.
pub fn upsert_fundamentals(
    conn: &Connection,
    company_id: i64,
    f: &FundamentalsAnnual,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO fundamentals_annual
         (company_id, fiscal_year, fiscal_period_end, source, revenue, gross_profit,
          ebit, ebitda, net_income, ocf, capex, fcf, dividends_paid, total_assets,
          total_equity, total_debt, cash, goodwill_intangibles, interest_expense,
          shares_diluted, current_assets, current_liabilities, retained_earnings,
          eff_tax_rate, ifrs16_flag, dq_flags, raw_json)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,0,?25,'')",
        params![
            company_id,
            f.fiscal_year,
            f.fiscal_period_end,
            f.source,
            f.revenue,
            f.gross_profit,
            f.ebit,
            f.ebitda,
            f.net_income,
            f.ocf,
            f.capex,
            f.fcf,
            f.dividends_paid,
            f.total_assets,
            f.total_equity,
            f.total_debt,
            f.cash,
            f.goodwill_intangibles,
            f.interest_expense,
            f.shares_diluted,
            f.current_assets,
            f.current_liabilities,
            f.retained_earnings,
            f.eff_tax_rate,
            f.dq_flags.join(","),
        ],
    )?;
    Ok(())
}

/// Insert one daily price bar (ignores duplicates).
pub fn insert_price(conn: &Connection, company_id: i64, p: &PriceBar) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO price_daily
         (company_id, date, close_local, adj_close, currency_local, market_cap_local)
         VALUES (?1,?2,?3,?4,?5,NULL)",
        params![company_id, p.date, p.close, p.adj_close, p.currency],
    )?;
    Ok(())
}

/// Persist a screen run (compact summary of results) for auditability.
pub fn save_screen_run(
    conn: &Connection,
    screen_name: &str,
    region: &str,
    results: &[ss_core::screen::ScreenResult],
) -> rusqlite::Result<()> {
    let ran_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string();
    let summary: Vec<serde_json::Value> = results
        .iter()
        .map(|r| {
            serde_json::json!({
                "ticker": r.ticker,
                "score": (r.score * 10.0).round() / 10.0,
                "passed": r.passed,
                "sector": r.gics_sector,
                "failed": r.failed_gates.iter().map(|g| g.gate.clone()).collect::<Vec<_>>(),
            })
        })
        .collect();
    let results_json = serde_json::to_string(&summary).unwrap_or_else(|_| "[]".into());
    conn.execute(
        "INSERT INTO screen_runs (screen_name, region, sector, ran_at, params_json, results_json)
         VALUES (?1, ?2, NULL, ?3, '{}', ?4)",
        params![screen_name, region, ran_at, results_json],
    )?;
    Ok(())
}
