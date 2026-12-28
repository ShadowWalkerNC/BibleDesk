# HANDOFF.md — BibleDesk

## Latest handoff — 2026-12-27 (production-readiness-m5)

- **Task**: BIBLEDESK-M5 — Docker Healthcheck, Behavioral OAuth/Calendar/Gmail Tests & Docs/AI Sync
- **Commit**: working-tree (`main`)
- **Files changed**: `docker-compose.yml`, `tests/real-db-and-oauth.test.ts`, `README.md`, `ARCHITECTURE.md`, `DEPLOYMENT.md`, `SECURITY.md`, `TODO.md`, `AGENTS.md`, `STATUS.md`, `CHANGELOG.md`, `.ai/*.md`
- **Tests**: `npx tsx --test tests/real-db-and-oauth.test.ts` → passing (real PGlite migrations, cross-user ownership denial, draft-only static check, behavioral OAuth token refresh / missing refresh / `invalid_grant`, Calendar idempotent export & `privateExtendedProperty` recovery, Gmail draft `reviewed` gate & `external_draft` persistence)
- **Dependencies added**: None
- **Architecture changes**: None (test coverage, Docker healthcheck flag split, and documentation sync)
- **Known issues**: Local `data/bibledesk_pg` should be reset/re-seeded via `npm run db:seed` after full test runs and prior to UAT.
- **Remaining work**: Execute Gate 1 + Gate 2 verification and M6 live headless Chromium CDP walkthrough.
- **Senior review required**: Yes — Gate 2 reviewer/challenger audit across M1–M5 before release sign-off.

(Append new handoffs at the top; keep the last ~5, archive older ones.)
