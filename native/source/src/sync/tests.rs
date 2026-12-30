use super::*;
use std::sync::OnceLock;

fn reader() -> &'static Reader {
    static READER: OnceLock<Reader> = OnceLock::new();
    READER.get_or_init(|| Reader::open().unwrap())
}
fn user(subject: &str, id: &str) -> VerifiedSession {
    VerifiedSession {
        device: Device {
            owner: Owner {
                deployment: "private-a".into(),
                tenant: "fictional-group".into(),
                subject: subject.into(),
            },
            id: id.into(),
        },
        session_id: format!("synthetic-{subject}-{id}"),
    }
}
fn address(edition: &str, verse: u16) -> Target {
    let chapter = reader().chapter(edition, "John", 3).unwrap();
    Target {
        edition: edition.into(),
        pack_sha256: chapter.pack_sha256,
        book: "John".into(),
        chapter: 3,
        verse,
    }
}
fn op(id: u32, base_revision: u64, change: Change) -> Mutation {
    Mutation {
        operation_id: format!("{id:032x}"),
        base_revision,
        target: address("WEB", 16),
        change,
    }
}
fn note(text: &str) -> Change {
    Change::SaveNote { text: text.into() }
}
fn saved<'a>(db: &'a Store, s: &VerifiedSession, g: &Consent, t: &Target) -> &'a Record {
    db.lookup(reader(), Some(s), g, t).unwrap().unwrap()
}
fn grant(db: &mut Store, s: &VerifiedSession, c: Collection) -> Consent {
    db.sessions.insert(
        s.session_id.clone(),
        SessionRow {
            device: s.device.clone(),
            expiry: u64::MAX,
            disabled: false,
            member: true,
        },
    );
    db.opt_in(Some(s), c).unwrap()
}

#[test]
fn identity_alone_never_stages_or_sends_and_guests_are_denied() {
    let mut db = Store::default();
    let a = user("person-a", "desktop");
    assert!(db.opt_in(None, Collection::Notes).is_err());
    assert!(db
        .opt_in(Some(&user(" ", "desktop")), Collection::Notes)
        .is_err());
    assert!(db.grants.is_empty() && db.rows.is_empty());
    let g = grant(&mut db, &a, Collection::Notes);
    let mut q = Outbox::new(g.clone());
    assert_eq!(q.pending_count(), 0);
    assert_eq!(
        q.stage(
            reader(),
            Some(&a),
            op(1, 0, Change::Bookmark { marked: true })
        ),
        Err(Refusal::ConsentRequired)
    );
    assert_eq!(
        q.stage(reader(), Some(&a), op(2, 0, Change::SetPosition {})),
        Err(Refusal::ConsentRequired)
    );
    assert_eq!(q.submit_one(reader(), &mut db, Some(&a)), Ok(None));
    q.stage(reader(), Some(&a), op(3, 0, note("Fictional study")))
        .unwrap();
    assert!(db.rows.is_empty());
    assert_eq!(
        q.submit_one(reader(), &mut db, None),
        Err(Refusal::Unverified)
    );
    assert!(db.lookup(reader(), None, &g, &address("WEB", 16)).is_err());
    assert_eq!(q.pending_count(), 1);
    assert!(db.rows.is_empty() && db.receipts.is_empty());
}

#[test]
fn body_cannot_assign_owner_session_or_consent() {
    let valid = op(1, 0, note("Fictional note"));
    let body = serde_json::to_value(valid).unwrap();
    assert!(serde_json::from_value::<Mutation>(body.clone()).is_ok());
    for key in [
        "owner",
        "user_id",
        "tenant",
        "deployment",
        "role",
        "device",
        "consent",
        "session_id",
    ] {
        for level in ["root", "target", "change"] {
            let mut bad = body.clone();
            let obj = if level == "root" {
                &mut bad
            } else {
                &mut bad[level]
            };
            obj[key] = serde_json::json!("fictional-override");
            assert!(serde_json::from_value::<Mutation>(bad).is_err());
        }
    }
}

#[test]
fn account_tenant_and_deployment_cannot_rebind_an_outbox_or_read_across_scopes() {
    let mut db = Store::default();
    let a = user("person-a", "desktop");
    let g = grant(&mut db, &a, Collection::Notes);
    let mut q = Outbox::new(g.clone());
    let m = op(1, 0, note("Only A"));
    db.apply(reader(), Some(&a), &g, &m).unwrap();
    q.stage(reader(), Some(&a), op(2, 1, note("Only A edit")))
        .unwrap();
    let mut tenant = a.clone();
    tenant.session_id = "group-b".into();
    tenant.device.owner.tenant = "other-group".into();
    let mut site = a.clone();
    site.session_id = "site-b".into();
    site.device.owner.deployment = "self-host-b".into();
    for different in [user("person-b", "desktop"), tenant, site] {
        let other = grant(&mut db, &different, Collection::Notes);
        assert!(db
            .lookup(reader(), Some(&different), &g, &m.target)
            .is_err());
        assert!(db
            .lookup(reader(), Some(&different), &other, &m.target)
            .unwrap()
            .is_none());
        assert_eq!(
            q.submit_one(reader(), &mut db, Some(&different)),
            Err(Refusal::ConsentRequired)
        );
        // Identical operation ID in a different scope is independent.
        db.apply(reader(), Some(&different), &other, &op(1, 0, note("Other")))
            .unwrap();
    }
    assert_eq!(db.rows.len(), 4);
    assert_eq!(q.pending_count(), 1);
    assert!(
        matches!(&saved(&db,&a,&g,&m.target).change,Some(Change::SaveNote{text}) if text=="Only A")
    );
}

#[test]
fn device_session_revocation_and_reconsent_do_not_replay_old_edits() {
    let a = user("person-a", "pc");
    let mut db = Store::default();
    let mut q = Outbox::new(grant(&mut db, &a, Collection::Notes));
    q.stage(reader(), Some(&a), op(1, 0, note("Offline")))
        .unwrap();
    let mut fresh = a.clone();
    fresh.session_id = "synthetic-login-2".into();
    for switched in [user("person-a", "phone"), fresh] {
        assert_eq!(
            q.stage(reader(), Some(&switched), op(2, 0, note("Wrong login"))),
            Err(Refusal::ConsentRequired)
        );
        assert_eq!(
            q.submit_one(reader(), &mut db, Some(&switched)),
            Err(Refusal::ConsentRequired)
        );
    }
    db.revoke(Some(&a), Collection::Notes).unwrap();
    assert_eq!(
        q.submit_one(reader(), &mut db, Some(&a)),
        Err(Refusal::ConsentRequired)
    );
    let _fresh = grant(&mut db, &a, Collection::Notes);
    assert_eq!(
        q.submit_one(reader(), &mut db, Some(&a)),
        Err(Refusal::ConsentRequired)
    );
    assert_eq!(q.pending_count(), 1);
    assert!(db.rows.is_empty());
}

#[test]
fn lost_ack_replays_once_and_changed_payload_cannot_reuse_id() {
    let mut db = Store::default();
    let a = user("a", "pc");
    let g = grant(&mut db, &a, Collection::Notes);
    let m = op(1, 0, note("First"));
    let mut q = Outbox::new(g.clone());
    q.stage(reader(), Some(&a), m.clone()).unwrap();
    let ack = db.apply(reader(), Some(&a), &g, &m).unwrap(); // response lost
    assert_eq!(q.submit_one(reader(), &mut db, Some(&a)), Ok(Some(ack)));
    assert_eq!(q.pending_count(), 0);
    assert_eq!(
        db.apply(reader(), Some(&a), &g, &op(1, 1, note("Changed"))),
        Err(Refusal::IdReused)
    );
    assert_eq!(saved(&db, &a, &g, &m.target).revision, 1);
    assert_eq!(db.receipts.len(), 1);
}

#[test]
fn concurrent_edit_and_stale_create_cannot_resurrect_deleted_note() {
    let mut db = Store::default();
    let a = user("a", "pc");
    let b = user("a", "phone");
    let g = grant(&mut db, &a, Collection::Notes);
    let h = grant(&mut db, &b, Collection::Notes);
    let original = op(1, 0, note("First"));
    db.apply(reader(), Some(&a), &g, &original).unwrap();
    let mut q = Outbox::new(h.clone());
    q.stage(reader(), Some(&b), op(2, 1, note("Local draft")))
        .unwrap();
    db.apply(reader(), Some(&a), &g, &op(2, 1, Change::DeleteNote {}))
        .unwrap();
    assert_eq!(
        q.submit_one(reader(), &mut db, Some(&b)),
        Err(Refusal::Conflict {
            current_revision: 2
        })
    );
    assert_eq!(q.pending_count(), 1);
    assert_eq!(
        db.apply(reader(), Some(&b), &h, &op(3, 0, note("Stale"))),
        Err(Refusal::Conflict {
            current_revision: 2
        })
    );
    assert_eq!(
        db.apply(reader(), Some(&a), &g, &original)
            .unwrap()
            .revision,
        1
    );
    let row = saved(&db, &b, &h, &original.target);
    assert!(row.change.is_none() && row.revision == 2);
}

#[test]
fn bookmark_tombstones_and_position_are_independent_per_edition() {
    let mut db = Store::default();
    let a = user("a", "pc");
    let bm = grant(&mut db, &a, Collection::Bookmarks);
    let pos = grant(&mut db, &a, Collection::Position);
    db.apply(
        reader(),
        Some(&a),
        &bm,
        &op(1, 0, Change::Bookmark { marked: true }),
    )
    .unwrap();
    let delete = op(2, 1, Change::Bookmark { marked: false });
    assert!(db.apply(reader(), Some(&a), &bm, &delete).unwrap().deleted);
    assert_eq!(
        db.apply(
            reader(),
            Some(&a),
            &bm,
            &op(3, 0, Change::Bookmark { marked: true })
        ),
        Err(Refusal::Conflict {
            current_revision: 2
        })
    );
    for (id, rev, edition, v) in [(4, 0, "WEB", 16), (5, 1, "WEB", 17), (6, 0, "ASV", 16)] {
        let mut m = op(id, rev, Change::SetPosition {});
        m.target = address(edition, v);
        db.apply(reader(), Some(&a), &pos, &m).unwrap();
    }
    assert_eq!(saved(&db, &a, &pos, &address("WEB", 16)).target.verse, 17);
    assert_eq!(saved(&db, &a, &pos, &address("ASV", 16)).target.verse, 16);
    assert!(saved(&db, &a, &bm, &delete.target).change.is_none());
    assert_eq!(db.rows.len(), 3);
}

#[test]
fn unverified_or_blank_targets_and_invalid_inputs_never_enter_the_queue() {
    let mut db = Store::default();
    let a = user("a", "pc");
    let g = grant(&mut db, &a, Collection::Notes);
    let mut q = Outbox::new(g.clone());
    let valid = op(5, 0, note("Ok"));
    for fault in 0..8 {
        let mut m = valid.clone();
        match fault {
            0 => m.target.pack_sha256 = address("ASV", 16).pack_sha256,
            1 => m.target.edition = "ebible-eng-web-66-20261225-v1".into(),
            2 => m.target.verse = 999,
            3 => {
                m.target.book = "Romans".into();
                m.target.chapter = 16;
                m.target.verse = 25;
            }
            4 => m.operation_id = "invalid".into(),
            5 => m.change = note("   "),
            6 => m.change = note(&"x".repeat(8001)),
            _ => m.target.edition = "web".into(),
        }
        assert_eq!(db.apply(reader(), Some(&a), &g, &m), Err(Refusal::Invalid));
        assert_eq!(q.stage(reader(), Some(&a), m), Err(Refusal::Invalid));
    }
    assert_eq!(q.pending_count(), 0);
    assert!(db.rows.is_empty());
    for i in 0..MAX_PENDING {
        q.stage(reader(), Some(&a), op(i as u32, 0, note("Fictional")))
            .unwrap();
    }
    assert_eq!(q.stage(reader(), Some(&a), valid), Err(Refusal::QueueFull));
}

fn fictional_server_session(db: &mut Store, device: Device, n: u8) -> (String, VerifiedSession) {
    let token = format!("{n:064x}");
    let digest = format!("{:x}", Sha256::digest(token.as_bytes()));
    db.sessions.insert(
        digest,
        SessionRow {
            device,
            expiry: u64::MAX,
            disabled: false,
            member: true,
        },
    );
    let header = format!("Bearer {token}");
    let session = db.authenticate(&[&header]).unwrap();
    (header, session)
}

#[test]
fn server_rechecks_opaque_session_membership_expiry_and_signout() {
    let mut db = Store::default();
    let unknown = format!("Bearer {:064x}", 1);
    assert!(db.authenticate(&[&unknown]).is_err());
    let (header, s) = fictional_server_session(&mut db, user("fictional", "pc").device, 2);
    for headers in [
        vec![],
        vec!["Bearer short"],
        vec![&header[..], &header],
        vec![&header[7..]],
        vec![&unknown],
    ] {
        assert!(db.authenticate(&headers).is_err());
    }
    assert!(db.grants.is_empty() && db.rows.is_empty());
    let g = db.opt_in(Some(&s), Collection::Notes).unwrap();
    let mut q = Outbox::new(g.clone());
    q.stage(reader(), Some(&s), op(1, 0, note("fictional pending")))
        .unwrap();
    for reason in ["expired", "disabled", "removed"] {
        let row = db.sessions.get_mut(&s.session_id).unwrap();
        row.expiry = if reason == "expired" { 0 } else { u64::MAX };
        row.disabled = reason == "disabled";
        row.member = reason != "removed";
        assert!(db.authenticate(&[&header]).is_err());
        assert!(db.opt_in(Some(&s), Collection::Position).is_err());
        assert!(db
            .lookup(reader(), Some(&s), &g, &address("WEB", 16))
            .is_err());
        assert_eq!(
            q.submit_one(reader(), &mut db, Some(&s)),
            Err(Refusal::Unverified)
        );
    }
    db.sign_out(&s);
    assert!(db.authenticate(&[&header]).is_err());
    assert!(q.submit_one(reader(), &mut db, Some(&s)).is_err());
    assert_eq!(q.pending_count(), 1);
    assert!(db.rows.is_empty() && db.receipts.is_empty());
}

fn isolated_dir(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("sync QA {tag} {}", std::process::id()));
    std::fs::create_dir(&p).unwrap();
    p
}

#[test]
fn restart_retains_revision_tombstone_receipts_and_requires_fresh_consent() {
    let dir = isolated_dir("restart");
    let device = user("one", "desktop").device;
    let create = op(1, 0, note("Fictional removed text"));
    let dead = op(2, 1, Change::DeleteNote {});
    let key = address("WEB", 16);
    let mut db = Store::create_local(&dir, "private-a").unwrap();
    assert!(Store::reopen_local(&dir, "private-a", reader()).is_err());
    let (header, first) = fictional_server_session(&mut db, device.clone(), 1);
    let old = db.opt_in(Some(&first), Collection::Notes).unwrap();
    let created = db.apply(reader(), Some(&first), &old, &create).unwrap();
    let deleted = db.apply(reader(), Some(&first), &old, &dead).unwrap();
    for (id, c, change) in [
        (3, Collection::Bookmarks, Change::Bookmark { marked: true }),
        (4, Collection::Position, Change::SetPosition {}),
    ] {
        let g = db.opt_in(Some(&first), c).unwrap();
        db.apply(reader(), Some(&first), &g, &op(id, 0, change))
            .unwrap();
    }
    db.sign_out(&first);
    drop(db);
    let bytes = std::fs::read_to_string(dir.join("sync-v1.state")).unwrap();
    assert!(
        !bytes.contains("Fictional removed text")
            && !bytes.contains(&header[7..])
            && !bytes.contains(&first.session_id)
    );
    assert!(Store::create_local(&dir, "private-a").is_err());
    assert!(Store::reopen_local(&dir, "private-b", reader()).is_err());
    let mut recovered = Store::reopen_local(&dir, "private-a", reader()).unwrap();
    assert!(recovered.grants.is_empty() && recovered.authenticate(&[&header]).is_err());
    let (_, s) = fictional_server_session(&mut recovered, device, 2);
    assert!(recovered.lookup(reader(), Some(&s), &old, &key).is_err());
    let g = recovered.opt_in(Some(&s), Collection::Notes).unwrap();
    assert_eq!(
        recovered.apply(reader(), Some(&s), &g, &create),
        Ok(created)
    );
    assert_eq!(recovered.apply(reader(), Some(&s), &g, &dead), Ok(deleted));
    assert_eq!(
        recovered.apply(reader(), Some(&s), &g, &op(1, 0, note("Changed"))),
        Err(Refusal::IdReused)
    );
    assert_eq!(
        recovered.apply(reader(), Some(&s), &g, &op(5, 0, note("Stale"))),
        Err(Refusal::Conflict {
            current_revision: 2
        })
    );
    let row = saved(&recovered, &s, &g, &key);
    assert!(row.revision == 2 && row.change.is_none());
    for c in [Collection::Bookmarks, Collection::Position] {
        let access = recovered.opt_in(Some(&s), c).unwrap();
        assert!(saved(&recovered, &s, &access, &key).change.is_some());
    }
    let (_, other) = fictional_server_session(&mut recovered, user("two", "desktop").device, 3);
    let own = recovered.opt_in(Some(&other), Collection::Notes).unwrap();
    assert!(recovered
        .lookup(reader(), Some(&other), &own, &key)
        .unwrap()
        .is_none());
    assert_eq!(
        recovered.apply(reader(), Some(&other), &own, &create),
        Ok(created)
    );
    let mut wrong = user("one", "desktop").device;
    wrong.owner.deployment = "private-b".into();
    recovered.sessions.insert(
        "wrong".into(),
        SessionRow {
            device: wrong.clone(),
            expiry: u64::MAX,
            disabled: false,
            member: true,
        },
    );
    assert!(recovered
        .opt_in(
            Some(&VerifiedSession {
                device: wrong,
                session_id: "wrong".into()
            }),
            Collection::Notes
        )
        .is_err());
}

#[test]
fn changed_disk_never_acknowledges_or_advances_and_corruption_fails_closed() {
    let dir = isolated_dir("mismatch");
    assert!(Store::reopen_local(&dir, "private-a", reader()).is_err());
    let mut db = Store::create_local(&dir, "private-a").unwrap();
    let (_, s) = fictional_server_session(&mut db, user("one", "desktop").device, 9);
    let g = db.opt_in(Some(&s), Collection::Notes).unwrap();
    let mut q = Outbox::new(g);
    q.stage(
        reader(),
        Some(&s),
        op(1, 0, note("Unsaved fictional draft")),
    )
    .unwrap();
    let path = dir.join("sync-v1.state");
    let previous = std::fs::read(&path).unwrap();
    std::fs::write(&path, b"{incomplete").unwrap();
    assert_eq!(
        q.submit_one(reader(), &mut db, Some(&s)),
        Err(Refusal::Storage)
    );
    assert!(db.rows.is_empty() && db.receipts.is_empty() && q.pending_count() == 1);
    drop(db);
    assert!(Store::reopen_local(&dir, "private-a", reader()).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"{incomplete");
    std::fs::write(&path, &previous).unwrap();
    std::fs::write(dir.join(".local-study-interrupted.tmp"), b"partial").unwrap();
    let safe = Store::reopen_local(&dir, "private-a", reader()).unwrap();
    assert!(safe.rows.is_empty() && safe.receipts.is_empty());
}
