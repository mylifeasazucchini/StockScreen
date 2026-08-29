# StockScreen — Task Checklist

## M0 — Scaffold
- [X] 1. 4 crates + workspace + ci.sh + .gitignore + git init
- [X] 2. config TOMLs (metrics.toml, 4 presets, regions, sector_map)
- [X] 3. ss-db migrations + schema DDL + idempotency test

## M1 — US data spike
- [X] 4. EDGAR companyfacts + frames bulk-pull verified
- [X] 5. Yahoo Nordic price coverage verified
- [X] 6. Decision gate: US path solid

## M2 — US ingestion (ss-data)
- [X] 7. FundamentalsProvider trait + EDGAR impl + canonical mapping (fixture TDD)
- [X] 8. GAAP tag mapping table + dq_flags + sanity checks
- [X] 9. FX via Frankfurter
- [X] 10. CIK mapping (company_tickers) + Yahoo price ingest
- [X] 11. Full US ingest job (token bucket, watermark, resumable)

## M3 — Metrics engine (ss-core)
- [X] 12. Domain types + hand-computed golden tests per metric
- [X] 13. F-Score + Z'' vs published worked examples
- [X] 14. Consistency metrics + graceful window degradation
- [X] 15. Applicability matrix engine (from TOML)
- [X] 16. Percentile + composite scorer
- [X] 17. Full screen pipeline + per-preset snapshot tests

## M4 — DB queries + wiring
- [X] 18. Repository queries + metric_cache + screen_runs
- [X] 19. End-to-end fixture → screen test

## M5 — GUI (egui)
- [X] 20. Shell + region/sector pickers + Start Screener
- [X] 21. Results table + convergence column + tinting
- [X] 22. Detail view + "?" tooltips
- [X] 23. config/tooltips.toml
- [X] 24. Refresh data + data-health view
- [ ] 25. Settings + Advanced thresholds panel

## M6 — Hardening
- [ ] 26. Full US ingest + manual QA pass
- [ ] 27. Error surfaces + README
- [ ] 28. Milestone: USA-only app

## M7 — Nordics
- [ ] 29. Spike Nasdaq Nordic endpoints + ESEF coverage
- [ ] 30. NasdaqNordic + YahooNordic providers
- [ ] 31. iXBRL parser (EsefProvider)
- [ ] 32. sector_map.toml build-out
- [ ] 33. Wire Nordics end-to-end
- [ ] 34. Document ESEF history limitation

## M8 — v2 backlog
- [ ] Windows build, theme overlays, GUI editor, liquidity filter, backtesting, more countries, watchlist, EODHD upgrade
