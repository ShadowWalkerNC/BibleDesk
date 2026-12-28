# DECISIONS.md — BibleDesk

Architectural decision records. Check here before revisiting settled questions.

## BIBLEDESK-D-001 | 2026-11-21 | accepted | Pure Railway PostgreSQL + Drizzle ORM + Embedded PGlite Dual Mode

- **Context**: Maintaining separate Supabase SQL chains alongside local development created drift and vendor lock-in.
- **Decision**: Standardize on Drizzle ORM (`src/db/schema.ts`, 35 tables) with `drizzle/` SQL migrations, dual-mode execution (`pg.Pool` with strict TLS for remote `DATABASE_URL`, `@electric-sql/pglite` when unset), and stateless JWT auth (`src/lib/auth.ts`). Keep `supabase/` strictly as historical migration reference.
- **Consequences**: Zero-config local dev/testing via PGlite and turnkey Railway production deploys via `node scripts/migrate.mjs && node server.js`.

## BIBLEDESK-D-002 | 2026-12-25 | accepted | 100% Free + BYOK Access Model

- **Context**: Paid subscription tiers conflicted with the open-source, paywall-free mission and created UI/API contradictions.
- **Decision**: Operate 100% free + BYOK (5 free daily hosted Gemini answers for signed-in users; unlimited with personal Gemini or Muse key). `getUserTier()` defaults to `'free'`, and `/api/billing/checkout` + `/api/billing/portal` return `410 Gone`.
- **Consequences**: No billing barriers to core study; quota enforcement focuses strictly on preventing abuse of server-hosted AI keys.

## BIBLEDESK-D-003 | 2026-12-25 | accepted | Fail-Closed Security Boundaries (BYOK Crypto, DB TLS, Rate Limit, Draft-Only Gmail)

- **Context**: Production hardening required eliminating silent secret fallbacks, unverified TLS, non-atomic rate limits, and accidental auto-send surfaces.
- **Decision**: Require dedicated 32-byte `BYOK_ENCRYPTION_KEY`/`GOOGLE_TOKEN_ENCRYPTION_KEY` in production, enforce `rejectUnauthorized: true` for remote DBs, use atomic SQL conditional upserts for rate limiting (failing closed on DB errors), derive Prayer Care ownership exclusively from verified JWTs, and restrict Gmail integration to `gmail.compose` `/users/me/drafts` after `reviewed: true`.
- **Consequences**: Misconfigured production secrets fail loudly instead of silently degrading; personal prayer data and external email drafts stay strictly under user control.
