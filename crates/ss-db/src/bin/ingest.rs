//! US ingest CLI — populate the warehouse for a universe of tickers.
//!
//! Usage:
//!   ingest --db data/us.sqlite --universe config/universes/sp500.tsv [--limit N] [--no-prices]
//!
//! Universe file: TSV lines of `ticker<TAB>cik<TAB>name`.
//! The actual job logic lives in `ss_db::ingest` (shared with the GUI refresh);
//! this binary is just flags + pretty printing.

use ss_data::cik_map::TickerEntry;
use ss_data::edgar::EdgarClient;
use ss_data::yahoo::YahooClient;

const EDGAR_UA: &str = "StockScreen Research zucc@example.com";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let db_path = arg_val(&args, "--db").unwrap_or_else(|| "data/us.sqlite".to_string());
    let universe_path = arg_val(&args, "--universe").expect("--universe <file> required");
    let limit: usize = arg_val(&args, "--limit")
        .and_then(|s| s.parse().ok())
        .unwrap_or(usize::MAX);
    let prices = !args.iter().any(|a| a == "--no-prices");

    if let Some(parent) = std::path::PathBuf::from(&db_path).parent() {
        std::fs::create_dir_all(parent).expect("create data dir");
    }

    let universe = load_universe(&universe_path);
    println!("universe: {} tickers (limit {})", universe.len(), limit);
    let universe: Vec<TickerEntry> = universe.into_iter().take(limit).collect();

    let edgar = EdgarClient::new(EDGAR_UA).expect("edgar client");
    let yahoo = YahooClient::new().expect("yahoo client");

    let job = ss_db::ingest::IngestJob {
        db_path,
        universe,
        edgar: &edgar,
        prices: &yahoo,
        fetch_prices: prices,
        edgar_delay_ms: 220, // EDGAR politeness (~4 req/s)
        price_delay_ms: 800, // Yahoo ~1 req/s
    };

    let report = ss_db::ingest::run_ingest(
        &job,
        |p| {
            if p.done % 25 == 0 {
                println!(
                    "progress {}/{} ok={} failed={} skipped={}",
                    p.done, p.total, p.ok, p.failed, p.skipped
                );
            }
            // Print each failure as it happens (matches old CLI behaviour).
            // `failures` in the final report covers the summary; per-ticker errors
            // are streamed through the report.
        },
        || false,
    )
    .expect("ingest run");

    eprintln!("--- failures ---");
    for (ticker, err) in &report.failures {
        eprintln!("{ticker:<10} FAIL: {err}");
    }
    println!(
        "DONE in {:.1}s — ok={} failed={} skipped={}",
        report.elapsed_secs, report.ok, report.failed, report.skipped
    );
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
