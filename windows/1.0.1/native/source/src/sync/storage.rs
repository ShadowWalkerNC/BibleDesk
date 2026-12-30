//! A single trusted local file for the private prototype. Never use a reader
//! journal here. No session, bearer, consent or pending client draft is saved.
use super::*;
use crate::local_json::{read_snapshot, replace_snapshot};
use bibledesk_native_reader::profile_lock::ProfileLock;
use std::{
    io,
    path::{Path, PathBuf},
};

// ponytail: one bounded snapshot under one process lock. Replace with a
// transactional server store before supporting concurrent server writers.
const LIMIT: u64 = 4 * 1024 * 1024;

pub(super) struct Disk {
    pub(super) deployment: String,
    path: PathBuf,
    expected: Vec<u8>,
    _lock: ProfileLock,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    schema: String,
    // Saves a high-water mark only. Grants never survive a restart.
    #[serde(default)]
    last_grant: u64,
    deployment: String,
    rows: Vec<(Key, Record)>,
    receipts: Vec<(Operation, Receipt)>,
}

fn invalid() -> io::Error {
    io::Error::other("Invalid sync snapshot. Original retained.")
}

impl Store {
    /// Only initialization can create the server file. A missing file on restart
    /// is a recovery error, not an empty account or reset revision counter.
    pub fn create_local(dir: &Path, deployment: &str) -> io::Result<Self> {
        let mut disk = Disk::lock(dir, deployment)?;
        if read_snapshot(&disk.path, LIMIT)?.is_some() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let empty = Snapshot {
            schema: SCHEMA.into(),
            deployment: deployment.into(),
            last_grant: 0,
            rows: vec![],
            receipts: vec![],
        };
        disk.expected = serde_json::to_vec(&empty)?;
        replace_snapshot(&disk.path, LIMIT, None, &disk.expected)?;
        Ok(Self {
            disk: Some(disk),
            ..Self::default()
        })
    }

    pub fn reopen_local(dir: &Path, deployment: &str, reader: &Reader) -> io::Result<Self> {
        let mut disk = Disk::lock(dir, deployment)?;
        disk.expected = read_snapshot(&disk.path, LIMIT)?.ok_or(io::ErrorKind::NotFound)?;
        let data: Snapshot = serde_json::from_slice(&disk.expected).map_err(|_| invalid())?;
        if data.schema != SCHEMA || data.deployment != deployment {
            return Err(invalid());
        }
        let mut store = Self {
            last_grant: data.last_grant,
            disk: Some(disk),
            ..Self::default()
        };
        for (key, row) in data.rows {
            if key.owner.deployment != deployment
                || !key.owner.valid()
                || row.revision == 0
                || Self::scoped_key(reader, &key.owner, key.collection, &row.target)
                    .map_err(|_| invalid())?
                    != key
                || match &row.change {
                    None => key.collection == Collection::Position,
                    Some(change) => {
                        change.collection() != key.collection || change.deleted() || !change.valid()
                    }
                }
                || store.rows.insert(key, row).is_some()
            {
                return Err(invalid());
            }
        }
        for (op, receipt) in data.receipts {
            let (device, id) = &op;
            if device.owner.deployment != deployment
                || !device.owner.valid()
                || !valid_id(&device.id)
                || !valid_op(id)
                || receipt.1.revision == 0
                || store.receipts.insert(op, receipt).is_some()
            {
                return Err(invalid());
            }
        }
        // Exactly one committed receipt per accepted revision, including deletes.
        let count = store
            .rows
            .values()
            .try_fold(0u64, |total, r| total.checked_add(r.revision));
        if count != Some(store.receipts.len() as u64) {
            return Err(invalid());
        }
        Ok(store)
    }

    pub(super) fn commit(
        &mut self,
        key: Key,
        row: Record,
        op: Operation,
        receipt: Receipt,
    ) -> Result<(), Refusal> {
        if let Some(disk) = &mut self.disk {
            let mut rows: Vec<_> = self
                .rows
                .iter()
                .filter(|(k, _)| *k != &key)
                .map(|(k, r)| (k.clone(), r.clone()))
                .collect();
            rows.push((key.clone(), row.clone()));
            let mut receipts: Vec<_> = self.receipts.iter().map(|(k, r)| (k.clone(), *r)).collect();
            receipts.push((op.clone(), receipt));
            let snapshot = Snapshot {
                schema: SCHEMA.into(),
                deployment: disk.deployment.clone(),
                last_grant: self.last_grant,
                rows,
                receipts,
            };
            disk.replace(&snapshot)?;
        }
        self.rows.insert(key, row);
        self.receipts.insert(op, receipt);
        Ok(())
    }
}

#[cfg(feature = "sync-http")]
impl Store {
    // A delayed request cannot be rebound to a later grant after revocation or
    // restart. The generation is public ordering metadata, never authentication.
    pub(super) fn reserve_generation(&mut self) -> Result<u64, Refusal> {
        let next = self.last_grant.checked_add(1).ok_or(Refusal::Storage)?;
        if let Some(disk) = &mut self.disk {
            let mut snapshot: Snapshot =
                serde_json::from_slice(&disk.expected).map_err(|_| Refusal::Storage)?;
            snapshot.last_grant = next;
            disk.replace(&snapshot)?;
        }
        self.last_grant = next;
        Ok(next)
    }
}

impl Disk {
    fn replace(&mut self, snapshot: &Snapshot) -> Result<(), Refusal> {
        let bytes = serde_json::to_vec(snapshot).map_err(|_| Refusal::Storage)?;
        replace_snapshot(&self.path, LIMIT, Some(&self.expected), &bytes)
            .map_err(|_| Refusal::Storage)?;
        self.expected = bytes;
        Ok(())
    }

    fn lock(dir: &Path, deployment: &str) -> io::Result<Self> {
        if !valid_id(deployment) {
            return Err(invalid());
        }
        let path = dir.canonicalize()?.join("sync-v1.state");
        let lock = ProfileLock::acquire(&path)?;
        Ok(Self {
            path,
            deployment: deployment.into(),
            expected: vec![],
            _lock: lock,
        })
    }
}
