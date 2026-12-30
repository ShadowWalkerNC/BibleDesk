//! V2 opt-in sync contract over the existing S1 reader. Private local snapshot option.
//! Optional HTTP transport. No issuer, journal scan or background transfer.
#[cfg(feature = "sync-http")]
pub(crate) mod http;
#[cfg(any(feature = "sync-http", feature = "private-desktop-host"))]
pub(crate) mod connected;
#[cfg(feature = "private-desktop-host")]
pub use connected::host::{PrivateHost,SupervisorBoot,HostStatus,ConsentResult,DeviceView,DeviceViewStatus,QueueResult};
mod native;
#[cfg(feature = "church-pilot")]
pub(crate) mod pilot;
#[cfg(feature = "sync-http")]
pub use native::LoopbackClient;
pub use native::{NativeOutbox, OutboxProtection, PendingReview};
mod storage;
use crate::Reader;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

pub const SCHEMA: &str = "bibledesk.sync.v1";
const MAX_PENDING: usize = 64;

// Only trusted server authentication can supply these. No public constructor
// or wire conversion. Tests construct fictional sessions inside this module.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Owner {
    deployment: String,
    tenant: String,
    subject: String,
}
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Device {
    owner: Owner,
    id: String,
}
#[derive(Clone, PartialEq, Eq)]
pub struct VerifiedSession {
    device: Device,
    session_id: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Collection {
    Notes,
    Bookmarks,
    Position,
}

// No owner, device, consent, role, or session field in the mutation envelope.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub edition: String,
    pub pack_sha256: String,
    pub book: String,
    pub chapter: u16,
    pub verse: u16,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    SaveNote { text: String },
    DeleteNote {},
    Bookmark { marked: bool },
    SetPosition {},
}
impl Change {
    fn deleted(&self) -> bool {
        matches!(self, Self::DeleteNote {} | Self::Bookmark { marked: false })
    }
    fn valid(&self) -> bool {
        !matches!(self, Self::SaveNote{text} if text.trim().is_empty() || text.len()>8000)
    }
    fn collection(&self) -> Collection {
        match self {
            Self::SaveNote { .. } | Self::DeleteNote {} => Collection::Notes,
            Self::Bookmark { .. } => Collection::Bookmarks,
            Self::SetPosition {} => Collection::Position,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mutation {
    pub operation_id: String,
    pub base_revision: u64,
    pub target: Target,
    pub change: Change,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Unverified,
    ConsentRequired,
    Invalid,
    QueueFull,
    IdReused,
    Storage,
    Conflict { current_revision: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ack {
    pub revision: u64,
    pub deleted: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub revision: u64,
    pub target: Target,
    // None retains the deletion revision to reject stale creates.
    pub change: Option<Change>,
}

#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    owner: Owner,
    collection: Collection,
    edition: String,
    digest: String,
    // Positions move within one edition. Notes and bookmarks stay on a verse.
    verse: Option<(String, u16, u16)>,
}

struct Binding {
    #[cfg(feature = "sync-http")]
    generation: u64,
    session: VerifiedSession,
    collection: Collection,
}

// Opaque process-local capability. Re-consent never revives a previous queue.
#[derive(Clone)]
pub struct Consent(Arc<Binding>);

// Same opaque bearer lookup as the private Rust actor verifier. Session rows
// must come from a trusted server authority, never the request or church store.
// This candidate deliberately has no live issuer. Only tests seed the table.
struct SessionRow {
    device: Device,
    expiry: u64,
    disabled: bool,
    member: bool,
}

impl Store {
    /// The caller supplies every Authorization value. Reject duplicates.
    pub fn authenticate(&self, headers: &[&str]) -> Result<VerifiedSession, Refusal> {
        #[cfg(any(feature = "sync-http", feature = "private-desktop-host"))]
        if self.connected.is_some() { return Err(Refusal::Unverified); }
        let [header] = headers else {
            return Err(Refusal::Unverified);
        };
        let token = header
            .strip_prefix("Bearer ")
            .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or(Refusal::Unverified)?;
        let session_id = format!("{:x}", Sha256::digest(token.as_bytes()));
        let row = self.sessions.get(&session_id).ok_or(Refusal::Unverified)?;
        let session = VerifiedSession {
            device: row.device.clone(),
            session_id,
        };
        self.active(Some(&session))?;
        Ok(session)
    }

    // Recheck on server access, including previously authorized queues.
    fn active<'a>(
        &self,
        session: Option<&'a VerifiedSession>,
    ) -> Result<&'a VerifiedSession, Refusal> {
        #[cfg(any(feature = "sync-http", feature = "private-desktop-host"))]
        if self.connected.is_some() { return Err(Refusal::Unverified); }
        let session = verified(session)?;
        let row = self
            .sessions
            .get(&session.session_id)
            .ok_or(Refusal::Unverified)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Refusal::Unverified)?
            .as_secs();
        if row.disabled
            || !row.member
            || now >= row.expiry
            || row.device != session.device
            || self
                .disk
                .as_ref()
                .is_some_and(|d| d.deployment != row.device.owner.deployment)
        {
            return Err(Refusal::Unverified);
        }
        Ok(session)
    }

    pub fn sign_out(&mut self, session: &VerifiedSession) {
        self.sessions.remove(&session.session_id);
        self.grants.retain(|_, grant| grant.0.session != *session);
    }
}

type Operation = (Device, String);
type Receipt = ([u8; 32], Ack);

#[derive(Default)]
pub struct Store {
    #[cfg(any(feature = "sync-http", feature = "private-desktop-host"))]
    connected: Option<connected::Config>,
    last_grant: u64,
    sessions: HashMap<String, SessionRow>,
    disk: Option<storage::Disk>,
    grants: HashMap<(Device, Collection), Consent>,
    rows: HashMap<Key, Record>,
    receipts: HashMap<Operation, Receipt>,
}

fn valid_id(v: &str) -> bool {
    !v.is_empty() && v.len() <= 128 && v.trim() == v && !v.chars().any(char::is_control)
}
fn valid_op(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
}
impl Owner {
    fn valid(&self) -> bool {
        valid_id(&self.deployment) && valid_id(&self.tenant) && valid_id(&self.subject)
    }
}
fn verified(session: Option<&VerifiedSession>) -> Result<&VerifiedSession, Refusal> {
    session
        .filter(|s| s.device.owner.valid() && valid_id(&s.device.id) && valid_id(&s.session_id))
        .ok_or(Refusal::Unverified)
}

impl Store {
    /// One explicit user action per collection. No existing content is read.
    pub fn opt_in(
        &mut self,
        session: Option<&VerifiedSession>,
        collection: Collection,
    ) -> Result<Consent, Refusal> {
        let session = self.active(session)?;
        let grant = Consent(Arc::new(Binding {
            #[cfg(feature = "sync-http")]
            generation: self.reserve_generation()?,
            session: session.clone(),
            collection,
        }));
        self.grants
            .insert((session.device.clone(), collection), grant.clone());
        Ok(grant)
    }

    pub fn revoke(
        &mut self,
        session: Option<&VerifiedSession>,
        collection: Collection,
    ) -> Result<(), Refusal> {
        self.grants
            .remove(&(self.active(session)?.device.clone(), collection));
        Ok(())
    }

    fn authorize(&self, session: Option<&VerifiedSession>, grant: &Consent) -> Result<(), Refusal> {
        let session = verified(session)?;
        if session != &grant.0.session
            || !self
                .grants
                .get(&(session.device.clone(), grant.0.collection))
                .is_some_and(|active| Arc::ptr_eq(&active.0, &grant.0))
        {
            return Err(Refusal::ConsentRequired);
        }
        self.active(Some(session))?;
        Ok(())
    }

    fn key(reader: &Reader, grant: &Consent, at: &Target) -> Result<Key, Refusal> {
        Self::scoped_key(
            reader,
            &grant.0.session.device.owner,
            grant.0.collection,
            at,
        )
    }

    fn scoped_key(
        reader: &Reader,
        owner: &Owner,
        collection: Collection,
        at: &Target,
    ) -> Result<Key, Refusal> {
        let chapter = reader
            .chapter(&at.edition, &at.book, at.chapter)
            .map_err(|_| Refusal::Invalid)?;
        if chapter.pack_sha256 != at.pack_sha256
            || !chapter
                .verses
                .iter()
                .any(|v| v.verse == at.verse && v.text.is_some())
        {
            return Err(Refusal::Invalid);
        }
        Ok(Key {
            owner: owner.clone(),
            collection,
            edition: at.edition.clone(),
            digest: at.pack_sha256.clone(),
            verse: (collection != Collection::Position)
                .then(|| (at.book.clone(), at.chapter, at.verse)),
        })
    }

    pub fn lookup(
        &self,
        reader: &Reader,
        session: Option<&VerifiedSession>,
        grant: &Consent,
        at: &Target,
    ) -> Result<Option<&Record>, Refusal> {
        self.authorize(session, grant)?;
        Ok(self.rows.get(&Self::key(reader, grant, at)?))
    }

    // Publish the new revision and receipt only after the snapshot succeeds.
    fn apply(
        &mut self,
        reader: &Reader,
        session: Option<&VerifiedSession>,
        grant: &Consent,
        op: &Mutation,
    ) -> Result<Ack, Refusal> {
        self.authorize(session, grant)?;
        self.apply_scoped(reader, &grant.0.session.device, grant.0.collection, op)
    }

    // Common mutation path; callers must establish their own current authority
    // before entering. Connected mode never inserts bearer-only session rows.
    fn apply_scoped(&mut self, reader: &Reader, device: &Device, collection: Collection, op: &Mutation) -> Result<Ack, Refusal> {
        op.validate_collection(collection)?;
        let key = Self::scoped_key(reader, &device.owner, collection, &op.target)?;
        let operation = (device.clone(), op.operation_id.clone());
        let hash: [u8; 32] =
            Sha256::digest(serde_json::to_vec(op).map_err(|_| Refusal::Invalid)?).into();
        if let Some((previous, ack)) = self.receipts.get(&operation) {
            return if hash == *previous {
                Ok(*ack)
            } else {
                Err(Refusal::IdReused)
            };
        }
        let current_revision = self.rows.get(&key).map_or(0, |v| v.revision);
        if current_revision != op.base_revision {
            return Err(Refusal::Conflict { current_revision });
        }
        let revision = current_revision.checked_add(1).ok_or(Refusal::Invalid)?;
        let deleted = op.change.deleted();
        let ack = Ack { revision, deleted };
        self.commit(
            key,
            Record {
                revision,
                target: op.target.clone(),
                change: (!deleted).then(|| op.change.clone()),
            },
            operation,
            (hash, ack),
        )?;
        Ok(ack)
    }
}

impl Mutation {
    fn validate(&self, grant: &Consent) -> Result<(), Refusal> {
        self.validate_collection(grant.0.collection)
    }
    fn validate_collection(&self, collection: Collection) -> Result<(), Refusal> {
        if self.change.collection() != collection {
            return Err(Refusal::ConsentRequired);
        }
        if !valid_op(&self.operation_id)
            || self.target.book.len() > 80
            || self.target.edition.len() > 80
            || self.target.pack_sha256.len() != 64
            || !self.change.valid()
        {
            return Err(Refusal::Invalid);
        }
        Ok(())
    }
}

/// Only explicitly staged edits enter this volatile queue. The local journal
/// stays authoritative. A conflict or failed identity check leaves the head intact.
pub struct Outbox {
    grant: Consent,
    pending: VecDeque<Mutation>,
}

impl Outbox {
    pub fn new(grant: Consent) -> Self {
        Self {
            grant,
            pending: VecDeque::new(),
        }
    }
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
    pub fn stage(
        &mut self,
        reader: &Reader,
        session: Option<&VerifiedSession>,
        op: Mutation,
    ) -> Result<(), Refusal> {
        if verified(session)? != &self.grant.0.session {
            return Err(Refusal::ConsentRequired);
        }
        op.validate(&self.grant)?;
        Store::key(reader, &self.grant, &op.target)?;
        if self.pending.len() >= MAX_PENDING {
            return Err(Refusal::QueueFull);
        }
        self.pending.push_back(op);
        Ok(())
    }

    /// Called only for an explicit send with a freshly verified online session.
    pub fn submit_one(
        &mut self,
        reader: &Reader,
        store: &mut Store,
        session: Option<&VerifiedSession>,
    ) -> Result<Option<Ack>, Refusal> {
        store.authorize(session, &self.grant)?;
        let Some(op) = self.pending.front() else {
            return Ok(None);
        };
        let ack = store.apply(reader, session, &self.grant, op)?;
        self.pending.pop_front();
        Ok(Some(ack))
    }
}

#[cfg(test)]
mod tests;
