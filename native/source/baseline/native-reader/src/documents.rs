//! Exact edition-specific quotations for study documents.
use crate::{catalog::Catalog, Passage};

pub fn quote(catalog: &Catalog, first: &Passage, last: u16) -> Result<String, String> {
    let edition = match first.edition.as_str() {
        "ASV" => "American Standard Version",
        "WEB" => "World English Bible",
        "ebible-eng-web-66-20261225-v1" => "World English Bible Classic (66-book selection; 2026-12-25)",
        _ => return Err("Scripture insertion requires a bundled public-domain edition.".into()),
    };
    if last < first.verse || last - first.verse >= 200 {
        return Err("Choose 1 to 200 verses in the selected chapter.".into());
    }
    let mut citation = format!("{} {}:{}", first.book, first.chapter, first.verse);
    if last != first.verse {
        citation.push_str(&format!("-{last}"));
    }
    let mut lines = vec![format!("{citation} ({}, {edition})", first.edition)];
    for n in first.verse..=last {
        let p = Passage {
            verse: n,
            ..first.clone()
        };
        let row = catalog.lookup(&p).ok_or_else(|| {
            format!(
                "{} {}:{n} unavailable in {}. Nothing inserted.",
                first.book, first.chapter, first.edition
            )
        })?;
        lines.push(format!("[{n}] {}", row.text));
    }
    Ok(lines.join("\n"))
}
