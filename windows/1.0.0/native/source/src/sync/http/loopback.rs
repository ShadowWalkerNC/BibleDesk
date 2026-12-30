//! Compiled only by the focused Ally test. No accounts, production sessions or
//! Scripture input. Exercise the real Axum router on ephemeral IPv4 loopback.
use super::*;
use crate::{Edition, Pack};
use bibledesk_native_reader::catalog::Catalog;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

pub(in crate::sync) fn fixture() -> Reader {
    let pack = |id: &str| {
        let tsv=format!("edition\tbook\tchapter\tverse\ttext\n{id}\tWorkshop\t1\t1\tFictional sample.\n{id}\tWorkshop\t1\t2\tSecond sample.\n");
        Pack {
            catalog: Catalog::parse(&tsv).unwrap(),
            info: Edition {
                id: id.into(),
                title: "Synthetic".into(),
                sha256: format!("{:x}", Sha256::digest(tsv.as_bytes())),
                populated_verses: 2,
                blank_slots: 0,
                redistribution_status: "synthetic test only".into(),
            },
            blanks: vec![],
        }
    };
    let packs = [pack("QA"), pack("QB")];
    let catalog_sha256 = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&packs.each_ref().map(|p| &p.info)).unwrap())
    );
    Reader {
        packs,
        catalog_sha256,
    }
}

pub(in crate::sync) fn seed(store: &mut Store, i: u8, subject: &str, expiry: u64) -> String {
    let raw = format!("{i:064x}");
    let device = Device {
        owner: Owner {
            deployment: "fixture".into(),
            tenant: "sample".into(),
            subject: subject.into(),
        },
        id: "device".into(),
    };
    store.sessions.insert(
        format!("{:x}", Sha256::digest(raw.as_bytes())),
        SessionRow {
            device,
            expiry,
            member: true,
            disabled: false,
        },
    );
    format!("Authorization: Bearer {raw}\r\n")
}

async fn serve(reader: Reader, store: Option<Store>) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let app = crate::server::router(reader, addr.to_string(), store).unwrap();
    (
        addr,
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() }),
    )
}

// No HTTP client dependency. The fixture emits one small request per connection.
pub(in crate::sync) async fn call(
    addr: SocketAddr,
    path: &str,
    headers: &str,
    body: Value,
    status: u16,
) -> Value {
    assert!(addr.ip().is_loopback());
    let get = body.is_null();
    let raw = if get { String::new() } else { body.to_string() };
    let method = if get { "GET" } else { "POST" };
    let request=format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\n{headers}Content-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{raw}",raw.len());
    let response = tokio::task::spawn_blocking(move || {
        let timeout = Duration::from_secs(5);
        let mut stream = TcpStream::connect_timeout(&addr, timeout).unwrap();
        stream.set_read_timeout(Some(timeout)).unwrap();
        stream.set_write_timeout(Some(timeout)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut output = String::new();
        stream.take(128 * 1024).read_to_string(&mut output).unwrap();
        output
    })
    .await
    .unwrap();
    let (meta, body) = response.split_once("\r\n\r\n").unwrap();
    assert_eq!(
        meta.split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u16>()
            .unwrap(),
        status,
        "{path}"
    );
    assert!(meta
        .to_ascii_lowercase()
        .contains("cache-control: no-store"));
    serde_json::from_str(body).unwrap()
}

#[tokio::test(flavor = "current_thread")]
async fn private_sync_http() {
    let root = std::env::temp_dir().join(format!(
        "BibleDesk V2 HTTP synthetic {}",
        std::process::id()
    ));
    std::fs::create_dir(&root).unwrap();
    let choice = json!({"collection":"Notes","enabled":true});
    let (guest, task) = serve(fixture(), None).await;
    call(guest, CONSENT, "", choice.clone(), 404).await;
    let health = call(guest, "/api/v1/health", "", Value::Null, 200).await;
    assert_eq!(health["sync_routes"], false);
    assert_eq!(
        health["release"],
        serde_json::from_str::<Value>(crate::RELEASE_JSON).unwrap()
    );
    assert_eq!(health["release"]["hosted_sync_available"], false);
    task.abort();
    let _ = task.await;

    let mut db = Store::create_local(&root, "fixture").unwrap();
    let a = seed(&mut db, 1, "fictional-a", u64::MAX);
    let b = seed(&mut db, 2, "fictional-b", u64::MAX);
    let expired = seed(&mut db, 3, "expired", 0);
    let disabled = seed(&mut db, 4, "disabled", u64::MAX);
    db.sessions
        .values_mut()
        .find(|row| row.device.owner.subject == "disabled")
        .unwrap()
        .disabled = true;
    let (addr, task) = serve(fixture(), Some(db)).await;
    let ready = call(addr, "/api/v1/ready", "", Value::Null, 200).await;
    assert_eq!(ready["sync_routes"], true);
    assert_eq!(ready["hosted_issuer"], false);
    for h in [
        String::new(),
        format!("Authorization: Bearer {:064x}\r\n", 77),
        expired,
        disabled,
        format!("{a}{a}"),
    ] {
        call(addr, CONSENT, &h, choice.clone(), 401).await;
    }
    call(
        addr,
        CONSENT,
        &format!("{a}Origin: https://example.invalid\r\n"),
        choice.clone(),
        403,
    )
    .await;
    call(addr, "/api/v1/sync/consent?x=1", &a, choice.clone(), 400).await;
    call(addr, "/api/v1/catalog", &a, Value::Null, 403).await;
    let ch = call(addr, "/api/v1/chapters/QA/Workshop/1", "", Value::Null, 200).await;
    let at = json!({"edition":"QA","pack_sha256":ch["pack_sha256"],"book":"Workshop","chapter":1,"verse":1});
    let pull = |generation: u64| json!({"generation":generation,"collection":"Notes","target":at});
    call(addr, PULL, &a, pull(1), 403).await;
    call(
        addr,
        CONSENT,
        &a,
        json!({"enabled":true,"collection":"Notes","owner":"other"}),
        400,
    )
    .await;
    let gen = call(addr, CONSENT, &a, choice.clone(), 200).await["result"]["generation"]
        .as_u64()
        .unwrap();
    let edit = |id: u32, rev: u64, change: Value| json!({"generation":gen,"mutation":{"operation_id":format!("{id:032x}"),"base_revision":rev,"target":at,"change":change}});
    let note = json!({"kind":"save_note","text":"Fictional note"});
    let first = edit(1, 0, note.clone());
    let mut forged = first.clone();
    forged["mutation"]["owner"] = json!("wrong");
    call(addr, PUSH, &a, forged, 400).await;
    call(
        addr,
        PUSH,
        &a,
        edit(3, 0, json!({"kind":"bookmark","marked":true})),
        403,
    )
    .await;
    let mut wrong = first.clone();
    wrong["mutation"]["target"]["pack_sha256"] = json!("0".repeat(64));
    call(addr, PUSH, &a, wrong, 400).await;
    let ack = call(addr, PUSH, &a, first.clone(), 200).await;
    assert_eq!(ack["result"]["ack"]["revision"], 1);
    assert_eq!(call(addr, PUSH, &a, first.clone(), 200).await, ack);
    assert_eq!(
        call(addr, PULL, &a, pull(gen), 200).await["result"]["record"]["change"],
        note
    );
    for (id, collection, change) in [
        (5, "Bookmarks", json!({"kind":"bookmark","marked":true})),
        (6, "Position", json!({"kind":"set_position"})),
    ] {
        let grant = call(
            addr,
            CONSENT,
            &a,
            json!({"enabled":true,"collection":collection}),
            200,
        )
        .await;
        let generation = &grant["result"]["generation"];
        let mut push = edit(id, 0, change.clone());
        push["generation"] = generation.clone();
        call(addr, PUSH, &a, push, 200).await;
        let query = json!({"collection":collection,"generation":generation,"target":at});
        assert_eq!(
            call(addr, PULL, &a, query, 200).await["result"]["record"]["change"],
            change
        );
    }
    let other = call(addr, CONSENT, &b, choice.clone(), 200).await["result"]["generation"]
        .as_u64()
        .unwrap();
    call(addr, PUSH, &b, first.clone(), 403).await;
    assert!(call(addr, PULL, &b, pull(other), 200).await["result"]["record"].is_null());
    call(
        addr,
        PUSH,
        &a,
        edit(2, 1, json!({"kind":"delete_note"})),
        200,
    )
    .await;
    call(addr, PUSH, &a, edit(4, 0, note.clone()), 409).await;
    call(
        addr,
        CONSENT,
        &a,
        json!({"enabled":false,"collection":"Notes"}),
        200,
    )
    .await;
    call(addr, PULL, &a, pull(gen), 403).await;
    task.abort();
    let _ = task.await;

    let reader = fixture();
    let mut store = Store::reopen_local(&root, "fixture", &reader).unwrap();
    assert!(store.sessions.is_empty() && store.grants.is_empty());
    let again = seed(&mut store, 5, "fictional-a", u64::MAX);
    let (addr, task) = serve(reader, Some(store)).await;
    call(addr, PULL, &a, pull(gen), 401).await;
    let fresh = call(addr, CONSENT, &again, choice, 200).await["result"]["generation"]
        .as_u64()
        .unwrap();
    assert!(fresh > other);
    call(addr, PUSH, &again, first.clone(), 403).await;
    let mut retry = first;
    retry["generation"] = json!(fresh);
    assert_eq!(call(addr, PUSH, &again, retry, 200).await, ack);
    let result = call(addr, PULL, &again, pull(fresh), 200).await;
    let tombstone = &result["result"]["record"];
    assert!(tombstone["change"].is_null() && tombstone["revision"] == 2);
    task.abort();
    let _ = task.await;
}

mod native_queue;
