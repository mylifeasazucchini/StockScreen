//! Schema migration runner.
//!
//! Migrations are plain SQL files applied in order, tracked by SQLite's
//! `PRAGMA user_version`. Re-running is a no-op (idempotent), which is what the
//! test below pins down.

use rusqlite::Connection;

/// Ordered migrations. Index `i` corresponds to `user_version = i + 1`.
pub const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    // add future migrations here, never edit an already-released one
];

/// Current schema version (= number of migrations).
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

/// Apply any pending migrations to `conn`. Safe to call repeatedly.
pub fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;

    for (i, sql) in MIGRATIONS.iter().enumerate() {
        let target = (i + 1) as i64;
        if target > current {
            conn.execute_batch(sql)?;
            conn.pragma_update(None, "user_version", target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user_version(conn: &Connection) -> i64 {
        conn.query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn migrations_reach_schema_version() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(user_version(&conn), SCHEMA_VERSION);
    }

    #[test]
    fn migrations_are_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        migrate(&mut conn).unwrap(); // re-run must not error or change version
        assert_eq!(user_version(&conn), SCHEMA_VERSION);
    }

    #[test]
    fn all_core_tables_exist() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        for table in [
            "company",
            "fundamentals_annual",
            "price_daily",
            "fx_rates",
            "metric_cache",
            "screen_runs",
            "ingest_watermarks",
        ] {
            let n: i64 = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "table `{table}` missing");
        }
    }
}
