//! US ingest CLI — populate the warehouse for a universe of tickers.
//!
//! Usage:
//!   ingest --db data/us.sqlite --universe config/universes/sp500.tsv [--limit N] [--no-prices]
//!
//! Universe file: TSV lines of `ticker<TAB>cik<TAB>name`.
//! Resumable: companies that already have fundamentals are skipped on re-run.
//! Politeness: ~5 req/s EDGAR, ~1 req/s Yahoo.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use ss_core::model::Company;
use ss_data::cik_map::TickerEntry;
use ss_data::edgar::{EdgarClient, FundamentalsProvider};
use ss_data::yahoo::YahooClient;

const EDGAR_UA: &str = "StockScreen Research zucc@example.com";

#[derive(Debug, Default)]
struct Stats {
    ok: usize,
    failed: usize,
    skipped: usize,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let db_path = arg_val(&args, "--db").unwrap_or_else(|| "data/us.sqlite".to_string());
    let universe_path = arg_val(&args, "--universe").expect("--universe <file> required");
    let limit: usize = arg_val(&args, "--limit")
        .and_then(|s| s.parse().ok())
        .unwrap_or(usize::MAX);
    let prices = !args.iter().any(|a| a == "--no-prices");

    if let Some(parent) = PathBuf::from(&db_path).parent() {
        std::fs::create_dir_all(parent).expect("create data dir");
    }

    let universe = load_universe(&universe_path);
    println!("universe: {} tickers (limit {})", universe.len(), limit);

    let mut conn = Connection::open(&db_path).expect("open sqlite");
    ss_db::migrate(&mut conn).expect("migrate");

    let edgar = EdgarClient::new(EDGAR_UA).expect("edgar client");
    let yahoo = YahooClient::new().expect("yahoo client");

    let mut stats = Stats::default();
    let started = Instant::now();

    for (i, e) in universe.iter().take(limit).enumerate() {
        // Resumable: skip if this company already has fundamentals.
        let already = match ss_db::write::company_id_by_cik(&conn, &e.cik) {
            Ok(Some(id)) => ss_db::write::has_fundamentals(&conn, id).unwrap_or(false),
            _ => false,
        };
        if already {
            stats.skipped += 1;
            continue;
        }

        match ingest_one(&edgar, &yahoo, &mut conn, e, prices) {
            Ok(()) => stats.ok += 1,
            Err(err) => {
                stats.failed += 1;
                eprintln!("{:<10} FAIL: {}", e.ticker, err);
            }
        }

        if (i + 1) % 25 == 0 {
            println!(
                "progress {}/{} ok={} failed={} skipped={} ({:.1}s)",
                i + 1,
                universe.len().min(limit),
                stats.ok,
                stats.failed,
                stats.skipped,
                started.elapsed().as_secs_f32()
            );
        }
        std::thread::sleep(Duration::from_millis(220)); // EDGAR politeness
    }

    println!(
        "DONE in {:.1}s — ok={} failed={} skipped={}",
        started.elapsed().as_secs_f32(),
        stats.ok,
        stats.failed,
        stats.skipped
    );
}

fn ingest_one(
    edgar: &EdgarClient,
    yahoo: &YahooClient,
    conn: &mut Connection,
    e: &TickerEntry,
    prices: bool,
) -> Result<(), String> {
    // 1) Fetch (network) — do all I/O before opening the write transaction.
    let nc = edgar
        .fetch_fundamentals(&e.cik)
        .map_err(|err| err.to_string())?;
    if nc.fundamentals.is_empty() {
        return Err("no annual fundamentals".to_string());
    }
    let bars = if prices {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let start = now - 11 * 365 * 86_400;
        let b = yahoo
            .daily_prices(&e.ticker, start, now, "USD")
            .map_err(|err| err.to_string())?;
        if b.is_empty() {
            return Err("no price data".to_string());
        }
        std::thread::sleep(Duration::from_millis(800)); // Yahoo ~1 req/s
        b
    } else {
        Vec::new()
    };

    // 2) Write — one transaction, so ~2,800 inserts don't each hit autocommit fsync.
    let company = Company {
        ticker: e.ticker.clone(),
        exchange: "US".to_string(),
        country: "US".to_string(),
        name: nc.name.clone(),
        isin: None,
        cik: Some(e.cik.clone()),
        currency: "USD".to_string(),
        gics_sector: None,
        gics_industry_group: None,
        gics_industry: None,
    };
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let company_id =
        match ss_db::write::company_id_by_cik(&tx, &e.cik).map_err(|err| err.to_string())? {
            Some(id) => id,
            None => ss_db::write::insert_company(&tx, &company).map_err(|err| err.to_string())?,
        };
    for f in &nc.fundamentals {
        ss_db::write::upsert_fundamentals(&tx, company_id, f).map_err(|err| err.to_string())?;
    }
    for b in &bars {
        ss_db::write::insert_price(&tx, company_id, b).map_err(|err| err.to_string())?;
    }
    tx.commit().map_err(|err| err.to_string())?;

    Ok(())
}

fn load_universe(path: &str) -> Vec<TickerEntry> {
    let text = std::fs::read_to_string(path).expect("read universe file");
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let ticker = parts.next()?.trim().to_string();
            let cik = parts.next()?.trim().to_string();
            let name = parts.next().map(str::trim).unwrap_or_default().to_string();
            if ticker.is_empty() || cik.is_empty() {
                return None;
            }
            Some(TickerEntry { cik, ticker, name })
        })
        .collect()
}

fn arg_val(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}
