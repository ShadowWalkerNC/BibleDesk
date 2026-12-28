# STATE.md — BibleDesk

_Last updated: 2026-12-27_

## Current state

- **Platform:** Next.js 16.3.5 (React 19) standalone app deployed via `Dockerfile` (`node scripts/migrate.mjs && node server.js`) and `docker-compose.yml`.
- **Database:** Drizzle ORM (`35` tables in `drizzle/0000` + `drizzle/0001_railway-migration.sql`), dual-mode Railway PostgreSQL (`rejectUnauthorized: true` TLS) and embedded PGlite.
- **Access Model:** 100% free + BYOK (5 free daily server Gemini answers for signed-in users; unlimited with AES-256-GCM encrypted personal Gemini or Muse key). Paid checkout/portal routes return `410 Gone`.
- **Security Hardening:** Fail-closed production BYOK encryption, strict remote Postgres TLS, atomic SQL rate limiter with fail-closed auth limits, gated `/api/system/diagnostics` & `/api/system/repair`, JWT-derived Prayer Care ownership, and draft-only Gmail (`gmail.compose`, `reviewed: true` required).
- **Test Suite:** 14 automated test suites covering security boundaries, `@bibledesk/sdk`, 5D evidence, DB schema, core APIs, critical path E2E, TV/VOTD, BYOK crypto, DB TLS, rate-limiting & quota, moderation & sharing, reader persistence, and real PGlite + Google OAuth/Calendar/Gmail behavioral flows.

## In progress

- Final production-readiness Gate 1 + Gate 2 verification and M6 live headless Chromium CDP walkthrough (`http://127.0.0.1:3099` and `http://localhost:3099`).

## Known issues

- Full verse-level Greek/Hebrew morphological tagging corpus (OSHB / tagged GNT) is not yet ingested; Strong's lookups work by number.
- Full PWA offline caching (service worker) is not yet added; bundled Scripture reading/search works locally without network calls.
- Post-test local `data/bibledesk_pg` requires `npm run db:seed` reset prior to live UAT.

## Last verified

- `npx tsx --test tests/real-db-and-oauth.test.ts`: passing (2026-12-27)
- Canonical Gate 1 suite (`check:env`, `typecheck`, `lint`, `test`, `sdk:build`, `build`): pending final Milestone M6 gate run.
