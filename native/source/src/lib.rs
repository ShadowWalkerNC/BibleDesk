//! Offline chapter contract shared with the loopback API. No HTTP dependency for local readers.
use bibledesk_native_reader::{catalog::Catalog, Passage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io;
#[cfg(all(feature="clean-distribution",feature="server"))]
compile_error!("Clean desktop distribution is not a server profile");

#[cfg(all(
    feature = "public-web-only",
    any(
        feature = "sync-prototype",
        feature = "private-desktop-host",
        feature = "private-edition-client",
        feature = "church-pilot",
        feature = "mobile-preview"
    )
))]
compile_error!(
    "public-web-only cannot be combined with sync-prototype, private-desktop-host, private-edition-client, church-pilot, or mobile-preview"
);

#[cfg(all(feature = "private-edition-http", any(feature = "public-web-only", feature = "sync-prototype", feature = "private-desktop-host", feature = "private-edition-client", feature = "church-pilot", feature = "mobile-preview")))]
compile_error!("private-edition-http is a separate private read-only profile and cannot be combined with public WEB, sync, church, desktop host or mobile");

#[cfg(feature="private-edition-client")]
pub mod private_editions_client;

// Exact private local-only inputs; never compiled into the public WEB profile.
#[cfg(not(feature = "public-web-only"))]
pub mod private_editions;
#[cfg(not(feature = "public-web-only"))]
pub mod kjv_strongs;
#[cfg(not(feature = "public-web-only"))]
pub mod step_lexicon;

// Preserve beta.27's exact admission checks and catalog parser for private dual builds.
#[cfg(not(feature = "public-web-only"))]
#[allow(dead_code)]
#[path = "../baseline/native-reader/desktop/src/bundled.rs"]
mod bundled;

#[cfg(feature = "sync-prototype")]
#[path = "../baseline/native-reader/src/local_json.rs"]
mod local_json;
#[cfg(feature = "sync-prototype")]
pub mod sync;

#[cfg(feature = "mobile-preview")]
pub mod mobile;
#[cfg(feature = "server")]
pub mod server;

// Reuse the existing church domain and its exact serde helper. No second binary.
#[cfg(feature = "church-pilot")]
#[allow(dead_code)]
#[path = "../../church-server/src/church.rs"]
mod church;
#[cfg(feature = "church-pilot")]
#[path = "../../church-server/src/map_pairs.rs"]
mod map_pairs;

#[cfg(feature = "public-web-only")]
mod public_web {
    use super::{Catalog, Digest, Edition, Pack, Passage, Sha256};
    use serde::Deserialize;
    use std::{
        collections::{BTreeMap, BTreeSet},
        fmt::Write,
        io,
    };

    pub(super) const PUBLIC_WEB_MANIFEST_BYTES: &[u8] =
        include_bytes!("../public-web-manifest.json");
    pub(super) const PUBLIC_WEB_MANIFEST_SHA256: &str =
        "C9FC56416944C936E9EAE5624CD0E2F863F57FA18C1A0BAF5B617EA71CFF0A84";

    const REQUIRED_WEB_TITLE: &str = "World English Bible Classic \u{2014} 66-book selection";
    const REQUIRED_WEB_PATH: &str = "src/data/bibles/web.json";
    const REQUIRED_WEB_SHA256: &str =
        "FD0F5DC56569DFC32153DDFE140F31188B1DB5581B35E2A350D6B9CE3314C731";
    const REQUIRED_WEB_BYTES: usize = 6_316_321;
    const REQUIRED_WEB_BOOKS: usize = 66;
    const REQUIRED_WEB_CHAPTERS: usize = 1_189;
    const REQUIRED_WEB_VERSES: usize = 31_098;
    const REQUIRED_WEB_BLANKS: usize = 5;
    const REQUIRED_WEB_TOTAL_SLOTS: usize = 31_103;
    const REQUIRED_PUBLISHER_DATE: &str = "2026-12-25";
    const REQUIRED_SOURCE_URL: &str = "https://ebible.org/Scriptures/eng-web_vpl.zip";
    const REQUIRED_OMITTED_BOOKS: [&str; 15] = [
        "TOB", "JDT", "ESG", "WIS", "SIR", "BAR", "1MA", "2MA", "1ES", "MAN", "PS2", "3MA",
        "2ES", "4MA", "DAG",
    ];

    #[derive(Deserialize)]
    struct Module {
        books: Vec<Book>,
    }
    #[derive(Deserialize)]
    struct Book {
        book_name: String,
        chapters: Vec<ChapterRow>,
    }
    #[derive(Deserialize)]
    struct ChapterRow {
        chapter: u16,
        verses: Vec<VerseRow>,
    }
    #[derive(Deserialize)]
    struct VerseRow {
        verse: u16,
        text: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PublicManifest {
        schema: u8,
        edition_profile: String,
        editions: Vec<PublicEdition>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PublicEdition {
        id: String,
        title: String,
        path: String,
        sha256: String,
        bytes: usize,
        verses: usize,
        books: usize,
        chapters: usize,
        total_slots: usize,
        blank_slots: usize,
        publisher_date: String,
        repository_blob: String,
        source_url: String,
        source_revision: String,
        omitted_books: Vec<String>,
        omission_notice: String,
        license_context: String,
        redistribution_status: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PublicSlots {
        sha256: String,
        blanks: Vec<(String, u16, u16)>,
    }

    fn verified_manifest(bytes: &[u8]) -> io::Result<PublicEdition> {
        if format!("{:X}", Sha256::digest(bytes)) != PUBLIC_WEB_MANIFEST_SHA256 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Public WEB manifest identity mismatch",
            ));
        }
        let manifest: PublicManifest = serde_json::from_slice(bytes)?;
        if manifest.schema != 1
            || manifest.edition_profile != "public-web-only"
            || manifest.editions.len() != 1
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Public WEB manifest must declare schema 1, public-web-only profile, and WEB only",
            ));
        }
        let ed = manifest.editions.into_iter().next().unwrap();
        let omitted_ok = ed.omitted_books.len() == REQUIRED_OMITTED_BOOKS.len()
            && ed
                .omitted_books
                .iter()
                .zip(REQUIRED_OMITTED_BOOKS.iter())
                .all(|(actual, expected)| actual == expected);
        if ed.id != "WEB"
            || ed.title != REQUIRED_WEB_TITLE
            || ed.path != REQUIRED_WEB_PATH
            || ed.sha256 != REQUIRED_WEB_SHA256
            || ed.bytes != REQUIRED_WEB_BYTES
            || ed.books != REQUIRED_WEB_BOOKS
            || ed.chapters != REQUIRED_WEB_CHAPTERS
            || ed.verses != REQUIRED_WEB_VERSES
            || ed.blank_slots != REQUIRED_WEB_BLANKS
            || ed.total_slots != REQUIRED_WEB_TOTAL_SLOTS
            || ed.verses + ed.blank_slots != ed.total_slots
            || ed.publisher_date != REQUIRED_PUBLISHER_DATE
            || ed.source_url != REQUIRED_SOURCE_URL
            || !omitted_ok
            || ed.omission_notice.trim().is_empty()
            || ed.repository_blob.trim().is_empty()
            || ed.source_revision.trim().is_empty()
            || ed.license_context.trim().is_empty()
            || ed.redistribution_status.trim().is_empty()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Public WEB manifest metadata failed exact admission checks",
            ));
        }
        Ok(ed)
    }

    fn embedded_web_json() -> io::Result<&'static str> {
        #[cfg(translation_web)]
        {
            Ok(include_str!("../baseline/src/data/bibles/web.json"))
        }
        #[cfg(not(translation_web))]
        {
            Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Verified public WEB Classic pack is unavailable in this build. Supply the exact authorized web.json and rebuild.",
            ))
        }
    }

    pub(super) fn open_web() -> io::Result<Pack> {
        let p = verified_manifest(PUBLIC_WEB_MANIFEST_BYTES)?;
        let json = embedded_web_json()?;
        let raw = json.as_bytes();
        if raw.len() != p.bytes || format!("{:X}", Sha256::digest(raw)) != p.sha256 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Bundled WEB Classic integrity check failed",
            ));
        }
        let module: Module = serde_json::from_str(json)?;
        let book_count = module.books.len();
        let mut chapter_count = 0usize;
        let mut data = String::from("edition\tbook\tchapter\tverse\ttext\n");
        for book in module.books {
            for chapter in book.chapters {
                chapter_count += 1;
                for verse in chapter.verses {
                    if verse.text.is_empty() {
                        continue;
                    }
                    writeln!(
                        data,
                        "WEB\t{}\t{}\t{}\t{}",
                        book.book_name, chapter.chapter, verse.verse, verse.text
                    )
                    .unwrap();
                }
            }
        }
        let catalog = Catalog::parse(&data)?;
        if book_count != p.books || chapter_count != p.chapters || catalog.readings().len() != p.verses {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Bundled WEB Classic counts differ from manifest",
            ));
        }
        let mut slots: BTreeMap<String, PublicSlots> =
            serde_json::from_str(include_str!("../fixtures/public-web-blank-slots.json"))?;
        if slots.len() != 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Public WEB blank slot ledger must contain only WEB",
            ));
        }
        let slots = slots
            .remove("WEB")
            .filter(|s| s.sha256 == p.sha256 && s.blanks.len() == p.blank_slots)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Public WEB blank slot inventory does not match the edition",
                )
            })?;
        let mut seen = BTreeSet::new();
        for (book, ch, v) in &slots.blanks {
            if !seen.insert((book.as_str(), *ch, *v))
                || catalog.lookup(&Passage::new(book, *ch, *v, "WEB")?).is_some()
                || catalog.lookup(&Passage::new(book, *ch, 1, "WEB")?).is_none()
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid public WEB blank reference",
                ));
            }
        }
        if catalog.readings().len() + slots.blanks.len() != p.total_slots {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Public WEB total slot reconciliation failed",
            ));
        }
        Ok(Pack {
            catalog,
            info: Edition {
                id: p.id,
                title: p.title,
                sha256: p.sha256,
                populated_verses: p.verses,
                blank_slots: slots.blanks.len(),
                redistribution_status: p.redistribution_status,
                publisher_date: p.publisher_date,
                source_url: p.source_url,
                books: p.books,
                chapters: p.chapters,
                total_slots: p.total_slots,
                omitted_books: p.omitted_books,
                omission_notice: p.omission_notice,
                license_context: p.license_context,
            },
            blanks: slots.blanks,
        })
    }
}

pub const RELEASE_JSON: &str = include_str!("../release.json");
pub const API: &str = "v1";
pub const SCHEMA: &str = "bibledesk.reader.v1";

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Chapter {
    pub api: String,
    pub edition: String,
    pub book: String,
    pub chapter: u16,
    pub pack_sha256: String,
    pub verses: Vec<Verse>,
}
#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Verse {
    pub verse: u16,
    /// None serializes as JSON null only for a numbered empty slot in the exact source.
    pub text: Option<String>,
}

#[derive(Serialize)]
pub struct Edition {
    pub id: String,
    pub title: String,
    pub sha256: String,
    pub populated_verses: usize,
    pub blank_slots: usize,
    pub redistribution_status: String,
    #[cfg(feature = "public-web-only")]
    pub publisher_date: String,
    #[cfg(feature = "public-web-only")]
    pub source_url: String,
    #[cfg(feature = "public-web-only")]
    pub books: usize,
    #[cfg(feature = "public-web-only")]
    pub chapters: usize,
    #[cfg(feature = "public-web-only")]
    pub total_slots: usize,
    #[cfg(feature = "public-web-only")]
    pub omitted_books: Vec<String>,
    #[cfg(feature = "public-web-only")]
    pub omission_notice: String,
    #[cfg(feature = "public-web-only")]
    pub license_context: String,
}
struct Pack {
    catalog: Catalog,
    info: Edition,
    blanks: Vec<(String, u16, u16)>,
}
pub struct Reader {
    #[cfg(not(feature = "public-web-only"))]
    packs: [Pack; 2],
    #[cfg(feature = "public-web-only")]
    packs: [Pack; 1],
    catalog_sha256: String,
}
#[derive(Debug, PartialEq)]
pub enum ReadError {
    Invalid,
    Missing,
    #[cfg(feature = "public-web-only")]
    ForbiddenEdition,
}

pub fn catalog_id() -> String {
    #[cfg(feature = "public-web-only")]
    let bytes = public_web::PUBLIC_WEB_MANIFEST_BYTES;
    #[cfg(not(feature = "public-web-only"))]
    let bytes = include_bytes!("../baseline/native-reader/translation-manifest.json");
    format!("{:x}", Sha256::digest(bytes))
}

impl Reader {
    /// Verify admitted packs before accepting any request. Never infer blanks from another edition.
    pub fn open() -> io::Result<Self> {
        #[cfg(feature = "public-web-only")]
        {
            Ok(Self {
                packs: [public_web::open_web()?],
                catalog_sha256: catalog_id(),
            })
        }
        #[cfg(not(feature = "public-web-only"))]
        {
            let load = |id: &str| -> io::Result<Pack> {
                let catalog = bundled::edition(id)?;
                let p = bundled::provenance(id)?;
                // The native catalog omits empty rows, including the final WEB Romans 16 slot.
                // The sidecar has only addresses and the exact pack digest, never replacement text.
                #[derive(Deserialize)]
                struct Slots {
                    sha256: String,
                    blanks: Vec<(String, u16, u16)>,
                }
                let mut slots: std::collections::BTreeMap<String, Slots> =
                    serde_json::from_str(include_str!("../fixtures/blank-slots.json"))?;
                let slots = slots
                    .remove(id)
                    .filter(|s| s.sha256 == p.sha256)
                    .ok_or_else(|| {
                        io::Error::other("Blank slot inventory does not match the edition")
                    })?;
                for (book, ch, v) in &slots.blanks {
                    if catalog.lookup(&Passage::new(book, *ch, *v, id)?).is_some()
                        || catalog.lookup(&Passage::new(book, *ch, 1, id)?).is_none()
                    {
                        return Err(io::Error::other("Invalid blank reference"));
                    }
                }
                Ok(Pack {
                    catalog,
                    info: Edition {
                        id: p.id,
                        title: p.title,
                        sha256: p.sha256,
                        populated_verses: p.verses,
                        blank_slots: slots.blanks.len(),
                        redistribution_status: p.redistribution_status,
                    },
                    blanks: slots.blanks,
                })
            };
            Ok(Self {
                packs: [load("ASV")?, load("WEB")?],
                catalog_sha256: catalog_id(),
            })
        }
    }

    #[cfg(not(feature = "public-web-only"))]
    pub fn editions(&self) -> [&Edition; 2] {
        self.packs.each_ref().map(|p| &p.info)
    }

    #[cfg(feature = "public-web-only")]
    pub fn editions(&self) -> [&Edition; 1] {
        self.packs.each_ref().map(|p| &p.info)
    }

    pub fn chapter(&self, edition: &str, book: &str, chapter: u16) -> Result<Chapter, ReadError> {
        if edition.is_empty()
            || book.trim() != book
            || book.contains("  ")
            || !book.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' ')
            || !edition.bytes().all(|b| b.is_ascii_uppercase())
        {
            return Err(ReadError::Invalid);
        }
        #[cfg(feature = "public-web-only")]
        if edition != "WEB" {
            return Err(ReadError::ForbiddenEdition);
        }
        let address = Passage::new(book, chapter, 1, edition).map_err(|_| ReadError::Invalid)?;
        let pack = self
            .packs
            .iter()
            .find(|p| p.info.id == edition)
            .ok_or(ReadError::Missing)?;
        let mut row = pack.catalog.lookup(&address).ok_or(ReadError::Missing)?;
        let mut verses = Vec::new();
        while row.address.book == book && row.address.chapter == chapter {
            verses.push(Verse {
                verse: row.address.verse,
                text: Some(row.text.clone()),
            });
            let Some(next) = pack.catalog.next(&row.address) else {
                break;
            };
            row = next;
        }
        for (b, c, v) in &pack.blanks {
            if b == book && *c == chapter {
                verses.push(Verse {
                    verse: *v,
                    text: None,
                });
            }
        }
        verses.sort_unstable_by_key(|v| v.verse);
        Ok(Chapter {
            api: API.into(),
            edition: edition.into(),
            book: book.into(),
            chapter,
            pack_sha256: pack.info.sha256.clone(),
            verses,
        })
    }
}
