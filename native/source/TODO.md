# Outstanding release gates

1. Resolve ASV source edition provenance and WEB source fidelity and redistribution evidence before any public package or catalog. The local hashes prove identity only.
2. Wire explicit client adapters to this contract and verify the same references and blanks through both real product entry points. Never silently combine edition-specific passage notes with older edition-less server notes.
3. Keep hosted identity and storage under one Rust authority per deployment. Require tenant and account derived from verified sessions, device-specific consent by collection, revocation and no uploads at sign-in. Plan separate revision, operation-ID, tombstone, retry, migration and rollback acceptance before writing data.
4. Keep the bridge unchanged pending the separate S0 approval. No release installer or updater work belongs in this slice.


## V2 private sync gates

- [x] Exercise collection consent, scoped access, immutable passage checks, revisions, tombstones, retry deduplication and volatile queue refusal with fictional sessions.
- [ ] Verify real server-issued identity and active device/session status on every request. Require tenant membership and explicit consent. Revoke on sign-out. No shared guest or self-declared church authority.
- [x] Verify fictional opaque server sessions and bounded local restart recovery of revisions, deletion markers and idempotency receipts.
- [ ] Add a hosted transactional store, bounded retention, protected local pending edits and explicit conflict review. Prove interrupted writes, restore, account switching and revocation before adding any live transport. Test church hosting separately.

## Sync-03 acceptance still required

- [ ] Build the locked Windows server offline on Ally. Exercise the single private_sync_http loopback test with the synthetic reader. Preserve the result and hashes.
- [ ] Bind a real deployment issuer and verify account, membership, device revocation, consent and hosted storage recovery before enabling any public sync.
- [ ] Compare one approved release.json across API, website, native launcher and release notes before promotion. Keep Setup and V2 private.

## Sync-04 gates

- [ ] On Ally run only the three synthetic native_queue tests against the locked Sync-03 source plus this patch.
- [ ] Require protected local storage, a verified native session adapter, explicit conflict review and interrupted-write acceptance before enabling real sync. Keep hosted sync and updates disabled.

## Sync-05 private storage gates

- [ ] Confirm Sync-04 on Ally before integration. Apply only on the locked copy. Check Windows non-test code and run the six affected synthetic cases.
- [ ] Require trusted OS enrollment, recovery, key loss, rotation, same-scope rollback and protected server storage acceptance before real data. No legacy plaintext conversion in this patch.

## Sync-06 pending acceptance

- [ ] Confirm the exact Sync-05 parent passes first. Verify the new Windows connected_outbox test offline on Ally using only fictional data.
- [ ] Keep remote and production sync disabled until trusted issuance, session revocation, TLS, storage and recovery pass. No account or network requirement for basic reading.

## Private church gate

- [ ] Require accepted Sync-06 first, then run just the pinned two_church_boundary test on Ally.
- [ ] Before real church use, verify operator onboarding, isolated durable storage and restore, TLS, configuration and per-instance deployment. Do not enable hosted sync or remote church service on this evidence.

## V3 mobile preview gates

- [x] Exercise the Rust-backed fictional entry point, responsive controls, target retention, stale responses, guest isolation and opt-in offline reopening headlessly.
- [ ] Complete physical phone and tablet checks, screen reader use, durable protected guest study storage and offline startup before parity claims.
- [ ] Verify a compatible Android phone toolchain, permission scope, signing, upgrades and real APK acceptance. Keep TV separate.

## V4 private study gates

Keep the fictional study route preview-only. Before expanding coverage, require exact-source rights, editorial approval of each link set, a verified release manifest and review of any range or multiple-link support. Check physical keyboard, touch, screen reader, scaling and printer output on supported devices. Android packaging and independent acceptance remain open. No publisher release, hosted study or contributor publishing is enabled.

## Private Windows client integration 01

Require independent locked Windows acceptance and interactive small-window checks. Keep desktop transport off until trusted service/device identity, enrolled user protection, exact library association, consent and a cancellable reviewed-send UI are verified. Require explicit rejection or resolution of stale pending edits, conflicts, deletes, remote sign-out and offline revocation acknowledgement. No sync of imported or publisher-adopted journals. Verify rights, provenance and editorial quality before enabling any distribution. Keep real data, signing, installation and public service changes out of this candidate.

## Private support rehearsal 02

Keep provider delivery disabled. Before real intake, verify sender and reviewer authority independently, bind consent to the exact reviewed revision, support withdrawal and resolve distinct reports with similar summaries. Require production receipt and issue reconciliation across machines, protected retention and deletion rules, independent privacy review and approved project permissions. Free-text filters cannot guarantee anonymity. Human review remains mandatory. A confirmed real issue precedes any separate tested change and pull request. No automated publication or merge.

Keep QA journaling outside all shipped clients. Require real reviewer authentication, protected key custody, rollback detection, a way to reconcile lost responses and a privacy-approved retention policy before any field use. Do not recreate a missing journal on retry.
