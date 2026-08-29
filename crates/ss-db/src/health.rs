//! Warehouse health report (plan.md M5 task 24) — answers "is my local data
//! usable for screening?" without hitting the network. egui-free.

use rusqlite::Connection;

/// Snapshot of warehouse freshness/coverage. All fields are cheap counts/max
/// queries that run in well under a millisecond on the S&P 500 warehouse.
#[derive(Debug, Clone, Default)]
pub struct HealthReport {
    pub companies: usize,
    /// Companies with >= 1 year of fundamentals.
    pub with_fundamentals: usize,
    /// Companies with >= 1 price bar.
    pub with_prices: usize,
    /// Latest price date across the warehouse, `YYYY-MM-DD`.
    pub latest_price: Option<String>,
    /// Days between `latest_price` and today (negative = future-dated data).
    pub price_age_days: Option<u32>,
    /// Companies whose most recent fundamentals are older than N years (default 3).
    pub stale_fundamentals: usize,
}

impl HealthReport {
    /// True when the warehouse has enough data to run a screen.
    pub fn is_usable(&self) -> bool {
        self.companies > 0 && self.with_fundamentals > 0 && self.with_prices > 0
    }

    /// One-line human summary for the UI chip.
    pub fn headline(&self) -> String {
        match (&self.latest_price, self.price_age_days) {
            (Some(d), Some(age)) => format!("{d} · {age}d old"),
            _ => "no price data".to_string(),
        }
    }
}

/// Compute health from an open connection. `today_unix` lets tests pin the clock.
pub fn health_report(conn: &Connection, today_unix: i64) -> rusqlite::Result<HealthReport> {
    let mut r = HealthReport {
        companies: count(conn, "SELECT count(*) FROM company")?,
        with_fundamentals: count(
            conn,
            "SELECT count(DISTINCT company_id) FROM fundamentals_annual",
        )?,
        with_prices: count(conn, "SELECT count(DISTINCT company_id) FROM price_daily")?,
        ..Default::default()
    };

    conn.query_row("SELECT max(date) FROM price_daily", [], |row| {
        r.latest_price = row.get::<_, Option<String>>(0)?;
        Ok(())
    })?;

    if let Some(latest) = r.latest_price.clone() {
        if let Ok(d) = chrono::NaiveDate::parse_from_str(&latest, "%Y-%m-%d") {
            let latest_unix = d
                .and_hms_opt(0, 0, 0)
                .map(|t| t.and_utc().timestamp())
                .unwrap_or(0);
            let age = (today_unix - latest_unix) / 86_400;
            r.price_age_days = Some(age.max(0) as u32);
        }
    }

    r.stale_fundamentals = count(
        conn,
        "SELECT count(*) FROM (
            SELECT company_id, max(fiscal_year) AS fy
            FROM fundamentals_annual GROUP BY company_id
            HAVING fy < strftime('%Y','now') - 3
        )",
    )?;
    Ok(r)
}

fn count(conn: &Connection, sql: &str) -> rusqlite::Result<usize> {
    Ok(conn.query_row(sql, [], |r| r.get::<_, i64>(0))? as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest;
    use ss_core::model::{FundamentalsAnnual, PriceBar};
    use ss_data::cik_map::TickerEntry;
    use ss_data::edgar::{EdgarError, FundamentalsProvider, NormalizedCompany};
    use ss_data::yahoo::PriceProvider as _;

    struct FakeEdgar;
    impl FundamentalsProvider for FakeEdgar {
        fn fetch_fundamentals(&self, _cik: &str) -> Result<NormalizedCompany, EdgarError> {
            Ok(NormalizedCompany {
                cik: "1".into(),
                name: "Test".into(),
                tickers: vec!["TST".into()],
                fundamentals: vec![FundamentalsAnnual {
                    fiscal_year: 2024,
                    source: "fake".into(),
                    revenue: Some(100.0),
                    ..Default::default()
                }],
            })
        }
    }
    struct FakePrices;
    impl ss_data::yahoo::PriceProvider for FakePrices {
        fn daily_prices(
            &self,
            _s: &str,
            _p1: i64,
            _p2: i64,
            _c: &str,
        ) -> Result<Vec<PriceBar>, ss_data::yahoo::YahooError> {
            Ok(vec![PriceBar {
                date: "2026-08-01".into(),
                close: 10.0,
                adj_close: Some(10.0),
                currency: "USD".into(),
            }])
        }
    }

    #[test]
    fn health_reports_freshness_and_coverage() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::migrate(&mut conn).unwrap();
        let entry = TickerEntry {
            cik: "1".into(),
            ticker: "TST".into(),
            name: "Test".into(),
        };
        let nc = FakeEdgar.fetch_fundamentals("1").unwrap();
        let bars = FakePrices.daily_prices("TST", 0, 0, "USD").unwrap();
        ingest::persist(&mut conn, &entry, &nc, &bars).unwrap();

        // 2026-08-29 (a Saturday) as "today".
        let today = chrono::NaiveDate::from_ymd_opt(2026, 8, 29)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let r = health_report(&conn, today).unwrap();
        assert_eq!(r.companies, 1);
        assert_eq!(r.with_fundamentals, 1);
        assert_eq!(r.with_prices, 1);
        assert_eq!(r.latest_price.as_deref(), Some("2026-08-01"));
        assert_eq!(r.price_age_days, Some(28));
        assert!(r.is_usable());
        assert_eq!(r.headline(), "2026-08-01 · 28d old");
    }

    #[test]
    fn health_on_empty_warehouse() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::migrate(&mut conn).unwrap();
        let r = health_report(&conn, 0).unwrap();
        assert_eq!(r.companies, 0);
        assert!(!r.is_usable());
        assert_eq!(r.headline(), "no price data");
    }
}
