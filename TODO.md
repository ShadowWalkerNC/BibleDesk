# BibleDesk release plan

> **Phase:** Phase 0 — local-first Bible foundation
> **Updated:** 2026-12-30

## Post-1.0.0 maintenance

See the [version matrix and rollback gates](ROADMAP.md). The current Windows tag is immutable.

- [x] Separate public health from admin diagnostics, retire the onboarding sample request and expose per-draft support controls.
- [x] Replace preview cards with the five unmodified registered Windows 1.0.1 screenshots.
- [ ] Before restoring browser import, preview conflicts, verify owner and edition, take a recoverable backup and require separate consent for each destination.
- [x] Ship an explicit stable version check and local, default-off session counters in Windows 1.0.1.
- [ ] Confirm a live manual lookup from the installed app. Keep automatic installation off pending signing and recovery acceptance.

## Windows distribution

- [x] Preserve the Windows 1.0.0 source and verify the exact unsigned installer inventory, starter and four optional edition hashes.
- [x] Record the RC1 → 1.0.1 upgrade and verify the 22 payloads and eight retained library files.
- [ ] Verify clean install, 1.0.0 upgrade and uninstall on separate supported devices.

## Release and community

Keep the verified portable preview until the final installer, included edition files, delivery territory and signature status match the release evidence. Check the download, README and GitHub asset together. Publish community invitations only after verifying an official public destination. Keep support context opt-in and separate from issue consent.

## Reader acceptance

- [x] Separate text search from dictionary lookup and keep counts scoped to the selected web edition.

- [ ] Verify H2617 to H2616 and back with keyboard, touch and Hebrew diacritics. Confirm John 3:16 to Romans 5:8 and back restores the exact target and edition.
- [ ] Require exact source and token identities before enabling inline links or displaying counts for any edition.

## Windows release evidence

- [x] Pin the beta.26 portable ZIP and check its tag, file size and SHA-256 against GitHub and the website.
- [ ] Verify the final signed installer and matching executable, library retention and recovery on Windows before changing the published download.
- [ ] Confirm edition rights, production guest access and church isolation against the exact hosted build. Keep sample prayer and sermon records out of release data.

The remaining checklist records earlier web work. Legacy AI, iPhone, TV and sermon entries are outside the current release scope.

## Historical web checklist

- [x] Reopen a saved highlight at its verse and show the matching local note without a second chapter fetch.
- [x] Keep all seven Study tools visible and keyboard accessible in the mobile sheet and desktop drawer.
- [x] Offer ASV, WEB, BBE, Darby and YLT on the web. Retain historical KJV IDs while withholding that selection.
- [ ] Resolve the KJV digital source and territorial rights before restoring public selection. Verify publisher-edition fidelity for converted files separately from their repository hashes.
- [x] Strong's Greek/Hebrew lexicons and TSK cross-references are bundled.
- [x] Study Desk, Study Resources, Prayer, Developers, Download, Login, Moderation, Pricing and share surfaces compile.
- [x] Five-dimension assistant, streaming, rate limiting, SDK, REST API, MCP and Sigil HMAC endpoint remain in scope.
- [x] Turnkey deployment suite ready: multi-stage Dockerfile, docker-compose.yml, railway.json, dedicated `/api/health` endpoint, and environment doctor (`npm run check:env`).
- [x] Railway cloud hosting compatibility: Next.js standalone output mode, dynamic `$PORT` binding, unified web/API server, and automatic `RAILWAY_PUBLIC_DOMAIN` origin detection.
- [x] Drizzle migration chain (`drizzle/0000` + `0001_railway-migration`) creates all 35 tables via `drizzle-kit migrate` (auto-run by the Docker CMD).
- [x] First-run Onboarding Modal (`OnboardingModal.tsx`) personalizes translation, study persona, and AI mode.
- [x] 100% free + BYOK access model active (`src/lib/tiers.ts`, `/pricing`); `/api/billing/checkout` and `/api/billing/portal` return `410 Gone`.
- [x] Personal Obsidian Vault (.zip) export bundles user study notes and theological knowledge graph.
- [x] Printable passage study worksheet (`StudyGuideModal.tsx`) with `@media print` layout.
- [x] Self-hosted mode (`NEXT_PUBLIC_SELF_HOSTED=true`) in Docker Compose runs the full 100% free + BYOK experience out-of-the-box.
- [x] Personal study notes persisted to Railway PostgreSQL (`/api/notes`) with `localStorage` offline cache and auto-merge on login.
- [x] Isomorphic TypeScript client SDK (`@bibledesk/sdk`) builds cleanly to ESM and CJS with automated unit tests.
- [x] Private local prayer commitments remain separate from consent-based public Atlas records.
- [x] Prayer Care API ownership is derived from verified JWT sessions.
- [x] Google Calendar export and reviewed Gmail draft creation use direct per-user BibleDesk OAuth; Gmail has no send path.
- [x] Relational PostgreSQL database tables and Drizzle ORM schema (`scripture_verses`, `cross_references`, `commentaries`, `study_notes`, `study_collections`, `collection_items`, `research_findings`).
- [x] Zero-config dual database runtime: embedded WASM PostgreSQL (`@electric-sql/pglite`) or external PostgreSQL (`DATABASE_URL`).
- [x] Seeding pipeline loads 910 scripture verses, 647 cross-references, 5-dimension commentaries, notes, and collections (`npm run db:seed`).
- [x] Multi-factor 5-dimension evidence and confidence scoring algorithm ($w_1=0.30, w_2=0.20, w_3=0.20, w_4=0.15, w_5=0.15$) with transparent factor breakdown and rating tiers (High/Moderate/Low).
- [x] Research assistant endpoint (`POST /api/research`) powered by Anthropic Claude 3.5 Sonnet or Google Gemini Flash (`gemini-3.5-flash` fallback chain) with verifiable, traceable citations.
- [x] Dedicated Research Assistant workbench (`/research`) with Collections creation/picker and integrated Study Desk tab (`/bible` Research Tab).
- [x] Hybrid unified full-text search (`GET /api/search`) merging PostgreSQL rows with all 66 bundled Bible books, 5-dimension commentary, and caller-scoped personal notes.
- [x] Personal study notes CRUD (`/api/notes` with debounced verse-note upsert/delete) and thematic study collections (`/api/collections`) with production guest isolation (`localStorage` for guests; private PostgreSQL sync for signed-in users).
- [x] Ten-foot Bible reader route (`/tv`) and Android TV Leanback shell (`apps/tv/`) with verse-of-the-day (`votd.ts`) and saved TV reading position (`tv-position.ts`).
- [x] AES-256-GCM encryption at rest for user-provided BYOK Gemini & Muse AI keys (`src/lib/byok-crypto.ts`), plus automatic Railway starter data seeding on first diagnostics boot.
- [x] Instant In-Modal BYOK Key Validation (`POST /api/byok/validate`): real-time Gemini 3.5 Flash probe and token format verification directly within the API Key Modal.
- [x] Multi-format Study Exports in Research Assistant: Obsidian `.md` with backlinks (`[[Book Chapter:Verse]]`), Clean Print / PDF Study Sheet (`@media print`), and formatted text citation copy.
- [x] Seamless Guest-to-Account Auto-Merge: automatically syncs local study collections, notes, bookmarks, and highlights to private PostgreSQL upon sign-up or login without data loss.
- [x] AI Rate Limit Input Countdown: grays out the AI ask bar when daily free answers are exhausted, displaying an active countdown timer until daily reset with 1-click free key unlock.
- [x] 14 automated test suites passing with zero failures across unit, database, API, security-boundary, cross-user ownership denial, BYOK crypto, DB TLS, rate-limit & quota, moderation & sharing, reader persistence, real PGlite & OAuth/Calendar/Gmail behavioral flows, TV/VOTD, SDK, and end-to-end critical path suites (`npm test`).
- [x] Responsive Desktop, Tablet, and Mobile multi-device architecture with device-tailored UI/UX: Desktop admin workspace (dashboards, bulk actions, audit logs, 3-column desk), Tablet touch oversight (56px compact rail, 2-pane reader, 48px targets), and Mobile operational engine (bottom nav rail, distraction-free reading canvas, Rapid Triage moderation deck, Today's Prayers checklist).
- [x] Turnkey Guided Onboarding Flow (`OnboardingModal.tsx`): 4-step progressive wizard with sensible defaults, optional starter workspace auto-load, and real-time Gemini API key validation with plain-language status feedback.
- [x] System Health, Diagnostics & Recovery Hub (`/system` & `GET /api/system/diagnostics`): real-time diagnostic checks for public Scripture modules, PostgreSQL/PGlite relational database, Strong's lexicons, TSK cross-references, AI service readiness, and cloud sync.
- [x] 1-Click Safe Maintenance & Repair Operations (`POST /api/system/repair`): single-click starter study data seeding, database index and table verification, and live AI connectivity diagnostics.
- [x] Complete Data Portability & Disaster Recovery: export full workspace JSON backup (notes, collections, prayer commitments, highlights, reading plans) and safe restore with preview confirmation dialog.
- [x] Commercial-Grade Plain Language & Purposeful Empty States: replaced vague labels and raw errors with action-oriented buttons ("Record Verification Vote", "Promote Answer to Canonical", "Investigate Question", "Save to Study Notes") and informative empty states with clear next actions across `/bible`, `/research`, `/prayer`, and `/mod`.
- [x] Real-world UAT inspection via Chrome DevTools Protocol across Desktop (1440×900), Tablet (820×1180), and Mobile (390×844) with 26 clean screenshots, 0 console errors, and comprehensive 31-step user testing checklist.
- [x] Responsive layout refinements: stacked mobile header actions on `/prayer`, neutral pulsing `Verifying...` status pills on `/system` to eliminate initial status flash, tablet flex-wrap for 5D preview tabs, and safe-area inset protection (`env(safe-area-inset-bottom)`) with Next.js dev indicator disabled (`devIndicators: false`) to safeguard mobile navigation.
- [x] Next.js 16.3.5 production build and TypeScript check exit 0 with clean page generation across all routes.
- [x] Active navigation, sitemap, and `/pricing` copy reflect the web MVP and 100% free + BYOK model.

## Required before a public production launch

- [x] Create and connect production Railway PostgreSQL service (`DATABASE_URL`).
- [x] Apply `drizzle/` migrations automatically via Docker container startup (`drizzle/0001_railway-migration.sql`).
- [x] Configure Railway deployment environment from `.env.example`; canonical HTTPS `https://bibledesk.up.railway.app`.
- [x] Verify the production bundle does not expose server-only secrets.
- [x] Run authenticated production smoke tests for login, notes, 5D commentary, research assistant, and AI rate limiting.
- [x] 100% free model active: 5 free AI answers daily per user, with BYOK Google Gemini and Muse AI account options.
- [ ] Confirm monitoring and rollback ownership before announcing availability.

## High-priority follow-up

- [x] Reduce the remaining ESLint warnings in active code: achieved 0 errors, 0 warnings across all project code and scripts.
- [x] Add live migration/ownership tests; real PGlite migration + cross-user ownership denial tests are implemented in `tests/real-db-and-oauth.test.ts`.
- [ ] Import and attribute a complete verse-level Greek and Hebrew tagging corpus before enabling clickable original-language words. Candidate sources are OSHB for the Hebrew Bible and an openly licensed tagged Greek New Testament; validate versification and Strong's alignment during ingestion.
- [x] Add behavior tests for Google token refresh, revoked consent and duplicate Calendar/draft requests (`tests/real-db-and-oauth.test.ts`).
- [ ] Decide whether authenticated local prayer data should sync to Railway PostgreSQL; do not claim sync until implemented and tested.
- [ ] Add a service worker and cache policy before describing the whole PWA as offline. Bundled Scripture reading/search is the verified offline capability.
- [ ] Review public AI copy against observed grounding quality and keep citations framed as a requirement, not a guarantee.

## Parked scope

Sermons, church and creator suites; the graph explorer UI; worship radio; Discord and WhatsApp bots; and Android, Electron and Chrome extension packaging are preserved under `archive/`. They are not part of the current public web release. Reintroduce each only with its own security, UX and deployment review.

See [ARCHITECTURE.md](ARCHITECTURE.md) for boundaries and [README.md](README.md) for setup.

## Feedback review candidate

Before publication, check the Feedback links in a full Next preview and the external mail handler with a disposable profile. Keep the Windows v26 ZIP listed until the installer passes upgrade, library and uninstall checks and receives release approval.
