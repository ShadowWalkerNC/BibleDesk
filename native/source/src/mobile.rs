//! Explicit fictional mobile demo on the existing guest router. No real packs,
//! identities, service worker, external assets or second API.
use crate::{
    server::{configured_router, Deployment, Shared},
    Edition, Pack, Reader,
};
use axum::{http::header, routing::get, Router};
use bibledesk_native_reader::catalog::Catalog;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io};

mod study;

const SOURCE: &[u8] = include_bytes!("../mobile/fixture.json");
type Books = BTreeMap<String, Vec<Vec<Option<String>>>>;

fn pack(id: &str, books: &Books) -> io::Result<Pack> {
    let mut tsv = String::from("edition\tbook\tchapter\tverse\ttext\n");
    let mut blanks = vec![];
    let mut populated_verses = 0;
    for (book, chapters) in books {
        for (c, chapter) in chapters.iter().enumerate() {
            for (v, text) in chapter.iter().enumerate() {
                let (ch, verse) = (c + 1, v + 1);
                if let Some(line) = text {
                    tsv.push_str(&format!("{id}\t{book}\t{ch}\t{verse}\t{line}\n"));
                    populated_verses += 1;
                } else {
                    blanks.push((book.clone(), ch as u16, verse as u16));
                }
            }
        }
    }
    Ok(Pack {
        catalog: Catalog::parse(&tsv)?,
        info: Edition {
            id: id.into(),
            title: format!("Fictional sample {id}"),
            sha256: format!("{:x}", Sha256::digest(serde_json::to_vec(&(id, books))?)),
            populated_verses,
            blank_slots: blanks.len(),
            redistribution_status: "synthetic test only".into(),
        },
        blanks,
    })
}

pub fn preview(authority: String) -> io::Result<Router> {
    let books: BTreeMap<String, Books> = serde_json::from_slice(SOURCE)?;
    let reader = Reader {
        packs: [pack("QA", &books["QA"])?, pack("QB", &books["QB"])?],
        catalog_sha256: format!("{:x}", Sha256::digest(SOURCE)),
    };
    configured_router(reader, authority, Deployment::MobileFixture)
}

pub(crate) fn mount(mut routes: Router<Shared>) -> Router<Shared> {
    for (path, kind, data) in [
        (
            "/mobile/",
            "text/html; charset=utf-8",
            include_str!("../mobile/index.html"),
        ),
        (
            "/mobile/reader.css",
            "text/css",
            include_str!("../mobile/reader.css"),
        ),
        (
            "/mobile/pins.mjs",
            "text/javascript",
            include_str!("../mobile/pins.mjs"),
        ),
        (
            "/mobile/reader.mjs",
            "text/javascript",
            include_str!("../mobile/reader.mjs"),
        ),
        (
            "/mobile/study.mjs",
            "text/javascript",
            include_str!("../mobile/study.mjs"),
        ),
        (
            "/mobile/page.mjs",
            "text/javascript",
            include_str!("../mobile/page.mjs"),
        ),
        (
            "/mobile/app.webmanifest",
            "application/manifest+json",
            include_str!("../mobile/app.webmanifest"),
        ),
        (
            "/mobile/book.svg",
            "image/svg+xml",
            include_str!("../mobile/book.svg"),
        ),
    ] {
        routes=routes.route(path,get(move || async move {
            ([(header::CONTENT_TYPE,kind),
              (header::CONTENT_SECURITY_POLICY,"default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; manifest-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"),
              (header::X_CONTENT_TYPE_OPTIONS,"nosniff"),(header::REFERRER_POLICY,"no-referrer")], data)
        }));
    }
    routes.route(
        "/api/v1/study/{edition}/{book}/{chapter}/{verse}",
        get(study::sheet),
    )
}
