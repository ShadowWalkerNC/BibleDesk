# V2 private server and S1 guest reader

An offline Rust library loads both reviewed packs using the unchanged beta.27 bundled.rs and native Catalog/Passage types. The binary exposes that same chapter method over Axum. One immutable reader is shared by requests. Neither the old viewer nor the church prototype runs as a second server here.

The pinned manifest and pack digests and populated counts are verified before binding to IPv4 localhost on an OS-assigned port. The native loader skips blank text. The edition-specific sidecar contains only the corresponding numbered blank addresses, tied to each pack digest. No text is filled from another edition. A full source comparison guards against omission, duplication or numbering changes, including the terminal WEB Romans 16:25 slot.

## GET routes

- /api/v1/health and /api/v1/ready return the backend, crate version, API and schema, actual on-disk executable SHA-256, translation manifest SHA-256, mode and ready flag. Both are available only after successful admission. Readiness here means both in-memory catalogs are available. No database readiness is implied.
- /api/v1/catalog returns the two permitted local review editions, titles, byte digests, populated and blank counts and the original redistribution caveats.
- /api/v1/chapters/{edition}/{book}/{chapter} returns a Chapter. Edition is exact uppercase ASV or WEB, book is the exact catalog spelling with spaces URL-encoded, chapter is canonical positive decimal u16 without leading zeros. Verse text is a string or an explicit null for a source blank. No renumbering or substitute text.
- Invalid references return 400. Unknown books, unsupported uppercase edition identifiers and absent chapters return 404. Routes are read-only. Mutating methods on a chapter return 405. A foreign Host or Origin or an Authorization header returns 403. Unexpected query parameters return 400. No permissive CORS headers. These controls are for a private loopback acceptance process and provide no remote authentication or tenant isolation.

The private test passes a synthetic catalog through the same router. Its catalog digest describes the fixture. Actual desktop and web release integration is a separate gate.


## V2 sync prototype

`bibledesk.sync.v1` keeps owner, deployment, tenant, device and session outside the mutation body. The handler derives them from the active server session. Issuance remains blocked. No client-authored scope, role or shared guest identity is accepted. Each collection has its own explicit device grant. Grants are process-local capabilities. A new grant invalidates the old queue for that collection. Sign-in never scans or stages local records.

Each operation has a 32-character lowercase hex ID, an expected revision, a target and a tagged change. Targets require an exact S1 edition and pack digest with a populated numbered verse. Notes and bookmarks use separate per-verse keys. Reading position uses one key per edition. Unsupported publisher revisions and editionless legacy records remain local. A delete or unmark retains a versioned tombstone. Exact retries return the original acknowledgment. Reusing an ID with another body is rejected.

The outbox holds up to 64 explicitly staged edits. A send requires a current matching session and grant. Failed sends retain the head. The queue performs no automatic rebase, migration or network transfer. A private single-writer store can persist acknowledgments and payload digests with the corresponding revision. The authoritative local copy must survive process exit independently. Durable owner-scoped compare-and-set, receipt and tombstone writes must share one transaction before real use.

### Local server recovery checkpoint

The existing Rust opaque bearer lookup pattern uses a SHA-256 token digest and derives the principal from server session rows. Authentication rejects ambiguous headers, unknown or expired sessions, disabled accounts and inactive membership. Only fictional tests seed the table. There is no live issuer or church-session import. Guest reads still reject credentials. Only the three explicitly enabled POST routes accept bearer headers.

Create a sync store once in a dedicated trusted local directory. Reopen the same deployment explicitly after restart. The profile lock, bounded snapshot reader and same-folder replacement helper serialize writers. One snapshot contains rows, tombstones and retry receipts. Only a successful replacement changes memory or acknowledges an edit. Missing, malformed or changed files are retained for manual recovery. Sessions, grants and the volatile outbox are excluded. Reauthenticate and obtain fresh consent.

The 4 MiB plaintext snapshot assumes trusted local storage and a cooperating single writer. It does not resist a privileged file editor or prove power-loss recovery. A real hosted service still needs authoritative session issuance, revocation and membership checks, transactional storage, protected backups and tested recovery.

### Optional loopback POST routes

All three require one verified bearer, same-origin or native loopback requests, no query, JSON up to 64 KiB and an explicitly opened store. Authentication runs before reading the body and active state is checked again under the writer lock. Identity fields in the JSON are rejected.

- /api/v1/sync/consent takes collection (Notes, Bookmarks or Position) and enabled. Opt-in returns a generation. Opt-out drops the grant. Neither uploads a record.
- /api/v1/sync/push takes generation and one mutation. Conflicting revisions and operation reuse with changed content return 409.
- /api/v1/sync/pull takes generation, collection and one exact target. An absent record is null. A tombstone retains the revision and a null change.

A generation is an ordering check bound to an active server session and collection. Persisting only the high-water mark prevents delayed requests from using a later grant on ordinary reopen. Use a fresh disposable folder. Older Sync-02 binaries reject the added snapshot field. Snapshot rollback and concurrent writers are outside this prototype. No live transport or renewal protocol is configured.

## Sync-05 private native outbox

The optional sync-prototype core wraps the existing Outbox. The local filename and snapshot bind deployment, tenant, subject, device and collection via the same scope digest. The existing scope digest keeps filenames stable. The envelope authenticates both that scope and the format marker as associated data. A previous valid snapshot could still be replayed by a file editor. The single-writer snapshot holds at most 64 mutations and 4 MiB. Never create a replacement on a failed reopen. The reader journal stays authoritative.

Use create_local only for first use. After restart, reopen_local checks the active grant and validates every pending target against the supplied Reader. A fresh grant cannot authorize the old in-memory queue. A new instance can recover the same scope for explicit review. PendingReview borrows one head. Submit checks the session, grant and disk again and reuses Sync-03 apply and receipts in process. Conflicts keep the head. On local acknowledgment persistence failure, retain the same operation ID for retry. No pending file contains a session or grant.

The in-process path requires access to the trusted Store for verification. Without it, keep edits in the local journal. A native remote client cannot infer identity from the consent generation. A trusted native session adapter, key enrollment and recovery acceptance are required before real use.

### Protection and recovery boundary

The isolated Sync-05 source uses the pinned ring ChaCha20-Poly1305 implementation from the church backup stack. Each write uses a fresh 96-bit system random nonce. Only the sealed envelope reaches the snapshot writer. Authenticate before parsing and validating pending mutations. Keep the same file path so a plaintext Sync-04 queue blocks creation. Never discard, convert or silently bypass an old journal.

Future Windows enrollment must supply a trusted per-user DPAPI blob containing a dedicated 32-byte key. The exact optional entropy is the eight-byte BDOUT02 marker with trailing NUL followed by the ASCII scope digest. No machine-wide protection, interactive prompt or password fallback is requested. Key origin and recovery require separate approval and testing. The unlock adapter cannot establish enrollment provenance by itself. Test builds exclude DPAPI calls and inject fictional keys only. Other platforms remain closed.

This change does not protect the server snapshot, reader journal, unsealed process memory, backups, metadata or an unlocked OS session. No enrollment, live sync, automatic migration or restoration from an older snapshot is provided.

## Sync-06 private connected boundary

The new synchronous client is compiled with sync-http. Only test code can attach a login using the existing verifier. The adapter keeps a verified scope, expiry, a transient bearer and per-collection grants. It has no server database handle. The sealed outbox authority check permits only the local Store or this client. The server remains authoritative on every request. Foreign identities are never accepted in the request body.

The client serializes the same request structs as the server. It uses numeric 127.0.0.1, bounded JSON and one HTTP/1.1 response per connection. The native church client targets a different path and authentication domain. No private church credentials, TLS settings, redirects or DNS resolution are used here. A remote client still requires verified HTTPS, genuine session issuance and trusted device binding.

Revoke invalidates local consent before attempting server confirmation. A server denial invalidates the affected grant. A remote revocation is observed at the next server check. Local sign-out clears only this client and cannot invalidate other bearer copies. Re-consent requires a fresh grant and explicit review. A wrong acknowledgment, failed request, stale revision or failed local replacement leaves the head available for deliberate recovery. Pull checks edition, pack, target, collection and tombstones before returning a record. It never writes to a reader journal.

## Church pilot 01

The existing Axum router takes one typed deployment choice. LocalSingleUser preserves guest Scripture reading, PrivateSync preserves the prior explicit personal fixture, and Church registers only POST /api/v1/church/membership alongside the guest reader routes. The unchanged launcher defaults to the local reader. There is no production church switch.

ChurchPilot starts with an empty, independent verifier and requires one matching nonzero church and deployment. Only an authenticated server row supplies canonical deployment, tenant and account IDs. The membership request accepts an empty JSON object. Roles come from the current Directory even for published churches. Revocation uses the original role rules and invalidates the affected account's church sessions while holding the same lock. The other deployment has its own directory and verifier. No personal sync store, guest fallback, private journal or cloud login is shared.

The synthetic operator uses the existing in-memory invite and redemption methods. No administrative HTTP action, database schema, backup, restore or migration code changes here. Prior v42 partition and recovery evidence is separate from this route. Persistent deployment configuration, real session issuance, trusted operator binding and per-instance recovery remain unverified.

## V3 mobile preview 01

The existing Axum router serves an allowlist of seven static assets for Deployment::MobileFixture. The preview uses the existing native Catalog loader, Reader chapter assembly and Rust v1 GET routes. It has no account or sync handler. The V1 layout supplies the column, verse typography, navy and cream design tokens and non-spelling navigation pattern. No legacy server, service worker, auth hook or account store is loaded.

A pinned catalog and per-edition and chapter checksums identify the two approved fictional samples. The adapter only makes same-origin guest reads with credentials omitted, no redirects and no HTTP cache. It rejects extra chapter fields, a changed revision, missing or renumbered slots, unexpected text and superseded requests. The optional local copy contains only the verified chapter, scoped by origin, catalog, pack digest, book and chapter. The in-memory study map adds verse identity. There is no automatic upload, persistent annotation or authenticated cache.

This isolated fixture proves a bounded reader contract. New edition rights and content pins, protected durable notes, an offline launch strategy, accessibility on real devices and Android packaging are separate gates.

## V4 fictional study boundary

Only MobileFixture mounts GET /api/v1/study/{edition}/{book}/{chapter}/{verse}. The native Catalog resolves one exact populated Passage. Native CrossRefs reads five directional pairs pinned to mobile/links.json and the fictional catalog. Each source has at most one outgoing link. A missing target counts as unavailable and supplies no alternate-edition text. The route shares the guest Host, Origin, credential and no-store controls.

On navigation, cancellation and page exit, the sheet clears and aborts its request. Response, view identity and source metadata must match before showing or printing. The browser trusts the loopback Rust resolver for editorial relationships. Hashes identify this private fixture and confer no publication rights. Printed pages include only the worksheet when its dialog is open.

## Private Windows client integration 01

One native-reader tree contains the publisher-aware desktop and the API's shared Catalog, Passage and StudyRepository. Notebook and the private sync adapter both use journal_selection::Selection. Only a deliberate review reads one current saved value. The position must match the exact final record emitted by remember. Missing values never imply deletion. A synthetic authenticated client opts in separately for each collection. NativeOutbox::stage_saved rechecks saved content, grant, edition digest and target before sealing one item. Explicit PendingReview::submit_saved rechecks the saved value, client and reviewed operation. Retries keep the operation ID and revision. No inbound record is auto-applied.

The desktop has no production credential or outbox enrollment path. The API integration is exercised by a separate test build, with the same native source. No sync network code runs in the desktop event loop. The worksheet consumes only PublicStudyContext before local annotations are attached. A preexisting draft blocks creation.

## Private support rehearsal 02

The desktop and site each format a bounded BibleDesk feedback v1 message. Both previews include the fixed recipient and subject. The web route imports only its client formatter and styles. The Node-only support/feedback-adapter.mjs composes the private intake with the local issue mock. It accepts only an explicit review, an independently assigned message ID, the copied draft and optional separate confirmation of permission. These are test inputs and do not authenticate live consent.

The bounded 128-item queue defaults to memory. Equivalent replays under the same message ID reuse a receipt. Conflicting reuse fails. Similar normalized summaries lead to separate private receipts and a manual match decision. Matching never transfers consent. Issue preparation needs confirmed status, independently verified opt-in, authorized review and separately written redacted text. Replays return no second payload. No generated content, external posting, account lookup, bot, persistent inbox, diagnostics or journal attachment.

The Node QA reviewer can explicitly create or reopen a dedicated SQLite journal using an externally held disposable random key. Only generated references, source enum, rate-limit timestamps, hashes, sharing decisions, review state and duplicate links persist. The snapshot is authenticated with Node HMAC-SHA256. This detects wrong keys and damaged content. Hashes and timing metadata are sensitive. The journal is not encrypted and cannot detect restoration of an older valid snapshot.

Each operation verifies the previous snapshot under a SQLite write reservation. The adapter compares the new state with a read-back and commits before acknowledging or returning a local draft. A failed write or stale view closes the handle. Restart requires an exact copy before further review. A previously prepared issue remains suppressed even if the process died before handing back the result. No plaintext issue recovery or external delivery is implied.
