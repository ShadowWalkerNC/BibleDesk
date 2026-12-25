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

// Reviewed local edition provenance only. A new pack/metadata version must be
// deliberately admitted; a mutable manifest cannot self-authorize changed text or rights.
const TRANSLATION_MANIFEST_SHA256:&str="81C6B9AABFFCF299686E0E642F10A42192C97DD3616B2D45DAE9FA5C764BC4D1";
fn verified_manifest(bytes:&[u8])->io::Result<Manifest>{
    if format!("{:X}",Sha256::digest(bytes))!=TRANSLATION_MANIFEST_SHA256{
        return Err(io::Error::new(io::ErrorKind::InvalidData,"Reviewed translation manifest identity mismatch"));
    }
    let manifest:Manifest=serde_json::from_slice(bytes)?;
    if manifest.schema!=1{return Err(io::Error::other("Unsupported translation manifest"));}
    Ok(manifest)
}
pub(crate) fn provenance(source: &str) -> io::Result<Provenance> {
    let manifest=verified_manifest(include_bytes!("../../translation-manifest.json"))?;
    manifest.editions.into_iter().find(|p| p.id == source)
        .ok_or_else(|| io::Error::other("Choose ASV or WEB"))
}

fn validate(bytes: &[u8], p: &Provenance) -> io::Result<()> {
    if bytes.len() != p.bytes || format!("{:X}", Sha256::digest(bytes)) != p.sha256 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Bundled translation integrity check failed"));
    }
    Ok(())
}

// A source-only build contains no replacement or synthetic Scripture.
// The cfgs are enabled only for exact reviewed local bytes and manifest.
fn embedded_json(source: &str) -> io::Result<&'static str> {
    match source {
        #[cfg(translation_asv)]
        "ASV" => Ok(include_str!("../../../src/data/bibles/asv.json")),
        #[cfg(translation_web)]
        "WEB" => Ok(include_str!("../../../src/data/bibles/web.json")),
        _ if matches!(source, "ASV" | "WEB") => Err(io::Error::new(io::ErrorKind::NotFound,
            "Reviewed local translation is unavailable in this build. Supply the exact authorized local input and rebuild, or use an explicitly imported licensed edition.")),
        _ => Err(io::Error::new(io::ErrorKind::InvalidInput, "Choose ASV or WEB")),
    }
}

pub(crate) fn available(source: &str) -> bool {
    use std::sync::OnceLock;
    static ASV: OnceLock<bool> = OnceLock::new();
    static WEB: OnceLock<bool> = OnceLock::new();
    let cache = match source { "ASV" => &ASV, "WEB" => &WEB, _ => return false };
    *cache.get_or_init(|| embedded_json(source)
        .and_then(|text| provenance(source).and_then(|p| validate(text.as_bytes(), &p))).is_ok())
}

/// Only explicitly bundled texts; never opens a file path.
pub(crate) fn edition(source: &str) -> io::Result<Catalog> {
    let json = embedded_json(source)?;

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
        if available(id) { assert_eq!(edition(id).unwrap().readings().len(), p.verses); }
        assert!(validate(b"tampered", &p).is_err());
        assert!(p.source_revision.contains("Verified historical converter revision"));
        assert!(p.redistribution_status.contains("unverified") || p.redistribution_status.contains("review remains open"));
    }
}


#[test]
fn translation_manifest_rights_and_pack_identity_cannot_self_authorize(){
    let raw=include_str!("../../translation-manifest.json");
    assert_eq!(verified_manifest(raw.as_bytes()).unwrap().editions.len(),2);
    let rights=raw.replace("public redistribution approval not established.","public redistribution approved.");
    assert_ne!(rights,raw);assert!(verified_manifest(rights.as_bytes()).is_err());
    let digest=raw.replace("D186F1AFFD7779D7FB129E0F57F6B5FE3F83FB1EEAD98F5C27C619D13BFA520E",&"0".repeat(64));
    assert_ne!(digest,raw);assert!(verified_manifest(digest.as_bytes()).is_err());
}

#[test]
fn bundled_absent_editions_are_not_substituted() {
    for (id, expected) in [("ASV", cfg!(translation_asv)), ("WEB", cfg!(translation_web))] {
        assert_eq!(available(id), expected, "exact admission state");
        if !expected {
            let error = match edition(id) { Err(e) => e, Ok(_) => panic!("missing edition returned a substitute") };
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
            assert!(error.to_string().contains("unavailable"));
            assert_eq!(provenance(id).unwrap().id, id);
        }
    }
    assert!(!available("demo"));
    assert!(edition("demo").is_err());
}

