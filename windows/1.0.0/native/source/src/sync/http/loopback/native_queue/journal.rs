use super::*;
use bibledesk_native_reader::{
    journal_selection::{Item, Selection},
    profile_lock::ProfileLock,
    remember,
    study::{Entry, StudyRepository},
    Passage,
};
use std::net::Ipv4Addr;

#[tokio::test(flavor = "current_thread")]
async fn selected_journal_to_rust() {
    let dir = folder("saved journal");
    let mut db = Store::create_local(&folder("saved service"), "fixture").unwrap();
    let header = seed(&mut db, 30, "fictional-reader", u64::MAX);
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let mut client = LoopbackClient::from_fixture(
        addr,
        &db,
        header.trim().strip_prefix("Authorization: ").unwrap(),
    )
    .unwrap();
    let router = crate::server::router(fixture(), addr.to_string(), Some(db)).unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let (mut client, mut pending, session) = tokio::task::spawn_blocking(move || {
        let reader = fixture();
        let session = client.session().unwrap().clone();
        let file = dir.join("journal.state");
        let _lock = ProfileLock::acquire(&file).unwrap();
        let p = Passage::new("Workshop", 1, 1, "QA").unwrap();
        let mut repo = StudyRepository::open(&file).unwrap();
        let entry = Entry {
            note: "Fictional journal exercise".into(),
            marked: true,
        };
        repo.save(&p, entry.clone()).unwrap();
        remember(&file, &p).unwrap();
        let digest = &reader.editions()[0].sha256;
        let select = |item| Selection::saved(&file, &p, digest, item).unwrap();
        let at = edit(&reader, 12).target;
        let mut last = None;
        for (kind, item) in [
            (Collection::Notes, Item::Note),
            (Collection::Bookmarks, Item::Bookmark),
            (Collection::Position, Item::Position),
        ] {
            let selected = select(item);
            let grant = client.opt_in(kind).unwrap();
            let mut queue =
                NativeOutbox::create_local(&dir, &client, &session, grant.clone(), KEY).unwrap();
            assert!(client.pull(&reader, &grant, &at).unwrap().is_none());
            let wrong = Selection::saved(&file, &p, &reader.editions()[1].sha256, item).unwrap();
            assert_eq!(
                queue.stage_saved(&reader, &client, &wrong, 0),
                Err(Refusal::Invalid)
            );
            if kind == Collection::Notes {
                assert_eq!(
                    queue.stage_saved(&reader, &client, &select(Item::Bookmark), 0),
                    Err(Refusal::ConsentRequired)
                );
            }
            queue.stage_saved(&reader, &client, &selected, 0).unwrap();
            let id = queue
                .review_next(&client, &session)
                .unwrap()
                .unwrap()
                .mutation()
                .operation_id
                .clone();
            drop(queue);
            let mut queue =
                NativeOutbox::reopen_local(&dir, &reader, &client, &session, grant.clone(), KEY)
                    .unwrap();
            queue.stage_saved(&reader, &client, &selected, 0).unwrap();
            assert!(client.pull(&reader, &grant, &at).unwrap().is_none());
            if kind == Collection::Notes {
                repo.save(
                    &p,
                    Entry {
                        note: "Changed after review".into(),
                        marked: true,
                    },
                )
                .unwrap();
                let pending = queue.review_next(&client, &session).unwrap().unwrap();
                assert_eq!(
                    pending.submit_saved(&mut client, &selected),
                    Err(Refusal::Storage)
                );
                assert!(client.pull(&reader, &grant, &at).unwrap().is_none());
                repo.save(&p, entry.clone()).unwrap();
            }
            let pending = queue.review_next(&client, &session).unwrap().unwrap();
            assert_eq!(pending.mutation().operation_id, id);
            assert_eq!(
                pending
                    .submit_saved(&mut client, &selected)
                    .unwrap()
                    .revision,
                1
            );
            let row = client.pull(&reader, &grant, &at).unwrap().unwrap();
            assert_eq!(row.target.edition, "QA");
            assert_eq!(row.revision, 1);
            match (kind, row.change) {
                (Collection::Notes, Some(Change::SaveNote { text })) => {
                    assert_eq!(text, entry.note)
                }
                (Collection::Bookmarks, Some(Change::Bookmark { marked: true }))
                | (Collection::Position, Some(Change::SetPosition {})) => (),
                _ => panic!("unexpected data in selected collection"),
            }
            assert!(queue.review_next(&client, &session).unwrap().is_none());
            if kind == Collection::Position {
                queue.stage_saved(&reader, &client, &selected, 1).unwrap();
                last = Some((queue, selected));
            } else {
                client.revoke(kind).unwrap();
                assert!(queue.stage_saved(&reader, &client, &selected, 1).is_err());
            }
        }
        (client, last.unwrap(), session)
    })
    .await
    .unwrap();
    task.abort();
    let _ = task.await;
    tokio::task::spawn_blocking(move || {
        let review = pending.0.review_next(&client, &session).unwrap().unwrap();
        let id = review.mutation().operation_id.clone();
        assert_eq!(
            review.submit_saved(&mut client, &pending.1),
            Err(Refusal::Storage)
        );
        assert_eq!(
            pending
                .0
                .review_next(&client, &session)
                .unwrap()
                .unwrap()
                .mutation()
                .operation_id,
            id
        );
        assert!(client.revoke(Collection::Position).is_err());
        assert!(pending.0.review_next(&client, &session).is_err());
        client.sign_out();
        assert!(client.session().is_err());
    })
    .await
    .unwrap();
}
