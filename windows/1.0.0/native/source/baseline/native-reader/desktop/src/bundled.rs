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
pub(crate) const STARTER_WEB:&str="ebible-eng-web-66-20261225-v1";
pub(crate) fn default_id()->&'static str{if cfg!(feature="clean-distribution"){STARTER_WEB}else{"ASV"}}
pub(crate) fn selectable(id:&str)->bool{if cfg!(feature="clean-distribution"){id==STARTER_WEB}else{matches!(id,"ASV"|"WEB")}}
pub(crate) fn reserved(id:&str)->bool{matches!(id,"ASV"|"WEB"|"demo")||id==STARTER_WEB}
pub(crate) const REVIEWED_EDITIONS: [&str; 5] = ["ASV", "WEB", "DBY", "YLT", "BSB"];
// Only the verified local reader creates these IDs. Never use a short
// translation label as a journal key for a newly admitted publisher file.
pub(crate) fn reviewed_key(code: &str, digest: &str) -> Option<String> {
    let key = format!("bdpack-{code}-{digest}");
    reviewed_parts(&key)?;
    Some(key)
}
pub(crate) fn reviewed_parts(id: &str) -> Option<(&str, &str)> {
    let (code, digest) = id.strip_prefix("bdpack-")?.split_once('-')?;
    if !cfg!(feature="clean-distribution") || code == "WEB" || !REVIEWED_EDITIONS.contains(&code)
        || digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    Some((code, digest))
}
pub(crate) fn display_id(id: &str) -> &str {
    if id == STARTER_WEB { "WEB Classic" } else { reviewed_parts(id).map_or(id, |(code, _)| code) }
}
#[cfg(feature="clean-distribution")]
#[inline(never)]
pub(crate) fn starter_bytes() -> &'static [u8] {
    static DATA: &[u8] = include_bytes!("../approved-web-classic.json");
    DATA
}
#[cfg(feature="clean-distribution")]
fn exact_starter()->io::Result<Catalog>{bibledesk_native_reader::publisher::Pack::open(STARTER_WEB,starter_bytes()).map(|p|p.into_catalog())}
pub(crate) fn provenance(source: &str) -> io::Result<Provenance> {
    #[cfg(feature="clean-distribution")]
    if source==STARTER_WEB{
        let ed=bibledesk_native_reader::publisher::registered(STARTER_WEB).ok_or_else(||io::Error::other("Publisher metadata unavailable"))?;
        return Ok(Provenance{id:ed.id.into(),title:ed.title.into(),sha256:ed.sha256.to_ascii_uppercase(),bytes:6316321,verses:ed.slots-ed.blanks,repository_blob:"Not a historical converter snapshot".into(),source_url:ed.source.into(),source_revision:format!("Publisher VPL 2026-12-25; archive {}",ed.archive_sha256),license_context:"Publisher-dedicated public-domain WEB Classic, 66-book selection; preserve text and name.".into(),redistribution_status:"Private clean-distribution review; publication requires release approval.".into()});
    }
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
    #[cfg(feature="clean-distribution")]
    if source==STARTER_WEB{static READY:std::sync::OnceLock<bool>=std::sync::OnceLock::new();return *READY.get_or_init(||exact_starter().is_ok());}
    if cfg!(feature="clean-distribution"){return false;}
    use std::sync::OnceLock;
    static ASV: OnceLock<bool> = OnceLock::new();
    static WEB: OnceLock<bool> = OnceLock::new();
    let cache = match source { "ASV" => &ASV, "WEB" => &WEB, _ => return false };
    *cache.get_or_init(|| embedded_json(source)
        .and_then(|text| provenance(source).and_then(|p| validate(text.as_bytes(), &p))).is_ok())
}

#[cfg(all(test,feature="clean-distribution"))]
#[test]
fn clean_starter_exact_dated_identity_and_no_legacy(){
    let c=edition(STARTER_WEB).unwrap();assert_eq!(c.readings().len(),31098);assert!(c.readings().iter().all(|r|r.address.edition==STARTER_WEB));assert!(c.lookup(&bibledesk_native_reader::Passage::new("Acts",8,37,STARTER_WEB).unwrap()).is_none());assert!(edition("ASV").is_err()&&edition("WEB").is_err()&&edition("demo").is_err());
}
/// Only explicitly bundled texts; never opens a file path.
pub(crate) fn edition(source: &str) -> io::Result<Catalog> {
    #[cfg(feature="clean-distribution")]
    {if source==STARTER_WEB{return exact_starter();}return Err(io::Error::new(io::ErrorKind::NotFound,"Historical edition unavailable in clean build; original notes retained."));}
    #[allow(unreachable_code)]
    let json = embedded_json(source)?;

    verified_catalog(source, json)
}

pub(crate) fn verified_catalog(source: &str, json: &str) -> io::Result<Catalog> {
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
    if cfg!(feature="clean-distribution"){return;}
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
    if cfg!(feature="clean-distribution"){assert!(!available("ASV")&&!available("WEB"));assert!(edition("ASV").is_err()&&edition("WEB").is_err());return;}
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

