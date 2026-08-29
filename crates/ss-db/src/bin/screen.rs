//! Screener CLI — load the warehouse, run every preset, print ranked results,
//! and persist them to `screen_runs`.
//!
//! Usage:
//!   screen --db data/us.sqlite --config config [--sectors config/universes/sp500_sectors.tsv]

use rusqlite::Connection;
use ss_core::config::{load_metrics_config, load_preset, ScreenPreset};
use ss_core::screen::run_screen;

const PRESETS: &[&str] = &[
    "invest_and_forget_v1",
    "classic_deep_value",
    "quality_compounder",
    "dividend_income",
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let db = arg_val(&args, "--db").unwrap_or_else(|| "data/us.sqlite".to_string());
    let cfg_dir = arg_val(&args, "--config").unwrap_or_else(|| "config".to_string());
    let sectors = arg_val(&args, "--sectors");

    let metrics =
        load_metrics_config(&read(&format!("{cfg_dir}/metrics.toml"))).expect("metrics.toml parse");
    let presets: Vec<ScreenPreset> = PRESETS
        .iter()
        .map(|n| load_preset(&read(&format!("{cfg_dir}/screens/{n}.toml"))).expect(n))
        .collect();

    let mut conn = Connection::open(&db).expect("open db");

    if let Some(sf) = sectors {
        let n = ss_db::query::enrich_sectors(&mut conn, &sf).expect("enrich sectors");
        println!("enriched sectors for {n} companies\n");
    }

    let snapshots = ss_db::query::load_snapshots(&conn).expect("load snapshots");
    println!("loaded {} screened companies", snapshots.len());

    for (i, preset) in presets.iter().enumerate() {
        let results = run_screen(&metrics, preset, &snapshots);
        let passing: Vec<_> = results.iter().filter(|r| r.passed).collect();
        println!(
            "\n== {} ==  {} / {} passed",
            PRESETS[i],
            passing.len(),
            results.len()
        );
        for r in passing.iter().take(30) {
            println!(
                "  {:<8} {:>5.1}  {:<24} {}",
                r.ticker,
                r.score,
                r.gics_sector,
                r.failed_gates
                    .iter()
                    .map(|g| g.gate.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
        ss_db::write::save_screen_run(&conn, PRESETS[i], "US", &results).expect("save run");
    }
}

fn read(p: &str) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("read {p}: {e}"))
}

fn arg_val(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}
