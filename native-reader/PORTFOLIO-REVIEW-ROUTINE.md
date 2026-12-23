# Run the routine — portfolio release-review protocol v1

**Applies to:** BibleDesk, ShorelineOps, CulinaryOS.  
**Trigger:** “Run the routine” (all three); “Run the routine on [project]” (one project).  
**Purpose:** Produce evidence that the specific build works for a real operator. Fix defects in the actual application, not merely in a test report. Preserve existing work and never treat an untested feature as passed.

```text
Inventory & exact build → parallel developer checks → live visual walkthrough
      ↑                           │                          │
      └── updated evidence ← fix first failure ← grade + prioritize
                                      │
                              draft PR → retest exact head
```

## 1. Establish scope and protect data

- [ ] Record repo, branch, exact commit/PR head, working-tree status, executable/package hash, environment, and date. Identify divergence between source and binary. Never reset dirty work, merge conflicting branches, or deploy just to test.
- [ ] Open the real release/review entrypoint the operator will use. Use a disposable profile, database, site, and synthetic identities/records. Confirm the target before writes. Do not touch actual patient/resident, financial, church, prayer, employee, or payment records.
- [ ] Inventory actual implemented features/routes/screens/menu commands/actions/roles/permissions and supported platforms from code, docs and running app. Mark every item **verified**, **failed**, **blocked**, **not yet built**, or **not applicable**. Track missing screens and options explicitly; do not invent functionality.
- [ ] Compare previous review and open PRs. Reuse evidence only if it applies to the exact changed scope and artifact.

## 2. Architecture and engineering review — parallel, read-first

- [ ] **Graphify:** trace dependencies, ownership, state and data paths, feature-to-handler links, duplicate or orphaned code. Record index commit/time, node/edge counts and exclusions. A stale map is advisory only.
- [ ] **Archify:** generate accurate diagrams of components, data flow, interactions, authorization, and release/PR changes using source evidence. If the renderer is unavailable, use a clear textual diagram, label the limitation, and do not pass it off as an Archify artifact.
- [ ] **Ponytail:** identify needless abstractions, duplicate business rules, dead UI, fake buttons, overengineered state or services. Simplify only when a real feature is preserved.
- [ ] Inspect every changed source line and relevant dependency/authorization boundary; use feature and branch inventories to find unreviewed areas. Record coverage gaps honestly; code review and automated coverage do not prove all behavior.
- [ ] Plan changes around a working user flow and acceptance criteria. Use grill-me / planning tools only for actual unresolved product or safety decisions. Show the owner the precise issue while reviewing; do not ask obvious questions.
- [ ] Review dependencies, licenses/provenance, secrets/config, migrations, build reproducibility, error handling, concurrency, and logging. Use existing skills and approved tool access; no credits or purchases just to run routine.

## 3. Actual UI and accessibility — one visible app at a time

- [ ] At the actual native/browser/mobile entrypoint, inspect navigation, menus, buttons, labels, icons/tooltips, typography, color contrast, consistent light/dark themes, margins, whitespace, alignment, wrapping, focus and empty/loading/error states.
- [ ] Exercise each implemented destination and option through the feature inventory. Include keyboard-only, focus order, screen-reader/accessibility names where supported, shortcuts, back/forward, cancellation and escape. Ensure critical controls are visible/reachable and inactive states explain why.
- [ ] Resize at documented desktop and narrow/tablet widths; test real mobile/web/TV where supported. Use adaptive layout and no clipped actions. Remote navigation applies only to a built TV client; do not claim unbuilt platforms.
- [ ] Exercise common tasks as a real owner/user, starting from launch or sign-in. Invite the owner to comment on what they actually see and fix high-impact issues. Save scoped before/after screenshots with synthetic data.
- [ ] Verify that the GUI uses the same business rules as the API/CLI; errors and disabled actions must be sensible, not silently fail.

## 4. Every feature's functional and data lifecycle checklist

Apply this matrix to **each applicable feature**, not an arbitrary handful of clicks. Keep feature IDs and evidence in the run report.

| Category | What to exercise |
|---|---|
| Create | Valid and invalid inputs; required fields; duplicate/edge cases; cancel |
| Read | Correct record, filters, sorting, search, paging, no results, scoped records |
| Update | Edit, validation, save, cancel/discard, simultaneous edit conflict |
| Remove | Safe removal/archival with confirmation, dependencies, undo/restore if supported; only disposable data |
| Persist | Reload, close/reopen, restart service/client, reconnect; verify storage independently when meaningful |
| Multi-step workflow | Actual work from start to result across roles; intermediate state, errors and recovery |
| Integrations | Imports/exports, format validation, missing/malformed data, offline behavior, downstream result |
| Reliability | Idempotent retries, double-click, stale callbacks, interruption, crash recovery, concurrency, backup/restore |
| Usability | Discoverability, clear confirmation/errors, appropriate defaults, realistic turnaround and response time |

For each row capture the observed result, expected result, artifact/test ID, and issue or fix. Do not mark a destructive action as passed if it was only simulated when a safe isolated real path exists.

## 5. Security and roles — positive *and* negative tests

- [ ] Map actual roles, permissions, object ownership, organization/site/church boundaries and every relevant command/route. Test allowed actions and denial for guests, ordinary staff, privileged roles and wrong tenant with synthetic accounts.
- [ ] Test RLS (row-level security) where the database uses it; exercise policies using actual low-privilege identities rather than only an administrator. Where RLS isn't present (e.g., SQLite or local filesystem), verify equivalent scoped query/command enforcement instead. No fake claim of PostgreSQL RLS based on a SQLite test.
- [ ] Check authentication, invite/token lifecycle where applicable, expiration, revocation, session switching, unauthorized direct requests, object IDs, cross-site/tenant or profile access, pagination/exports, and default-deny behavior. Verify secrets don't appear in logs or UI.
- [ ] Test access to local and remote services, allowed endpoint origin, TLS where required, offline behavior and error handling. Never widen permissions or bypass security to make the tests pass.
- [ ] Review input validation, injection, unsafe file paths/uploads, import trust, integrity/checksums, dependency vulnerabilities, backup confidentiality, and data minimization. Indicate actual threats and fix severity.
- [ ] Sensitive content remains private by default; private exports or sharing are opt-in and scope-bound. Do not perform security tests on real clinical, payment, or user data.

## 6. Native/headless and API parity

For each project, identify what's real and what is planned.

- [ ] Document shared Rust domain operations, versioned commands/queries, data stores, CLI/JSON result schema, API and optional MCP tools. Prefer the same domain functions, not duplicated policy in each client.
- [ ] Exercise installed CLI commands and help, schema/error codes, read-only operations, bounded queries, malformed inputs, and offline compatibility. Verify parity with real UI/domain outputs for synthetic fixtures.
- [ ] If MCP exists, use actual handshake, tools/list, tools/call, input schemas, output validation, timeouts, allowlist, access denial and audit. Default to read-only; future writes require explicit scope and confirmation, especially private or shared data. Do not label planned MCP as implemented.
- [ ] Test API via independently authenticated/authorized callers; check contract versions, retry/idempotency, tenant scope, and safe errors. Do not expose localhost previews remotely. Confirm endpoint and storage identity across desktop, web, mobile and device flows.
- [ ] Document what cannot be validated: unbuilt client, unavailable hardware, external service or missing runtime. No claims of full platform parity based on headless tests.

## 7. Background engineering checks

- [ ] Reproducible locked build, formatting, lint/static analysis, test suite, unit/domain, integration, storage/migration and contract tests; UI automation when available. Record commands, exit status, exact head, passes/fails/skips, known ignored tests and environment.
- [ ] Measure high-value performance: cold start, warm navigation/search, latency and data size, memory and CPU. Compare a fixed fixture on the same machine; no misleading synthetic release score.
- [ ] Run an independent review (Muse if available; otherwise source/visual reviewer) against the same exact build. Do not invent reviews if tool access fails.
- [ ] Run independent background checks in parallel only when safe. One heavy build at a time on the Windows workstation; coordinate the visual review to avoid competing input. Use no unnecessary repetitive runs; rerun targeted failures then a suitable final regression.

## 8. Defects, fixes, and retest loop

| Class | Meaning | Response |
|---|---|---|
| P0 | Data loss, security bypass, crash preventing core flow | Hold release, fix root cause and regression |
| P1 | Core workflow unusable, persistence or role failure, severe accessibility | Implement fix, retest end-to-end |
| P2 | Usability/layout defect, misleading state, performance issue | Prioritize by impact; fix before sign-off if core |
| P3 | Cosmetic or future enhancement | Track separately; no scope creep |

- [ ] Record exact reproduction, expected/observed, severity, implementation files, and acceptance test.
- [ ] Make the smallest sound code change that resolves the observed behavior; review diff and adjacent paths including role/security regressions. Do not turn an actual feature failure into a test expectation change unless the old expectation is demonstrably wrong.
- [ ] Build and test the corrected artifact. Push permitted changes to a draft PR/worktree with source, tests, evidence, limitations and known follow-ups. No merge, deployment, production migration or real account/data change absent owner approval.
- [ ] Retest **the exact pushed head and corresponding executable/package**, not the previous build. Repeat the workflow physically, validate persistence and negative paths, and show the owner what changed.

## 9. Project-specific initial workflow coverage

| BibleDesk | ShorelineOps | CulinaryOS |
|---|---|---|
| Reader/jump/search, editions/imports, original word/lexicon, references, notes/highlights/bookmarks, notebook, documents, prayer map, settings | Setup/sign-in/roles, resident workflow with synthetic data, recipes, menu cycle and choices, prep worksheet, production quantities, dispatch, inventory/reporting as implemented | Local/practice prep, PIN roles, menu/catalog, inventory counts/waste/yield, POS order/payments in simulation, KDS dispatch, shifts/cash totals, manager/back-office, reopen/exports |
| Prove translation provenance and missing verses; distinguish contextual original-language candidates; keep notes/prayer private | Prove exact facility → meal slot → resident selection → recipe yield calculation; no clinical changes or real residents | Prove inventory/shift persistence and exact trusted endpoint; simulate payment/no hardware if unavailable and label limitation |
| Church roles/invites, server sync and future headless/MCP/Android TV: test only shipped slices | Site/role isolation, PostgreSQL/RLS where implemented, native/browser/two-device/backup gates separately | POS→KDS and two-device interoperability, native/browser bridge, authorized manager path and idempotency |

This table is a starting set, not a substitute for a complete feature inventory. Older test evidence is context, not a fresh pass.

## 10. Final run report and acceptance

Record: run ID/date, project, repo/PR and build hash, tested platforms, exact feature/action coverage and per-role coverage, UI screenshots (synthetic only), automated counts, manual passes, security/headless coverage, performance baseline, P0–P3 defects, code/draft PR links, owner decisions, and what remains untested.

**Grade:** functionality 25%, data/reliability 20%, security/privacy 20%, UI/accessibility 15%, performance 10%, docs/release 10%. Grade only from evidence; unknown/not built are visibly unverified, not free passes. Numeric grade never overrides a P0/P1 release hold. Do not promise zero bugs or 100% code/feature coverage unless measured and defined.

A routine is complete for a run only when tested work, blockers and next concrete fixes are recorded, not because the test suite is green. Before release readiness, review the actual current build with Nathaniel. No auto-merge or deployment.
