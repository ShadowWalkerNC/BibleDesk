//! Private protocol 2 inert runner. No executable process, real installation,
//! registry, discovery or data migration. Caller supplies an isolated lab.
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Applied,
    RolledBack,
}

fn absent(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(_) => Err(invalid()),
    }
}

fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    files::directory(from)?;
    files::directory(to.parent().ok_or_else(invalid)?)?;
    absent(to)?;
    fs::rename(from, to)
}

fn sync_dir(path: &Path) -> io::Result<()> {
    files::directory(path)?;
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    Ok(())
}

impl Transaction<'_> {
    // Fresh private runner only. The existing external phase checkpoint must
    // authenticate the exact current journal head, signed plan and release.
    // Original installed/ and library/ are never modified. Uncertain partial
    // runs are preserved and refused on restart, not automatically replayed.
    pub(super) fn run_private(
        &self,
        checkpoints: &Path,
        accepted: &Receipt,
        simulate_post_switch_failure: bool,
    ) -> io::Result<Outcome> {
        self.run_with_hook(checkpoints, accepted, simulate_post_switch_failure, || {})
    }

    fn run_with_hook(
        &self, checkpoints: &Path, accepted: &Receipt,
        simulate_post_switch_failure: bool, after_retire: impl FnOnce(),
    ) -> io::Result<Outcome> {
        check(self.phase() == Phase::AwaitingEvidence && self.matches_receipt(accepted))?;
        let held = read_checkpoint(
            &self.root, checkpoints, Phase::AwaitingEvidence,
            &self.head.entry.release, self.key,
        )?;
        check(self.matches_receipt(&held))?;
        self.check_layout()?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        verify_source(&self.root, &self.plan)?;
        let library = self.library(&self.root.join("library"))?;

        let work = self.root.join("private-runner");
        // Create-new owns the entire confined runner directory. Any residue,
        // including a torn prior run, requires review; never reuse it.
        fs::create_dir(&work)?;
        files::directory(&work)?;
        let active = work.join("active");
        let stage = work.join("stage");
        let old = work.join("retired");
        let failed = work.join("failed");
        let data = work.join("library");

        preserve(&self.saved(SAVED_APP), &active, &self.plan.prior)?;
        preserve(&self.saved(SAVED_DATA), &data, &library)?;
        preserve(&self.root.join("proposed"), &stage, &self.plan.proposed)?;
        check(scan(&active)? == self.plan.prior && scan(&stage)? == self.plan.proposed)?;
        self.library(&data)?;
        verify_source(&self.root, &self.plan)?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        sync_dir(&work)?;

        move_new(&active, &old)?;
        sync_dir(&work)?;
        after_retire();
        // Any switch or post-switch verification failure attempts a verified
        // rollback. Retain both trees; never delete uncertain evidence.
        let mut switched = false;
        let result = (|| -> io::Result<()> {
            move_new(&stage, &active)?;
            switched = true;
            sync_dir(&work)?;
            check(!simulate_post_switch_failure)?;
            check(scan(&active)? == self.plan.proposed)?;
            check(scan(&old)? == self.plan.prior)?;
            self.library(&data)?;
            verify_source(&self.root, &self.plan)?;
            self.verify_pair(SAVED_APP, SAVED_DATA)?;
            Ok(())
        })();
        if result.is_ok() {
            record_finished(&work, self.key, &held, "applied")?;
            return Ok(Outcome::Applied);
        }

        check(scan(&old)? == self.plan.prior)?;
        if switched {
            move_new(&active, &failed)?;
        }
        move_new(&old, &active)?;
        sync_dir(&work)?;
        check(scan(&active)? == self.plan.prior)?;
        self.library(&data)?;
        verify_source(&self.root, &self.plan)?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        record_finished(&work, self.key, &held, "rolled-back")?;
        Ok(Outcome::RolledBack)
    }

    // Resume only the reviewed torn swap with exact prior and candidate trees.
    // A committed or unknown topology refuses instead of guessing.
    fn recover_private(&self, checkpoints: &Path, accepted: &Receipt) -> io::Result<Outcome> {
        check(self.phase() == Phase::AwaitingEvidence && self.matches_receipt(accepted))?;
        let held = read_checkpoint(&self.root, checkpoints, Phase::AwaitingEvidence,
             &self.head.entry.release, self.key)?;
        check(self.matches_receipt(&held))?;
        self.check_layout()?;
        verify_source(&self.root, &self.plan)?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        let work = self.root.join("private-runner");
        files::directory(&work)?;
        absent(&work.join("finished"))?;
        let active = work.join("active");
        let old = work.join("retired");
        let stage = work.join("stage");
        let failed = work.join("failed");
        self.library(&work.join("library"))?;
        check(scan(&old)? == self.plan.prior)?;
        absent(&failed)?;
        if absent(&active).is_ok() {
            check(scan(&stage)? == self.plan.proposed)?;
        } else {
            absent(&stage)?;
            check(scan(&active)? == self.plan.proposed)?;
            move_new(&active, &failed)?;
        }
        move_new(&old, &active)?;
        sync_dir(&work)?;
        check(scan(&active)? == self.plan.prior)?;
        self.library(&work.join("library"))?;
        verify_source(&self.root, &self.plan)?;
        self.verify_pair(SAVED_APP, SAVED_DATA)?;
        record_finished(&work, self.key, &held, "rolled-back")?;
        Ok(Outcome::RolledBack)
    }
}

fn record_finished(work: &Path, key: &hmac::Key, receipt: &Receipt, outcome: &str) -> io::Result<()> {
    let body = format!("BD private runner v1:{outcome}:{}:{}", receipt.index, receipt.mac);
    let tag = hmac::sign(key, body.as_bytes());
    let mut f = File::create_new(work.join("finished"))?;
    writeln!(f, "{body}")?;
    for b in tag.as_ref() { write!(f, "{b:02x}")?; }
    f.sync_all()?;
    drop(f);
    sync_dir(work)
}

// Explicit internal entry; this is not an installer command. No production
// caller exists. Trusted parent is chosen by the private QA caller, never
// discovered from AppData/registry. All writable names are deterministic,
// confined to a signer-bound disposable child and a separate sibling receipt.
pub(crate) struct PrivateReview<'a> {
    pub trusted_parent: &'a Path,
    pub manifest: &'a [u8],
    // Independently reviewed exact signed envelope digest, not inferred from
    // fetched bytes by this host. Caller must supply explicit acceptance.
    pub approved_sha: &'a str,
    pub public_key: &'a [u8; 32],
    pub journal_key: &'a hmac::Key,
    pub channel: core::Channel,
    pub prior_version: &'a str,
    pub profile_format: u32,
}

pub(crate) struct PrivateRunRequest<'a> {
    pub review: PrivateReview<'a>,
    pub approved_mac: &'a str,
    pub recover: bool,
}

impl PrivateReview<'_> {
    fn paths(&self) -> io::Result<(PathBuf, PathBuf)> {
        files::directory(self.trusted_parent)?;
        check(hash(self.manifest) == self.approved_sha)?;
        core::hex(self.approved_sha, 32)?;
        let root = self.trusted_parent.join(format!("BD transaction {}", &hash(self.public_key)[..12]));
        let checkpoints = self.trusted_parent.join(format!("BD runner receipt {}", &self.approved_sha[..12]));
        files::directory(&root)?;
        Ok((root, checkpoints))
    }
    fn consent(&self) -> Consent<'_> {
        Consent { approved_sha: self.approved_sha, public_key: self.public_key,
            channel: self.channel, prior_version: self.prior_version, profile_format: self.profile_format }
    }
}

// This private host entry verifies signed plan, payload, prior and proposed
// trees before reserving the independent receipt folder. A failed preparation
// retains partial evidence and refuses reuse; no UI or installer is invoked.
// Return value is the exact reviewed checkpoint MAC to retain independently.
#[allow(dead_code)]
pub(crate) fn prepare_reviewed_private(review: PrivateReview<'_>) -> io::Result<String> {
    let (root, checkpoints) = review.paths()?;
    let consent = review.consent();
    let plan = Plan::verify(review.manifest, &consent)?;
    verify_source(&root, &plan)?;
    let data = scan(&root.join("library"))?;
    check(data.iter().any(|f| f.path == "reading.state" && f.file.is_some()))?;
    absent(&root.join("recovery"))?;
    absent(&root.join("private-runner"))?;
    fs::create_dir(&checkpoints)?;
    files::directory(&checkpoints)?;
    let mut tx = Transaction::begin(&root, review.manifest, &consent, review.journal_key)?;
    tx.snapshot()?;
    tx.seal_before_observation()?;
    Ok(tx.checkpoint(&checkpoints)?.mac)
}

#[allow(dead_code)]
pub(crate) fn run_reviewed_private(request: PrivateRunRequest<'_>) -> io::Result<bool> {
    let review = request.review;
    let (root, checkpoints) = review.paths()?;
    files::directory(&checkpoints)?;
    core::hex(request.approved_mac, 32)?;
    let consent = review.consent();
    let tx = Transaction::resume_checkpoint(&root, &checkpoints, Phase::AwaitingEvidence,
        review.manifest, &consent, review.journal_key)?;
    let approved = Receipt { index: Phase::AwaitingEvidence as usize, mac: request.approved_mac.into() };
    let outcome = if request.recover { tx.recover_private(&checkpoints, &approved)? }
        else { tx.run_private(&checkpoints, &approved, false)? };
    Ok(outcome == Outcome::Applied)
}

#[cfg(test)]
pub(super) fn exit_after_retire(tx: &Transaction<'_>, folder: &Path, receipt: &Receipt) -> ! {
    tx.run_with_hook(folder, receipt, false, || std::process::exit(79)).unwrap();
    panic!("retire hook did not terminate");
}
