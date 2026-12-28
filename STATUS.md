# BibleDesk status

Updated: 2026-12-27.

## Track A — Web Platform (`main`)
- 100% free + BYOK model active (paid checkout/portal disabled with HTTP `410`; `getUserTier()` returns `'free'` unless `STRIPE_SECRET_KEY` is configured).
- Security hardening completed: fail-closed production BYOK AES-256-GCM encryption (`BYOK_ENCRYPTION_KEY` / `GOOGLE_TOKEN_ENCRYPTION_KEY`), strict remote PostgreSQL TLS (`rejectUnauthorized: true` with optional CA), atomic SQL rate limiter with ephemeral CSPRNG fallback salt, closed `x-muse-api-key` quota bypass & server-key drain, sanitized 4xx/5xx error responses, rate-limited `/api/byok/validate`, fail-closed auth rate limits across PostgreSQL & PGlite, gated `/api/system/diagnostics` & `/api/system/repair` (no GET API keys).
- Reliability & UX fixes completed: `/mod` `FlagQueueItem` crash & pre-hydration auth gate, `saveAnswer` persistence for Sigil/MCP share links, instant `/share/[slug]` not-found UI, `/api/bible/chapter` DB `book_name`/`chapter` + `KJV`/`Psalm` normalization, `/api/search` quote & reference lookup, `/api/commentary` JSON `405`, RESTful `DELETE /api/notes/[id]` & `/api/collections/[id]`, `/bible` highlight hydration/migration & `WEB -> KJV` reload persistence, unified `biblenote:` & `bibledesk_reading_plans` keys, `/tv` SSR hydration fix, homepage VOTD & locked 5-dimension labels, standalone fail-fast `scripts/migrate.mjs`.
- Prayer Care endpoints live under `/api/prayer-care/contacts`, `/api/prayer-care/commitments`, and `/api/prayer-care/followups/gmail-draft` (server-derived JWT ownership, encrypted BibleDesk Google OAuth tokens, Gmail draft-only), backed by real PGlite behavioral tests for OAuth refresh, revoked consent, Calendar idempotency, and `reviewed: true` draft gating.
- Container & test hygiene: `docker-compose.yml` healthcheck split into separate `wget` args (`--tries=1`, `--spider`), all 14 automated test suites verified, and `.ai/*.md` + root docs synchronized.

## Track B — Native Desktop (`v24` packed review build)
- Single-row collapsed top menu/navigation bar, right-side docked Study panel at `>= 900px` (floor-capped bottom sheet below `900px`), protected vertical reading floor across viewports, bordered `Study panel` button, sticky chapter header + accented active verse highlight on jump, floating word-boundary search overlay, padded multiline note editor, and TSV import format/example guidance.
