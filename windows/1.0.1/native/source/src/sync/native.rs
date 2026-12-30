//! Private native boundary. Only an explicitly staged edit enters this file.
//! No credentials, session, consent or automatic transport survive a restart.
#[cfg(feature = "sync-http")]
mod client;
#[cfg(feature = "sync-http")]
mod journal;
#[cfg(feature = "sync-http")]
pub use client::LoopbackClient;
#[cfg(feature="church-pilot")]
pub(in crate::sync) use client::exchange_church_sermons;
pub(super) mod protection;
use super::*;
use crate::local_json::{read_snapshot, replace_snapshot};
use bibledesk_native_reader::profile_lock::ProfileLock;
pub use protection::OutboxProtection;
use protection::Protection;
use std::path::{Path, PathBuf};

const FORMAT: &str = "bibledesk.native.outbox.v1";
const LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    schema: String,
    scope: String,
    pending: VecDeque<Mutation>,
}

// Both callers must verify the current grant before touching protected state.
mod sealed {
    pub trait Authority {}
}
pub trait OutboxAuthority: sealed::Authority {
    fn confirm(&self, session: &VerifiedSession, grant: &Consent) -> Result<(), Refusal>;
}
impl sealed::Authority for Store {}
impl OutboxAuthority for Store {
    fn confirm(&self, session: &VerifiedSession, grant: &Consent) -> Result<(), Refusal> {
        self.authorize(Some(session), grant)
    }
}

pub struct NativeOutbox {
    queue: Outbox,
    protection: Protection,
    path: PathBuf,
    scope: String,
    expected: Vec<u8>,
    _lock: ProfileLock,
}

// A review borrows exactly one nonempty queue. The head cannot be swapped or
// rebound to another grant between preview and the explicit submit action.
pub struct PendingReview<'a>(&'a mut NativeOutbox);

impl NativeOutbox {
    /// First use only. Never use creation as a fallback for a failed reopen.
    pub fn create_local(
        dir: &Path,
        authority: &impl OutboxAuthority,
        session: &VerifiedSession,
        grant: Consent,
        source: OutboxProtection<'_>,
    ) -> Result<Self, Refusal> {
        let mut local = Self::lock(dir, authority, session, grant, source)?;
        local.persist()?;
        Ok(local)
    }

    pub fn reopen_local(
        dir: &Path,
        reader: &Reader,
        authority: &impl OutboxAuthority,
        session: &VerifiedSession,
        grant: Consent,
        source: OutboxProtection<'_>,
    ) -> Result<Self, Refusal> {
        let mut local = Self::lock(dir, authority, session, grant, source)?;
        local.expected = local.read()?;
        let data = local.protection.open(&local.expected)?;
        if data.schema != FORMAT || data.scope != local.scope || data.pending.len() > MAX_PENDING {
            return Err(Refusal::Storage);
        }
        for op in data.pending {
            if local
                .queue
                .pending
                .iter()
                .any(|p| p.operation_id == op.operation_id)
            {
                return Err(Refusal::Storage);
            }
            local.queue.stage(reader, Some(session), op)?;
        }
        Ok(local)
    }

    fn lock(
        dir: &Path,
        authority: &impl OutboxAuthority,
        session: &VerifiedSession,
        grant: Consent,
        source: OutboxProtection<'_>,
    ) -> Result<Self, Refusal> {
        authority.confirm(session, &grant)?;
        // Device includes deployment, tenant and subject. Never use account text in a path.
        let key = serde_json::to_vec(&(FORMAT, &session.device, grant.0.collection))
            .map_err(|_| Refusal::Storage)?;
        let scope = format!("{:x}", Sha256::digest(key));
        let protection = Protection::unlock(source, &scope)?;
        let path = dir
            .canonicalize()
            .map_err(|_| Refusal::Storage)?
            .join(format!("outbox-{scope}.state"));
        let lock = ProfileLock::acquire(&path).map_err(|_| Refusal::Storage)?;
        Ok(Self {
            queue: Outbox::new(grant),
            protection,
            path,
            scope,
            expected: Vec::new(),
            _lock: lock,
        })
    }

    fn read(&self) -> Result<Vec<u8>, Refusal> {
        read_snapshot(&self.path, LIMIT)
            .map_err(|_| Refusal::Storage)?
            .ok_or(Refusal::Storage)
    }

    fn check(
        &self,
        authority: &impl OutboxAuthority,
        session: &VerifiedSession,
    ) -> Result<(), Refusal> {
        authority.confirm(session, &self.queue.grant)?;
        if self.read()? != self.expected {
            return Err(Refusal::Storage);
        }
        Ok(())
    }

    fn persist(&mut self) -> Result<(), Refusal> {
        // ponytail: bounded full snapshot. Only sealed bytes reach the atomic writer.
        let bytes = self.protection.seal(&Snapshot {
            schema: FORMAT.into(),
            scope: self.scope.clone(),
            pending: self.queue.pending.clone(),
        })?;
        let expected = (!self.expected.is_empty()).then_some(self.expected.as_slice());
        replace_snapshot(&self.path, LIMIT, expected, &bytes).map_err(|_| Refusal::Storage)?;
        self.expected = bytes;
        Ok(())
    }

    pub fn stage(
        &mut self,
        reader: &Reader,
        authority: &impl OutboxAuthority,
        session: &VerifiedSession,
        op: Mutation,
    ) -> Result<(), Refusal> {
        self.check(authority, session)?;
        if let Some(prior) = self
            .queue
            .pending
            .iter()
            .find(|p| p.operation_id == op.operation_id)
        {
            let bytes = |m: &Mutation| serde_json::to_vec(m).map_err(|_| Refusal::Storage);
            return if bytes(prior)? == bytes(&op)? {
                Ok(())
            } else {
                Err(Refusal::IdReused)
            };
        }
        self.queue.stage(reader, Some(session), op)?;
        if let Err(reason) = self.persist() {
            self.queue.pending.pop_back();
            return Err(reason);
        }
        Ok(())
    }

    pub fn review_next(
        &mut self,
        authority: &impl OutboxAuthority,
        session: &VerifiedSession,
    ) -> Result<Option<PendingReview<'_>>, Refusal> {
        self.check(authority, session)?;
        Ok((self.queue.pending_count() != 0).then_some(PendingReview(self)))
    }
}

impl PendingReview<'_> {
    pub fn mutation(&self) -> &Mutation {
        &self.0.queue.pending[0]
    }

    /// Explicit approval only. Recheck the grant even if preview succeeded.
    pub fn submit(
        self,
        reader: &Reader,
        store: &mut Store,
        session: &VerifiedSession,
    ) -> Result<Ack, Refusal> {
        self.0.check(store, session)?;
        let head = self.mutation().clone();
        let ack = self
            .0
            .queue
            .submit_one(reader, store, Some(session))?
            .ok_or(Refusal::Storage)?;
        self.finish(head, ack)
    }

    // Both transports have received an acknowledgment and removed the head.
    fn finish(self, head: Mutation, ack: Ack) -> Result<Ack, Refusal> {
        if let Err(reason) = self.0.persist() {
            // The server may already have committed. Retry the identical operation ID.
            self.0.queue.pending.push_front(head);
            return Err(reason);
        }
        Ok(ack)
    }
}
