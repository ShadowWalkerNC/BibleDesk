---
name: bibledesk-ops
description: "BibleDesk development, Drizzle ORM migrations, Strong's lexicon data pipelines, PGlite/PostgreSQL database ops, and theological evidence test suite. Use when working on BibleDesk Next.js 16 app, Drizzle schemas, Verse-of-the-Day, 3D text viewer, or security boundary testing."
tools: run_command, Bash
---

# BibleDesk Platform Operations

Specialized workflows for BibleDesk — Bible-first study platform with 5-dimension AI assistant, Strong's lexicons, knowledge graphs, and Drizzle ORM.

## Core Architectural Boundaries

1. **Theological & Evidence Integrity**:
   - Every Bible passage citation and Strong's lexicon mapping must be verifiable and immutable.
   - `evidence.test.ts` and `tests/critical-path.test.ts` test theological parsing and verse mapping; never bypass or weaken these assertions.
2. **Security & Rate Boundaries**:
   - `tests/security-boundaries.test.mjs` validates token allowances, public vs member rate limiting, and JWT sessions.
3. **Drizzle ORM as Canonical Schema**:
   - `src/db/schema.ts` is the source of truth. All PostgreSQL and PGlite instances are synchronized via `drizzle-kit`.

---

## Primary Commands

### 1. Environment Diagnostics & Testing
```powershell
# Run environment doctor (checks .env, database connectivity, local Bible data files, AI readiness)
npm run check:env

# Run full multi-suite automated tests (security boundaries, SDK, evidence, DB, API, critical path)
npm test

# Run isolated unit tests (evidence & database)
npm run test:unit

# Run security boundary & authorization test
npm run test:security

# Run critical path end-to-end integration test
npm run test:e2e
```

### 2. Drizzle Database Lifecycle
```powershell
# Generate migration files from changes in src/db/schema.ts
npm run db:generate

# Execute pending Drizzle migrations against PostgreSQL / PGlite
npm run db:migrate

# Seed database with baseline theological data and test verses
npm run db:seed

# Bundle schema initialization SQL for embedded distribution
npm run db:bundle
```

### 3. Data Pipelines & Ingestion
```powershell
# Ingest raw Bible translations and books
npx tsx scripts/ingest-bible-data.ts

# Ingest Strong's Greek/Hebrew lexicons and cross-references
npx tsx scripts/ingest-lexicon-and-refs.ts
```

### 4. Build & Typecheck
```powershell
# Typecheck TypeScript definitions across App Router & components
npm run typecheck

# Production Next.js build
npm run build

# Build packages/sdk
npm run sdk:build
```

---

## Pre-Release Verification Checklist
- [ ] Run `npm run check:env` — verify all required environment variables and data assets are present.
- [ ] Run `npm run typecheck` — verify zero TypeScript errors.
- [ ] Run `npm test` — ensure 100% pass across evidence, security, API, and DB suites.
