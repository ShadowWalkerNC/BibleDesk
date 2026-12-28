# CHECKPOINT.md — BibleDesk

## CHECKPOINT-2026-12-27 — 2026-12-27

- **Commit**: working-tree (branch `main`, production readiness milestones M1–M5)
- **State hash**: verified via `npm run typecheck`, `npm run lint`, `npm test`, `npm run sdk:build`, and `npm run build`
- **Tests**: 14 automated test files across unit, DB, API, security boundaries, BYOK crypto, DB TLS, rate-limiting/quota, moderation/share, reader persistence, OAuth/Prayer Care, TV, VOTD, SDK, and E2E critical path
- **Resume**: Run full Gate 1 + Gate 2 verification, reset/re-seed `data/bibledesk_pg` (`npm run db:seed`), and execute M6 live headless Chromium CDP walkthrough
- **Data notes**: Drizzle schema (`drizzle/0000` + `drizzle/0001_railway-migration.sql`, 35 tables) auto-applied via `scripts/migrate.mjs` or `ensureSchema()`; local dev/UAT embedded PGlite DB lives in `data/bibledesk_pg`
