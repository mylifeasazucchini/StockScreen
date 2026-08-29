//! Warehouse ingest library (plan.md M5 task 24) — the same job the CLI runs,
//! extracted so the GUI can run it on a background thread with progress,
//! cancellation and a final report. egui-free and network-mockable: the
//! providers are passed in as trait objects, so tests run fully offline.
//!
//! Politeness limits are unchanged from the CLI: ~4 req/s EDGAR (220 ms),
//! ~1 req/s Yahoo (800 ms).

use std::time::Duration;

use rusqlite::Connection;
use ss_core::model::{Company, PriceBar};
use ss_data::cik_map::TickerEntry;
use ss_data::edgar::{EdgarError, FundamentalsProvider, NormalizedCompany};
use ss_data::yahoo::PriceProvider;

use crate::write;

/// Ticker-level outcome streamed by the ingest loop.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Ok,
    Skipped,
    Failed(String),
}

/// Progress snapshot streamed to the caller after each ticker.
#[derive(Debug, Clone)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub current_ticker: String,
    pub ok: usize,
    pub failed: usize,
    pub skipped: usize,
}

/// Final ingest report.
#[derive(Debug, Clone, Default)]
pub struct IngestReport {
    pub ok: usize,
    pub failed: usize,
    pub skipped: usize,
    /// (ticker, error) pairs for anything that failed.
    pub failures: Vec<(String, String)>,
    pub cancelled: bool,
    pub elapsed_secs: f64,
}

/// Everything the ingest job needs. `edgar` / `prices` are the live providers
/// in production; tests pass offline fakes.
pub struct IngestJob<'a> {
    pub db_path: String,
    pub universe: Vec<TickerEntry>,
    pub edgar: &'a dyn FundamentalsProvider,
    pub prices: &'a dyn PriceProvider,
    pub fetch_prices: bool,
    /// Override the politeness sleeps (tests pass 0 ms).
    pub edgar_delay_ms: u64,
    pub price_delay_ms: u64,
}

/// Run the ingest over the universe, resumable (companies that already have
/// fundamentals are skipped). `on_progress` fires after each ticker;
/// `cancelled()` is polled between tickers.
pub fn run_ingest<F, C>(
    job: &IngestJob,
    mut on_progress: F,
    cancelled: C,
) -> Result<IngestReport, String>
where
    F: FnMut(&Progress),
    C: Fn() -> bool,
{
    let started = std::time::Instant::now();
    let mut report = IngestReport::default();
    let total = job.universe.len();

    let mut conn = Connection::open(&job.db_path).map_err(|e| e.to_string())?;
    crate::migrate(&mut conn).map_err(|e| e.to_string())?;

    for (i, entry) in job.universe.iter().enumerate() {
        if cancelled() {
            report.cancelled = true;
            break;
        }

        // Resumable: skip companies that already have fundamentals.
        let already = match write::company_id_by_cik(&conn, &entry.cik) {
            Ok(Some(id)) => write::has_fundamentals(&conn, id).unwrap_or(false),
            _ => false,
        };

        let outcome = if already {
            Outcome::Skipped
        } else {
            match ingest_one(job, &mut conn, entry) {
                Ok(()) => Outcome::Ok,
                Err(e) => Outcome::Failed(e),
            }
        };

        match &outcome {
            Outcome::Ok => report.ok += 1,
            Outcome::Skipped => report.skipped += 1,
            Outcome::Failed(e) => {
                report.failed += 1;
                report.failures.push((entry.ticker.clone(), e.clone()));
            }
        }

        on_progress(&Progress {
            done: i + 1,
            total,
            current_ticker: entry.ticker.clone(),
            ok: report.ok,
            failed: report.failed,
            skipped: report.skipped,
        });

        if !matches!(outcome, Outcome::Skipped) {
            std::thread::sleep(Duration::from_millis(job.edgar_delay_ms));
        }
    }

    report.elapsed_secs = started.elapsed().as_secs_f64();
    Ok(report)
}

/// Fetch then persist one company (all network I/O before the write tx).
fn ingest_one(job: &IngestJob, conn: &mut Connection, entry: &TickerEntry) -> Result<(), String> {
    let nc = job
        .edgar
        .fetch_fundamentals(&entry.cik)
        .map_err(|e| e.to_string())?;
    if nc.fundamentals.is_empty() {
        return Err("no annual fundamentals".to_string());
    }

    let bars = if job.fetch_prices {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let start = now - 11 * 365 * 86_400;
        let b = job
            .prices
            .daily_prices(&entry.ticker, start, now, "USD")
            .map_err(|e| e.to_string())?;
        if b.is_empty() {
            return Err("no price data".to_string());
        }
        std::thread::sleep(Duration::from_millis(job.price_delay_ms));
        b
    } else {
        Vec::new()
    };

    persist(conn, entry, &nc, &bars)
}

/// Pure DB write — also directly testable.
pub fn persist(
    conn: &mut Connection,
    entry: &TickerEntry,
    nc: &NormalizedCompany,
    bars: &[PriceBar],
) -> Result<(), String> {
    let company = Company {
        ticker: entry.ticker.clone(),
        exchange: "US".to_string(),
        country: "US".to_string(),
        name: nc.name.clone(),
        isin: None,
        cik: Some(entry.cik.clone()),
        currency: "USD".to_string(),
        gics_sector: None,
        gics_industry_group: None,
        gics_industry: None,
    };
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let company_id = match write::company_id_by_cik(&tx, &entry.cik).map_err(|e| e.to_string())? {
        Some(id) => id,
        None => write::insert_company(&tx, &company).map_err(|e| e.to_string())?,
    };
    for f in &nc.fundamentals {
        write::upsert_fundamentals(&tx, company_id, f).map_err(|e| e.to_string())?;
    }
    for b in bars {
        write::insert_price(&tx, company_id, b).map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

// Silence the unused-import lint for the error type re-export consumers use.
#[allow(unused_imports)]
use EdgarError as _EdgarErrorReexport;

impl IngestReport {
    /// Tickers processed before cancel/finish.
    pub fn done_count(&self) -> usize {
        self.ok + self.failed + self.skipped
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss_core::model::{FundamentalsAnnual, PriceBar};
    use ss_data::edgar::NormalizedCompany;

    struct FakeEdgar;
    impl FundamentalsProvider for FakeEdgar {
        fn fetch_fundamentals(&self, cik: &str) -> Result<NormalizedCompany, EdgarError> {
            if cik == "1" {
                // OK company with one year of fundamentals
                Ok(NormalizedCompany {
                    cik: "1".into(),
                    name: "Test Co".into(),
                    tickers: vec!["TST".into()],
                    fundamentals: vec![FundamentalsAnnual {
                        fiscal_year: 2024,
                        source: "fake".into(),
                        revenue: Some(1000.0),
                        ..Default::default()
                    }],
                })
            } else if cik == "2" {
                // Fails: EDGAR returns no fundamentals
                Ok(NormalizedCompany {
                    cik: "2".into(),
                    name: "Empty Co".into(),
                    tickers: vec!["EMP".into()],
                    fundamentals: vec![],
                })
            } else {
                Err(EdgarError::Missing("network down".into()))
            }
        }
    }

    struct FakePrices;
    impl PriceProvider for FakePrices {
        fn daily_prices(
            &self,
            _symbol: &str,
            _p1: i64,
            _p2: i64,
            _cur: &str,
        ) -> Result<Vec<PriceBar>, ss_data::yahoo::YahooError> {
            Ok(vec![PriceBar {
                date: "2026-08-29".into(),
                close: 10.0,
                adj_close: Some(10.0),
                currency: "USD".into(),
            }])
        }
    }

    fn entry(cik: &str, ticker: &str) -> TickerEntry {
        TickerEntry {
            cik: cik.into(),
            ticker: ticker.into(),
            name: ticker.into(),
        }
    }

    /// Each test gets a unique temp-file DB so parallel test runs don't collide.
    fn temp_db(tag: &str) -> String {
        let path =
            std::env::temp_dir().join(format!("ss-ingest-{}-{}.sqlite", std::process::id(), tag));
        let _ = std::fs::remove_file(&path);
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn ingest_persists_and_reports() {
        let db = temp_db("persist");
        let universe = vec![entry("1", "TST"), entry("2", "EMP"), entry("3", "ERR")];
        let edgar = FakeEdgar;
        let prices = FakePrices;
        let j = IngestJob {
            db_path: db.clone(),
            universe,
            edgar: &edgar,
            prices: &prices,
            fetch_prices: true,
            edgar_delay_ms: 0,
            price_delay_ms: 0,
        };
        let mut last: Option<Progress> = None;
        let report = run_ingest(&j, |p| last = Some(p.clone()), || false).unwrap();
        assert_eq!(report.ok, 1);
        assert_eq!(report.failed, 2);
        assert_eq!(report.skipped, 0);
        // One OK (cik 1), one empty-fundamentals failure (cik 2), one network failure (cik 3).
        assert_eq!(report.failures.len(), 2);
        assert!(last.is_some());
        assert_eq!(last.unwrap().total, 3);
    }

    #[test]
    fn ingest_is_resumable_and_cancellable() {
        let db = temp_db("resume");
        let universe = vec![entry("1", "TST")];
        let edgar = FakeEdgar;
        let prices = FakePrices;
        let j = IngestJob {
            db_path: db.clone(),
            universe: universe.clone(),
            edgar: &edgar,
            prices: &prices,
            fetch_prices: true,
            edgar_delay_ms: 0,
            price_delay_ms: 0,
        };
        let r1 = run_ingest(&j, |_| {}, || false).unwrap();
        assert_eq!(r1.ok, 1);
        assert_eq!(r1.skipped, 0);
        let r2 = run_ingest(&j, |_| {}, || false).unwrap();
        assert_eq!(r2.ok, 0);
        assert_eq!(r2.skipped, 1);
        // Cancel immediately: nothing done.
        let r3 = run_ingest(&j, |_| {}, || true).unwrap();
        assert!(r3.cancelled);
        assert_eq!(r3.done_count(), 0);
        let _ = std::fs::remove_file(&db);
    }
}
