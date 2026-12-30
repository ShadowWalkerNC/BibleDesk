//! Distinct connected personal-sync outbox and in-memory credential lifecycle.
//!
//! Security & lifecycle boundaries:
//! - Distinct encrypted format (`BDCOUT1\0`, schema `bibledesk.connected.outbox.v1`);
//!   legacy `BDOUT02\0` snapshots, legacy `NativeOutbox`, and bearer/JWT sessions are
//!   explicitly refused and never used as a fallback.
//! - Raw `grant`, `device_proof`, and HMAC/issuer keys are NEVER stored in this struct,
//!   persisted to disk, serialized, or printed (`Debug`/`Display`/`Clone` omitted).
//! - AEAD uses `ring::aead::CHACHA20_POLY1305` with fresh 12-byte `SystemRandom` nonces,
//!   bound to exact scope AAD (`deployment`, `tenant`, `subject`, `device_digest`,
//!   `session_digest`, `consent_revision`, `collection`, `edition`, `pack_sha256`),
//!   unlocked via Windows current-user DPAPI (`CRYPTPROTECT_UI_FORBIDDEN`) with fail-closed
//!   behavior when unavailable.
//! - Explicit lifecycle only: opt-in create, reopen (with current credentials), `stage_saved`,
//!   separate `review_next`, and `submit_saved`. No automatic retry, silent rebase, or upload
//!   on sign-in/profile open.
//! - Ambiguous `Refusal::Storage` outcomes (timeout, signed 503, or post-ack persist failure)
//!   mark the queue head `QueueDisposition::AmbiguousRetryRequired` and keep the identical
//!   `operation_id` and local journal draft intact for explicit user review.
//! - Does NOT claim cross-process atomic revocation via HMAC.

use super::{token, AuthorityCheck, ConnectedBinding, ConnectedOperation, ConnectedResult, TENANT};
use crate::local_json::{read_snapshot, replace_snapshot};
use crate::sync::native::protection::{OutboxProtection, Protection, enroll_windows};
use crate::sync::{Ack, Change, Collection, Mutation, Refusal, Store, Target, MAX_PENDING};
use crate::Reader;
use bibledesk_native_reader::journal_selection::{Item, Selection};
use bibledesk_native_reader::profile_lock::ProfileLock;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

pub(crate) const CONNECTED_FORMAT: &str = "bibledesk.connected.outbox.v1";
pub(crate) const CONNECTED_MAGIC: &[u8] = b"BDCOUT1\0";
const LIMIT: u64 = 4 * 1024 * 1024;

/// Explicit in-memory-only credentials supplied by the trusted session lifecycle.
/// Intentionally omits `Debug`, `Display`, `Clone`, `Serialize`, and `Deserialize`.
pub(crate) struct ConnectedCredentials {
    grant: Zeroizing<String>,
    device_proof: Zeroizing<String>,
}

impl ConnectedCredentials {
    pub(crate) fn new(grant: String, device_proof: String) -> Result<Self, Refusal> {
        if !token(&grant) || !token(&device_proof) || grant == device_proof {
            return Err(Refusal::Unverified);
        }
        Ok(Self {
            grant: Zeroizing::new(grant),
            device_proof: Zeroizing::new(device_proof),
        })
    }

    pub(crate) fn grant(&self) -> &str {
        self.grant.as_str()
    }

    pub(crate) fn device_proof(&self) -> &str {
        self.device_proof.as_str()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectedScope {
    deployment: String,
    tenant: String,
    subject: String,
    device_digest: String,
    session_digest: String,
    consent_revision: u64,
    collection: Collection,
    edition: String,
    pack_sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum QueueDisposition {
    Staged,
    AmbiguousRetryRequired,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectedEntry {
    mutation: Mutation,
    disposition: QueueDisposition,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectedSnapshot {
    schema: String,
    scope_id: String,
    scope: ConnectedScope,
    pending: VecDeque<ConnectedEntry>,
}

/// Encrypted persistent queue scoped to one verified connected binding, collection,
/// edition, and pack digest. Holds no raw credentials or cached authority receipt.
pub(crate) struct ConnectedOutbox {
    binding: ConnectedBinding,
    scope: ConnectedScope,
    scope_id: String,
    pending: VecDeque<ConnectedEntry>,
    protection: Protection,
    path: PathBuf,
    expected: Vec<u8>,
    _lock: ProfileLock,
}

/// Exclusive review handle borrowing one non-empty connected outbox. Prevents head swap
/// or rebinding between preview and explicit submit.
pub(crate) struct ConnectedPendingReview<'a>(&'a mut ConnectedOutbox);

fn item_collection(selection: &Selection) -> Collection {
    match selection.item() {
        Item::Note => Collection::Notes,
        Item::Bookmark => Collection::Bookmarks,
        Item::Position => Collection::Position,
    }
}

fn matches_saved(op: &Mutation, selection: &Selection) -> bool {
    let p = selection.passage();
    let t = &op.target;
    t.edition == p.edition
        && t.book == p.book
        && t.chapter == p.chapter
        && t.verse == p.verse
        && t.pack_sha256 == selection.pack()
        && match (&op.change, selection.item()) {
            (Change::SaveNote { text }, Item::Note) => Some(text.as_str()) == selection.note(),
            (Change::Bookmark { marked: true }, Item::Bookmark)
            | (Change::SetPosition {}, Item::Position) => true,
            _ => false,
        }
}

fn scope_hash(scope: &ConnectedScope) -> Result<String, Refusal> {
    let bytes = serde_json::to_vec(&(CONNECTED_FORMAT, scope)).map_err(|_| Refusal::Storage)?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

fn verify_edition_pack(reader: &Reader, edition: &str, pack_sha256: &str) -> Result<(), Refusal> {
    if reader
        .editions()
        .iter()
        .any(|e| e.id == edition && e.sha256 == pack_sha256)
    {
        Ok(())
    } else {
        Err(Refusal::Invalid)
    }
}

fn build_scope(
    binding: &ConnectedBinding,
    collection: Collection,
    edition: &str,
    pack_sha256: &str,
) -> ConnectedScope {
    ConnectedScope {
        deployment: binding.device.owner.deployment.clone(),
        tenant: binding.device.owner.tenant.clone(),
        subject: binding.device.owner.subject.clone(),
        device_digest: binding.device.id.clone(),
        session_digest: binding.session_digest.clone(),
        consent_revision: binding.consent_revision,
        collection,
        edition: edition.to_owned(),
        pack_sha256: pack_sha256.to_owned(),
    }
}

impl ConnectedOutbox {
    /// Explicit first-time opt-in creation. Refuses to overwrite an existing file or fall
    /// back to legacy `NativeOutbox`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_local(
        dir: &Path,
        reader: &Reader,
        store: &Store,
        authority: &mut impl AuthorityCheck,
        creds: &ConnectedCredentials,
        collection: Collection,
        edition: &str,
        pack_sha256: &str,
        source: OutboxProtection<'_>,
    ) -> Result<Self, Refusal> {
        verify_edition_pack(reader, edition, pack_sha256)?;
        let binding = if matches!(&source,OutboxProtection::WindowsProfile){
            let (binding,receipt)=store.connected_check(authority,creds.grant(),creds.device_proof(),None)?;
            if !receipt.enabled(collection){return Err(Refusal::ConsentRequired);}
            binding
        }else{store.connected_binding(authority, creds.grant(), creds.device_proof())?};
        let mut local = Self::lock(dir, binding, collection, edition, pack_sha256, source, true)?;
        if read_snapshot(&local.path, LIMIT)
            .map_err(|_| Refusal::Storage)?
            .is_some()
        {
            return Err(Refusal::Storage);
        }
        local.persist()?;
        Ok(local)
    }

    /// Reopen requires current credentials and a live `connected_binding` check. Fails
    /// closed on missing file, wrong key, tamper, legacy `BDOUT02\0` format, or scope drift.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reopen_local(
        dir: &Path,
        reader: &Reader,
        store: &Store,
        authority: &mut impl AuthorityCheck,
        creds: &ConnectedCredentials,
        collection: Collection,
        edition: &str,
        pack_sha256: &str,
        source: OutboxProtection<'_>,
    ) -> Result<Self, Refusal> {
        verify_edition_pack(reader, edition, pack_sha256)?;
        let binding = if matches!(&source,OutboxProtection::WindowsProfile){
            let (binding,receipt)=store.connected_check(authority,creds.grant(),creds.device_proof(),None)?;
            if !receipt.enabled(collection){return Err(Refusal::ConsentRequired);}
            binding
        }else{store.connected_binding(authority, creds.grant(), creds.device_proof())?};
        let mut local = Self::lock(dir, binding, collection, edition, pack_sha256, source, false)?;
        local.expected = local.read()?;
        let data: ConnectedSnapshot = local.protection.open_typed(&local.expected)?;
        if data.schema != CONNECTED_FORMAT
            || data.scope_id != local.scope_id
            || data.scope != local.scope
            || data.scope.tenant != TENANT
            || data.pending.len() > MAX_PENDING
        {
            return Err(Refusal::Storage);
        }
        let mut seen_ids = std::collections::HashSet::with_capacity(data.pending.len());
        for entry in &data.pending {
            let op = &entry.mutation;
            op.validate_collection(local.scope.collection)?;
            if op.target.edition != local.scope.edition
                || op.target.pack_sha256 != local.scope.pack_sha256
                || !seen_ids.insert(op.operation_id.as_str())
            {
                return Err(Refusal::Storage);
            }
            Store::scoped_key(
                reader,
                &local.binding.device.owner,
                local.scope.collection,
                &op.target,
            )?;
        }
        local.pending = data.pending;
        Ok(local)
    }

    fn lock(
        dir: &Path,
        binding: ConnectedBinding,
        collection: Collection,
        edition: &str,
        pack_sha256: &str,
        source: OutboxProtection<'_>,
        create: bool,
    ) -> Result<Self, Refusal> {
        let scope = build_scope(&binding, collection, edition, pack_sha256);
        let scope_id = scope_hash(&scope)?;
        let path = dir
            .canonicalize()
            .map_err(|_| Refusal::Storage)?
            .join(format!("connected-outbox-{scope_id}.state"));
        let lock = ProfileLock::acquire(&path).map_err(|_| Refusal::Storage)?;
        let protection=if matches!(&source,OutboxProtection::WindowsProfile){
            // The scope lock covers both encrypted snapshot and key sidecar.
            // Missing half of a pair is a held recovery case, NEVER auto-reset.
            let key_path=path.with_extension("dpapi");
            let regular=|p:&Path|->Result<(),Refusal>{
                match std::fs::symlink_metadata(p){
                    Ok(m) if m.is_file()&&!m.file_type().is_symlink()=>{
                        #[cfg(windows)] {use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{return Err(Refusal::Storage);}}
                        Ok(())
                    },
                    Ok(_)=>Err(Refusal::Storage),
                    Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),
                    Err(_)=>Err(Refusal::Storage),
                }
            };
            regular(&key_path)?;regular(&path)?;
            let snapshot=read_snapshot(&path,LIMIT).map_err(|_|Refusal::Storage)?;
            let blob=read_snapshot(&key_path,16*1024).map_err(|_|Refusal::Storage)?;
            if create {
                if snapshot.is_some()||blob.is_some(){return Err(Refusal::Storage);}
                let new=enroll_windows(CONNECTED_MAGIC,&scope_id)?;
                let p=Protection::unlock_with_magic(OutboxProtection::WindowsUser(&new),CONNECTED_MAGIC,&scope_id)?;
                replace_snapshot(&key_path,16*1024,None,&new).map_err(|_|Refusal::Storage)?;
                p
            }else{
                if snapshot.is_none(){return Err(Refusal::Storage);}
                let blob=blob.ok_or(Refusal::Storage)?;
                Protection::unlock_with_magic(OutboxProtection::WindowsUser(&blob),CONNECTED_MAGIC,&scope_id)?
            }
        }else{Protection::unlock_with_magic(source,CONNECTED_MAGIC,&scope_id)?};
        Ok(Self {
            binding,
            scope,
            scope_id,
            pending: VecDeque::new(),
            protection,
            path,
            expected: Vec::new(),
            _lock: lock,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn head_disposition(&self) -> Option<QueueDisposition> {
        self.pending.front().map(|e| e.disposition)
    }

    fn read(&self) -> Result<Vec<u8>, Refusal> {
        read_snapshot(&self.path, LIMIT)
            .map_err(|_| Refusal::Storage)?
            .ok_or(Refusal::Storage)
    }

    fn check(
        &self,
        store: &Store,
        authority: &mut impl AuthorityCheck,
        creds: &ConnectedCredentials,
    ) -> Result<(), Refusal> {
        let _ = store.connected_check(
            authority,
            creds.grant(),
            creds.device_proof(),
            Some(&self.binding),
        )?;
        if self.read()? != self.expected {
            return Err(Refusal::Storage);
        }
        Ok(())
    }

    fn persist(&mut self) -> Result<(), Refusal> {
        let bytes = self.protection.seal_typed(&ConnectedSnapshot {
            schema: CONNECTED_FORMAT.into(),
            scope_id: self.scope_id.clone(),
            scope: self.scope.clone(),
            pending: self.pending.clone(),
        })?;
        let expected = (!self.expected.is_empty()).then_some(self.expected.as_slice());
        replace_snapshot(&self.path, LIMIT, expected, &bytes).map_err(|_| Refusal::Storage)?;
        self.expected = bytes;
        Ok(())
    }

    /// Deliberately stage one saved local journal item with the explicitly reviewed
    /// `base_revision`. Never silently rebases or replaces an existing pending head.
    pub(crate) fn stage_saved(
        &mut self,
        reader: &Reader,
        store: &Store,
        authority: &mut impl AuthorityCheck,
        creds: &ConnectedCredentials,
        selection: &Selection,
        base_revision: u64,
    ) -> Result<(), Refusal> {
        self.check(store, authority, creds)?;
        if self.scope.collection != item_collection(selection) {
            return Err(Refusal::ConsentRequired);
        }
        let p = selection.passage();
        if p.edition != self.scope.edition || selection.pack() != self.scope.pack_sha256 {
            return Err(Refusal::Invalid);
        }
        selection.recheck().map_err(|_| Refusal::Storage)?;

        if let Some(head) = self.pending.front() {
            return if matches_saved(&head.mutation, selection)
                && head.mutation.base_revision == base_revision
            {
                Ok(())
            } else {
                Err(Refusal::QueueFull)
            };
        }
        if self.pending.len() >= MAX_PENDING {
            return Err(Refusal::QueueFull);
        }

        let target = Target {
            edition: p.edition.clone(),
            pack_sha256: selection.pack().into(),
            book: p.book.clone(),
            chapter: p.chapter,
            verse: p.verse,
        };
        let change = match selection.item() {
            Item::Note => Change::SaveNote {
                text: selection.note().ok_or(Refusal::Invalid)?.into(),
            },
            Item::Bookmark => Change::Bookmark { marked: true },
            Item::Position => Change::SetPosition {},
        };
        Store::scoped_key(
            reader,
            &self.binding.device.owner,
            self.scope.collection,
            &target,
        )?;
        let mut id_bytes = [0u8; 16];
        SystemRandom::new()
            .fill(&mut id_bytes)
            .map_err(|_| Refusal::Storage)?;
        let mutation = Mutation {
            operation_id: format!("{:032x}", u128::from_be_bytes(id_bytes)),
            base_revision,
            target,
            change,
        };
        mutation.validate_collection(self.scope.collection)?;

        self.pending.push_back(ConnectedEntry {
            mutation,
            disposition: QueueDisposition::Staged,
        });
        if let Err(reason) = self.persist() {
            self.pending.pop_back();
            return Err(reason);
        }
        Ok(())
    }

    /// Separate explicit approval step before sending. Rechecks live binding & disk state.
    pub(crate) fn review_next(
        &mut self,
        store: &Store,
        authority: &mut impl AuthorityCheck,
        creds: &ConnectedCredentials,
    ) -> Result<Option<ConnectedPendingReview<'_>>, Refusal> {
        self.check(store, authority, creds)?;
        Ok((!self.pending.is_empty()).then_some(ConnectedPendingReview(self)))
    }
}

impl ConnectedPendingReview<'_> {
    pub(crate) fn mutation(&self) -> &Mutation {
        &self.0.pending[0].mutation
    }

    pub(crate) fn requires_ambiguous_retry(&self) -> bool {
        self.0.pending[0].disposition == QueueDisposition::AmbiguousRetryRequired
    }

    /// Submit ONLY the exact reviewed queue head via `Store::connected_request`.
    /// Preserves the head and local journal draft on every refusal; marks
    /// `AmbiguousRetryRequired` on `Refusal::Storage` (timeout/503/post-ack persist error).
    pub(crate) fn submit_saved(
        self,
        reader: &Reader,
        store: &mut Store,
        authority: &mut impl AuthorityCheck,
        creds: &ConnectedCredentials,
        selection: &Selection,
    ) -> Result<Ack, Refusal> {
        self.0.check(store, authority, creds)?;
        if !matches_saved(self.mutation(), selection) {
            return Err(Refusal::Invalid);
        }
        selection.recheck().map_err(|_| Refusal::Storage)?;

        let head_entry = self.0.pending[0].clone();
        let op = ConnectedOperation::Push {
            binding: self.0.binding.clone(),
            mutation: head_entry.mutation.clone(),
        };
        let result =
            store.connected_request(reader, authority, creds.grant(), creds.device_proof(), op);
        match result {
            Ok(ConnectedResult::Push(ack)) => {
                if Some(ack.revision) != head_entry.mutation.base_revision.checked_add(1)
                    || ack.deleted != head_entry.mutation.change.deleted()
                {
                    return Err(Refusal::Invalid);
                }
                self.0.pending.pop_front();
                if let Err(reason) = self.0.persist() {
                    // Server may have committed; keep identical operation_id marked ambiguous.
                    self.0.pending.push_front(ConnectedEntry {
                        mutation: head_entry.mutation,
                        disposition: QueueDisposition::AmbiguousRetryRequired,
                    });
                    let _ = self.0.persist();
                    return Err(reason);
                }
                Ok(ack)
            }
            Ok(ConnectedResult::Pull(_)) => Err(Refusal::Invalid),
            Err(Refusal::Storage) => {
                self.0.pending[0].disposition = QueueDisposition::AmbiguousRetryRequired;
                let _ = self.0.persist();
                Err(Refusal::Storage)
            }
            Err(other) => Err(other),
        }
    }
}

// Authored tests below are SOURCE-ONLY and NOT RUN on PC (Ally/Codex will compile & run).
#[cfg(all(test,feature="sync-http"))]
mod tests {
    use super::*;
    use crate::sync::connected::transport::{
        response_mac_input, LoopbackAuthorityClient, LoopbackAuthorityConfig, AUTHORITY_PATH,
    };
    use crate::sync::connected::{digest, now, AUDIENCE, ORIGIN};
    use crate::sync::http::loopback::fixture;
    use bibledesk_native_reader::study::{Entry, StudyRepository};
    use bibledesk_native_reader::Passage;
    use ring::hmac;
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    const KEY_A: [u8; 32] = [
        10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32,
        33, 34, 35, 36, 37, 38, 39, 40, 41,
    ];
    const KEY_B: [u8; 32] = [
        50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72,
        73, 74, 75, 76, 77, 78, 79, 80, 81,
    ];
    const OUTBOX_KEY: [u8; 32] = [91; 32];
    const WRONG_OUTBOX_KEY: [u8; 32] = [92; 32];

    fn hex_lower(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut s = String::with_capacity(bytes.len() * 2);
        for &b in bytes {
            s.push(HEX[(b >> 4) as usize] as char);
            s.push(HEX[(b & 0x0f) as usize] as char);
        }
        s
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bd-conn-outbox-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[derive(Clone)]
    struct ServerState {
        key: [u8; 32],
        instance: String,
        deployment: String,
        subject: String,
        grant: String,
        proof: String,
        notes: bool,
        consent_revision: u64,
        mode: ServerMode,
        scripted_modes: std::collections::VecDeque<ServerMode>,
        calls: usize,
    }

    #[derive(Clone, Copy)]
    enum ServerMode {
        Allow,
        Denied403,
        Busy503,
    }

    fn spawn_authority(
        state: Arc<Mutex<ServerState>>,
        expected_calls: usize,
    ) -> (u16, thread::JoinHandle<()>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            for _ in 0..expected_calls {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 1024];
                let split = loop {
                    let n = stream.read(&mut buf).unwrap();
                    raw.extend_from_slice(&buf[..n]);
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos;
                    }
                };
                let head = String::from_utf8(raw[..split].to_vec()).unwrap();
                assert!(head.starts_with(&format!("POST {AUTHORITY_PATH} HTTP/1.1\r\n")));
                let len = head
                    .split("\r\n")
                    .find_map(|l| l.strip_prefix("Content-Length: "))
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                while raw.len() < split + 4 + len {
                    let n = stream.read(&mut buf).unwrap();
                    raw.extend_from_slice(&buf[..n]);
                }
                let hval = |name: &str| {
                    head.split("\r\n")
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case(name).then(|| v.trim())
                        })
                        .unwrap()
                };
                let ts = hval("x-bd-time");
                let nonce = hval("x-bd-nonce");
                let st = {
                    let mut g = state.lock().unwrap();
                    g.calls += 1;
                    let mut snap = g.clone();
                    if let Some(next_mode) = g.scripted_modes.pop_front() {
                        snap.mode = next_mode;
                    }
                    snap
                };
                let (status, reason, body) = match st.mode {
                    ServerMode::Allow => (
                        200u16,
                        "OK",
                        format!(
                            "{{\"subject\":\"{}\",\"deployment\":\"{}\",\"audience\":\"{AUDIENCE}\",\
                              \"deviceDigest\":\"{}\",\"sessionDigest\":\"{}\",\"expires\":{},\
                              \"consentRevision\":{},\"consent\":{{\"notes\":{},\"bookmarks\":false,\"position\":false}}}}",
                            st.subject,
                            st.deployment,
                            digest(&st.proof),
                            digest(&st.grant),
                            now().unwrap() + 60,
                            st.consent_revision,
                            st.notes
                        ),
                    ),
                    ServerMode::Denied403 => (
                        403,
                        "Forbidden",
                        "{\"error\":\"unverified\"}".to_string(),
                    ),
                    ServerMode::Busy503 => (
                        503,
                        "Service Unavailable",
                        "{\"error\":\"unavailable\"}".to_string(),
                    ),
                };
                let hk = hmac::Key::new(hmac::HMAC_SHA256, &st.key);
                let sig = hex_lower(
                    hmac::sign(
                        &hk,
                        response_mac_input(status, &st.instance, ts, nonce, body.as_bytes())
                            .as_bytes(),
                    )
                    .as_ref(),
                );
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\n\
                     Content-Type: application/json\r\n\
                     Content-Length: {}\r\n\
                     Cache-Control: no-store\r\n\
                     Connection: close\r\n\
                     X-BD-Instance: {}\r\n\
                     X-BD-Time: {ts}\r\n\
                     X-BD-Nonce: {nonce}\r\n\
                     X-BD-Signature: {sig}\r\n\r\n{body}",
                    body.len(),
                    st.instance
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });
        (port, handle)
    }

    fn setup_journal(dir: &Path, reader: &Reader, note: &str) -> (PathBuf, String, Selection) {
        let journal = dir.join("reading.state");
        let _lock = ProfileLock::acquire(&journal).unwrap();
        let pack = reader.chapter("QA", "Workshop", 1).unwrap().pack_sha256;
        let at = Passage::new("Workshop", 1, 1, "QA").unwrap();
        let mut repo = StudyRepository::open(&journal).unwrap();
        repo.save(
            &at,
            Entry {
                marked: false,
                note: note.into(),
            },
        )
        .unwrap();
        let sel = Selection::saved(&journal, &at, &pack, Item::Note).unwrap();
        (journal, pack, sel)
    }

    fn make_client(port: u16, instance: &str, key: [u8; 32], dep: &str) -> LoopbackAuthorityClient {
        LoopbackAuthorityClient::new(
            LoopbackAuthorityConfig::new(port, instance.into(), key, dep.into()).unwrap(),
        )
    }

    fn base_state(instance: &str, grant: &str, proof: &str) -> Arc<Mutex<ServerState>> {
        Arc::new(Mutex::new(ServerState {
            key: KEY_A,
            instance: instance.into(),
            deployment: "fixture-dep".into(),
            subject: "fictional_A".into(),
            grant: grant.into(),
            proof: proof.into(),
            notes: true,
            consent_revision: 1,
            mode: ServerMode::Allow,
            scripted_modes: std::collections::VecDeque::new(),
            calls: 0,
        }))
    }

    #[test]
    fn encrypted_restart_reopen_and_explicit_stage_review_submit_lifecycle() {
        let root = temp_dir("lifecycle");
        let reader = fixture();
        let (journal, pack, sel) = setup_journal(&root, &reader, "Secret fictional note text");
        let _jlock = ProfileLock::acquire(&journal).unwrap();

        let mut store = Store::create_local(&root, "fixture-dep").unwrap();
        store
            .enable_connected(ORIGIN, AUDIENCE, "fixture-dep")
            .unwrap();
        let instance = "12".repeat(32);
        let grant = "34".repeat(32);
        let proof = "56".repeat(32);
        let creds = ConnectedCredentials::new(grant.clone(), proof.clone()).unwrap();
        let st = base_state(&instance, &grant, &proof);
        // Calls: create(1) + stage(2) + reopen(3) + review(4) + submit_check(5) + connected_request(6)
        let (port, srv) = spawn_authority(st.clone(), 6);
        let mut client = make_client(port, &instance, KEY_A, "fixture-dep");

        let mut outbox = ConnectedOutbox::create_local(
            &root,
            &reader,
            &store,
            &mut client,
            &creds,
            Collection::Notes,
            "QA",
            &pack,
            OutboxProtection::Synthetic(&OUTBOX_KEY),
        )
        .unwrap();
        let path = outbox.path().to_path_buf();
        outbox
            .stage_saved(&reader, &store, &mut client, &creds, &sel, 0)
            .unwrap();
        assert_eq!(outbox.pending_count(), 1);
        assert_eq!(outbox.head_disposition(), Some(QueueDisposition::Staged));

        let sealed = std::fs::read(&path).unwrap();
        assert!(sealed.starts_with(CONNECTED_MAGIC));
        let as_text = String::from_utf8_lossy(&sealed);
        assert!(!as_text.contains("Secret fictional note text"));
        assert!(!as_text.contains(&grant));
        assert!(!as_text.contains(&proof));
        assert!(!as_text.contains("fictional_A"));
        drop(outbox);

        let mut reopened = ConnectedOutbox::reopen_local(
            &root,
            &reader,
            &store,
            &mut client,
            &creds,
            Collection::Notes,
            "QA",
            &pack,
            OutboxProtection::Synthetic(&OUTBOX_KEY),
        )
        .unwrap();
        assert_eq!(reopened.pending_count(), 1);
        let review = reopened
            .review_next(&store, &mut client, &creds)
            .unwrap()
            .unwrap();
        assert!(!review.requires_ambiguous_retry());
        let ack = review
            .submit_saved(&reader, &mut store, &mut client, &creds, &sel)
            .unwrap();
        assert_eq!(ack.revision, 1);
        assert_eq!(reopened.pending_count(), 0);
        assert!(store.sessions.is_empty() && store.grants.is_empty());

        srv.join().unwrap();
        assert_eq!(st.lock().unwrap().calls, 6);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn wrong_key_tamper_unavailable_dpapi_and_legacy_outbox_refusal() {
        let root = temp_dir("crypto");
        let reader = fixture();
        let (_journal, pack, sel) = setup_journal(&root, &reader, "Guarded note");
        let mut store = Store::create_local(&root, "fixture-dep").unwrap();
        store
            .enable_connected(ORIGIN, AUDIENCE, "fixture-dep")
            .unwrap();
        let instance = "14".repeat(32);
        let grant = "36".repeat(32);
        let proof = "58".repeat(32);
        let creds = ConnectedCredentials::new(grant.clone(), proof.clone()).unwrap();
        let st = base_state(&instance, &grant, &proof);
        // Calls: unavailable(1) + create(2) + stage(3) + wrong_key(4) + tampered(5) + legacy(6)
        let (port, srv) = spawn_authority(st, 6);
        let mut client = make_client(port, &instance, KEY_A, "fixture-dep");

        // Unavailable DPAPI fails closed immediately before creating file.
        assert_eq!(
            ConnectedOutbox::create_local(
                &root,
                &reader,
                &store,
                &mut client,
                &creds,
                Collection::Notes,
                "QA",
                &pack,
                OutboxProtection::Unavailable,
            )
            .err(),
            Some(Refusal::Storage)
        );

        let mut outbox = ConnectedOutbox::create_local(
            &root,
            &reader,
            &store,
            &mut client,
            &creds,
            Collection::Notes,
            "QA",
            &pack,
            OutboxProtection::Synthetic(&OUTBOX_KEY),
        )
        .unwrap();
        let path = outbox.path().to_path_buf();
        outbox
            .stage_saved(&reader, &store, &mut client, &creds, &sel, 0)
            .unwrap();
        let original = std::fs::read(&path).unwrap();
        drop(outbox);

        // Wrong key refused
        assert_eq!(
            ConnectedOutbox::reopen_local(
                &root,
                &reader,
                &store,
                &mut client,
                &creds,
                Collection::Notes,
                "QA",
                &pack,
                OutboxProtection::Synthetic(&WRONG_OUTBOX_KEY),
            )
            .err(),
            Some(Refusal::Storage)
        );

        // 1-byte tamper refused
        let mut tampered = original.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        std::fs::write(&path, &tampered).unwrap();
        assert_eq!(
            ConnectedOutbox::reopen_local(
                &root,
                &reader,
                &store,
                &mut client,
                &creds,
                Collection::Notes,
                "QA",
                &pack,
                OutboxProtection::Synthetic(&OUTBOX_KEY),
            )
            .err(),
            Some(Refusal::Storage)
        );

        // Legacy BDOUT02\0 format refused (no silent migration/fallback)
        let mut legacy = b"BDOUT02\0".to_vec();
        legacy.extend_from_slice(&original[CONNECTED_MAGIC.len()..]);
        std::fs::write(&path, &legacy).unwrap();
        assert_eq!(
            ConnectedOutbox::reopen_local(
                &root,
                &reader,
                &store,
                &mut client,
                &creds,
                Collection::Notes,
                "QA",
                &pack,
                OutboxProtection::Synthetic(&OUTBOX_KEY),
            )
            .err(),
            Some(Refusal::Storage)
        );

        srv.join().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mismatch_account_device_deployment_session_and_consent_revision_refusal() {
        let root = temp_dir("mismatch");
        let reader = fixture();
        let (_journal, pack, sel) = setup_journal(&root, &reader, "Scoped note");
        let mut store = Store::create_local(&root, "fixture-dep").unwrap();
        store
            .enable_connected(ORIGIN, AUDIENCE, "fixture-dep")
            .unwrap();
        let instance = "21".repeat(32);
        let grant = "42".repeat(32);
        let proof = "63".repeat(32);
        let creds = ConnectedCredentials::new(grant.clone(), proof.clone()).unwrap();
        let st = base_state(&instance, &grant, &proof);
        // create(1) + stage(2) + subject_mismatch(3) + rev_mismatch(4) + new_rev_create(5)
        let (port, srv) = spawn_authority(st.clone(), 5);
        let mut client = make_client(port, &instance, KEY_A, "fixture-dep");

        let mut outbox = ConnectedOutbox::create_local(
            &root,
            &reader,
            &store,
            &mut client,
            &creds,
            Collection::Notes,
            "QA",
            &pack,
            OutboxProtection::Synthetic(&OUTBOX_KEY),
        )
        .unwrap();
        let old_path = outbox.path().to_path_buf();
        outbox
            .stage_saved(&reader, &store, &mut client, &creds, &sel, 0)
            .unwrap();

        // Subject mismatch refuses review and leaves file intact
        st.lock().unwrap().subject = "other_account".into();
        assert_eq!(
            outbox.review_next(&store, &mut client, &creds).err(),
            Some(Refusal::Unverified)
        );
        assert!(old_path.exists());

        // Consent revision bump refuses old binding with ConsentRequired
        {
            let mut g = st.lock().unwrap();
            g.subject = "fictional_A".into();
            g.consent_revision = 2;
        }
        assert_eq!(
            outbox.review_next(&store, &mut client, &creds).err(),
            Some(Refusal::ConsentRequired)
        );
        drop(outbox);

        // Fresh explicit opt-in creates a distinct scope file; old queue is NOT revived or wiped.
        let fresh = ConnectedOutbox::create_local(
            &root,
            &reader,
            &store,
            &mut client,
            &creds,
            Collection::Notes,
            "QA",
            &pack,
            OutboxProtection::Synthetic(&OUTBOX_KEY),
        )
        .unwrap();
        assert_ne!(fresh.path(), old_path.as_path());
        assert_eq!(fresh.pending_count(), 0);
        assert!(old_path.exists());

        srv.join().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn revocation_between_stage_review_send_and_ambiguous_503_retry_semantics() {
        let root = temp_dir("race");
        let reader = fixture();
        let (_journal, pack, sel) = setup_journal(&root, &reader, "Retry note");
        let mut store = Store::create_local(&root, "fixture-dep").unwrap();
        store
            .enable_connected(ORIGIN, AUDIENCE, "fixture-dep")
            .unwrap();
        let instance = "24".repeat(32);
        let grant = "48".repeat(32);
        let proof = "72".repeat(32);
        let creds = ConnectedCredentials::new(grant.clone(), proof.clone()).unwrap();
        let st = base_state(&instance, &grant, &proof);
        // create(1)+stage(2)+review_denied(3)+review_ok(4)+submit_check(5)+connected_req_503(6)
        // +reopen(7)+review2(8)+submit_check2(9)+connected_req_ok(10)
        let (port, srv) = spawn_authority(st.clone(), 10);
        let mut client = make_client(port, &instance, KEY_A, "fixture-dep");

        let mut outbox = ConnectedOutbox::create_local(
            &root,
            &reader,
            &store,
            &mut client,
            &creds,
            Collection::Notes,
            "QA",
            &pack,
            OutboxProtection::Synthetic(&OUTBOX_KEY),
        )
        .unwrap();
        outbox
            .stage_saved(&reader, &store, &mut client, &creds, &sel, 0)
            .unwrap();
        let orig_op_id = outbox.pending[0].mutation.operation_id.clone();

        // Revoked between stage and review
        st.lock().unwrap().mode = ServerMode::Denied403;
        assert_eq!(
            outbox.review_next(&store, &mut client, &creds).err(),
            Some(Refusal::Unverified)
        );
        assert_eq!(outbox.pending_count(), 1);

        // Allow review, then allow submit pre-check (call 5) and return ambiguous 503 on
        // connected_request (call 6) so submit_saved marks AmbiguousRetryRequired.
        {
            let mut g = st.lock().unwrap();
            g.mode = ServerMode::Allow;
            g.scripted_modes.push_back(ServerMode::Allow); // call 4: review_next
            g.scripted_modes.push_back(ServerMode::Allow); // call 5: submit_saved check()
            g.scripted_modes.push_back(ServerMode::Busy503); // call 6: connected_request()
        }
        let review = outbox
            .review_next(&store, &mut client, &creds)
            .unwrap()
            .unwrap();
        assert_eq!(
            review
                .submit_saved(&reader, &mut store, &mut client, &creds, &sel)
                .err(),
            Some(Refusal::Storage)
        );
        assert_eq!(
            outbox.head_disposition(),
            Some(QueueDisposition::AmbiguousRetryRequired)
        );
        drop(outbox);

        // Reopen preserves AmbiguousRetryRequired + identical operation_id
        st.lock().unwrap().mode = ServerMode::Allow;
        let mut reopened = ConnectedOutbox::reopen_local(
            &root,
            &reader,
            &store,
            &mut client,
            &creds,
            Collection::Notes,
            "QA",
            &pack,
            OutboxProtection::Synthetic(&OUTBOX_KEY),
        )
        .unwrap();
        assert_eq!(
            reopened.head_disposition(),
            Some(QueueDisposition::AmbiguousRetryRequired)
        );
        assert_eq!(reopened.pending[0].mutation.operation_id, orig_op_id);
        let review2 = reopened
            .review_next(&store, &mut client, &creds)
            .unwrap()
            .unwrap();
        assert!(review2.requires_ambiguous_retry());
        let ack = review2
            .submit_saved(&reader, &mut store, &mut client, &creds, &sel)
            .unwrap();
        assert_eq!(ack.revision, 1);

        srv.join().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn supervisor_instance_and_key_rotation_preserves_queue_without_manufacturing_approval() {
        let root = temp_dir("rotation");
        let reader = fixture();
        let (_journal, pack, sel) = setup_journal(&root, &reader, "Rotation note");
        let mut store = Store::create_local(&root, "fixture-dep").unwrap();
        store
            .enable_connected(ORIGIN, AUDIENCE, "fixture-dep")
            .unwrap();
        let inst_old = "31".repeat(32);
        let inst_new = "32".repeat(32);
        let grant = "64".repeat(32);
        let proof = "96".repeat(32);
        let creds = ConnectedCredentials::new(grant.clone(), proof.clone()).unwrap();
        let st = base_state(&inst_old, &grant, &proof);
        // create(1) + stage(2) + stale_old_client(3) + fresh_client_reopen(4) + review(5) + submit_check(6) + connected_req(7)
        let (port, srv) = spawn_authority(st.clone(), 7);
        let mut old_client = make_client(port, &inst_old, KEY_A, "fixture-dep");

        let mut outbox = ConnectedOutbox::create_local(
            &root,
            &reader,
            &store,
            &mut old_client,
            &creds,
            Collection::Notes,
            "QA",
            &pack,
            OutboxProtection::Synthetic(&OUTBOX_KEY),
        )
        .unwrap();
        outbox
            .stage_saved(&reader, &store, &mut old_client, &creds, &sel, 0)
            .unwrap();
        let path = outbox.path().to_path_buf();

        // Rotate supervisor instance and HMAC key; old client MUST fail closed without wiping queue.
        {
            let mut g = st.lock().unwrap();
            g.instance = inst_new.clone();
            g.key = KEY_B;
        }
        assert_eq!(
            outbox.review_next(&store, &mut old_client, &creds).err(),
            Some(Refusal::Unverified)
        );
        assert!(path.exists());
        assert_eq!(outbox.pending_count(), 1);
        drop(outbox);

        // Fresh client with rotated instance/key reopens safely; still requires explicit review+submit.
        let mut new_client = make_client(port, &inst_new, KEY_B, "fixture-dep");
        let mut reopened = ConnectedOutbox::reopen_local(
            &root,
            &reader,
            &store,
            &mut new_client,
            &creds,
            Collection::Notes,
            "QA",
            &pack,
            OutboxProtection::Synthetic(&OUTBOX_KEY),
        )
        .unwrap();
        assert_eq!(reopened.pending_count(), 1);
        let ack = reopened
            .review_next(&store, &mut new_client, &creds)
            .unwrap()
            .unwrap()
            .submit_saved(&reader, &mut store, &mut new_client, &creds, &sel)
            .unwrap();
        assert_eq!(ack.revision, 1);

        srv.join().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}
