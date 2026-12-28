# PROJECT.md — BibleDesk

- **Purpose**: Open-source, local-first Bible study platform (6 public-domain translations, Strong's Greek/Hebrew lexicons, TSK cross-references, bidirectional knowledge graph) with an optional 5-dimension AI assistant, Open REST API, MCP server, and private Prayer Care.
- **Remote**: https://github.com/ShadowWalkerNC/BibleDesk.git
- **Branch**: main
- **Family**: business | **Status**: active
- **Stack**: TypeScript · Next.js 16.3.5 (App Router, standalone) · React 19 · Drizzle ORM · PostgreSQL / PGlite
- **Package manager**: npm (`package.json`, `AGENTS.md`, `README.md`)
- **Deploys to**: Railway (`https://bibledesk.up.railway.app`) via `railway.json` + multi-stage `Dockerfile`, or self-hosted via `docker-compose.yml`

## Boundaries

In scope: Local-first Scripture reading & search across 66 books, Strong's & TSK study tools, 5-dimension AI answers & Research Assistant, personal notes/collections, moderation & share pages, REST API + `@bibledesk/sdk` + MCP server, Sigil HMAC webhook, Prayer Atlas (consent-gated) & private Prayer Care (ICS, Google Calendar, reviewed Gmail drafts), `/tv` ten-foot reader.
Out of scope: Paid Stripe subscriptions (`/api/billing/*` disabled with `410`), automatic Gmail sending, sermons/church/creator suites, worship radio, Discord/WhatsApp server bots, and native Android/Electron/Chrome extension releases (parked in `archive/`).

## Key locations

- `src/app/` — App Router pages & `/api/**` routes
- `src/components/` — Study Desk, Research, Prayer, Moderation, System Hub components
- `src/db/` — Drizzle schema (`schema.ts`), DB client (`index.ts`), seeder (`seed.ts`)
- `src/lib/` — Core domain logic, crypto, rate-limiting, Google OAuth, Bible modules
- `packages/sdk/` — `@bibledesk/sdk` TypeScript client
- `drizzle/` — Versioned PostgreSQL migrations
- `tests/` — Automated unit, DB, API, security, and behavioral test suites
