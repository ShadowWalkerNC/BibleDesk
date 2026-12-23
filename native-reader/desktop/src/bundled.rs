//! Embedded Bible catalog and integrity manifest shared by native desktop and loopback reader.
use bibledesk_native_reader::catalog::Catalog;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fmt::Write, io};

#[derive(Deserialize)]
struct Module {
    books: Vec<Book>,
}
#[derive(Deserialize)]
struct Book {
    book_name: String,
    chapters: Vec<Chapter>,
}
#[derive(Deserialize)]
struct Chapter {
    chapter: u16,
    verses: Vec<Verse>,
}
#[derive(Deserialize)]
struct Verse {
    verse: u16,
    text: String,
}

#[derive(Deserialize)]
pub(crate) struct Provenance {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) sha256: String,
    pub(crate) bytes: usize,
    pub(crate) verses: usize,
    pub(crate) repository_blob: String,
    pub(crate) source_url: String,
    pub(crate) source_revision: String,
    pub(crate) license_context: String,
    pub(crate) redistribution_status: String,
}
#[derive(Deserialize)]
struct Manifest { schema: u8, editions: Vec<Provenance> }

pub(crate) fn provenance(source: &str) -> io::Result<Provenance> {
    let manifest: Manifest = serde_json::from_str(include_str!("../../translation-manifest.json"))?;
    if manifest.schema != 1 { return Err(io::Error::other("Unsupported translation manifest")); }
    manifest.editions.into_iter().find(|p| p.id == source)
        .ok_or_else(|| io::Error::other("Choose ASV or WEB"))
}

fn validate(bytes: &[u8], p: &Provenance) -> io::Result<()> {
    if bytes.len() != p.bytes || format!("{:X}", Sha256::digest(bytes)) != p.sha256 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Bundled translation integrity check failed"));
    }
    Ok(())
}

/// Only explicitly bundled texts; never opens a file path.
pub(crate) fn edition(source: &str) -> io::Result<Catalog> {
    let json = match source {
        "ASV" => include_str!("../../../src/data/bibles/asv.json"),
        "WEB" => include_str!("../../../src/data/bibles/web.json"),
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Choose ASV or WEB",
            ));
        }
    };
    let p = provenance(source)?;
    validate(json.as_bytes(), &p)?;
    let module: Module = serde_json::from_str(json)?;
    let mut data = String::from("edition\tbook\tchapter\tverse\ttext\n");
    for book in module.books {
        for chapter in book.chapters {
            for verse in chapter.verses {
                if verse.text.is_empty() {
                    continue;
                }
                writeln!(
                    data,
                    "{source}\t{}\t{}\t{}\t{}",
                    book.book_name, chapter.chapter, verse.verse, verse.text
                )
                .unwrap();
            }
        }
    }
    let catalog = Catalog::parse(&data)?;
    if catalog.readings().len() != p.verses {
        return Err(io::Error::other("Bundled verse count differs from manifest"));
    }
    Ok(catalog)
}

#[test]
fn bundled_manifest_validates_exact_data() {
    for id in ["ASV", "WEB"] {
        let p = provenance(id).unwrap();
        assert_eq!(edition(id).unwrap().readings().len(), p.verses);
        assert!(validate(b"tampered", &p).is_err());
        assert!(p.source_revision.contains("Verified historical converter revision"));
        assert!(p.redistribution_status.contains("unverified") || p.redistribution_status.contains("review remains open"));
    }
}

