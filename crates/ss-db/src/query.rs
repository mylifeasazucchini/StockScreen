//! Warehouse read queries — load companies, fundamentals, and prices into the
//! shapes the screen engine consumes (plan.md M4 task 18).

use rusqlite::{Connection, OptionalExtension};
use ss_core::model::FundamentalsAnnual;
use ss_core::screen::CompanySnapshot;

/// Load every company (with sector + price + full fundamentals) as a
/// `CompanySnapshot`, ready for `run_screen`. Skips companies with no sector or
/// no price (can't be screened).
pub fn load_snapshots(conn: &Connection) -> rusqlite::Result<Vec<CompanySnapshot>> {
    let mut stmt =
        conn.prepare("SELECT id, ticker, name, gics_sector FROM company WHERE active = 1")?;
    let rows: Vec<(i64, String, Option<String>, Option<String>)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;

    let mut out = Vec::with_capacity(rows.len());
    for (id, ticker, name, sector) in rows {
        let Some(sector) = sector else { continue };
        let Some(price) = latest_price(conn, id)? else {
            continue;
        };
        let fundamentals = load_fundamentals(conn, id)?;
        if fundamentals.is_empty() {
            continue;
        }
        // Peer set = GICS sector (11 sectors, ~20-80 names each). Sub-industry is
        // too fine for percentile ranking — plan.md C2.
        out.push(CompanySnapshot {
            name: name.unwrap_or_else(|| ticker.clone()),
            ticker,
            gics_sector: sector.clone(),
            peer_key: sector,
            fundamentals,
            price,
        });
    }
    Ok(out)
}

fn latest_price(conn: &Connection, company_id: i64) -> rusqlite::Result<Option<f64>> {
    conn.query_row(
        "SELECT close_local FROM price_daily WHERE company_id = ?1 ORDER BY date DESC LIMIT 1",
        [company_id],
        |r| r.get(0),
    )
    .optional()
}

fn load_fundamentals(
    conn: &Connection,
    company_id: i64,
) -> rusqlite::Result<Vec<FundamentalsAnnual>> {
    let mut stmt = conn.prepare(
        "SELECT fiscal_year, fiscal_period_end, source, revenue, gross_profit, ebit, ebitda,
                net_income, ocf, capex, fcf, dividends_paid, total_assets, total_equity,
                total_debt, cash, goodwill_intangibles, interest_expense, shares_diluted,
                current_assets, current_liabilities, retained_earnings, eff_tax_rate, dq_flags
         FROM fundamentals_annual WHERE company_id = ?1 ORDER BY fiscal_year ASC",
    )?;
    let rows = stmt.query_map([company_id], |r| {
        Ok(FundamentalsAnnual {
            fiscal_year: r.get(0)?,
            fiscal_period_end: r.get(1)?,
            source: r.get(2)?,
            revenue: r.get(3)?,
            gross_profit: r.get(4)?,
            ebit: r.get(5)?,
            ebitda: r.get(6)?,
            net_income: r.get(7)?,
            ocf: r.get(8)?,
            capex: r.get(9)?,
            fcf: r.get(10)?,
            dividends_paid: r.get(11)?,
            total_assets: r.get(12)?,
            total_equity: r.get(13)?,
            total_debt: r.get(14)?,
            cash: r.get(15)?,
            goodwill_intangibles: r.get(16)?,
            interest_expense: r.get(17)?,
            shares_diluted: r.get(18)?,
            current_assets: r.get(19)?,
            current_liabilities: r.get(20)?,
            retained_earnings: r.get(21)?,
            eff_tax_rate: r.get(22)?,
            dq_flags: split_flags(r.get(23)?),
        })
    })?;
    rows.collect()
}

fn split_flags(s: Option<String>) -> Vec<String> {
    s.map(|s| {
        s.split(',')
            .filter(|x| !x.is_empty())
            .map(String::from)
            .collect()
    })
    .unwrap_or_default()
}

/// List GICS sectors present in the warehouse with their covered-company counts,
/// sorted descending by count (for the GUI sector picker).
pub fn load_sectors(conn: &Connection) -> rusqlite::Result<Vec<(String, usize)>> {
    let mut stmt = conn.prepare(
        "SELECT gics_sector, COUNT(*) FROM company
         WHERE active = 1 AND gics_sector IS NOT NULL
         GROUP BY gics_sector ORDER BY COUNT(*) DESC",
    )?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<(String, usize)>, _>>()?;
    Ok(rows)
}

/// Update `company.gics_sector` / `gics_industry_group` from a TSV of
/// `ticker<TAB>sector<TAB>sub_industry`. Returns how many rows were updated.
pub fn enrich_sectors(conn: &Connection, path: &str) -> Result<usize, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut updated = 0;
    for line in text.lines() {
        let mut parts = line.split('\t');
        let ticker = parts.next().unwrap_or("").trim();
        let sector = parts.next().unwrap_or("").trim();
        let industry = parts.next().unwrap_or("").trim();
        if ticker.is_empty() || sector.is_empty() {
            continue;
        }
        let n = conn
            .execute(
                "UPDATE company SET gics_sector = ?1, gics_industry_group = ?2 WHERE ticker = ?3",
                [sector, industry, ticker],
            )
            .map_err(|e| e.to_string())?;
        updated += n;
    }
    Ok(updated)
}
