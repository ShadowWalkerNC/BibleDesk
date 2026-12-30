//! Bounded controller wiring the verified `ConnectedOutbox`, `ConnectedCredentials`,
//! `Store`, and `AuthorityCheck` for local-first opt-in UI flows.
//!
//! Security & lifecycle boundaries:
//! - Default state starts without credentials (`creds: None`) and without an opened queue
//!   (`outbox: None`): honest held/unavailable, zero network traffic, zero fake login.
//! - Intentionally omits `Debug`/`Display`; never caches authority receipts or persists
//!   raw grants, device proofs, or HMAC keys.
//! - Forces explicit sequence: `attach_session` -> `opt_in_create`/`reopen` -> `stage_saved`
//!   -> `review_next` -> `approve_and_send`. No automatic retry, silent rebase, or upload.
//! - `sign_out` zeroizes/drops credentials, closes outbox, and clears review state immediately.

use super::outbox::{ConnectedCredentials, ConnectedOutbox, QueueDisposition};
use super::AuthorityCheck;
use crate::sync::native::protection::OutboxProtection;
use crate::sync::{Collection, Refusal, Store};
use crate::Reader;
use bibledesk_native_reader::journal_selection::Selection;
use std::path::Path;

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum ControllerStatus {
    HeldUnavailable,
    SignedOut,
    Ready {
        pending_count: usize,
        head_ambiguous_retry: bool,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ControllerPreview {
    pub(crate) operation_id: String,
    pub(crate) base_revision: u64,
    pub(crate) ambiguous_retry: bool,
}

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum ControllerOutcome {
    Ready,
    Staged,
    Sent { revision: u64 },
    Denied,
    ConsentRequired,
    AmbiguousRetry,
    Conflict { current_revision: u64 },
    Unavailable,
    Invalid,
}

/// Trusted controller owning no persistent credentials or cached receipts.
pub(crate) struct ConnectedSyncController<A: AuthorityCheck> {
    authority: A,
    creds: Option<ConnectedCredentials>,
    outbox: Option<ConnectedOutbox>,
    reviewed_op_id: Option<String>,
}

impl<A: AuthorityCheck> ConnectedSyncController<A> {
    pub(crate) fn new(authority: A) -> Self {
        Self {
            authority,
            creds: None,
            outbox: None,
            reviewed_op_id: None,
        }
    }

    /// Attach explicit in-memory credentials only. Performs zero network or disk I/O.
    pub(crate) fn attach_session(&mut self, creds: ConnectedCredentials) {
        self.outbox = None;
        self.reviewed_op_id = None;
        self.creds = Some(creds);
    }

    /// Unified private worker borrows both live values from the single owner.
    /// Never exposes them in an opaque desktop/UI-facing reply.
    pub(super) fn with_trusted_session<R>(&mut self, action:impl FnOnce(&mut A,&ConnectedCredentials)->R)->Option<R>{
        let creds=self.creds.as_ref()?;
        Some(action(&mut self.authority,creds))
    }

    /// A changed or uncertain remote consent revision invalidates local approval.
    /// The durable outbox remains untouched and requires a fresh explicit reopen.
    pub(super) fn hold_queue(&mut self){self.outbox=None;self.reviewed_op_id=None;}
    pub(crate) fn status(&self) -> ControllerStatus {
        if self.creds.is_none() {
            return ControllerStatus::HeldUnavailable;
        }
        match &self.outbox {
            None => ControllerStatus::SignedOut,
            Some(box_ref) => ControllerStatus::Ready {
                pending_count: box_ref.pending_count(),
                head_ambiguous_retry: box_ref.head_disposition()
                    == Some(QueueDisposition::AmbiguousRetryRequired),
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn opt_in_create(
        &mut self,
        dir: &Path,
        reader: &Reader,
        store: &Store,
        collection: Collection,
        edition: &str,
        pack_sha256: &str,
        source: OutboxProtection<'_>,
    ) -> ControllerOutcome {
        let Some(creds) = self.creds.as_ref() else {
            return ControllerOutcome::Unavailable;
        };
        self.reviewed_op_id = None;
        match ConnectedOutbox::create_local(
            dir,
            reader,
            store,
            &mut self.authority,
            creds,
            collection,
            edition,
            pack_sha256,
            source,
        ) {
            Ok(ob) => {
                self.outbox = Some(ob);
                ControllerOutcome::Ready
            }
            Err(r) => map_refusal(r),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reopen(
        &mut self,
        dir: &Path,
        reader: &Reader,
        store: &Store,
        collection: Collection,
        edition: &str,
        pack_sha256: &str,
        source: OutboxProtection<'_>,
    ) -> ControllerOutcome {
        let Some(creds) = self.creds.as_ref() else {
            return ControllerOutcome::Unavailable;
        };
        self.reviewed_op_id = None;
        match ConnectedOutbox::reopen_local(
            dir,
            reader,
            store,
            &mut self.authority,
            creds,
            collection,
            edition,
            pack_sha256,
            source,
        ) {
            Ok(ob) => {
                self.outbox = Some(ob);
                ControllerOutcome::Ready
            }
            Err(r) => map_refusal(r),
        }
    }

    pub(crate) fn stage_saved(
        &mut self,
        reader: &Reader,
        store: &Store,
        selection: &Selection,
        base_revision: u64,
    ) -> ControllerOutcome {
        let (Some(creds), Some(outbox)) = (self.creds.as_ref(), self.outbox.as_mut()) else {
            return ControllerOutcome::Unavailable;
        };
        self.reviewed_op_id = None;
        match outbox.stage_saved(
            reader,
            store,
            &mut self.authority,
            creds,
            selection,
            base_revision,
        ) {
            Ok(()) => ControllerOutcome::Staged,
            Err(r) => map_refusal(r),
        }
    }

    pub(crate) fn review_next(
        &mut self,
        store: &Store,
    ) -> Result<Option<ControllerPreview>, ControllerOutcome> {
        let (Some(creds), Some(outbox)) = (self.creds.as_ref(), self.outbox.as_mut()) else {
            return Err(ControllerOutcome::Unavailable);
        };
        match outbox.review_next(store, &mut self.authority, creds) {
            Ok(Some(rev)) => {
                let pv = ControllerPreview {
                    operation_id: rev.mutation().operation_id.clone(),
                    base_revision: rev.mutation().base_revision,
                    ambiguous_retry: rev.requires_ambiguous_retry(),
                };
                self.reviewed_op_id = Some(pv.operation_id.clone());
                Ok(Some(pv))
            }
            Ok(None) => {
                self.reviewed_op_id = None;
                Ok(None)
            }
            Err(r) => {
                self.reviewed_op_id = None;
                Err(map_refusal(r))
            }
        }
    }

    /// Requires a matching prior `review_next` call on this exact queue head.
    pub(crate) fn approve_and_send(
        &mut self,
        reader: &Reader,
        store: &mut Store,
        selection: &Selection,
    ) -> ControllerOutcome {
        let (Some(creds), Some(outbox), Some(expected_op)) = (
            self.creds.as_ref(),
            self.outbox.as_mut(),
            self.reviewed_op_id.take(),
        ) else {
            return ControllerOutcome::Invalid;
        };
        let review = match outbox.review_next(store, &mut self.authority, creds) {
            Ok(Some(r)) => r,
            Ok(None) => return ControllerOutcome::Invalid,
            Err(r) => return map_refusal(r),
        };
        if review.mutation().operation_id != expected_op {
            return ControllerOutcome::Invalid;
        }
        match review.submit_saved(reader, store, &mut self.authority, creds, selection) {
            Ok(ack) => ControllerOutcome::Sent {
                revision: ack.revision,
            },
            Err(Refusal::Storage) => ControllerOutcome::AmbiguousRetry,
            Err(r) => map_refusal(r),
        }
    }

    /// Immediate fail-closed sign-out: drops/zeroizes credentials, closes outbox, clears review.
    /// Does NOT delete local journal drafts or encrypted on-disk queue snapshots.
    pub(crate) fn sign_out(&mut self) {
        self.reviewed_op_id = None;
        self.outbox = None;
        self.creds = None;
    }
}

fn map_refusal(r: Refusal) -> ControllerOutcome {
    match r {
        Refusal::Unverified => ControllerOutcome::Denied,
        Refusal::ConsentRequired => ControllerOutcome::ConsentRequired,
        Refusal::Conflict { current_revision } => ControllerOutcome::Conflict { current_revision },
        Refusal::Storage => ControllerOutcome::Unavailable,
        Refusal::Invalid | Refusal::QueueFull | Refusal::IdReused => ControllerOutcome::Invalid,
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
    use bibledesk_native_reader::journal_selection::Item;
    use bibledesk_native_reader::profile_lock::ProfileLock;
    use bibledesk_native_reader::study::{Entry, StudyRepository};
    use bibledesk_native_reader::Passage;
    use ring::hmac;
    use std::collections::VecDeque;
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    const KEY: [u8; 32] = [
        21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43,
        44, 45, 46, 47, 48, 49, 50, 51, 52,
    ];
    const OB_KEY: [u8; 32] = [77; 32];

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
            "bd-ui-ctrl-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[derive(Clone, Copy)]
    enum Mode {
        Allow,
        Denied403,
        Busy503,
    }

    fn spawn_scripted(
        instance: String,
        grant: String,
        proof: String,
        script: Vec<Mode>,
    ) -> (u16, thread::JoinHandle<()>) {
        let queue = Arc::new(Mutex::new(VecDeque::from(script)));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = thread::spawn(move || loop {
            let mode = {
                let mut g = queue.lock().unwrap();
                match g.pop_front() {
                    Some(m) => m,
                    None => break,
                }
            };
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 1024];
            let split = loop {
                let n = s.read(&mut buf).unwrap();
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
                let n = s.read(&mut buf).unwrap();
                raw.extend_from_slice(&buf[..n]);
            }
            let hval = |n: &str| {
                head.split("\r\n")
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case(n).then(|| v.trim())
                    })
                    .unwrap()
            };
            let ts = hval("x-bd-time");
            let nonce = hval("x-bd-nonce");
            let (status, reason, body) = match mode {
                    Mode::Allow => (
                        200u16,
                        "OK",
                        format!(
                            "{{\"subject\":\"fictional_A\",\"deployment\":\"fixture-dep\",\"audience\":\"{AUDIENCE}\",\
                              \"deviceDigest\":\"{}\",\"sessionDigest\":\"{}\",\"expires\":{},\
                              \"consentRevision\":1,\"consent\":{{\"notes\":true,\"bookmarks\":false,\"position\":false}}}}",
                            digest(&proof),
                            digest(&grant),
                            now().unwrap() + 60
                        ),
                    ),
                    Mode::Denied403 => (403, "Forbidden", "{\"error\":\"unverified\"}".to_string()),
                    Mode::Busy503 => (
                        503,
                        "Service Unavailable",
                        "{\"error\":\"unavailable\"}".to_string(),
                    ),
                };
            let hk = hmac::Key::new(hmac::HMAC_SHA256, &KEY);
            let sig = hex_lower(
                hmac::sign(
                    &hk,
                    response_mac_input(status, &instance, ts, nonce, body.as_bytes()).as_bytes(),
                )
                .as_ref(),
            );
            let resp = format!(
                "HTTP/1.1 {status} {reason}\r\n\
                     Content-Type: application/json\r\n\
                     Content-Length: {}\r\n\
                     Cache-Control: no-store\r\n\
                     Connection: close\r\n\
                     X-BD-Instance: {instance}\r\n\
                     X-BD-Time: {ts}\r\n\
                     X-BD-Nonce: {nonce}\r\n\
                     X-BD-Signature: {sig}\r\n\r\n{body}",
                body.len()
            );
            s.write_all(resp.as_bytes()).unwrap();
        });
        (port, h)
    }

    #[test]
    fn default_controller_without_credentials_is_held_and_fails_closed() {
        let root = temp_dir("held");
        let reader = fixture();
        let pack = reader.chapter("QA", "Workshop", 1).unwrap().pack_sha256;
        let mut store = Store::create_local(&root, "fixture-dep").unwrap();
        store
            .enable_connected(ORIGIN, AUDIENCE, "fixture-dep")
            .unwrap();
        let instance = "12".repeat(32);
        assert!(crate::sync::connected::token(&instance));
        let client = LoopbackAuthorityClient::new(
            LoopbackAuthorityConfig::new(18769, instance, KEY, "fixture-dep".into())
                .unwrap(),
        );
        let mut ctrl = ConnectedSyncController::new(client);
        assert_eq!(ctrl.status(), ControllerStatus::HeldUnavailable);
        assert_eq!(
            ctrl.opt_in_create(
                &root,
                &reader,
                &store,
                Collection::Notes,
                "QA",
                &pack,
                OutboxProtection::Synthetic(&OB_KEY),
            ),
            ControllerOutcome::Unavailable
        );
        assert_eq!(
            ctrl.review_next(&store).err().expect("held"),
            ControllerOutcome::Unavailable
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn explicit_opt_in_stage_review_approve_revoke_reopen_retry_and_sign_out() {
        let root = temp_dir("flow");
        let reader = fixture();
        let pack = reader.chapter("QA", "Workshop", 1).unwrap().pack_sha256;
        let journal = root.join("reading.state");
        let _jlock = ProfileLock::acquire(&journal).unwrap();
        let at = Passage::new("Workshop", 1, 1, "QA").unwrap();
        StudyRepository::open(&journal)
            .unwrap()
            .save(
                &at,
                Entry {
                    marked: false,
                    note: "Controller fixture note".into(),
                },
            )
            .unwrap();
        let sel = Selection::saved(&journal, &at, &pack, Item::Note).unwrap();

        let mut store = Store::create_local(&root, "fixture-dep").unwrap();
        store
            .enable_connected(ORIGIN, AUDIENCE, "fixture-dep")
            .unwrap();
        let instance = "23".repeat(32);
        let grant = "45".repeat(32);
        let proof = "67".repeat(32);
        assert!(
            crate::sync::connected::token(&instance)
                && crate::sync::connected::token(&grant)
                && crate::sync::connected::token(&proof)
                && grant != proof
        );
        let script = vec![
            Mode::Allow,     // 1 opt_in_create
            Mode::Allow,     // 2 stage_saved
            Mode::Denied403, // 3 review_next denied
            Mode::Allow,     // 4 review_next ok
            Mode::Allow,     // 5 approve_and_send -> review_next ok
            Mode::Allow,     // 6 submit_saved -> check ok
            Mode::Busy503,   // 7 submit_saved -> connected_request 503 (AmbiguousRetry)
            Mode::Allow,     // 8 reopen
            Mode::Allow,     // 9 review_next (retry)
            Mode::Allow,     // 10 approve_and_send -> review_next ok
            Mode::Allow,     // 11 submit_saved -> check ok
            Mode::Allow,     // 12 submit_saved -> connected_request ok
        ];
        let (port, srv) = spawn_scripted(instance.clone(), grant.clone(), proof.clone(), script);
        let client = LoopbackAuthorityClient::new(
            LoopbackAuthorityConfig::new(port, instance.clone(), KEY, "fixture-dep".into())
                .unwrap(),
        );
        let mut ctrl = ConnectedSyncController::new(client);
        ctrl.attach_session(ConnectedCredentials::new(grant.clone(), proof.clone()).unwrap());
        assert_eq!(ctrl.status(), ControllerStatus::SignedOut);
        assert_eq!(
            ctrl.opt_in_create(
                &root,
                &reader,
                &store,
                Collection::Notes,
                "QA",
                &pack,
                OutboxProtection::Synthetic(&OB_KEY),
            ),
            ControllerOutcome::Ready
        );
        assert_eq!(
            ctrl.stage_saved(&reader, &store, &sel, 0),
            ControllerOutcome::Staged
        );
        // approve_and_send without prior review_next fails closed.
        assert_eq!(
            ctrl.approve_and_send(&reader, &mut store, &sel),
            ControllerOutcome::Invalid
        );
        assert_eq!(
            ctrl.review_next(&store).err().expect("revoked"),
            ControllerOutcome::Denied
        );
        let pv = ctrl.review_next(&store).unwrap().unwrap();
        assert!(!pv.ambiguous_retry);
        assert_eq!(
            ctrl.approve_and_send(&reader, &mut store, &sel),
            ControllerOutcome::AmbiguousRetry
        );
        assert_eq!(
            ctrl.status(),
            ControllerStatus::Ready {
                pending_count: 1,
                head_ambiguous_retry: true
            }
        );
        ctrl.sign_out();
        assert_eq!(ctrl.status(), ControllerStatus::HeldUnavailable);

        // Reopen with fresh credentials preserves ambiguous retry state & identical op_id.
        ctrl.attach_session(ConnectedCredentials::new(grant, proof).unwrap());
        assert_eq!(
            ctrl.reopen(
                &root,
                &reader,
                &store,
                Collection::Notes,
                "QA",
                &pack,
                OutboxProtection::Synthetic(&OB_KEY),
            ),
            ControllerOutcome::Ready
        );
        let pv2 = ctrl.review_next(&store).unwrap().unwrap();
        assert!(pv2.ambiguous_retry);
        assert_eq!(pv2.operation_id, pv.operation_id);
        assert_eq!(
            ctrl.approve_and_send(&reader, &mut store, &sel),
            ControllerOutcome::Sent { revision: 1 }
        );
        assert_eq!(
            ctrl.status(),
            ControllerStatus::Ready {
                pending_count: 0,
                head_ambiguous_retry: false
            }
        );

        srv.join().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}
