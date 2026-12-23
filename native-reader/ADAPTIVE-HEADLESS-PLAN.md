# BibleDesk — adaptive surfaces and headless access

Status: design proposal only. Source baseline: native draft PR #9, commit `2cd437022fa939d3cb8bb3e8efcf855d38d7bff8`. This does not add a server, MCP endpoint, Android TV build, user account, or model dependency.

```text
Desktop / mobile / web / TV
          │ adaptive navigation + presentation
          ▼
     Rust application core ──► indexed scripture, lexicon, links, evidence
          ▲                               │
          │                               └─► stable source references
  local CLI or MCP adapter
          │
   verified personal permission ──► locked local private repositories (future)
```

## One design system, adaptive layout

Use shared design tokens: spacing, typography, foreground/background, contrast, focus, control size and semantic role. The global Day/Night preference changes every page, input, menu and drawer, not only Scripture paper. Maintain a single destination model (Read, Notebook, Prayer Atlas, Library, Settings, Documents, future Church). No second implementation of study logic.

- Desktop: conventional application menu (File, View, Study, Preferences); persistent left navigation for destinations; dominant reader and optional study drawer. Keep only reference/search, edition and context-relevant navigation in the reading header. Use labelled icons and keyboard shortcuts with accessible names and visible focus.
- Narrow windows and mobile: collapse navigation without losing destinations, wrap controls, use a single column; drawer becomes a selectable secondary view. No horizontally clipped controls. Touch actions require generous targets.
- Web: adapt using available space; retain shared route names and data contracts. Browser navigation and linkability are supported by the interface, not separate study semantics.
- Android TV (future): same data and visual language, a ten-foot reading mode, large focusable controls, directional remote navigation, clear current focus, and predictable Back behavior. Private notebooks and prayer requests must not be shown on a shared TV by default. No TV login keyboard or TV executable is claimed at this stage.

Acceptance: compare rendered UI to the approved concept at desktop sizes and narrow windows; inspect word selection, reference/back, menu/drawer dismissal, global color modes, library, notebook and atlas. Check keyboard-only and directional focus, contrast, text sizing, and right-to-left Hebrew. Do not claim device support until tested on that device.

## Existing source boundaries

The current Rust core has typed catalog, reference, search, cross-reference, evidence, and study-context functions (`native-reader/src/{catalog,reference,search,cross_references,evidence,study_context}.rs`). `PublicStudyContext` is bounded and borrows data; `with_local` is explicit and requires a matching caller-provided entry. Private study and prayer repositories and profile locking are separate.

The current CLI (`native-reader/src/main.rs`) is a demo-catalog navigation utility that writes a local position under a profile lock. It is not a general corpus query API. The current `native-reader/desktop/src/bin/bibledesk-web.rs` local public-reader prototype is GET-only loopback, not a multi-tenant or remote server.

## Proposed headless access

Implement a typed read-first command/query facade inside the Rust core. Both UI and headless adapters use the same corpus operations. Do not add a second database, LLM, cloud provider, or always-on service for local headless reads.

| Version 1 operation | Input | Result |
|---|---|---|
| scripture.lookup | edition, reference | text, stable verse ID, provenance |
| scripture.search | edition, query, limit, cursor | bounded results with references |
| scripture.compare | reference, editions | verses plus explicit missing-edition/missing-verse state |
| word.study | edition, reference, optional source token | source lemma, morphology, definition and evidence class |
| references.outgoing | edition, reference | directed, attributed references |
| evidence.context | edition, reference | bounded citations, not invented historical/scientific claims |

Provide stable JSON envelopes, schema version, documented errors, limit/cursor, edition and source identities, licence and corpus hash where available. Keep exact original-language alignment distinct from contextual gloss candidates. Missing datasets or editions are not empty search results.

The initial capability is an offline read-only CLI. An optional local, user-started MCP (Model Context Protocol) stdio adapter exposes precisely the allowlisted operations and their schemas. No AI SDK, remote access, provider key, network service or automatic note/prayer actions by default. Use a test client for handshake, tool listing, schema validation, error cases, result bounds and parity with the GUI and same ASV/WEB fixtures.

## Personal data boundary and future writes

Public Scripture reads require no account. Private notes, prayer, documents, account and church membership data are excluded from default headless tools and public web results. A future owner adapter requires verified local identity and explicit session scope for allowed collections or references; no arbitrary paths, raw database or credentials. Audit operation name, time, outcome and count, not private contents.

If write tools are added later, make them separate, explicitly enabled, typed operations with confirmation, expected revision, locking and transaction/rollback. Community server authorization is separate from local tool permissions. Never publish private data or bind an unauthenticated localhost preview to the network.

## Delivery sequence

1. Finish the native GUI and physically verify the adaptive shell, study drawer and global theme.
2. Add the local read-only typed CLI and parity/schema/unknown-state tests.
3. Add optional local MCP stdio with bounds and private-denial tests.
4. Expand the authenticated web/community service using the same domain contracts.
5. Validate responsive mobile and Android TV clients on real devices. Add corpus sources only after provenance, alignment and redistribution rights are checked.

No deployment, source-data collection, paid provider, or external account is part of this documentation change.
