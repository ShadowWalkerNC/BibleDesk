//! Private, read-only worksheet anchor for the existing admitted WEB Classic edition.
//! Never creates links, guesses verse alignments, reads notes or queries external sources.
use super::{error, Failure, Shared};
use crate::{catalog_id, ReadError, API};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const INDEX: &[u8] = include_bytes!("../../fixtures/publisher-web-crossrefs.json");
const INDEX_SHA: &str = "48e143c87d3fd20e76e1c9cb2075aff76d7120c5f61c7292de6eb924f9152b54";

type Anchor = (String, u16, u16);
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    origin: Anchor,
    target: Anchor,
    source_member: String,
    source_member_sha256: String,
    note_ordinal_in_verse: u16,
    target_ordinal_in_note: u16,
    literal_target: String,
    origin_text_sha256: String,
    target_text_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    schema: u8,
    edition: String,
    edition_sha256: String,
    catalog_sha256: String,
    source: Value,
    edges: Vec<Edge>,
}
fn text_sha(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.split_whitespace().collect::<Vec<_>>().join(" ").as_bytes()))
}
fn verified_links(app: &Shared, at: &Anchor, source_text: &str) -> Option<(Value, Vec<Value>)> {
    if format!("{:x}", Sha256::digest(INDEX)) != INDEX_SHA { return None; }
    let index: Index = serde_json::from_slice(INDEX).ok()?;
    let edition = app.reader.editions()[0];
    if index.schema != 1 || index.edition != edition.id
        || index.edition_sha256 != edition.sha256.to_ascii_lowercase()
        || index.catalog_sha256 != app.reader.catalog_sha256
        || index.edges.len() != 209 { return None; }
    let source_hash = text_sha(source_text);
    let mut links = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for e in index.edges.iter().filter(|e| &e.origin == at) {
        if links.len() >= 8 || e.origin == e.target || !seen.insert(e.target.clone())
            || e.origin_text_sha256 != source_hash || e.note_ordinal_in_verse == 0
            || e.target_ordinal_in_note == 0 { return None; }
        let (book, chapter, verse) = &e.target;
        let ch = app.reader.chapter(&edition.id, book, *chapter).ok()?;
        if ch.pack_sha256 != edition.sha256 || ch.book != *book || ch.chapter != *chapter { return None; }
        let text = ch.verses.iter().find(|v| v.verse == *verse)?.text.as_deref()?;
        if text.trim().is_empty() || text_sha(text) != e.target_text_sha256 { return None; }
        links.push(json!({
            "target": {"edition":edition.id,"book":book,"chapter":chapter,"verse":verse,"pack_sha256":edition.sha256},
            "source_member":e.source_member,"source_member_sha256":e.source_member_sha256,
            "note_ordinal_in_verse":e.note_ordinal_in_verse,"target_ordinal_in_note":e.target_ordinal_in_note,
            "literal_target":e.literal_target,"origin_text_sha256":e.origin_text_sha256,"target_text_sha256":e.target_text_sha256
        }));
    }
    Some((index.source, links))
}

pub(super) async fn sheet(
    State(app): State<Shared>,
    Path((edition, book, chapter, verse)): Path<(String, String, String, String)>,
) -> Result<Json<Value>, Failure> {
    let invalid = || error(StatusCode::BAD_REQUEST, "invalid_reference");
    let missing = || error(StatusCode::NOT_FOUND, "study_unavailable");
    let number = |s: &str| {
        s.parse::<u16>()
            .ok()
            .filter(|n| *n != 0 && n.to_string() == s)
            .ok_or_else(invalid)
    };
    let chapter_num = number(&chapter)?;
    let verse_num = number(&verse)?;
    if edition != "WEB" {
        return Err(error(StatusCode::NOT_FOUND, "edition_not_admitted"));
    }
    let chapter = app.reader.chapter(&edition, &book, chapter_num).map_err(|e| {
        match e {
            ReadError::Invalid => invalid(),
            ReadError::Missing => missing(),
            ReadError::ForbiddenEdition => error(StatusCode::NOT_FOUND, "edition_not_admitted"),
        }
    })?;
    let source = app.reader.editions()[0];
    // Reader::open() already verifies the immutable manifest and exact pack before bind.
    if app.reader.catalog_sha256 != catalog_id()
        || source.id != edition
        || source.sha256 != chapter.pack_sha256
        || chapter.book != book
        || chapter.chapter != chapter_num
    {
        return Err(missing());
    }
    let row = chapter.verses.iter().find(|v| v.verse == verse_num)
        .and_then(|v| v.text.as_ref()).filter(|t| !t.trim().is_empty())
        .ok_or_else(missing)?;
    let (link_source, links, link_status) = match verified_links(&app, &(book.clone(), chapter_num, verse_num), row) {
        Some((provenance, links)) => {
            let status = if links.is_empty() { "no_verified_publisher_link_for_anchor" } else { "partial_publisher_links_admitted" };
            (provenance, links, status)
        }
        None => (Value::Null, Vec::new(), "index_verification_failed"),
    };
    Ok(Json(json!({
        "api": API,
        "scope": "private-web-study-review",
        "anchor": {
            "edition": edition, "book": book, "chapter": chapter_num, "verse": verse_num,
            "pack_sha256": source.sha256, "catalog_sha256": app.reader.catalog_sha256
        },
        "text": row,
        "source": source,
        "links": links,
        "link_status": link_status,
        "link_index_sha256": INDEX_SHA,
        "link_source": link_source,
        "link_notice": "Partial publisher-only index. Only explicit, single-verse links with exact source/target text verified in this selected edition are included; missing links do not imply no related passages. No cross-edition mapping or inferred references.",
        "exercise": {
            "kind": "reader_observation",
            "prompt": "What do you observe in this verse? Read the surrounding chapter before drawing conclusions."
        }
    })))
}
