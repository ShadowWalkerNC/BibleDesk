//! The sample editorial index is approved only with the matching fictional text.
use crate::server::{error, Failure, Shared};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use bibledesk_native_reader::{cross_references::CrossRefs, Passage};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const INDEX: &[u8] = include_bytes!("../../mobile/links.json");
const INDEX_SHA: &str = "690bb506542f434ddaf6ec09033cd84dd94f7a8681631ca8bbafe179acf85046";
const CATALOG_SHA: &str = "5ff7f591465f1ff5ef51e16887e63ec6213988009c15f4acfa3da71919f3fd00";

pub(super) async fn sheet(
    State(app): State<Shared>,
    Path((edition, book, chapter, verse)): Path<(String, String, String, String)>,
) -> Result<Json<Value>, Failure> {
    let missing = || error(StatusCode::NOT_FOUND, "study_unavailable");
    let invalid = || error(StatusCode::BAD_REQUEST, "invalid_reference");
    let number = |s: &str| {
        s.parse::<u16>()
            .ok()
            .filter(|n| *n != 0 && n.to_string() == s)
            .ok_or_else(invalid)
    };
    let at =
        Passage::new(&book, number(&chapter)?, number(&verse)?, &edition).map_err(|_| invalid())?;
    let pack = app
        .reader
        .packs
        .iter()
        .find(|p| p.info.id == edition)
        .ok_or_else(missing)?;
    if app.reader.catalog_sha256 != CATALOG_SHA
        || pack.info.redistribution_status != "synthetic test only"
        || format!("{:x}", Sha256::digest(INDEX)) != INDEX_SHA
    {
        return Err(missing());
    }
    let row = pack.catalog.lookup(&at).ok_or_else(missing)?;
    let pairs: BTreeMap<String, Vec<String>> =
        serde_json::from_slice(INDEX).map_err(|_| missing())?;
    let index = CrossRefs::from_pairs(pairs).map_err(|_| missing())?;
    let targets = index.lookup(&pack.catalog, &at).map_err(|_| missing())?;
    let count = targets.len();
    let links: Vec<_> = targets
        .into_iter()
        .filter_map(|target| {
            let (a, b) = target.result.ok()?;
            (a == b).then(|| json!([a.book, a.chapter, a.verse]))
        })
        .collect();
    Ok(Json(json!({
        "api":crate::API, "edition":edition, "book":book, "chapter":at.chapter, "verse":at.verse,
        "text":row.text, "pack_sha256":pack.info.sha256, "rights":pack.info.redistribution_status,
        "index_sha256":INDEX_SHA, "links":links, "unavailable":count-links.len()
    })))
}
