# Loopback Church API contract (review v27)

Base `http://127.0.0.1:45819` (configurable port, IPv4 loopback only). POST `/api`, Content-Type application/json, Origin header exactly the loopback origin, Host exactly 127.0.0.1:PORT. For authenticated calls Authorization: Bearer <opaque token>. Client must hold token in memory only; never include in URLs, logs or persisted app preferences. All request bodies below include `action`. All IDs are exactly 32 hexadecimal characters, not JSON numbers. Usernames are local ASCII alphanumeric plus . _ -, 3–60 chars. Passwords 12–128 chars. Role and kind values are case-sensitive.

| action | input fields | success fields |
| --- | --- | --- |
| register | username, password | registered, account |
| login | username, password | token, expires_at (Unix seconds), account |
| logout | none | signed_out |
| church | church | id, name, role (Owner/Admin/Publisher/Member) |
| issue | church, recipient (existing local username), role, ttl (seconds <=604800) | token, expires_at, church, role |
| preview_invite | church, token | church, role, expires_at |
| redeem | church, token, accepted (true) | church, role |
| decline_invite | church, token | declined |
| revoke_invite | church, token | revoked |
| revoke_member | church, recipient (username) | revoked |
| draft | church, kind (Sermon/Devotional/Announcement), title, body, edition (ASV/WEB optional), verse (single reference optional) | id, revision |
| preview_draft | church, id | church, id, kind, title, body, revision, status, verse (null or address/edition/text) |
| edit | church, id, revision, title, body | revision |
| publish | church, id, revision, published (true/false) | revision |
| feed | church | entries[{id,kind,title,revision}], next_after (cap100); cursor consumption remains follow-up |
| read | church, id | same as preview_draft, published only |

Church bootstrap: explicitly local CLI `bibledesk-church-server.exe bootstrap DB REGISTERED_USERNAME "NAME"`. No HTTP owner creation. No external emails or verification claims. Guest cannot access any private feed. Owner can invite Admin/Publisher/Member; Admin only Member; Publisher and Member cannot invite. Owner/Publisher edit and publish. Admin cannot publish; current members see published entries only. Revoked roles and tokens rechecked each call. API statuses 400 invalid fields/reference, 404 unavailable including unauthorized/expired tokens/wrong tenant, 409 stale/conflicting revision, 422 malformed action JSON, 500 storage unavailable. UI shows plain text feedback. Bounds are not comprehensive production abuse protection.

The scope is local review: TLS, remote devices, secure discovery, production authority verification, rate limit/password recovery, stable migration schema, account deletion, permission audit and group/prayer sharing are not implemented.

## Membership and draft discovery (web UX)
| action | input | success |
| --- | --- | --- |
| my_churches | after (optional church ID cursor) | entries[{id,name,role}], next_after |
| drafts | church, after (optional content ID cursor) | entries[{id,kind,title,revision}], next_after |

Both return up to 100 current authorized entries. The requester supplies no account ID; membership discovery uses only the verified bearer session. Revoked or unknown memberships are not returned. Draft discovery requires active Owner or Publisher in the specified church, matching existing preview/edit permissions. It does not imply per-author draft ownership. The private Church home endpoint additionally checks current membership independently of any future explicitly public domain view. The browser hides connect/join controls after selection, shows discovery only on request, clears prior church data on access loss, and updates the feed and draft list after save/publish/unpublish. The linked verse on an existing draft remains read-only in this editor because the current edit API changes title/body only.

## Church groups and explicitly shared prayer (local review)
All actions require a current verified account and church membership. Owner/admin may manage groups and rosters, but management alone does not grant group prayer visibility. A group creator becomes a participant automatically. A church member can only see groups they currently participate in; managers see same-church management groups. The manager-only roster returns current same-church group usernames. Removing a church member also removes group memberships in the same transaction; rejoining does not restore old groups.

| action | inputs | success |
| --- | --- | --- |
| groups | church | entries[{id,name,is_member,can_manage}] |
| group_create | church,name | id |
| group_roster | church,group | entries[username] |
| group_member | church,group,recipient (existing active username),add (bool) | updated |
| shared_prayers | church,after (optional prayer cursor),include_archived (optional bool) | entries, next_after |
| shared_prayer | church,id | request |
| create_shared_prayer | church,visibility (Church or Group),group (group id or null),consent=true,title,body,country (optional two-letter code) | id,revision |
| edit_shared_prayer | church,id,revision,title,body,country,status (Active or Answered) | revision |
| archive_shared_prayer | church,id,revision,archived (bool) | revision |

Each request object contains id, visibility, group (null if church), title, body, country, status, archived, revision, is_author. No author account identifier exposed. Only the author in the current permitted scope may edit/status/archive/restore, and visibility is immutable after creation. Archive hides the request from other users; the current authorized author can opt in to see archived requests and restore. Past shared content stays under its original explicit audience even if the author later leaves; author loses access unless the relevant current membership is separately restored. Country code validates the two-letter format only, not actual geography; no city, coordinates or inferred location. This is not a copy/sync of the private Prayer Atlas, no global/public sharing or moderation claim. Local review cap: 100 groups/church, 500 participants/group, 100 visible prayers/page; production scaling and moderation remain separate.

## Sermon event date (UTC, optional)
This is the sermon event date/time, never an automatic publication time. A date on a future or past draft does not publish the draft. Owner/Publisher explicitly saves draft and publishes using its current revision. Published entries must be explicitly unpublished before changing their date. Old stored publications default undated; old clients omit scheduling fields, retain previous response shapes, and title/body edits preserve a date.

- `draft`: optional `scheduled_at` signed integer Unix seconds UTC (or null), only for Sermon. Bounds inclusive 1900-01-01 00:00:00 UTC through 2100-12-31 23:59:59 UTC. Non-sermon date rejected.
- `edit`: optional `schedule` object `{"mode":"set","at":1798763400}` or `{"mode":"clear"}` (or omit/preserve); only Sermon, revision checked, draft only. Timestamp changes are atomic with title/body revision.
- `drafts`, `preview_draft`, `read`: optional `include_schedule:true` returns `scheduled_at` (number or null); omission preserves original native-client response shape. `feed` remains unchanged.
- `scheduled_feed`: church, optional category `Upcoming` / `Past` / `Unscheduled` / `Other`, optional offset, limit up to 100 (default 50), optional `as_of_utc` for subsequent category pages. Omit category for a grouped initial response `sections` with all four categories evaluated against the same returned `as_of_utc`. Each section has entries [{id,kind,title,revision,scheduled_at}] and next_offset. Upcoming includes event time equal to as-of and later, sorted earliest first; Past earlier, latest first; stable ID ties. Undated sermons separate; announcements/devotionals separate. Only currently authorized tenant's already-published entries participate. Offset paging is a local-review snapshot aid; content can still change between pages; refresh to resynchronize. Subsequent as-of values must not be future or more than one hour old. No daemon, external calendar, or future-draft scheduler.

The web date editor explicitly interprets typed date/time as UTC and displays exact UTC seconds; browser local timezone is not inferred. This does not establish a church's preferred local timezone or external reminders. The native date editor/real native mobile/TV remain separate review gates.

### Local authentication resilience

The server still binds exclusively to loopback. Four API DB workers may be admitted at once; authentication has a two-worker cap within that total. Additional work is refused before scheduling a synchronous task: HTTP 503, Retry-After: 1. A disconnected client does not release the worker permit before completion. The existing 140 KiB JSON limit applies before admission. This bounds synchronous work, not all TCP connections or request parsing.

Login and registration share a monotonic 60-second sliding global budget of 32 admitted attempts, registration limited to 12 and each normalized username limited to eight. The global budget bounds the username map; active entries are never replaced. Successful attempts count because they consume password-hashing capacity. Rejected attempts do not extend the window. On exhaustion, 429 with Retry-After: 60 and a neutral retry message. Invalid field shape is rejected before charging attempt budget. Valid-shape bad credentials receive the same not-available response; missing usernames perform scrypt using a startup dummy hash with the same configured cost. This is structural equal work, not a constant-time guarantee.

Budgets reset on process restart. They are a service circuit breaker, not an IP identity check. A same-machine attacker could temporarily deny service. Registration reports duplicate usernames for local usability; this is an enumeration residual and must be addressed before public exposure. The SQLite snapshot remains plaintext and serialized; account lifecycle/session revocation, normalized storage, backup/restore, and TLS/pairing are subsequent gates. Do not expose the local service to a shared or public network.

### Local account lifecycle

Existing accounts without the disabled field deserialize as enabled. All authorized requests verify that the session's account still exists and is enabled. Disabled, absent or wrong-password login receives the neutral credential denial. A disabled account still performs normal password verification before denial. An account may have up to four active sessions. Expired sessions are ignored/pruned on successful login. If already at cap, a valid credential returns 429 with instructions to sign out on another device or wait for expiry; no active session is evicted. Old snapshots with more than four sessions keep them until logout/expiry but cannot gain another. Existing logout revokes only the current token. The new action {"action":"logout_all"} requires a valid bearer, rejects extra fields, revokes all tokens owned by that bearer including itself and returns {"signed_out":true}. It cannot target a different account.

Trusted local OS operator only (no HTTP route): church-server account-disable DB USER or church-server account-enable DB USER. Use the named existing Church DB; no database is created by these commands. Both changes atomically clear every token owned by the target account. Enable never restores a previous token. Operator commands use the same SQLite immediate transaction and five-second busy timeout; stop the local service first for predictable administration, or concurrent commands serialize with service writes. Disabled accounts cannot bootstrap a new church. Existing church membership/content is retained when disabled. Role-level member revocation remains separate and scoped. Logs omit usernames, tokens and passwords. No password reset, external identity verification, recovery or public hosting is claimed.

## Local browser session lifecycle UI (v37 review)

An authenticated user may explicitly confirm Sign out all devices. The browser sends one actor-only logout_all request, then clears the current token and private Church workspace. On failure or an ambiguous response, only local sign-out is asserted; other devices may still be signed in. A same-bearer stale response also clears local state without claiming confirmed global revocation, while a response for a newer unrelated session is ignored.

Authenticated resource 404s conservatively clear the current private scope (including unsaved scoped edits) and refresh my_churches once. Only that actor-only request's 404 ends the whole session; a valid empty list still means signed in. If the validation request cannot be completed, stale Church scope stays hidden and the locally held session is not presented as server-verified. No automatic retries, polling or offline instant-removal guarantee. Scope loss on denied actions is deliberate for privacy.


### B1a account/session SQLite v2 (local review)

Fresh databases use schema marker user_version=2 and one church_state version=2 row containing only directory, publications, community and verse references. Normalized STRICT accounts and sessions tables store canonical lowercase username, 32-character hex account IDs, password PHC hash and disabled flag, 64-character hex token digest, linked account ID, and checked nonnegative signed 64-bit expiry. FK constraints are enabled on every application connection; session account foreign key and account/digest uniqueness enforced. No raw password/token is persisted. Authentication record PHC hashes must match pinned v36 scrypt cost and output size; invalid/corrupt settings cannot cause unbounded KDF work.

An exact supported legacy v1 singleton is converted in one immediate transaction, preserving account IDs, disabled state, valid and expired token digest/expiry, and other content exactly. Typed serde rejects duplicate raw keys in the authentication maps and canonical aliases/duplicate IDs, orphan sessions, invalid hashes/digest/expiry. This is not a general duplicate-key validator for all nested legacy content. Unsupported versions, unknown schema, corrupt/inconsistent rows fail without reset. Legacy startup cannot insert a v1 row into the v2 marker: the same table name is retained, version=2 CHECK and explicit BEFORE INSERT RAISE(ABORT) guard override old INSERT OR IGNORE. Old operator queries find no v1 row. No downgrade to an older executable; use a separately verified offline pre-migration copy for recovery and revoke sessions before serving any restored database. B2 backup/restore remains unimplemented; no actual production data migration authorized. Operator account-enable/disable requires existing validated v2; legacy migration occurs through the approved new server startup/bootstrapping only.

This incremental repository still reconstructs domain state inside one serialized transaction and performs KDF under that transaction. Auth records are applied by row diff only; unchanged content/auth records are not rewritten. Directory, membership, publication, prayer, and verse-reference data remain one plaintext JSON snapshot under existing domain authorization; SQLite database and journals are plaintext, no live encryption, tenant RLS or production security claim. Future stages normalize tenant data, move KDF outside transaction with revision/disable recheck, and implement authenticated backup/restore. Historical v1 QA scripts that read or mutate old snapshot authentication directly remain v1 fixtures and are not general v2 storage tests. Use qa_storage_migration.py with exact approved candidate and previous executable SHA256 for affected v2 storage and actual compatibility checks.

WARNING: v2 migration makes the named local database incompatible with prior launchers (v34-v37). Do not point v38 at the shared real review profile or promote its shortcut automatically. Operator adoption requires stopped service, explicit versioned pre-migration backup and a verified recovery plan. Test only disposable copies. Removing old auth JSON from live content does not securely erase old SQLite free pages, rollback journals, OS caches or backups; plaintext residuals and backup encryption remain unresolved B2 concerns.


### B2 encrypted backup and isolated recovery (v2 Church server only)

Trusted local operator commands:
- church-server backup DB DEST --passphrase-stdin
- church-server restore BACKUP FRESH_DB --passphrase-stdin

Explicit flag required. Feed a single UTF-8 passphrase line through a noninteractive stdin pipe (16–256 bytes of content; optional final LF or CRLF, no embedded line breaks or control characters). Interactive terminal input is refused; a safe no-echo prompt/key vault is not implemented here. Do not put the passphrase into command-line arguments, environment variables, shell history, or output/logs. Use an approved trusted secret-input producer; no automatic passphrase recovery. A lost passphrase means this backup cannot be recovered.

Backup reads an existing exact validated normalized v2 Church server database using a read-only deferred transaction for a consistent logical view. It does not initialize or migrate the source. Account records, disabled flags, Church memberships/roles, publications and verse links, group and shared prayer content, and invitation history are included. Private standalone reader notes, private Prayer Atlas, device files and profiles are not accessed. No active session records or raw passwords/tokens are included. Logical content is capped at 64 MiB; conservative source row size preflight includes session metadata before reading typed state. Unsupported schema, malformed data and oversize input fail without creating output. Older v1 data is not supported by B2; this is not the required pre-upgrade v1 rollback backup.

Envelope format: 61-byte authenticated header: ASCII BDCHBK01; one byte schema kind 2; 32-byte OS-random salt; 12-byte OS-random nonce; big-endian u64 ciphertext length (including 16-byte tag). Entire header is AEAD additional authenticated data. Fixed scrypt ln=17/r=8/p=1/output=32 bytes derives the key; pinned ring 0.17.14 ChaCha20-Poly1305 protects payload confidentiality and integrity. Input file length/header is bounded and checked before KDF or ciphertext allocation; unsupported kind/version, truncation, trailing data, tampered header/ciphertext/tag or wrong passphrase fail generically. Passphrase/key/serialized payload buffers use zeroize; this does not guarantee erasure of all library copies, typed object memory, or OS swap.

Recovery validates the authenticated canonical typed payload, account integrity and existing Church-domain record relationships, then revokes ALL pending invitation capabilities and preserves terminal invitation history. Restored database starts with zero sessions, so all former bearer tokens and pending invites are denied; users must sign in and receive explicit new invites. Output must be a brand-new absent destination in a trusted operator-controlled parent directory. No overwrite, live replacement, auto-start, upload or sharing. File is staged on same volume in a random exclusive directory; Unix mode 0700 directory/0600 file, Windows inherits the trusted parent's ACL (no ACL protection claim). Backup staging contains ciphertext only; recovery staging necessarily contains plaintext SQLite. After completed close/flush and SQLite integrity/FK checks, final name is atomically created with a no-clobber hard link. Unsupported filesystem/hard-link publication fails, no destructive rename fallback. Normal cleanup removes only owned staged files; interrupted/error cleanup may leave staging residue, no secure deletion or crash-proof filesystem directory durability claim.

Recovery is for an isolated fresh database. Historical backups may include content or accounts deleted/changed since snapshot; they require operator reconciliation and separate authorization before any real use. Encrypted backup does not encrypt live SQLite, journals, free pages, memory or restore staging; no live-at-rest encryption, compliance, RLS, public hosting, or complete disaster-recovery guarantee. The legacy pre-upgrade backup/restore/downgrade gate, key management/UI, retention and deletion reconciliation remain outstanding before actual real-profile migration. No real profile may be migrated or replaced by this review.


### B2b explicit legacy pre-upgrade recovery (supplements B2 v2 scope)

The separate trusted operator commands below support only the exact historical v1 Church database shape (PRAGMA user_version=0, sole church_state singleton version=1):
- church-server backup-legacy DB DEST --passphrase-stdin
- church-server restore-legacy BACKUP FRESH_DB --passphrase-stdin

They require the same bounded noninteractive UTF-8 passphrase, fixed scrypt/ChaCha20-Poly1305 suite, 64 MiB logical limit, exclusive staging and no-overwrite hard-link publication as B2. Envelope magic remains BDCHBK01, but authenticated header kind=1 and typed payload schema=1. Kind and schema must agree with the explicit command. Ordinary backup/restore still accept kind2/v2 only; cross-kind, tampered kind, unsupported source or payload and future versions fail closed. No v2-to-v1 downgrade or implicit conversion is provided. No legacy migration is performed while backing up. Read-only deferred transaction checks exact v1 schema/integrity and singleton byte length before typed JSON read; duplicate raw auth keys, conflicting/invalid records and malformed domain relations fail without reset or mutation.

Legacy recovery writes a fresh isolated exact v1 DDL/singleton compatible with the previous service, with all sessions empty, pending invitations revoked, and terminal history preserved. Account IDs, disabled state, membership roles, publications and shared-prayer content are preserved. Reauthentication and explicit new invitations are required; never resurrect old bearer or pending invite capability. The previous v37b service can be tested against this fresh named database; the original v1 source, v2 database and stable executable stay untouched. B2 v2 encrypted envelopes retain their exact format and can be read by compatible v2 commands. This provides an operator-level pre-upgrade rollback artifact, not automatic profile migration or production readiness.

Before actual adoption, stop the real previous service, explicitly select its Church-only database, create and verify a versioned encrypted legacy backup to a safe destination, recover to a fresh separate path, reauthenticate and reconcile any post-backup deletions/updates, then explicitly approve any new-profile migration. Never overwrite the actual profile or use an older launcher on a normalized v2 database. No plaintext backup files are created; recovered legacy SQLite and staging are plaintext under the same trusted-directory, interrupted-cleanup and no-secure-erasure limitations described above. Live at-rest protection, key management/UI, backup retention and disaster-recovery drills for real data remain separate. No personal standalone reader data, private notes, private prayer journal, upload, or sharing is in scope.


### B3 explicit copy-only upgrade (supersedes B1a automatic migration)

The new service never migrates an existing v1 database on serve, bootstrap or account operator commands. It reports "Legacy Church database requires migrate-copy to a fresh destination." and exits before listening or changing source records. Only a fresh absent/empty database initializes v2 automatically. Existing valid v2 opens as before; unknown versions fail closed. This policy supersedes historical v38/v39/v40 startup migration behavior. The earlier qa_storage_migration.py is a historical v38 fixture, not a v41 migration acceptance script.

Explicit local operator-only command: church-server migrate-copy V1_SOURCE FRESH_V2_DEST. Exactly two path arguments; no passphrase flag because this is a local plaintext database copy, not an encrypted backup. The approved operator must choose a trusted destination parent and a fresh absent destination. Read-only deferred transaction checks exact v1 singleton schema/user_version0, bounded source, typed auth/content and integrity; it never modifies the old database. The explicit copy uses the same canonical typed backup validation boundary in memory, strips all sessions and revokes pending invitations before constructing the fresh normalized v2 server identity. Account IDs, disabled flags, membership roles, terminal invitation history, group/shared prayer, publication and verse references are preserved. Old session/invite capabilities cannot authorize the fresh destination. There is no auto-login or implicit start. The original old v1 remains available to the prior exact service; old executable still refuses the new v2 marker. Unsupported v2 source or invalid v1, unknown versions, missing destination parent or existing destination fail without publication. The operator must choose a trusted parent; ACLs are not independently verified. Same-volume exclusive staging, close/flush and no-clobber hard-link publication apply as for B2. No in-place replacement or downgrade.

Safe adoption is a separate explicit owner review: stop actual service, identify the Church-only database (never standalone private reader files); create and verify encrypted legacy rollback artifact with the v40 legacy recovery pair, restore only to a separately named test database, reconcile historical changes/deletions and confirm a fresh v2 migration copy. Review the result with the owner before switching any launcher or real clients; old profile and launcher remain intact. Migrate-copy itself does not attest that a rollback artifact has been created. Destination and staging remain plaintext; encrypted backup capability is not live-at-rest encryption or full compliance. No actual profile migration or production release authorized by this review.
