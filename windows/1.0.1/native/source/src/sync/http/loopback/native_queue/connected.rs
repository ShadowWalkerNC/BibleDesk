//! No client access to server memory after the listener starts.
use super::*;
use std::net::{Ipv4Addr, SocketAddr};
use std::os::windows::fs::OpenOptionsExt;

#[tokio::test(flavor = "current_thread")]
async fn connected_outbox() {
    let server_dir = folder("http-server");
    let mut issuer = Store::create_local(&server_dir, "fixture").unwrap();
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let a = seed(&mut issuer, 7, "fictional-a", u64::MAX);
    let b = seed(&mut issuer, 8, "fictional-b", u64::MAX);
    let dead = seed(&mut issuer, 9, "expired", 0);
    let attach = |header: &str| {
        LoopbackClient::from_fixture(
            addr,
            &issuer,
            header.trim().strip_prefix("Authorization: ").unwrap(),
        )
    };
    assert!(attach(&dead).is_err());
    assert!(LoopbackClient::from_fixture(
        SocketAddr::from(([192, 0, 2, 1], addr.port())),
        &issuer,
        a.trim().strip_prefix("Authorization: ").unwrap()
    )
    .is_err());
    let mut client = attach(&a).unwrap();
    let mut peer = attach(&a).unwrap();
    let mut other = attach(&b).unwrap();
    let router = crate::server::router(fixture(), addr.to_string(), Some(issuer)).unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    tokio::task::spawn_blocking(move || {
        let reader = fixture();
        let dir = folder("http-native");
        let s = client.session().unwrap().clone();
        let g = client.opt_in(Collection::Notes).unwrap();
        let op = edit(&reader, 1);
        let at = op.target.clone();
        let mut q = NativeOutbox::create_local(&dir, &client, &s, g.clone(), KEY).unwrap();
        q.stage(&reader, &client, &s, op.clone()).unwrap();
        assert!(client.pull(&reader, &g, &at).unwrap().is_none());
        assert!(peer.pull(&reader, &g, &at).is_err());
        assert!(q.review_next(&other, other.session().unwrap()).is_err());

        // The HTTP commit succeeds but Windows denies the local ACK replacement.
        let file = snapshot(&dir);
        let original = fs::read(&file).unwrap();
        let hold = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&file)
            .unwrap();
        let pending = q.review_next(&client, &s).unwrap().unwrap();
        assert_eq!(pending.submit_loopback(&mut client), Err(Refusal::Storage));
        assert_eq!(client.pull(&reader, &g, &at).unwrap().unwrap().revision, 1);
        assert_eq!(fs::read(&file).unwrap(), original);
        drop(hold);
        drop(q);

        let mut q = NativeOutbox::reopen_local(&dir, &reader, &client, &s, g.clone(), KEY).unwrap();
        let pending = q.review_next(&client, &s).unwrap().unwrap();
        assert_eq!(pending.mutation().operation_id, op.operation_id);
        assert_eq!(pending.submit_loopback(&mut client).unwrap().revision, 1);
        let record = client.pull(&reader, &g, &at).unwrap().unwrap();
        assert!(
            matches!(record.change, Some(Change::SaveNote{text}) if text=="Fictional pending note")
        );
        let bg = other.opt_in(Collection::Notes).unwrap();
        assert!(other.pull(&reader, &bg, &at).unwrap().is_none());

        let mut remove = edit(&reader, 2);
        remove.base_revision = 1;
        remove.change = Change::DeleteNote {};
        q.stage(&reader, &client, &s, remove).unwrap();
        let pending = q.review_next(&client, &s).unwrap().unwrap();
        peer.revoke(Collection::Notes).unwrap();
        assert_eq!(
            pending.submit_loopback(&mut client),
            Err(Refusal::ConsentRequired)
        );
        assert!(q.review_next(&client, &s).is_err());
        let fresh = client.opt_in(Collection::Notes).unwrap();
        assert!(q.review_next(&client, &s).is_err());
        drop(q);
        let mut q =
            NativeOutbox::reopen_local(&dir, &reader, &client, &s, fresh.clone(), KEY).unwrap();
        assert_eq!(
            client.pull(&reader, &fresh, &at).unwrap().unwrap().revision,
            1
        );
        let pending = q.review_next(&client, &s).unwrap().unwrap();
        assert!(pending.submit_loopback(&mut client).unwrap().deleted);
        let deleted = client.pull(&reader, &fresh, &at).unwrap().unwrap();
        assert!(deleted.revision == 2 && deleted.change.is_none());
        q.stage(&reader, &client, &s, edit(&reader, 3)).unwrap();
        let pending = q.review_next(&client, &s).unwrap().unwrap();
        assert_eq!(
            pending.submit_loopback(&mut client),
            Err(Refusal::Conflict {
                current_revision: 2
            })
        );
        assert!(q.review_next(&client, &s).unwrap().is_some());

        for (id, kind, change) in [
            (4, Collection::Bookmarks, Change::Bookmark { marked: true }),
            (5, Collection::Position, Change::SetPosition {}),
        ] {
            let grant = client.opt_in(kind).unwrap();
            let mut out =
                NativeOutbox::create_local(&dir, &client, &s, grant.clone(), KEY).unwrap();
            let mut m = edit(&reader, id);
            m.change = change;
            if kind == Collection::Position {
                m.target.verse = 2;
            }
            out.stage(&reader, &client, &s, m).unwrap();
            let pending = out.review_next(&client, &s).unwrap().unwrap();
            assert_eq!(pending.submit_loopback(&mut client).unwrap().revision, 1);
            let result = client.pull(&reader, &grant, &at).unwrap().unwrap();
            assert_eq!(
                result.target.verse,
                if kind == Collection::Position { 2 } else { 1 }
            );
            assert!(matches!(
                (kind, result.change),
                (
                    Collection::Bookmarks,
                    Some(Change::Bookmark { marked: true })
                ) | (Collection::Position, Some(Change::SetPosition {}))
            ));
        }
        let pending = q.review_next(&client, &s).unwrap().unwrap();
        client.sign_out();
        assert_eq!(
            pending.submit_loopback(&mut client),
            Err(Refusal::Unverified)
        );
        assert!(client.pull(&reader, &fresh, &at).is_err());
        assert!(q.review_next(&client, &s).is_err());
    })
    .await
    .unwrap();
    task.abort();
    let _ = task.await;
}
