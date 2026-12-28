# TASKS.md — BibleDesk

Task IDs: `BIBLEDESK-001`, … (link commits + handoffs to IDs).

## Active

- [ ] BIBLEDESK-M2 — Search cold-start verse index cache & behavioral `checkRateLimit()` tests (M2 owner, `npm test` + `npm run typecheck`)
- [ ] BIBLEDESK-M4 — Sidebar typecheck fix, canonical book normalization (`Psalm` → `Psalms`), and UI copy polish (M4 owner, `npm run typecheck` + `npm test`)
- [ ] BIBLEDESK-M6 — Final Gate 1 & Gate 2 verification, clean `data/bibledesk_pg` re-seed, and live Muse CDP walkthrough (Orchestrator, `GATE_RESULT.md` + `MUSE_FINAL_WALKTHROUGH.md`)

## Pending

- [ ] BIBLEDESK-FOLLOWUP-01 — Ingest licensed verse-level Greek/Hebrew morphological tagging corpus (OSHB / tagged GNT)
- [ ] BIBLEDESK-FOLLOWUP-02 — Add service worker & offline cache policy for full PWA offline mode
- [ ] BIBLEDESK-FOLLOWUP-03 — Confirm production monitoring and rollback ownership on Railway

## Completed

- [x] BIBLEDESK-M1 — Build hygiene, dev HMR origins, BYOK fail-closed AES-256-GCM crypto, strict DB TLS, and crypto/TLS tests (2026-12-25)
- [x] BIBLEDESK-M3 — Moderation crash/auth gate, Sigil/MCP `saveAnswer()` share persistence, `/share/[slug]` UI, chapter/graph/system/export fixes, and `@bibledesk/sdk` build (2026-12-25)
- [x] BIBLEDESK-M5 — `docker-compose.yml` healthcheck fix, real PGlite + Google OAuth/Calendar/Gmail behavioral tests, and root/` .ai/` doc sync (2026-12-27)
