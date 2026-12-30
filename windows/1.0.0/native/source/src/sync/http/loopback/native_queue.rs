//! Reuse Sync-03's fictional catalog and server verifier without opening sockets.
use super::*;
use std::fs;
use std::path::PathBuf;

const KEY: OutboxProtection<'static> = OutboxProtection::Synthetic(&[33; 32]);

fn snapshot(dir: &std::path::Path) -> PathBuf {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|v| v == "state"))
        .unwrap()
}

fn folder(case: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("BibleDesk outbox {case} {}", std::process::id()));
    fs::create_dir(&path).unwrap();
    path
}

fn login(db: &mut Store, token: u8) -> VerifiedSession {
    let h = seed(db, token, "fictional-a", u64::MAX);
    db.authenticate(&[h.trim().strip_prefix("Authorization: ").unwrap()])
        .unwrap()
}

fn edit(reader: &Reader, id: u32) -> Mutation {
    Mutation {
        operation_id: format!("{id:032x}"),
        base_revision: 0,
        target: Target {
            edition: "QA".into(),
            pack_sha256: reader.editions()[0].sha256.clone(),
            book: "Workshop".into(),
            chapter: 1,
            verse: 1,
        },
        change: Change::SaveNote {
            text: "Fictional pending note".into(),
        },
    }
}

#[test]
fn restart_after_lost_ack_reuses_the_sync03_receipt() {
    let dir = folder("retry");
    let reader = fixture();
    let mut db = Store::create_local(&dir, "fixture").unwrap();
    let s = login(&mut db, 1);
    let g = db.opt_in(Some(&s), Collection::Notes).unwrap();
    let mut q = NativeOutbox::create_local(&dir, &db, &s, g.clone(), KEY).unwrap();
    let op = edit(&reader, 1);
    q.stage(&reader, &db, &s, op.clone()).unwrap();
    q.stage(&reader, &db, &s, op.clone()).unwrap();
    let mut changed = op.clone();
    changed.change = Change::DeleteNote {};
    assert_eq!(q.stage(&reader, &db, &s, changed), Err(Refusal::IdReused));
    assert!(db.rows.is_empty());

    // The real Sync-03 push parser commits the head, but the client misses the ACK.
    let preview = q.review_next(&db, &s).unwrap().unwrap();
    let body = json!({"generation":g.0.generation,"mutation":preview.mutation()});
    let ack = db
        .request(&reader, &s, PUSH, &serde_json::to_vec(&body).unwrap())
        .unwrap();
    assert_eq!(ack["ack"]["revision"], 1);
    drop(q);
    drop(db);

    let mut db = Store::reopen_local(&dir, "fixture", &reader).unwrap();
    assert!(NativeOutbox::reopen_local(&dir, &reader, &db, &s, g, KEY).is_err());
    let again = login(&mut db, 2);
    let fresh = db.opt_in(Some(&again), Collection::Notes).unwrap();
    let mut q = NativeOutbox::reopen_local(&dir, &reader, &db, &again, fresh.clone(), KEY).unwrap();
    let review = q.review_next(&db, &again).unwrap().unwrap();
    assert_eq!(review.mutation().operation_id, op.operation_id);
    assert_eq!(review.submit(&reader, &mut db, &again).unwrap().revision, 1);
    assert_eq!(db.receipts.len(), 1);
    drop(q);
    let mut empty = NativeOutbox::reopen_local(&dir, &reader, &db, &again, fresh, KEY).unwrap();
    assert!(empty.review_next(&db, &again).unwrap().is_none());
}

#[test]
fn scope_and_withdrawal_fail_closed_even_after_preview() {
    let dir = folder("scope");
    let reader = fixture();
    let mut db = Store::default();
    let s = login(&mut db, 1);
    let g = db.opt_in(Some(&s), Collection::Notes).unwrap();
    let mut q = NativeOutbox::create_local(&dir, &db, &s, g.clone(), KEY).unwrap();
    q.stage(&reader, &db, &s, edit(&reader, 1)).unwrap();
    let review = q.review_next(&db, &s).unwrap().unwrap();
    db.revoke(Some(&s), Collection::Notes).unwrap();
    assert_eq!(
        review.submit(&reader, &mut db, &s),
        Err(Refusal::ConsentRequired)
    );
    assert!(q.stage(&reader, &db, &s, edit(&reader, 2)).is_err());
    drop(q);
    for field in ["subject", "tenant", "deployment", "device", "collection"] {
        let mut other = Store::default();
        let header = seed(&mut other, 3, "fictional-a", u64::MAX);
        let d = &mut other.sessions.values_mut().next().unwrap().device;
        match field {
            "subject" => d.owner.subject.push('b'),
            "tenant" => d.owner.tenant.push('b'),
            "deployment" => d.owner.deployment.push('b'),
            "device" => d.id.push('b'),
            _ => {}
        }
        let alt = other
            .authenticate(&[header.trim().strip_prefix("Authorization: ").unwrap()])
            .unwrap();
        let kind = if field == "collection" {
            Collection::Position
        } else {
            Collection::Notes
        };
        let grant = other.opt_in(Some(&alt), kind).unwrap();
        assert!(
            matches!(
                NativeOutbox::reopen_local(&dir, &reader, &other, &alt, grant, KEY),
                Err(Refusal::Storage)
            ),
            "{field}"
        );
    }
    let again = db.opt_in(Some(&s), Collection::Notes).unwrap();
    let mut q = NativeOutbox::reopen_local(&dir, &reader, &db, &s, again, KEY).unwrap();
    let review = q.review_next(&db, &s).unwrap().unwrap();
    db.sign_out(&s);
    assert!(review.submit(&reader, &mut db, &s).is_err());
    assert!(q.review_next(&db, &s).is_err());
    assert!(db.rows.is_empty());
}

#[test]
fn changed_file_and_revision_conflict_preserve_the_head() {
    let dir = folder("preserve");
    let reader = fixture();
    let mut db = Store::default();
    let s = login(&mut db, 4);
    let g = db.opt_in(Some(&s), Collection::Notes).unwrap();
    let mut q = NativeOutbox::create_local(&dir, &db, &s, g.clone(), KEY).unwrap();
    q.stage(&reader, &db, &s, edit(&reader, 1)).unwrap();
    let file = snapshot(&dir);
    let before = fs::read(&file).unwrap();
    for marker in [
        s.session_id.as_str(),
        "fictional-a",
        "Fictional pending note",
        "save_note",
        &format!("{:064x}", 4),
    ] {
        assert!(!before.windows(marker.len()).any(|b| b == marker.as_bytes()));
    }
    db.apply(&reader, Some(&s), &g, &edit(&reader, 2)).unwrap();
    let review = q.review_next(&db, &s).unwrap().unwrap();
    assert_eq!(
        review.submit(&reader, &mut db, &s),
        Err(Refusal::Conflict {
            current_revision: 1
        })
    );
    assert_eq!(fs::read(&file).unwrap(), before);
    let review = q.review_next(&db, &s).unwrap().unwrap();
    fs::write(&file, b"partial").unwrap();
    assert_eq!(review.submit(&reader, &mut db, &s), Err(Refusal::Storage));
    drop(q);
    assert!(NativeOutbox::reopen_local(&dir, &reader, &db, &s, g.clone(), KEY).is_err());
    assert!(NativeOutbox::create_local(&dir, &db, &s, g, KEY).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"partial");
}

// Deliberately exercise the same AEAD and atomic writer as the native adapter.
// Never call DPAPI or open a registered user profile in this module.
#[test]
fn protected_reopen_rejects_wrong_key_tamper_truncation_and_plaintext() {
    let dir = folder("protection");
    let reader = fixture();
    let mut db = Store::default();
    let s = login(&mut db, 5);
    let g = db.opt_in(Some(&s), Collection::Notes).unwrap();
    assert!(matches!(
        NativeOutbox::create_local(&dir, &db, &s, g.clone(), OutboxProtection::Unavailable),
        Err(Refusal::Storage)
    ));
    assert!(NativeOutbox::create_local(
        &dir,
        &db,
        &s,
        g.clone(),
        OutboxProtection::WindowsUser(&[])
    )
    .is_err());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    let mut q = NativeOutbox::create_local(&dir, &db, &s, g.clone(), KEY).unwrap();
    q.stage(&reader, &db, &s, edit(&reader, 1)).unwrap();
    drop(q);
    let file = snapshot(&dir);
    let bytes = fs::read(&file).unwrap();
    let reopen = |key| NativeOutbox::reopen_local(&dir, &reader, &db, &s, g.clone(), key);
    assert!(matches!(
        reopen(OutboxProtection::Synthetic(&[34; 32])),
        Err(Refusal::Storage)
    ));
    assert!(matches!(
        reopen(OutboxProtection::Unavailable),
        Err(Refusal::Storage)
    ));
    assert_eq!(fs::read(&file).unwrap(), bytes);
    let mut modified = bytes.clone();
    *modified.last_mut().unwrap() ^= 1;
    // Valid old schema, same scope, real fictional edit. Never auto-import.
    let scope = file
        .file_stem()
        .unwrap()
        .to_str()
        .unwrap()
        .strip_prefix("outbox-")
        .unwrap();
    let legacy = serde_json::to_vec(
        &json!({"schema":"bibledesk.native.outbox.v1","scope":scope,"pending":[edit(&reader,1)]}),
    )
    .unwrap();
    for damaged in [
        modified,
        bytes[..bytes.len() - 1].to_vec(),
        bytes[..10].to_vec(),
        legacy,
    ] {
        fs::write(&file, &damaged).unwrap();
        assert!(matches!(reopen(KEY), Err(Refusal::Storage)));
        assert!(NativeOutbox::create_local(&dir, &db, &s, g.clone(), KEY).is_err());
        assert_eq!(fs::read(&file).unwrap(), damaged);
    }
    fs::write(&file, &bytes).unwrap();
    let mut recovered = reopen(KEY).unwrap();
    assert_eq!(
        recovered
            .review_next(&db, &s)
            .unwrap()
            .unwrap()
            .mutation()
            .operation_id,
        edit(&reader, 1).operation_id
    );
    assert!(db.rows.is_empty());
}

#[cfg(windows)]
#[test]
fn atomic_replace_denial_keeps_the_ciphertext_and_retries_one_receipt() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = folder("atomic");
    let reader = fixture();
    let mut db = Store::default();
    let s = login(&mut db, 6);
    let g = db.opt_in(Some(&s), Collection::Notes).unwrap();
    let mut q = NativeOutbox::create_local(&dir, &db, &s, g.clone(), KEY).unwrap();
    q.stage(&reader, &db, &s, edit(&reader, 1)).unwrap();
    let file = snapshot(&dir);
    let sealed = fs::read(&file).unwrap();
    // Only this synthetic file. Allow reads but hold off replacement until close.
    let hold = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&file)
        .unwrap();
    assert_eq!(
        q.stage(&reader, &db, &s, edit(&reader, 2)),
        Err(Refusal::Storage)
    );
    let review = q.review_next(&db, &s).unwrap().unwrap();
    assert_eq!(review.submit(&reader, &mut db, &s), Err(Refusal::Storage));
    assert_eq!(db.receipts.len(), 1);
    assert_eq!(fs::read(&file).unwrap(), sealed);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    drop(hold);
    drop(q);
    let mut recovered = NativeOutbox::reopen_local(&dir, &reader, &db, &s, g, KEY).unwrap();
    let review = recovered.review_next(&db, &s).unwrap().unwrap();
    assert_eq!(review.submit(&reader, &mut db, &s).unwrap().revision, 1);
    assert_eq!(db.receipts.len(), 1);
    assert!(recovered.review_next(&db, &s).unwrap().is_none());
}

#[cfg(windows)]
mod connected;

#[cfg(windows)]
mod journal;
