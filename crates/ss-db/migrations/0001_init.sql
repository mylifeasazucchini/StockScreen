-- 0001_init.sql — core warehouse schema (plan.md §5.2).
-- Applied via the migration runner (ss-db/src/migrate.rs), tracked by PRAGMA user_version.

CREATE TABLE company (
    id                  INTEGER PRIMARY KEY,
    ticker              TEXT NOT NULL,
    exchange            TEXT NOT NULL,
    country             TEXT NOT NULL,
    name                TEXT NOT NULL,
    isin                TEXT UNIQUE,
    cik                 TEXT,
    currency            TEXT NOT NULL,
    gics_sector         TEXT,
    gics_industry_group TEXT,
    gics_industry       TEXT,
    active              INTEGER NOT NULL DEFAULT 1,
    first_listed        TEXT,
    delisted_date       TEXT,
    updated_at          TEXT
);
CREATE INDEX idx_company_exchange ON company(exchange);
CREATE INDEX idx_company_sector ON company(gics_sector);

CREATE TABLE fundamentals_annual (
    company_id          INTEGER NOT NULL REFERENCES company(id),
    fiscal_year         INTEGER NOT NULL,
    fiscal_period_end   TEXT,
    source              TEXT NOT NULL,
    revenue             REAL,
    gross_profit        REAL,
    ebit                REAL,
    ebitda              REAL,
    net_income          REAL,
    ocf                 REAL,
    capex               REAL,
    fcf                 REAL,
    dividends_paid      REAL,
    total_assets        REAL,
    total_equity        REAL,
    total_debt          REAL,
    cash                REAL,
    goodwill_intangibles REAL,
    interest_expense    REAL,
    shares_diluted      REAL,
    current_assets      REAL,
    current_liabilities REAL,
    retained_earnings   REAL,
    eff_tax_rate        REAL,
    ifrs16_flag         INTEGER NOT NULL DEFAULT 0,
    dq_flags            TEXT,
    raw_json            TEXT,
    PRIMARY KEY (company_id, fiscal_year)
);

CREATE TABLE price_daily (
    company_id        INTEGER NOT NULL REFERENCES company(id),
    date              TEXT NOT NULL,
    close_local       REAL,
    adj_close         REAL,
    currency_local    TEXT,
    market_cap_local  REAL,
    PRIMARY KEY (company_id, date)
);

CREATE TABLE fx_rates (
    date  TEXT NOT NULL,
    base  TEXT NOT NULL,
    quote TEXT NOT NULL,
    rate  REAL NOT NULL,
    PRIMARY KEY (date, base, quote)
);

CREATE TABLE metric_cache (
    company_id   INTEGER NOT NULL REFERENCES company(id),
    fiscal_year  INTEGER NOT NULL,
    metric       TEXT NOT NULL,
    value        REAL,
    window_years INTEGER,
    PRIMARY KEY (company_id, fiscal_year, metric)
);

CREATE TABLE screen_runs (
    id           INTEGER PRIMARY KEY,
    screen_name  TEXT NOT NULL,
    region       TEXT NOT NULL,
    sector       TEXT,
    ran_at       TEXT NOT NULL,
    params_json  TEXT,
    results_json TEXT
);

CREATE TABLE ingest_watermarks (
    provider   TEXT NOT NULL,
    kind       TEXT NOT NULL,
    last_seen  TEXT,
    updated_at TEXT,
    PRIMARY KEY (provider, kind)
);
