use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::env;

const OLD: &str = "1.0.0-beta.27";
const IMAGE: &str = "BibleDesk.exe";
struct Lab {
    root: PathBuf,
    signer: Ed25519KeyPair,
    key: [u8; 32],
    mac: hmac::Key,
    plan: Plan,
    bytes: Vec<u8>,
    approved: String,
}

fn sign(key: &Ed25519KeyPair, plan: &Plan) -> Vec<u8> {
    let body = serde_json::to_string(plan).unwrap();
    let signature: String = key
        .sign(body.as_bytes())
        .as_ref()
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect();
    serde_json::to_vec(&serde_json::json!({"manifest":body,"signature":signature})).unwrap()
}

fn image(dir: &Path, version: &str) {
    fs::create_dir_all(dir.join("Assets/Empty")).unwrap();
    fs::write(dir.join(IMAGE), format!("INERT image {version}")).unwrap();
    fs::write(dir.join("Assets/help.txt"), format!("INERT help {version}")).unwrap();
}
fn mac() -> hmac::Key {
    hmac::Key::generate(hmac::HMAC_SHA256, &SystemRandom::new()).unwrap()
}
impl Lab {
    fn new() -> Self {
        let seed = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let signer = Ed25519KeyPair::from_pkcs8(seed.as_ref()).unwrap();
        let key: [u8; 32] = signer.public_key().as_ref().try_into().unwrap();
        let root = env::temp_dir().join(format!("BD transaction {}", &hash(&key)[..12]));
        fs::create_dir(&root).unwrap();
        image(&root.join("installed"), "old");
        image(&root.join("proposed"), "new");
        fs::create_dir_all(root.join("library/Notes")).unwrap();
        fs::write(root.join("library/reading.state"), b"Fictional schema 3").unwrap();
        fs::write(root.join("library/Notes/note.txt"), b"Fictional entry").unwrap();
        fs::write(root.join("setup.bin"), b"inert setup data").unwrap();
        let plan = Plan {
            protocol: 2,
            app_id: core::APP_ID.into(),
            platform: "windows-x64".into(),
            channel: "beta".into(),
            from: OLD.into(),
            to: "1.0.0-beta.28".into(),
            prior_format: 3,
            target_format: 3,
            installer: inspect(&root.join("setup.bin")).unwrap(),
            prior: scan(&root.join("installed")).unwrap(),
            proposed: scan(&root.join("proposed")).unwrap(),
        };
        let bytes = sign(&signer, &plan);
        let approved = hash(&bytes);
        Self {
            root,
            signer,
            key,
            mac: mac(),
            plan,
            bytes,
            approved,
        }
    }
    fn consent(&self) -> Consent<'_> {
        Consent {
            approved_sha: &self.approved,
            public_key: &self.key,
            channel: core::Channel::Beta,
            prior_version: OLD,
            profile_format: 3,
        }
    }
    fn begin(&self) -> io::Result<Transaction<'_>> {
        Transaction::begin(&self.root, &self.bytes, &self.consent(), &self.mac)
    }
    fn resume(&self, r: &Receipt) -> io::Result<Transaction<'_>> {
        Transaction::resume(&self.root, &self.bytes, &self.consent(), &self.mac, r)
    }
    fn before(&self) -> Transaction<'_> {
        let mut tx = self.begin().unwrap();
        tx.snapshot().unwrap();
        tx.seal_before_observation().unwrap();
        tx
    }
    fn deny_signed(&self, plan: &Plan) {
        let other = sign(&self.signer, plan);
        let other_sha = hash(&other);
        let change = Consent {
            approved_sha: &other_sha,
            ..self.consent()
        };
        assert!(Plan::verify(&other, &change).is_err());
    }
}

#[test]
fn envelope_binds_full_release_and_never_enables_protocol_one() {
    let lab = Lab::new();
    assert!(super::super::config(core::Channel::Beta).is_err());
    assert!(core::verified_release(&lab.bytes, &lab.key, core::Channel::Beta, OLD).is_err());
    let mut other = lab.plan.clone();
    other
        .proposed
        .iter_mut()
        .find(|f| f.path == "Assets/help.txt")
        .unwrap()
        .file
        .as_mut()
        .unwrap()
        .sha256 = hash(b"other");
    let signed = sign(&lab.signer, &other);
    assert!(Plan::verify(&signed, &lab.consent()).is_err());
    let mut spoof: serde_json::Value = serde_json::from_slice(&lab.bytes).unwrap();
    spoof["manifest"] = serde_json::Value::String(serde_json::to_string(&other).unwrap());
    let spoof = serde_json::to_vec(&spoof).unwrap();
    let id = hash(&spoof);
    assert!(Plan::verify(
        &spoof,
        &Consent {
            approved_sha: &id,
            ..lab.consent()
        }
    )
    .is_err());
    let unrelated = Lab::new();
    assert!(Plan::verify(
        &lab.bytes,
        &Consent {
            public_key: &unrelated.key,
            ..lab.consent()
        }
    )
    .is_err());
    assert!(Plan::verify(
        &lab.bytes,
        &Consent {
            channel: core::Channel::Stable,
            ..lab.consent()
        }
    )
    .is_err());
}

#[test]
fn previous_release_identity_and_profile_format_are_exact_gates() {
    let lab = Lab::new();
    for p in [
        Plan {
            prior_format: 2,
            ..lab.plan.clone()
        },
        Plan {
            target_format: 4,
            ..lab.plan.clone()
        },
        Plan {
            to: OLD.into(),
            ..lab.plan.clone()
        },
        Plan {
            from: "1.0.0-beta.26".into(),
            ..lab.plan.clone()
        },
        Plan {
            app_id: "Other".into(),
            ..lab.plan.clone()
        },
        Plan {
            platform: "other".into(),
            ..lab.plan.clone()
        },
    ] {
        lab.deny_signed(&p);
    }
    assert!(Plan::verify(
        &lab.bytes,
        &Consent {
            profile_format: 0,
            ..lab.consent()
        }
    )
    .is_err());
    assert!(!lab.root.join("recovery").exists());
}

#[test]
fn refuses_altered_source_extra_file_and_wrong_setup_before_journaling() {
    for name in [
        "installed/Assets/help.txt",
        "proposed/Assets/help.txt",
        "proposed/extra.bin",
        "setup.bin",
    ] {
        let lab = Lab::new();
        fs::write(lab.root.join(name), b"unexpected").unwrap();
        assert!(lab.begin().is_err());
        assert!(!lab.root.join("recovery").exists());
    }
}

#[test]
fn refuses_windows_ambiguous_paths_collisions_and_reparse_attributes() {
    let lab = Lab::new();
    for bad in [
        "../escape",
        "C:/drive",
        "x\\escape",
        "//server/share",
        "x:stream",
        "x.",
        "x ",
        "NUL.txt",
        "COM1",
        "LPT2.bin",
        "AUX",
        "folder//child",
        "longna~1",
        "missing/child",
        "./file",
        "bibleDesk.exe",
        "BibleDesk.exe",
    ] {
        let mut plan = lab.plan.clone();
        let mut item = plan.proposed.last().unwrap().clone();
        item.path = bad.into();
        plan.proposed.push(item);
        plan.proposed.sort_by(|a, b| a.path.cmp(&b.path));
        lab.deny_signed(&plan);
    }
    assert!(files::directory(&lab.root.join("installed/../library")).is_err());
    #[cfg(windows)]
    {
        assert!(files::attributes(0x410).is_err());
        assert!(files::attributes(0x420).is_err());
    }
    assert!(!lab.root.join("recovery").exists());
}

#[test]
fn refuses_real_hard_links_and_preexisting_destination() {
    let lab = Lab::new();
    fs::hard_link(
        lab.root.join("library/reading.state"),
        lab.root.join("other"),
    )
    .unwrap();
    assert!(lab.begin().is_err());
    let lab = Lab::new();
    fs::create_dir(lab.root.join("recovery")).unwrap();
    fs::write(lab.root.join("recovery/state.log"), b"pre-existing").unwrap();
    assert!(lab.begin().is_err());
    assert_eq!(
        fs::read(lab.root.join("recovery/state.log")).unwrap(),
        b"pre-existing"
    );
}

#[test]
fn resume_after_copy_interruption_and_reopen_each_durable_stage() {
    let lab = Lab::new();
    let tx = lab.begin().unwrap();
    let intent = tx.receipt();
    assert!(lab.begin().is_err());
    assert!(lab.resume(&intent).is_err());
    // Simulated loss of process after the first file was written and flushed.
    let dest = tx.saved(SAVED_APP);
    fs::create_dir(&dest).unwrap();
    fs::copy(lab.root.join("installed").join(IMAGE), dest.join(IMAGE)).unwrap();
    drop(tx);
    let mut tx = lab.resume(&intent).unwrap();
    assert!(tx.seal_before_observation().is_err());
    tx.snapshot().unwrap();
    assert!(tx.finish_review_copy().is_err());
    let copied = tx.receipt();
    drop(tx);
    let mut tx = lab.resume(&copied).unwrap();
    tx.seal_before_observation().unwrap();
    let pending = tx.receipt();
    drop(tx);
    let tx = lab.resume(&pending).unwrap();
    assert_eq!(tx.inspect_outcome().unwrap(), Decision::OriginalIntact);
    assert_eq!(scan(&tx.saved(SAVED_APP)).unwrap(), lab.plan.prior);
    assert_eq!(
        scan(&tx.saved(SAVED_DATA)).unwrap(),
        scan(&lab.root.join("library")).unwrap()
    );
    assert!(tx.saved(SAVED_APP).join("Assets/Empty").is_dir());
    assert!(!tx.saved(REVIEW_APP).exists());
}

#[test]
fn mixed_install_and_future_profile_only_recover_to_separate_verified_copy() {
    let lab = Lab::new();
    let mut tx = lab.before();
    let installed = lab.root.join("installed");
    let profile = lab.root.join("library/reading.state");
    fs::write(installed.join(IMAGE), b"INERT image new").unwrap();
    assert_eq!(tx.inspect_outcome().unwrap(), Decision::StopForRecovery);
    fs::write(installed.join("Assets/help.txt"), b"INERT help new").unwrap();
    assert_eq!(tx.inspect_outcome().unwrap(), Decision::CandidateBytesMatch);
    fs::write(&profile, b"future incompatible schema").unwrap();
    assert_eq!(tx.inspect_outcome().unwrap(), Decision::StopForRecovery);
    assert!(tx.finish_review_copy().is_err());
    tx.request_review_copy().unwrap();
    let request = tx.receipt();
    preserve(&tx.saved(SAVED_APP), &tx.saved(REVIEW_APP), &lab.plan.prior).unwrap();
    drop(tx);
    let mut tx = lab.resume(&request).unwrap();
    tx.finish_review_copy().unwrap();
    let ready = tx.receipt();
    drop(tx);
    let mut tx = lab.resume(&ready).unwrap();
    assert_eq!(tx.phase(), Phase::ReviewReady);
    assert!(tx.finish_review_copy().is_err());
    assert_eq!(fs::read(&profile).unwrap(), b"future incompatible schema");
    assert_eq!(scan(&installed).unwrap(), lab.plan.proposed);
    assert_eq!(scan(&tx.saved(REVIEW_APP)).unwrap(), lab.plan.prior);
    assert_eq!(
        fs::read(tx.saved(REVIEW_DATA).join("reading.state")).unwrap(),
        b"Fictional schema 3"
    );
    assert_eq!(
        fs::read(tx.saved(REVIEW_DATA).join("Notes/note.txt")).unwrap(),
        b"Fictional entry"
    );
    fs::write(tx.saved(REVIEW_APP).join("Assets/help.txt"), b"tamper").unwrap();
    drop(tx);
    assert!(lab.resume(&ready).is_err());
}

#[test]
fn recovery_selection_requires_exact_review_and_reopens_verified_pair() {
    let lab = Lab::new();
    let mut tx = lab.before();
    let pending = tx.receipt();
    let installed = lab.root.join("installed");
    let current_journal = lab.root.join("library/reading.state");
    fs::write(installed.join(IMAGE), b"INERT mixed image").unwrap();
    fs::write(&current_journal, b"future incompatible schema").unwrap();
    assert_eq!(tx.inspect_outcome().unwrap(), Decision::StopForRecovery);
    assert!(tx.select_recovery(&pending).is_err());
    tx.request_review_copy().unwrap();
    tx.finish_review_copy().unwrap();
    let review = tx.receipt();
    assert!(tx.selected_recovery(&review).is_err());
    assert!(tx.select_recovery(&pending).is_err());
    let selected = tx.select_recovery(&review).unwrap();
    assert!(tx.selected_recovery(&review).is_err());
    assert!(tx.select_recovery(&review).is_err());
    let (app, journal) = tx.selected_recovery(&selected).unwrap();
    assert_eq!(fs::read(&app).unwrap(), b"INERT image old");
    assert_eq!(fs::read(&journal).unwrap(), b"Fictional schema 3");
    assert_eq!(fs::read(&current_journal).unwrap(), b"future incompatible schema");
    assert_eq!(fs::read(installed.join(IMAGE)).unwrap(), b"INERT mixed image");
    drop(tx);

    // Simulated restart with an already acknowledged external receipt.
    let tx = lab.resume(&selected).unwrap();
    assert_eq!(tx.phase(), Phase::RecoverySelected);
    assert_eq!(tx.selected_recovery(&selected).unwrap(), (app.clone(), journal.clone()));
    assert!(tx.selected_recovery(&review).is_err());
    drop(tx);

    // The acknowledged selected anchor rejects a valid but stale log.
    let log = lab.root.join("recovery/state.log");
    let bytes = fs::read(&log).unwrap();
    let end_of_review = bytes.iter().enumerate()
        .filter(|(_, b)| **b == b'\n')
        .nth(review.index).unwrap().0 + 1;
    fs::write(&log, &bytes[..end_of_review]).unwrap();
    assert!(lab.resume(&selected).is_err());
    assert_eq!(fs::read(&log).unwrap(), bytes[..end_of_review]);
    fs::write(&log, &bytes).unwrap();
    let tx = lab.resume(&selected).unwrap();
    assert_eq!(tx.selected_recovery(&selected).unwrap(), (app, journal));
}

#[test]
fn recovery_selection_never_accepts_drift_in_either_review_copy() {
    for rel in ["review-install/Assets/help.txt", "review-library/Notes/note.txt"] {
        let lab = Lab::new();
        let mut tx = lab.before();
        tx.request_review_copy().unwrap();
        tx.finish_review_copy().unwrap();
        let review = tx.receipt();
        let changed = tx.saved(rel);
        fs::write(&changed, b"tampered before selection").unwrap();
        assert!(tx.select_recovery(&review).is_err());
        assert_eq!(tx.phase(), Phase::ReviewReady);
        assert_eq!(fs::read(&changed).unwrap(), b"tampered before selection");
        drop(tx);
        assert!(lab.resume(&review).is_err());

        let lab = Lab::new();
        let mut tx = lab.before();
        tx.request_review_copy().unwrap();
        tx.finish_review_copy().unwrap();
        let selected = tx.select_recovery(&tx.receipt()).unwrap();
        let changed = tx.saved(rel);
        fs::write(&changed, b"tampered after selection").unwrap();
        assert!(tx.selected_recovery(&selected).is_err());
        assert_eq!(fs::read(&changed).unwrap(), b"tampered after selection");
        drop(tx);
        assert!(lab.resume(&selected).is_err());
    }
}

#[test]
fn drift_and_torn_copies_are_preserved_and_block_the_next_stage() {
    let lab = Lab::new();
    let mut tx = lab.begin().unwrap();
    let dst = tx.saved(SAVED_APP);
    fs::create_dir(&dst).unwrap();
    fs::write(dst.join(IMAGE), b"torn").unwrap();
    assert!(tx.snapshot().is_err());
    assert_eq!(fs::read(dst.join(IMAGE)).unwrap(), b"torn");
    assert_eq!(tx.phase(), Phase::Intent);
    let lab = Lab::new();
    let mut tx = lab.begin().unwrap();
    tx.snapshot().unwrap();
    fs::write(lab.root.join("library/Notes/note.txt"), b"later edit").unwrap();
    assert!(tx.seal_before_observation().is_err());
    assert_eq!(tx.phase(), Phase::SnapshotsVerified);
    assert_eq!(
        fs::read(tx.saved(SAVED_DATA).join("Notes/note.txt")).unwrap(),
        b"Fictional entry"
    );
}

#[test]
fn damaged_snapshot_blocks_recovery_without_rewriting_anything() {
    for rel in [
        "before-install/Assets/help.txt",
        "before-library/Notes/note.txt",
    ] {
        let lab = Lab::new();
        let mut tx = lab.before();
        let anchor = tx.receipt();
        fs::write(tx.saved(rel), b"changed").unwrap();
        assert!(tx.request_review_copy().is_err());
        drop(tx);
        assert!(lab.resume(&anchor).is_err());
        assert_eq!(
            fs::read(lab.root.join("recovery").join(rel)).unwrap(),
            b"changed"
        );
    }
}

#[test]
fn journal_detects_torn_bytes_wrong_key_replay_and_truncation() {
    let lab = Lab::new();
    let tx = lab.before();
    let anchor = tx.receipt();
    drop(tx);
    assert!(Transaction::resume(&lab.root, &lab.bytes, &lab.consent(), &mac(), &anchor).is_err());
    let path = lab.root.join("recovery/state.log");
    let bytes = fs::read(&path).unwrap();
    let first = bytes.iter().position(|b| *b == b'\n').unwrap() + 1;
    let mut changed = bytes.clone();
    let idx = changed.windows(8).position(|b| b == b"release\"").unwrap() + 10;
    changed[idx] = if changed[idx] == b'1' { b'0' } else { b'1' };
    for altered in [
        changed,
        bytes[..first].to_vec(),
        bytes[..bytes.len() - 1].to_vec(),
        [&bytes[..first], &bytes[..]].concat(),
    ] {
        fs::write(&path, &altered).unwrap();
        assert!(lab.resume(&anchor).is_err());
        assert_eq!(fs::read(&path).unwrap(), altered);
    }
}

#[test]
fn refuses_journal_for_other_approved_release_or_workspace() {
    let lab = Lab::new();
    let tx = lab.begin().unwrap();
    let receipt = tx.receipt();
    drop(tx);
    let plan = Plan {
        to: "1.0.0-beta.29".into(),
        ..lab.plan.clone()
    };
    let bytes = sign(&lab.signer, &plan);
    let sha = hash(&bytes);
    let other = Consent {
        approved_sha: &sha,
        ..lab.consent()
    };
    assert!(Transaction::resume(&lab.root, &bytes, &other, &lab.mac, &receipt).is_err());
    let foreign = Lab::new();
    fs::create_dir(foreign.root.join("recovery")).unwrap();
    fs::copy(
        lab.root.join("recovery/state.log"),
        foreign.root.join("recovery/state.log"),
    )
    .unwrap();
    assert!(Transaction::resume(
        &foreign.root,
        &lab.bytes,
        &lab.consent(),
        &lab.mac,
        &receipt
    )
    .is_err());
}

#[test]
#[cfg(windows)]
fn named_stream_never_silently_dropped() {
    let lab = Lab::new();
    fs::write(
        lab.root.join("library/reading.state:fixture"),
        b"inert named bytes",
    )
    .unwrap();
    assert!(lab.begin().is_err());
    assert_eq!(
        fs::read(lab.root.join("library/reading.state:fixture")).unwrap(),
        b"inert named bytes"
    );
    assert!(!lab.root.join("recovery").exists());
}

#[test]
#[ignore = "only the disposable child-process test supplies this pipe"]
fn interrupted_process_fixture() {
    let mut input = String::new();
    io::stdin()
        .take(100_000)
        .read_to_string(&mut input)
        .unwrap();
    let (name, bytes, public, secret): (String, Vec<u8>, [u8; 32], [u8; 32]) =
        serde_json::from_str(&input).unwrap();
    assert_eq!(name, format!("BD transaction {}", &hash(&public)[..12]));
    let root = env::temp_dir().join(name);
    let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
    let consent = Consent {
        approved_sha: &hash(&bytes),
        public_key: &public,
        channel: core::Channel::Beta,
        prior_version: OLD,
        profile_format: 3,
    };
    let mut tx = Transaction::begin(&root, &bytes, &consent, &key).unwrap();
    println!("QA-ANCHOR={}", tx.receipt().mac);
    io::stdout().flush().unwrap();
    // Commit one more stage, then exit without Drop or returning the newer receipt.
    tx.snapshot().unwrap();
    std::process::exit(77);
}

#[test]
fn durable_receipt_survives_actual_child_exit_without_dropping_the_lock() {
    use std::process::{Command, Stdio};
    let mut lab = Lab::new();
    let mut key = [0u8; 32];
    SystemRandom::new().fill(&mut key).unwrap();
    lab.mac = hmac::Key::new(hmac::HMAC_SHA256, &key);
    let input = serde_json::to_vec(&(
        lab.root.file_name().unwrap().to_str().unwrap(),
        &lab.bytes,
        lab.key,
        key,
    ))
    .unwrap();
    let mut child = Command::new(env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "updater::transaction::tests::interrupted_process_fixture",
            "--nocapture",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    let result = child.wait_with_output().unwrap();
    assert_eq!(result.status.code(), Some(77));
    let out = String::from_utf8(result.stdout).unwrap();
    let mac = out
        .split("QA-ANCHOR=")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .to_owned();
    let mut tx = lab.resume(&Receipt { index: 0, mac }).unwrap();
    assert_eq!(tx.phase(), Phase::SnapshotsVerified);
    tx.seal_before_observation().unwrap();
    assert_eq!(tx.inspect_outcome().unwrap(), Decision::OriginalIntact);
}


fn external_checkpoint_dir(lab: &Lab) -> PathBuf {
    lab.root.with_file_name(format!("BD checkpoint {}", &hash(&lab.key)[..12]))
}

#[test]
fn durable_checkpoint_refuses_stale_corrupt_or_aliased_receipt() {
    let lab = Lab::new();
    let anchor_dir = external_checkpoint_dir(&lab);
    fs::create_dir(&anchor_dir).unwrap();
    let mut tx = lab.begin().unwrap();
    assert!(tx.checkpoint(&lab.root).is_err());
    assert!(tx.checkpoint(&lab.root.join("library")).is_err());
    let first = tx.checkpoint(&anchor_dir).unwrap();
    assert!(tx.matches_receipt(&first));
    let path = anchor_dir.join("checkpoint-0.json");
    let original = fs::read(&path).unwrap();
    assert!(tx.checkpoint(&anchor_dir).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    tx.snapshot().unwrap();
    let next = tx.checkpoint(&anchor_dir).unwrap();
    assert!(tx.matches_receipt(&next));
    drop(tx);
    let reopen = |phase| Transaction::resume_checkpoint(
        &lab.root, &anchor_dir, phase, &lab.bytes, &lab.consent(), &lab.mac,
    );
    assert!(reopen(Phase::Intent).is_err());
    assert!(reopen(Phase::AwaitingEvidence).is_err());
    let tx = reopen(Phase::SnapshotsVerified).unwrap();
    assert_eq!(tx.phase(), Phase::SnapshotsVerified);
    drop(tx);
    let path_next = anchor_dir.join("checkpoint-1.json");
    let intact = fs::read(&path_next).unwrap();
    assert!(read_checkpoint(&lab.root, &anchor_dir, Phase::SnapshotsVerified, &lab.approved, &mac()).is_err());
    let alias = anchor_dir.join("alias.json");
    fs::hard_link(&path_next, &alias).unwrap();
    assert!(reopen(Phase::SnapshotsVerified).is_err());
    fs::remove_file(&alias).unwrap();
    // Tampered canonical receipt and mismatched phase both fail authentication.
    let mut row: Line = serde_json::from_slice(&intact).unwrap();
    row.mac = "00".repeat(32);
    fs::write(&path_next, serde_json::to_vec(&row).unwrap()).unwrap();
    assert!(reopen(Phase::SnapshotsVerified).is_err());
    fs::write(&path_next, &original).unwrap();
    assert!(reopen(Phase::SnapshotsVerified).is_err());
    fs::write(&path_next, &intact).unwrap();
    // A valid checkpoint cannot authorize a truncated earlier journal prefix.
    let log = lab.root.join("recovery/state.log");
    let existing = fs::read(&log).unwrap();
    let prefix = existing.split_inclusive(|b| *b == b'\n').next().unwrap();
    fs::write(&log, prefix).unwrap();
    assert!(reopen(Phase::SnapshotsVerified).is_err());
    assert_eq!(fs::read(lab.root.join("library/reading.state")).unwrap(), b"Fictional schema 3");
}

#[test]
#[ignore = "only the disposable checkpoint child-process test supplies this pipe"]
fn external_checkpoint_child_fixture() {
    let mut input = String::new();
    io::stdin().take(100_000).read_to_string(&mut input).unwrap();
    let (name, bytes, public, secret): (String, Vec<u8>, [u8; 32], [u8; 32]) =
        serde_json::from_str(&input).unwrap();
    assert_eq!(name, format!("BD transaction {}", &hash(&public)[..12]));
    let root = env::temp_dir().join(name);
    let anchor_dir = root.with_file_name(format!("BD checkpoint {}", &hash(&public)[..12]));
    let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
    let consent = Consent {
        approved_sha: &hash(&bytes),
        public_key: &public,
        channel: core::Channel::Beta,
        prior_version: OLD,
        profile_format: 3,
    };
    let mut tx = Transaction::begin(&root, &bytes, &consent, &key).unwrap();
    tx.snapshot().unwrap();
    tx.checkpoint(&anchor_dir).unwrap();
    // Exit after the immutable external checkpoint, without dropping the lock.
    std::process::exit(77);
}

#[test]
fn external_checkpoint_survives_actual_child_exit() {
    use std::process::{Command, Stdio};
    let mut lab = Lab::new();
    let anchor_dir = external_checkpoint_dir(&lab);
    fs::create_dir(&anchor_dir).unwrap();
    let mut key = [0u8; 32];
    SystemRandom::new().fill(&mut key).unwrap();
    lab.mac = hmac::Key::new(hmac::HMAC_SHA256, &key);
    let input = serde_json::to_vec(&(
        lab.root.file_name().unwrap().to_str().unwrap(), &lab.bytes, lab.key, key,
    )).unwrap();
    let mut child = Command::new(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "updater::transaction::tests::external_checkpoint_child_fixture"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    assert_eq!(child.wait_with_output().unwrap().status.code(), Some(77));
    let mut tx = Transaction::resume_checkpoint(
        &lab.root, &anchor_dir, Phase::SnapshotsVerified, &lab.bytes, &lab.consent(), &lab.mac,
    ).unwrap();
    assert_eq!(tx.phase(), Phase::SnapshotsVerified);
    tx.seal_before_observation().unwrap();
    tx.checkpoint(&anchor_dir).unwrap();
    drop(tx);
    let mut tx = Transaction::resume_checkpoint(
        &lab.root, &anchor_dir, Phase::AwaitingEvidence, &lab.bytes, &lab.consent(), &lab.mac,
    ).unwrap();
    assert_eq!(tx.inspect_outcome().unwrap(), Decision::OriginalIntact);
    tx.request_review_copy().unwrap();
    tx.finish_review_copy().unwrap();
    let review = tx.checkpoint(&anchor_dir).unwrap();
    tx.select_recovery(&review).unwrap();
    let selected = tx.checkpoint(&anchor_dir).unwrap();
    drop(tx);
    let tx = Transaction::resume_checkpoint(
        &lab.root, &anchor_dir, Phase::RecoverySelected, &lab.bytes, &lab.consent(), &lab.mac,
    ).unwrap();
    let (exe, journal) = tx.selected_recovery(&selected).unwrap();
    assert_eq!(fs::read(exe).unwrap(), b"INERT image old");
    assert_eq!(fs::read(journal).unwrap(), b"Fictional schema 3");
    assert_eq!(fs::read(lab.root.join("library/reading.state")).unwrap(), b"Fictional schema 3");
}

#[test]
fn private_runner_requires_exact_consent_and_applies_reviewed_set() {
    let lab = Lab::new();
    let folder = lab.root.with_file_name(format!("BD runner receipt {}", &lab.approved[..12]));
    fs::create_dir(&folder).unwrap();
    let tx = lab.before();
    let accepted = tx.receipt();
    assert!(tx.run_private(&folder, &accepted, false).is_err());
    let held = tx.checkpoint(&folder).unwrap();
    let wrong = Receipt { index: held.index, mac: "00".repeat(32) };
    assert!(tx.run_private(&folder, &wrong, false).is_err());
    assert!(!lab.root.join("private-runner").exists());
    drop(tx);
    let tx = Transaction::resume_checkpoint(
        &lab.root, &folder, Phase::AwaitingEvidence,
        &lab.bytes, &lab.consent(), &lab.mac,
    ).unwrap();
    assert_eq!(tx.run_private(&folder, &held, false).unwrap(), runner::Outcome::Applied);
    let work = lab.root.join("private-runner");
    assert_eq!(scan(&work.join("active")).unwrap(), lab.plan.proposed);
    assert_eq!(scan(&work.join("retired")).unwrap(), lab.plan.prior);
    assert_eq!(scan(&lab.root.join("installed")).unwrap(), lab.plan.prior);
    assert_eq!(scan(&work.join("library")).unwrap(), scan(&lab.root.join("library")).unwrap());
    assert!(tx.run_private(&folder, &held, false).is_err());
    fs::remove_dir_all(&folder).unwrap();
    drop(tx);
    fs::remove_dir_all(&lab.root).unwrap();
}

#[test]
fn private_runner_rolls_back_verified_prior_and_retains_failed_candidate() {
    let lab = Lab::new();
    let folder = lab.root.with_file_name(format!("BD runner receipt {}", &lab.approved[..12]));
    fs::create_dir(&folder).unwrap();
    let tx = lab.before();
    let held = tx.checkpoint(&folder).unwrap();
    fs::write(lab.root.join("setup.bin"), b"tampered payload").unwrap();
    assert!(tx.run_private(&folder, &held, true).is_err());
    assert!(!lab.root.join("private-runner").exists());
    fs::write(lab.root.join("setup.bin"), b"inert setup data").unwrap();
    assert_eq!(tx.run_private(&folder, &held, true).unwrap(), runner::Outcome::RolledBack);
    let work = lab.root.join("private-runner");
    assert_eq!(scan(&work.join("active")).unwrap(), lab.plan.prior);
    assert_eq!(scan(&work.join("failed")).unwrap(), lab.plan.proposed);
    assert_eq!(scan(&work.join("library")).unwrap(), scan(&lab.root.join("library")).unwrap());
    assert_eq!(scan(&lab.root.join("installed")).unwrap(), lab.plan.prior);
    assert!(tx.run_private(&folder, &held, false).is_err());
    fs::remove_dir_all(&folder).unwrap();
    drop(tx);
    fs::remove_dir_all(&lab.root).unwrap();
}

#[test]
#[ignore]
fn runner_crash_child_fixture() {
    let mut input = String::new();
    io::stdin().take(100_000).read_to_string(&mut input).unwrap();
    let (bytes, public, secret, approved_mac): (Vec<u8>, [u8; 32], [u8; 32], String) =
        serde_json::from_str(&input).unwrap();
    let root = env::temp_dir().join(format!("BD transaction {}", &hash(&public)[..12]));
    let approved = hash(&bytes);
    let folder = root.with_file_name(format!("BD runner receipt {}", &approved[..12]));
    let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
    let consent = Consent { approved_sha: &approved, public_key: &public,
        channel: core::Channel::Beta, prior_version: OLD, profile_format: 3 };
    let tx = Transaction::resume_checkpoint(&root, &folder, Phase::AwaitingEvidence,
        &bytes, &consent, &key).unwrap();
    let receipt = Receipt { index: Phase::AwaitingEvidence as usize, mac: approved_mac };
    runner::exit_after_retire(&tx, &folder, &receipt);
}

#[test]
fn private_internal_runner_reopens_actual_crash_and_restores_prior() {
    use std::process::{Command, Stdio};
    let mut lab = Lab::new();
    let folder = lab.root.with_file_name(format!("BD runner receipt {}", &lab.approved[..12]));
    fs::create_dir(&folder).unwrap();
    let mut secret = [0u8; 32];
    SystemRandom::new().fill(&mut secret).unwrap();
    lab.mac = hmac::Key::new(hmac::HMAC_SHA256, &secret);
    let tx = lab.before();
    let receipt = tx.checkpoint(&folder).unwrap();
    drop(tx);
    let input = serde_json::to_vec(&(&lab.bytes, lab.key, secret, &receipt.mac)).unwrap();
    let mut child = Command::new(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "updater::transaction::tests::runner_crash_child_fixture"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    assert_eq!(child.wait_with_output().unwrap().status.code(), Some(79));
    let work = lab.root.join("private-runner");
    assert!(!work.join("active").exists());
    assert_eq!(scan(&work.join("retired")).unwrap(), lab.plan.prior);
    assert_eq!(scan(&work.join("stage")).unwrap(), lab.plan.proposed);
    let request = |mac, recover| PrivateRunRequest {
        review: PrivateReview { trusted_parent: lab.root.parent().unwrap(),
            manifest: &lab.bytes, approved_sha: &lab.approved, public_key: &lab.key,
            journal_key: &lab.mac, channel: core::Channel::Beta, prior_version: OLD,
            profile_format: 3 },
        approved_mac: mac, recover };
    let wrong_mac = "00".repeat(32);
    assert!(run_reviewed_private(request(&wrong_mac, true)).is_err());
    assert!(!run_reviewed_private(request(&receipt.mac, true)).unwrap());
    assert_eq!(scan(&work.join("active")).unwrap(), lab.plan.prior);
    assert_eq!(scan(&work.join("stage")).unwrap(), lab.plan.proposed);
    assert_eq!(scan(&lab.root.join("installed")).unwrap(), lab.plan.prior);
    assert_eq!(scan(&work.join("library")).unwrap(), scan(&lab.root.join("library")).unwrap());
    assert!(run_reviewed_private(request(&receipt.mac, true)).is_err());
    assert!(run_reviewed_private(request(&receipt.mac, false)).is_err());
    fs::remove_dir_all(&folder).unwrap();
    fs::remove_dir_all(&lab.root).unwrap();
}

#[test]
fn private_manifest_and_host_prepare_require_signed_exact_release() {
    let lab = Lab::new();
    let request = |target, channel| PrivateManifestRequest {
        trusted_parent: lab.root.parent().unwrap(), public_key: &lab.key,
        channel, prior_version: OLD, target_version: target, profile_format: 3,
    };
    assert!(draft_private_manifest(request(OLD, core::Channel::Beta)).is_err());
    assert!(draft_private_manifest(request("1.0.0-beta.28", core::Channel::Stable)).is_err());
    let body = draft_private_manifest(request("1.0.0-beta.28", core::Channel::Beta)).unwrap();
    assert_eq!(body, serde_json::to_string(&lab.plan).unwrap());
    let signature: String = lab.signer.sign(body.as_bytes()).as_ref().iter()
        .map(|n| format!("{n:02x}")).collect();
    let envelope = serde_json::to_vec(&serde_json::json!({"manifest": body, "signature": signature})).unwrap();
    let approved = hash(&envelope);
    let review = |manifest, sha| PrivateReview {
        trusted_parent: lab.root.parent().unwrap(), manifest, approved_sha: sha,
        public_key: &lab.key, journal_key: &lab.mac,
        channel: core::Channel::Beta, prior_version: OLD, profile_format: 3,
    };
    let unsigned = serde_json::to_vec(&serde_json::json!({"manifest": body})).unwrap();
    let unsigned_hash = hash(&unsigned);
    assert!(prepare_reviewed_private(review(&unsigned, &unsigned_hash)).is_err());
    assert!(!lab.root.join("recovery").exists());
    fs::write(lab.root.join("setup.bin"), b"changed").unwrap();
    assert!(prepare_reviewed_private(review(&envelope, &approved)).is_err());
    assert!(!lab.root.join("recovery").exists());
    fs::write(lab.root.join("setup.bin"), b"inert setup data").unwrap();
    let mac = prepare_reviewed_private(review(&envelope, &approved)).unwrap();
    assert!(prepare_reviewed_private(review(&envelope, &approved)).is_err());
    assert!(run_reviewed_private(PrivateRunRequest {
        review: review(&envelope, &approved), approved_mac: &mac, recover: false,
    }).unwrap());
    let work = lab.root.join("private-runner");
    assert_eq!(scan(&work.join("active")).unwrap(), lab.plan.proposed);
    assert_eq!(scan(&work.join("retired")).unwrap(), lab.plan.prior);
    assert_eq!(scan(&lab.root.join("installed")).unwrap(), lab.plan.prior);
    let folder = lab.root.with_file_name(format!("BD runner receipt {}", &approved[..12]));
    fs::remove_dir_all(&folder).unwrap();
    fs::remove_dir_all(&lab.root).unwrap();
}
