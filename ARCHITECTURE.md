# BibleDesk Architecture

> **Status:** Phase 0 — local-first Bible foundation
> **Updated:** 2026-12-30

## Public boundaries

The hosted guest surface exposes service health, policies and a reviewed support draft. The telemetry page reuses the feedback form. It has no automatic reporting or saved tracking consent. Detailed diagnostics require a verified administrator on every deployment. Browser repair and sample seeding are retired. Browser-only export does not request account rows. The separate signed-in option requires an unchanged session. Browser restore remains unavailable because the older path could overwrite local records and send writes without a verified restore plan.

## Windows 1.0.1

The previous 1.0.0 tag and assets remain immutable. Windows 1.0.1 uses a user-initiated GitHub metadata check, separate from disabled installation. Performance counters stay in memory until disabled or closed. Adding a snapshot to an F1 draft requires a separate opt-in.

The Git tree under `windows/1.0.1/` preserves the exact native release snapshot. The web build excludes this directory. [Desktop verification metadata](docs/windows-1.0.1.json) identifies the unsigned U.S. build independently of the web service and the public portable preview. The landing page and download page read the Windows installer record. The beta.26 ZIP has a separate historical record.

## Hosted release identity and support

The health endpoint reports process availability and the web package version. The feedback page passes only that version from the server to the form. Optional window grouping uses a local media query on request. No analytics endpoint, identifiers, storage or background reporting are involved in this feature. Windows downloads use their own tag and digest.

## Reader study boundaries

Web text search uses the selected local module. A miss returns zero matching verses without forwarding the query to another service. Keep dictionary lookups separate from verse evidence. The reference trail retains the edition and verse. Database results rank destinations. Only the translation-specific local reference response supplies preview text. Discard superseded responses and exclude other targets from Study Sheet exports.

## Release identity

The website package version identifies the transitional web service. Its health response does not attest to a desktop installer, database readiness or sync. The Windows [preview record](docs/windows-preview.json) pins the public GitHub prerelease. The private Rust candidate keeps its own build and edition identities. Preserve existing reading records under their original editions.

The sections below describe the legacy web architecture. AI integrations and archived shells are excluded from the release scope.

BibleDesk is a Next.js 16 and React 19 web application. Its product center is the bundled public-domain Bible reader and search experience. AI, JWT accounts on Railway PostgreSQL, public prayer, and Google Prayer Care exports are optional server capabilities.

## Active product surfaces

| Surface | Purpose |
|---|---|
| `/` | Public overview for signed-out visitors; study launcher and optional 5-dimension assistant for signed-in users |
| `/bible` | Local chapter reading, translation compare, search, debounced notes, highlights, lexicon, cross-references, and integrated 5D research |
| `/tv` | Ten-foot D-pad Bible reader for Smart TVs and Android TV Leanback (`apps/tv/`) |
| `/research` | Dedicated Research Assistant workbench with 5-dimension evidence synthesis, confidence derivation, and Collections creation/picker |
| `/study-resources` | Plans, daily reading, memory, catechisms, creeds and encouragement in one hub |
| `/prayer` | Local private commitments and the consent-based public Prayer Atlas |
| `/developers` | REST API, SDK and MCP documentation |
| `/download` | Windows 1.0.1 Setup, checksums and previous portable preview |
| `/pricing` | Transparent 100% free + BYOK access explanation (paid checkout disabled with HTTP `410`) |
| `/login` | JWT email/password auth (`/api/auth/*`), with a local profile only in explicitly local/development builds |
| `/mod` | Server-authorized moderation UI |
| `/system` | In-app System Health, Diagnostics & Disaster Recovery Hub (diagnostics, 1-click repairs, full JSON backup/restore) |
| `/share/[slug]` | Public shared study answers |

Sermons, church tools, creator pages, the graph explorer UI, radio, Discord and WhatsApp bots, and native wrappers are outside the web MVP. Preserved work lives under `archive/`. Direct `wa.me` sharing remains a client-side convenience.

## Runtime layers

```text
Browser / installed PWA
  ├─ bundled Bible modules, Strong's lexicons and TSK data
  ├─ local notes, highlights, personal collections, and private prayer commitments
  └─ authenticated requests with a stateless JWT Bearer header

Next.js server routes
  ├─ Bible, cross-references, commentary, research, notes, collections, search, and MCP APIs
  ├─ Drizzle ORM connecting to dual-mode PostgreSQL (embedded WASM PGlite or remote DATABASE_URL)
  ├─ 5-dimension evidence scoring engine with multi-factor confidence rating ($w_1..w_5$)
  ├─ Anthropic Claude 3.5 Sonnet or Gemini Flash research pipeline with verifiable citations and traceability
  ├─ Hybrid 66-book `/api/search` merging PostgreSQL rows with bundled Bible modules, plus auto-seeded Railway starter data
  ├─ 100% free + BYOK access model (`/api/billing/checkout` & `/api/billing/portal` return `410 Gone`)
  ├─ rate-limited Gemini Flash (`gemini-2.5-flash` / `gemini-2.0-flash` fallback chain) & BYOK Gemini AI answer pipeline (fail-closed AES-256-GCM encryption at rest in production)
  ├─ Production guest isolation (`localStorage` for guests; private PostgreSQL sync for signed-in users)
  ├─ owner-scoped Prayer Care APIs
  ├─ consent-gated public prayer submission
  ├─ system health diagnostics and repair endpoints (/api/system/diagnostics, /api/system/repair)
  └─ moderation and HMAC-protected Sigil endpoint

External services when configured
  ├─ Railway PostgreSQL via Drizzle ORM (+ pgvector extension for RAG)
  ├─ Anthropic Claude (claude-3-5-sonnet) with web search for research assistant
  ├─ Google Gemini and OpenAI embeddings
  └─ Google OAuth for Calendar events and Gmail draft creation
```

## Security boundaries

- Server keys never enter the browser bundle.
- Paid AI routes are rate limited. AI output must preserve the five dimensions and cite Scripture.
- Prayer Care derives ownership from a verified JWT bearer token. Request JSON cannot select an owner.
- Public Atlas submission requires explicit consent and creates a pending moderation record. Private local commitments are not published by escalation alone.
- Google tokens are encrypted at rest in `google_connections`, which the browser can never touch; all access is server-side via Drizzle.
- Gmail export requires a reviewed request and creates an editable draft. There is no automatic send path.
- Obsidian export includes personal study notes for signed-in users or self-hosted instances (in both PostgreSQL and embedded PGlite modes).
- `/api/billing/checkout` and `/api/billing/portal` return `410 Gone` in free+BYOK mode.
- `/api/v1/bible/answer` retains the Sigil-compatible HMAC contract and persists answers via `saveAnswer()` before returning `share_url`.
- Prayer Care endpoints live at `/api/prayer-care/contacts`, `/api/prayer-care/commitments`, and `/api/prayer-care/followups/gmail-draft`.

## Data and migrations

For turnkey deployment, `Dockerfile` runs `node scripts/migrate.mjs && node server.js` (fail-fast idempotent runner applying `drizzle/0000` + `drizzle/0001_railway-migration`, 35 tables). You can also run `npx drizzle-kit migrate` manually.

The legacy Supabase SQL chain under `supabase/` is kept as a data-migration reference only and is no longer applied:

`schema.sql` → `schema-v2.sql` → `schema-v3.sql` → `schema-v4.sql` → `schema-v5.sql` → `schema-v6.sql` → `schema-v7.sql` → `schema-v8.sql` → `schema-v9.sql` → `schema-v10-public-prayer.sql` → `rpc.sql` → `migrations/20260918_saas_subscriptions.sql`

The repository build and mocked boundary tests do not prove these migrations against a live database. A fresh-schema run, existing-schema upgrade run, server-side ownership verification, and cross-user denial test are release gates.

## Deployment model

BibleDesk runs on Railway cloud hosting (https://bibledesk.up.railway.app) with native Docker containerization (`Dockerfile` and `docker-compose.yml`):
- **Railway Cloud Deployment**: Primary production deployment at `https://bibledesk.up.railway.app`. Automated deployment via `railway.json` and the production multi-stage `Dockerfile`. Next.js 16 standalone mode runs a unified Node.js process (`server.js`) that handles both the web frontend and all `/api/...` routes without requiring a separate backend service. Dynamic `$PORT` binding and `/api/health` probes provide zero-downtime healthcheck compliance.
- **Docker Compose**: Run `docker compose up -d` for an instant self-hosted production container.
- **Environment Doctor**: Run `npm run check:env` to validate environment variables, keys, and database connectivity.
- **Canonical Origin**: `NEXT_PUBLIC_APP_URL` defines `https://bibledesk.up.railway.app` so metadata, OAuth callbacks, sitemap URLs and share links agree.

## Multi-Device Responsive Architecture

BibleDesk adopts an intentional three-tier responsive architecture rather than shrinking desktop views:
- **Study tools** use a wrapping tab list in the existing sheet and drawer. Arrow keys, Home and End move focus without fetching tool content. The selected tab labels the shared panel. Each verse jump is consumed once after the chapter loads so Saved keeps the target selected. Width and close controls are outside the tab list.
- **Edition availability** comes from `TRANSLATIONS` in `src/types/index.ts`. The hosted catalog includes ASV, WEB, Darby, BBE and YLT. KJV remains a valid historical ID while its public release is on hold. The desktop manifest at `ac7e3009` lists ASV and WEB. Their Git blobs match hosted `5f4dfa84` and `17668f23` respectively. The ASV conversion came from scrollmapper/bible_databases at `e1b254ce` and WEB from TehShrike/world-english-bible at `68669ba3`. This establishes file identity only. The chapter API can also return database or upstream text.
- **Desktop ($\ge 1024\text{px}$)**: Administrative command center and scholarly workspace. Full sidebar with `⌘K` Quick Jump palette; 3-column Study Desk grid (Left Hub, Center Reader, Right 5D Study Drawer); full moderation KPI dashboards, multi-facet filtering, bulk verification actions, and role management; dual-panel Prayer Atlas map and Care CRM table.
- **Tablet ($768\text{px} - 1023\text{px}$)**: Adaptive touch oversight. 56px compact sidebar rail with slide-over drawer; 2-pane reader initializing with left hub collapsed to give 65–75ch optimal reading line width; touch targets $\ge 48\text{px}$; segmented control pills; $2\times 2$ metric cards.
- **Mobile Phone ($< 768\text{px}$)**: Fast operational engine. Ergonomic thumb-zone bottom navigation rail (`Study`, `Prayer`, `Research`, `More`); distraction-free single-column scripture reader with sticky translation switcher and bottom study drawer; Rapid Triage card deck in Moderation for 1-tap review; "Today's Prayers" operational checklist with 1-tap "Prayed" and WhatsApp care encouragement. Safe-area insets (`env(safe-area-inset-bottom)`) prevent clipping on all modern mobile devices.

Native Android, Electron and Chrome extension packages are parked under `archive/` and are not advertised as downloadable releases.

## Reliability, Diagnostics & Disaster Recovery

BibleDesk is built as a turnkey, commercial-grade solution that non-technical users can maintain and recover independently without developer intervention:
- **First-Run Onboarding (`OnboardingModal.tsx`)**: 4-step progressive wizard with sensible defaults (preferred Bible translation, study persona, optional starter workspace auto-load), and real-time live API key validation that provides plain-language status feedback before proceeding.
- **System Health Diagnostics Hub (`/system` & `GET /api/system/diagnostics`)**: Live in-app health verification of the public Scripture modules, PostgreSQL/PGlite database connectivity and row counts, Strong's Greek/Hebrew lexicons, TSK cross-references, AI service readiness, and cloud sync mode.
- **1-Click Safe Repairs (`POST /api/system/repair`)**: Single-button idempotent maintenance actions to populate starter study workspaces, verify database tables and indices, and ping AI connectivity with plain-language recommendations.
- **Universal Data Portability & Backup Engine**: Full workspace state export (`bibledesk-complete-backup-[date].json`) bundling PostgreSQL notes and collections with browser storage (local prayer commitments, highlights, reading plan progress). A preview confirmation dialog validates backup file integrity and counts prior to restoring.
- **Action-Oriented Copy & Purposeful Empty States**: Interfaces eliminate ambiguous labels ("Submit", "Manage") in favor of specific user intents ("Record Verification Vote", "Promote Answer to Canonical", "Investigate Question", "Save to Study Notes"), with helpful next actions on all empty states.

## Key directories

```text
src/app/                 active pages and route handlers
src/components/          product UI and navigation
src/lib/bibleModules/    bundled public-domain Scripture modules
src/lib/data/            Strong's and TSK data
packages/sdk/            TypeScript/JavaScript client SDK
supabase/                legacy SQL reference (active migrations live in drizzle/)
archive/                 preserved, non-MVP product work
public/                  PWA manifest and static assets
```

See [README.md](README.md) for setup and [TODO.md](TODO.md) for the current release gates.

## Feedback review candidate

The /feedback client page keeps its fields in React state. It prepares a fixed-recipient mailto link or a copyable draft for long text. It does not call an API, attach data or persist fields. The reader opens the page in a separate tab to preserve the current passage.
