//! Isolated protocol 2 rehearsal. This module has no launcher or installer.
//! A selected recovery pair is a verified separate copy, never a live rollback.
//! One quiescent, disposable workspace. All live inputs are read-only.
use super::core;
use files::{inspect, preserve, scan, tree_id, Blob, Tree};
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

mod files;
mod runner;
mod release;
#[cfg(test)]
mod tests;
pub(crate) use runner::{prepare_reviewed_private, run_reviewed_private, PrivateReview, PrivateRunRequest};
pub(crate) use release::{draft_private_manifest, PrivateManifestRequest};

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Transaction evidence incomplete or inconsistent",
    )
}
fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid())
    }
}
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    protocol: u8,
    app_id: String,
    platform: String,
    channel: String,
    from: String,
    to: String,
    prior_format: u32,
    target_format: u32,
    installer: Blob,
    prior: Tree,
    proposed: Tree,
}

// Consent refers to one exact signed envelope and independently known local state.
// No unattended discovery of an installation, profile or key.
struct Consent<'a> {
    approved_sha: &'a str,
    public_key: &'a [u8; 32],
    channel: core::Channel,
    prior_version: &'a str,
    profile_format: u32,
}

impl Plan {
    fn verify(bytes: &[u8], consent: &Consent<'_>) -> io::Result<Self> {
        check(hash(bytes) == consent.approved_sha)?;
        let body = core::verified_manifest(bytes, consent.public_key)?;
        let plan: Self = serde_json::from_str(&body)?;
        plan.validate(consent)?;
        Ok(plan)
    }

    fn validate(&self, consent: &Consent<'_>) -> io::Result<()> {
        let plan = self;
        check(
            plan.protocol == 2
                && plan.app_id == core::APP_ID
                && plan.platform == "windows-x64"
                && plan.channel == consent.channel.label()
                && plan.from == consent.prior_version
                && core::Version::parse(&plan.to)? > core::Version::parse(&plan.from)?
                && (consent.channel == core::Channel::Beta || !plan.to.contains("-beta.")),
        )?;
        check(
            plan.prior_format != 0
                && plan.prior_format == consent.profile_format
                && plan.prior_format == plan.target_format,
        )?;
        core::hex(&plan.installer.sha256, 32)?;
        check(plan.installer.bytes > 0 && plan.installer.bytes <= core::MAX_ARTIFACT)?;
        for tree in [&plan.prior, &plan.proposed] {
            files::validate(tree)?;
            check(tree.iter().any(|f| {
                f.path == "BibleDesk.exe" && f.file.as_ref().is_some_and(|b| b.bytes > 0)
            }))?;
        }
        check(plan.prior != plan.proposed)

    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Phase {
    Intent,
    SnapshotsVerified,
    AwaitingEvidence,
    ReviewRequested,
    ReviewReady,
    RecoverySelected,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Decision {
    OriginalIntact,
    CandidateBytesMatch,
    StopForRecovery,
}

const ORDER: [Phase; 6] = [
    Phase::Intent,
    Phase::SnapshotsVerified,
    Phase::AwaitingEvidence,
    Phase::ReviewRequested,
    Phase::ReviewReady,
    Phase::RecoverySelected,
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    transaction: String,
    release: String,
    location: String,
    library: String,
    phase: Phase,
    previous: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    entry: Entry,
    mac: String,
}

// Caller keeps the last acknowledged receipt outside the journal. Without this
// anchor, truncating a journal to an earlier valid prefix is indistinguishable.
#[derive(Clone, Debug)]
struct Receipt {
    index: usize,
    mac: String,
}

struct Transaction<'a> {
    root: PathBuf,
    plan: Plan,
    journal: File,
    key: &'a hmac::Key,
    head: Line,
    poisoned: bool,
}

const MAX_LOG: u64 = 8192;
const SAVED_APP: &str = "before-install";
const SAVED_DATA: &str = "before-library";
const REVIEW_APP: &str = "review-install";
const REVIEW_DATA: &str = "review-library";

fn location(root: &Path) -> io::Result<String> {
    files::directory(root)?;
    Ok(hash(root.to_str().ok_or_else(invalid)?.as_bytes()))
}

fn verify_source(root: &Path, plan: &Plan) -> io::Result<()> {
    check(
        inspect(&root.join("setup.bin"))? == plan.installer
            && scan(&root.join("proposed"))? == plan.proposed
            && scan(&root.join("installed"))? == plan.prior,
    )
}

fn append(journal: &mut File, key: &hmac::Key, entry: Entry) -> io::Result<Line> {
    let tag = hmac::sign(key, &serde_json::to_vec(&entry)?);
    let line = Line {
        entry,
        mac: tag.as_ref().iter().map(|b| format!("{b:02x}")).collect(),
    };
    let mut data = serde_json::to_vec(&line)?;
    data.push(b'\n');
    check(journal.metadata()?.len() + data.len() as u64 <= MAX_LOG)?;
    journal.write_all(&data)?;
    journal.sync_all()?;
    Ok(line)
}

fn log_file(folder: &Path) -> io::Result<File> {
    let file = files::open(&folder.join("state.log"), true)?;
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
}


// The checkpoint lives in a separately supplied trusted local directory, not
// inside the transaction tree. The caller must independently retain the
// expected phase; rolling back both trust stores is outside this protocol.
fn checkpoint_path(root: &Path, folder: &Path, phase: Phase) -> io::Result<PathBuf> {
    files::directory(root)?;
    files::directory(folder)?;
    // directory() rejects ambiguous paths, symlinks and Windows reparse points.
    // Compare normalized components conservatively, including case aliases.
    let normalized = |p: &Path| -> io::Result<PathBuf> {
        let path = fs::canonicalize(p)?;
        Ok(PathBuf::from(path.to_str().ok_or_else(invalid)?.to_ascii_lowercase()))
    };
    let a = normalized(root)?;
    let b = normalized(folder)?;
    check(!a.starts_with(&b) && !b.starts_with(&a))?;
    Ok(folder.join(format!("checkpoint-{}.json", phase as usize)))
}

fn read_checkpoint(
    root: &Path,
    folder: &Path,
    phase: Phase,
    release: &str,
    key: &hmac::Key,
) -> io::Result<Receipt> {
    let path = checkpoint_path(root, folder, phase)?;
    let mut data = Vec::new();
    files::open(&path, false)?.take(MAX_LOG + 1).read_to_end(&mut data)?;
    check(!data.is_empty() && data.len() as u64 <= MAX_LOG)?;
    let row: Line = serde_json::from_slice(&data)?;
    check(serde_json::to_vec(&row)? == data)?;
    check(row.entry.phase == phase
        && row.entry.location == location(root)?
        && row.entry.release == release)?;
    hmac::verify(key, &serde_json::to_vec(&row.entry)?, &core::hex(&row.mac, 32)?)
        .map_err(|_| invalid())?;
    Ok(Receipt { index: phase as usize, mac: row.mac })
}

impl<'a> Transaction<'a> {
    fn begin(
        root: &Path,
        bytes: &[u8],
        consent: &Consent<'_>,
        key: &'a hmac::Key,
    ) -> io::Result<Self> {
        let location = location(root)?;
        let plan = Plan::verify(bytes, consent)?;
        verify_source(root, &plan)?;
        let data = scan(&root.join("library"))?;
        check(
            data.iter()
                .any(|f| f.path == "reading.state" && f.file.is_some()),
        )?;
        let mut random = [0; 32];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| invalid())?;
        let folder = root.join("recovery");
        fs::create_dir(&folder)?;
        files::directory(&folder)?;
        // Reserve, then open only our exact regular file in append mode.
        File::create_new(folder.join("state.log"))?.sync_all()?;
        let mut journal = log_file(&folder)?;
        let head = append(
            &mut journal,
            key,
            Entry {
                transaction: hash(&random),
                release: consent.approved_sha.into(),
                location,
                library: tree_id(&data)?,
                phase: Phase::Intent,
                previous: String::new(),
            },
        )?;
        Ok(Self {
            root: root.into(),
            plan,
            journal,
            key,
            head,
            poisoned: false,
        })
    }

    fn resume(
        root: &Path,
        bytes: &[u8],
        consent: &Consent<'_>,
        key: &'a hmac::Key,
        anchor: &Receipt,
    ) -> io::Result<Self> {
        let location = location(root)?;
        let plan = Plan::verify(bytes, consent)?;
        let mut journal = log_file(&root.join("recovery"))?;
        let mut data = Vec::new();
        (&mut journal).take(MAX_LOG + 1).read_to_end(&mut data)?;
        check(data.len() as u64 <= MAX_LOG && data.pop() == Some(b'\n'))?;
        let mut last: Option<Line> = None;
        let mut anchored = false;
        for (idx, b) in data.split(|x| *x == b'\n').enumerate() {
            let row: Line = serde_json::from_slice(b)?;
            check(serde_json::to_vec(&row)? == b)?;
            hmac::verify(
                key,
                &serde_json::to_vec(&row.entry)?,
                &core::hex(&row.mac, 32)?,
            )
            .map_err(|_| invalid())?;
            let e = &row.entry;
            check(
                ORDER.get(idx) == Some(&e.phase)
                    && e.location == location
                    && e.release == consent.approved_sha,
            )?;
            if let Some(prev) = last.as_ref() {
                check(
                    prev.mac == e.previous
                        && prev.entry.transaction == e.transaction
                        && prev.entry.library == e.library,
                )?;
            } else {
                check(e.previous.is_empty())?;
            }
            if idx == anchor.index {
                check(anchor.mac == row.mac)?;
                anchored = true;
            }
            last = Some(row);
        }
        check(anchored)?;
        let tx = Self {
            root: root.into(),
            plan,
            journal,
            key,
            head: last.ok_or_else(invalid)?,
            poisoned: false,
        };
        tx.check_layout()?;
        if tx.phase() != Phase::Intent {
            tx.verify_pair(SAVED_APP, SAVED_DATA)?;
        }
        if matches!(tx.phase(), Phase::ReviewReady | Phase::RecoverySelected) {
            tx.verify_pair(REVIEW_APP, REVIEW_DATA)?;
        }
        Ok(tx)
    }

    // One immutable, synced checkpoint per acknowledged phase. Never replace a
    // partial or existing file. A missing checkpoint after a crash fails closed.
    fn checkpoint(&self, folder: &Path) -> io::Result<Receipt> {
        self.check_layout()?;
        let phase = self.phase();
        if phase != Phase::Intent {
            self.verify_pair(SAVED_APP, SAVED_DATA)?;
        }
        if matches!(phase, Phase::ReviewReady | Phase::RecoverySelected) {
            self.verify_pair(REVIEW_APP, REVIEW_DATA)?;
        }
        let path = checkpoint_path(&self.root, folder, phase)?;
        let data = serde_json::to_vec(&self.head)?;
        check(data.len() as u64 <= MAX_LOG)?;
        let mut file = File::create_new(&path)?;
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        File::open(folder)?.sync_all()?;
        let receipt = read_checkpoint(&self.root, folder, phase, &self.head.entry.release, self.key)?;
        check(self.matches_receipt(&receipt))?;
        Ok(receipt)
    }

    // Unlike the lower-bound in-memory resume(), durable restart requires an
    // exact acknowledged head. A journal that advanced without a checkpoint
    // is uncertain: stop and retain both copies rather than infer consent.
    fn resume_checkpoint(
        root: &Path,
        folder: &Path,
        phase: Phase,
        bytes: &[u8],
        consent: &Consent<'_>,
        key: &'a hmac::Key,
    ) -> io::Result<Self> {
        let anchor = read_checkpoint(root, folder, phase, consent.approved_sha, key)?;
        let tx = Self::resume(root, bytes, consent, key, &anchor)?;
        check(tx.matches_receipt(&anchor))?;
        Ok(tx)
    }

    fn phase(&self) -> Phase {
        self.head.entry.phase
    }
    fn receipt(&self) -> Receipt {
        Receipt {
            index: self.phase() as usize,
            mac: self.head.mac.clone(),
        }
    }
    fn advance(&mut self, next: Phase) -> io::Result<()> {
        let e = &self.head.entry;
        check(!self.poisoned && ORDER.get(self.receipt().index + 1) == Some(&next))?;
        // If a write or sync fails the caller has to reopen and authenticate the log.
        self.poisoned = true;
        self.head = append(
            &mut self.journal,
            self.key,
            Entry {
                transaction: e.transaction.clone(),
                release: e.release.clone(),
                library: e.library.clone(),
                location: e.location.clone(),
                phase: next,
                previous: self.head.mac.clone(),
            },
        )?;
        self.poisoned = false;
        Ok(())
    }
    fn saved(&self, name: &str) -> PathBuf {
        self.root.join("recovery").join(name)
    }
    fn check_layout(&self) -> io::Result<()> {
        let dir = self.root.join("recovery");
        files::directory(&dir)?;
        check(!self.poisoned)?;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().into_string().map_err(|_| invalid())?;
            if name == "state.log" {
                continue;
            }
            let copying = matches!(self.phase(), Phase::ReviewRequested | Phase::ReviewReady | Phase::RecoverySelected);
            check(
                matches!(name.as_str(), SAVED_APP | SAVED_DATA)
                    || (copying && matches!(name.as_str(), REVIEW_APP | REVIEW_DATA)),
            )?;
            files::directory(&entry.path())?;
        }
        Ok(())
    }
    fn library(&self, path: &Path) -> io::Result<Tree> {
        let tree = scan(path)?;
        check(tree_id(&tree)? == self.head.entry.library)?;
        Ok(tree)
    }
    fn verify_pair(&self, app: &str, library: &str) -> io::Result<()> {
        check(scan(&self.saved(app))? == self.plan.prior)?;
        self.library(&self.saved(library))?;
        Ok(())
    }
    fn snapshot(&mut self) -> io::Result<()> {
        check(self.phase() == Phase::Intent)?;
        self.check_layout()?;
        verify_source(&self.root, &self.plan)?;
        let home = self.root.join("library");
        let data = self.library(&home)?;
        preserve(
            &self.root.join("installed"),
            &self.saved(SAVED_APP),
            &self.plan.prior,
        )?;
        preserve(&home, &self.saved(SAVED_DATA), &data)?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        verify_source(&self.root, &self.plan)?;
        self.library(&home)?;
        self.advance(Phase::SnapshotsVerified)
    }
    fn seal_before_observation(&mut self) -> io::Result<()> {
        check(self.phase() == Phase::SnapshotsVerified)?;
        self.check_layout()?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        verify_source(&self.root, &self.plan)?;
        self.library(&self.root.join("library"))?;
        self.advance(Phase::AwaitingEvidence)
    }
    // Observe only. Matching bytes prove neither setup success nor migration compatibility.
    fn inspect_outcome(&self) -> io::Result<Decision> {
        check(matches!(
            self.phase(),
            Phase::AwaitingEvidence | Phase::ReviewRequested | Phase::ReviewReady
        ))?;
        self.check_layout()?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        if self.library(&self.root.join("library")).is_err() {
            return Ok(Decision::StopForRecovery);
        }
        let installed = scan(&self.root.join("installed"))?;
        Ok(if installed == self.plan.prior {
            Decision::OriginalIntact
        } else if installed == self.plan.proposed {
            Decision::CandidateBytesMatch
        } else {
            Decision::StopForRecovery
        })
    }
    // A separate, explicit request. Never overwrite live paths or launch either build.
    fn request_review_copy(&mut self) -> io::Result<()> {
        check(self.phase() == Phase::AwaitingEvidence)?;
        self.check_layout()?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        self.advance(Phase::ReviewRequested)
    }
    // The caller explicitly approves the exact completed review receipt. No
    // stale intent, partial copy, or one-sided install/library selection.
    // Durable journal append is the selection commit; no live path is changed.
    fn select_recovery(&mut self, approved_review: &Receipt) -> io::Result<Receipt> {
        check(self.phase() == Phase::ReviewReady && self.matches_receipt(approved_review))?;
        self.check_layout()?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        self.verify_pair(REVIEW_APP, REVIEW_DATA)?;
        self.advance(Phase::RecoverySelected)?;
        Ok(self.receipt())
    }

    fn matches_receipt(&self, receipt: &Receipt) -> bool {
        let current = self.receipt();
        current.index == receipt.index && current.mac == receipt.mac
    }

    // Revalidate both copies each time. The authenticated selected receipt
    // is required even if resume accepted an older valid journal prefix.
    // This returns a pair for offline review, not a command or launch token.
    fn selected_recovery(&self, selected: &Receipt) -> io::Result<(PathBuf, PathBuf)> {
        check(self.phase() == Phase::RecoverySelected && self.matches_receipt(selected))?;
        self.check_layout()?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        self.verify_pair(REVIEW_APP, REVIEW_DATA)?;
        Ok((
            self.saved(REVIEW_APP).join("BibleDesk.exe"),
            self.saved(REVIEW_DATA).join("reading.state"),
        ))
    }

    fn finish_review_copy(&mut self) -> io::Result<()> {
        check(self.phase() == Phase::ReviewRequested)?;
        self.check_layout()?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        let data = self.library(&self.saved(SAVED_DATA))?;
        preserve(
            &self.saved(SAVED_APP),
            &self.saved(REVIEW_APP),
            &self.plan.prior,
        )?;
        preserve(&self.saved(SAVED_DATA), &self.saved(REVIEW_DATA), &data)?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        self.verify_pair(REVIEW_APP, REVIEW_DATA)?;
        self.advance(Phase::ReviewReady)
    }
}
