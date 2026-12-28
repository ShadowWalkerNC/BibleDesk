# CONTEXT.md — BibleDesk

Compressed context for agents. Source files decide; this file locates.

## Map

- `src/app/` — Next.js 16 App Router pages (`/`, `/bible`, `/tv`, `/research`, `/study-resources`, `/prayer`, `/developers`, `/download`, `/pricing`, `/login`, `/mod`, `/system`, `/share/[slug]`) and API route handlers (`/api/**`)
- `src/components/` — UI components (Header, Sidebar, Study Desk, ResearchAssistant, Prayer Care, Moderation, System Hub)
- `src/db/` — Drizzle ORM schema (`schema.ts`, 35 tables), dual-mode client (`index.ts`), and seeder (`seed.ts`)
- `src/lib/` — Local Bible modules (`bible-local.ts`), Strong's/TSK data, BYOK AES-256-GCM crypto (`byok-crypto.ts`), atomic SQL rate limiter (`rate-limit.ts`), Google OAuth & Prayer Care (`google-oauth.ts`, `prayer-care.ts`), 5D AI pipeline & moderation
- `packages/sdk/` — Isomorphic TypeScript/JavaScript `@bibledesk/sdk`
- `drizzle/` — Versioned PostgreSQL migrations (`0000` + `0001_railway-migration.sql`)
- `scripts/` — `migrate.mjs` (fail-fast Docker startup migration), `doctor.mjs` (`check:env`), `build-schema-init.mjs`
- `tests/` — 13 root test files + `packages/sdk/test/sdk.test.mjs` (14 suites total)

## How it runs

- `npm run check:env` — Environment & asset integrity doctor
- `npm run dev` — Local Next.js 16 dev server (`http://localhost:3000`)
- `npm run typecheck` — `tsc --noEmit`
- `npm run lint` — `eslint`
- `npm test` — All 14 test suites (`node --test` + `tsx --test`)
- `npm run sdk:build` — Build `@bibledesk/sdk` ESM/CJS outputs
- `npm run build` — Production `next build` (standalone output)

## Gotchas

- `src/db/index.ts` caches `dbInstance` at module scope; set `PGLITE_DATA_DIR` (and unset `DATABASE_URL`) before dynamically importing `getDb()` or route handlers in isolated DB tests.
- Production BYOK encryption (`src/lib/byok-crypto.ts`) fails closed without `BYOK_ENCRYPTION_KEY` or `GOOGLE_TOKEN_ENCRYPTION_KEY` (64-hex or strict 32-byte base64).
- Remote PostgreSQL connections enforce `rejectUnauthorized: true` unless loopback or explicit `sslmode=disable`.
- BibleDesk is 100% free + BYOK; `/api/billing/checkout` and `/api/billing/portal` intentionally return HTTP `410 Gone`.
- Gmail integration uses `gmail.compose` only (`POST /api/prayer-care/followups/gmail-draft` requires `reviewed: true` and targets `/users/me/drafts`, never `/messages/send`).

## Glossary

- **5D Framework**: Locked 5-dimension study lenses — Scripture, Historical, Original Language, Theological, Practical Application.
- **BYOK**: Bring-Your-Own-Key (Gemini or Muse API key), encrypted at rest with AES-256-GCM.
- **Prayer Care**: Private JWT-authenticated prayer contacts, commitments, check-ins, ICS/Google Calendar export, and reviewed Gmail draft follow-ups.
- **Prayer Atlas**: Consent-gated public prayer map (`/prayer`), strictly separate from private Prayer Care records.
- **PGlite**: Embedded WASM PostgreSQL (`@electric-sql/pglite`) used when `DATABASE_URL` is unset.
