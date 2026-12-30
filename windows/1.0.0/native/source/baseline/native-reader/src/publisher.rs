//! Private review of the dated eBible.org VPL candidates. No discovery or fallback.
use crate::{
    catalog::{Catalog, Reading},
    Passage,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, io};

#[derive(Debug)]
pub struct Edition {
    pub id: &'static str,
    pub title: &'static str,
    pub source: &'static str,
    pub sha256: &'static str,
    pub slots: usize,
    pub blanks: usize,
    /// Historical labels are comparison inputs only, never aliases for this ID.
    pub historical_id: &'static str,
    pub historical_sha256: &'static str,
    pub archive_sha256: &'static str,
    pub vpl_sha256: &'static str,
    bytes: usize,
}

pub const REVISION: &str = "2026-12-25";
pub const CANON: &str = "protestant-66";
pub const CREDIT: &str =
    "eBible.org, plain-text 66-book selection. Other books and formatting are not included.";
// Each ID fixes its own publisher numbering, canon, payload and revision.
// ASV and WEB remain the original historical pack identifiers.
pub static EDITIONS: [Edition; 2] = [
    Edition {
        id: "ebible-eng-asv-66-20261225-v1",
        historical_id: "ASV",
        historical_sha256: "203d5e9a4c31d20493b0facec055765267788904fd8b244024fbc525195b2e00",
        archive_sha256: "8e6cf021ebc18e10865fbd53a908950ea3992f9e63060d835dd65b35a20389ca",
        vpl_sha256: "8924ef74086d572425b1e335f531c7c529a561969e5c851e456b84c2ce6ad858",
        title: "American Standard Version (1901)",
        source: "https://ebible.org/Scriptures/eng-asv_vpl.zip",
        sha256: "21c75042fd6822cd3512ce5208652e3e720d10d9aaa67b4218994715b4f1012a",
        slots: 31102,
        blanks: 16,
        bytes: 6449718,
    },
    Edition {
        id: "ebible-eng-web-66-20261225-v1",
        historical_id: "WEB",
        historical_sha256: "d186f1affd7779d7fb129e0f57f6b5fe3f83fb1eead98f5c27c619d13bfa520e",
        archive_sha256: "47d9b75b92862233a200192b5b9d9eb9d4d76a5f18d985c0a95effd5c011927e",
        vpl_sha256: "1bb33b7f94b54c8dc57a38c6f105672c8757339915c5ff52e9db10e852338b21",
        title: "World English Bible Classic (66-book selection)",
        source: "https://ebible.org/Scriptures/eng-web_vpl.zip",
        sha256: "fd0f5dc56569dfc32153ddfe140f31188b1db5581b35e2a350d6b9ce3314c731",
        slots: 31103,
        blanks: 5,
        bytes: 6316321,
    },
];

pub fn registered(id: &str) -> Option<&'static Edition> {
    EDITIONS.iter().find(|e| e.id == id)
}

#[derive(Deserialize)]
struct Module {
    id: String,
    name: String,
    books: Vec<Book>,
}
#[derive(Deserialize)]
struct Book {
    book_id: String,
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

pub struct Pack {
    edition: &'static Edition,
    catalog: Catalog,
    // Contiguous slot numbers are validated before a missing row can mean blank.
    books: HashMap<String, (String, Vec<u16>)>,
}

impl Pack {
    /// Limit the sidecar read before hashing. Reject extra bytes and never try another edition.
    pub fn read_verified(id: &str, input: impl io::Read) -> io::Result<Self> {
        use io::Read;
        let edition =
            registered(id).ok_or_else(|| io::Error::other("Unknown publisher edition"))?;
        let mut bytes = Vec::with_capacity(edition.bytes + 1);
        input
            .take(edition.bytes as u64 + 1)
            .read_to_end(&mut bytes)?;
        Self::open(id, &bytes)
    }

    pub fn open(id: &str, bytes: &[u8]) -> io::Result<Self> {
        let edition =
            registered(id).ok_or_else(|| io::Error::other("Unknown publisher edition"))?;
        if bytes.len() != edition.bytes || format!("{:x}", Sha256::digest(bytes)) != edition.sha256
        {
            return Err(io::Error::other("Publisher pack identity mismatch"));
        }
        let data: Module = serde_json::from_slice(bytes)?;
        if data.id != edition.historical_id || data.name != edition.title || data.books.len() != 66
        {
            return Err(io::Error::other("Publisher metadata mismatch"));
        }
        let mut books = HashMap::new();
        let mut rows = Vec::with_capacity(edition.slots - edition.blanks);
        let mut blanks = 0;
        for book in data.books {
            let mut counts = Vec::new();
            for ch in book.chapters {
                if ch.chapter as usize != counts.len() + 1 || ch.verses.is_empty() {
                    return Err(io::Error::other("Invalid publisher chapter"));
                }
                counts.push(
                    u16::try_from(ch.verses.len())
                        .map_err(|_| io::Error::other("Chapter too long"))?,
                );
                for (i, v) in ch.verses.into_iter().enumerate() {
                    if v.verse as usize != i + 1 {
                        return Err(io::Error::other("Invalid publisher verse slot"));
                    }
                    if v.text.is_empty() {
                        blanks += 1;
                        continue;
                    }
                    rows.push(Reading {
                        address: Passage::new(&book.book_name, ch.chapter, v.verse, id)?,
                        text: v.text,
                    });
                }
            }
            if books
                .insert(book.book_id, (book.book_name, counts))
                .is_some()
            {
                return Err(io::Error::other("Duplicate publisher book"));
            }
        }
        if blanks != edition.blanks || rows.len() + blanks != edition.slots {
            return Err(io::Error::other("Publisher slot count mismatch"));
        }
        Ok(Self {
            edition,
            catalog: Catalog::indexed(rows),
            books,
        })
    }

    pub fn edition(&self) -> &'static Edition {
        self.edition
    }
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Transfer the already verified rows, preserving every dated Passage ID.
    pub fn into_catalog(self) -> Catalog {
        self.catalog
    }

    /// Compare explicitly at a historical coordinate. This never creates a new
    /// study address or transfers annotations. Each position includes blank slots.
    pub fn compare_chapter(
        &self,
        original: &Passage,
        historical_sha256: &str,
    ) -> io::Result<Vec<Option<&str>>> {
        let ed = self.edition;
        if original.edition != ed.historical_id
            || !historical_sha256.eq_ignore_ascii_case(ed.historical_sha256)
        {
            return Err(io::Error::other("Historical edition identity mismatch"));
        }
        let (code, (_, lengths)) = self
            .books
            .iter()
            .find(|(_, (name, _))| *name == original.book)
            .ok_or_else(|| io::Error::other("No exact publisher book"))?;
        let end = original
            .chapter
            .checked_sub(1)
            .and_then(|index| lengths.get(index as usize))
            .copied()
            .ok_or_else(|| io::Error::other("No exact publisher chapter"))?;
        if original.verse == 0 || original.verse > end {
            return Err(io::Error::other("No exact publisher slot"));
        }
        Ok(self
            .resolve(ed.id, ed.sha256, code, original.chapter, 1, end)?
            .into_iter()
            .map(|slot| slot.map(|row| row.text.as_str()))
            .collect())
    }

    /// Resolve only against the exact saved revision. None is a numbered blank.
    /// Keep unresolved records with their original identity outside this reader.
    pub fn resolve(
        &self,
        id: &str,
        sha256: &str,
        book_id: &str,
        chapter: u16,
        first: u16,
        last: u16,
    ) -> io::Result<Vec<Option<&Reading>>> {
        if id != self.edition.id || sha256 != self.edition.sha256 {
            return Err(io::Error::other("Unresolved edition revision"));
        }
        let (name, counts) = self
            .books
            .get(book_id)
            .ok_or_else(|| io::Error::other("Unknown book ID"))?;
        if chapter == 0
            || first == 0
            || last < first
            || last > counts.get(chapter as usize - 1).copied().unwrap_or(0)
        {
            return Err(io::Error::other("Invalid passage range"));
        }
        (first..=last)
            .map(|verse| {
                let address = Passage::new(name, chapter, verse, id)?;
                Ok(self.catalog.lookup(&address))
            })
            .collect()
    }
}

/// A portable location, never the identity of a user's annotation.
/// The edition identifies the publisher's exact numbering for this revision.
#[derive(Debug, serde::Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub edition_id: String,
    pub sha256: String,
    pub canon: String,
    pub versification: String,
    pub book_id: String,
    pub chapter: u16,
    pub first: u16,
    pub last: u16,
}

impl Pack {
    /// Never translate a historical reference by matching only the display name.
    pub fn anchor(&self, passage: &Passage, last: u16) -> io::Result<Anchor> {
        let book_id = self
            .books
            .iter()
            .find(|(_, (name, _))| *name == passage.book)
            .map(|(id, _)| id)
            .ok_or_else(|| io::Error::other("Unknown book name"))?;
        let anchor = Anchor {
            edition_id: passage.edition.clone(),
            sha256: self.edition.sha256.into(),
            canon: CANON.into(),
            versification: self.edition.id.into(),
            book_id: book_id.clone(),
            chapter: passage.chapter,
            first: passage.verse,
            last,
        };
        self.restore(&anchor)?;
        Ok(anchor)
    }

    pub fn restore(&self, anchor: &Anchor) -> io::Result<Vec<Option<&Reading>>> {
        if anchor.canon != CANON || anchor.versification != self.edition.id {
            return Err(io::Error::other("Unresolved canon or numbering"));
        }
        self.resolve(
            &anchor.edition_id,
            &anchor.sha256,
            &anchor.book_id,
            anchor.chapter,
            anchor.first,
            anchor.last,
        )
    }
}

#[cfg(test)]
mod tests;
