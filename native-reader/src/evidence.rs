use crate::{Passage, catalog::Catalog};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX: usize = 256 * 1024;
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    version: u8,
    records: Vec<Record>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub id: String,
    pub kind: Kind,
    pub source: Source,
    pub observation: String,
    pub interpretation: String,
    pub uncertainty: String,
    pub links: Vec<Link>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    HistoricalGeography,
    ArchaeologicalObservation,
    HistoricalDocument,
    ScientificMeasurement,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub title: String,
    pub publisher: String,
    pub url: String,
    pub date: String,
    pub role: Role,
    pub license: Option<String>,
    pub redistribution: Reuse,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Gazetteer,
    InstitutionalSynthesis,
    PrimaryReport,
    Dataset,
}
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Reuse {
    AttributionRequired,
    CitationOnly,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub osis: String,
    pub relation: Relation,
    pub basis: String,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    MentionsPlace,
    RegionalContext,
    ContextOnly,
}
pub struct Evidence {
    records: Vec<Record>,
    links: BTreeMap<String, Vec<usize>>,
}
fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
fn secure_url(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    s.len() <= 512
        && s.is_ascii()
        && !s
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        && !s.contains('\\')
        && host.contains('.')
        && host.split('.').all(|part| {
            !part.is_empty()
                && part.as_bytes()[0].is_ascii_alphanumeric()
                && part
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && !host.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && !host.to_ascii_lowercase().ends_with(".local")
}
fn date(s: &str) -> bool {
    let a: Vec<_> = s.split('-').collect();
    if !matches!(a.len(), 1..=3)
        || a[0].len() != 4
        || a.iter().skip(1).any(|v| v.len() != 2)
        || a.iter().any(|v| !v.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    let y: u16 = a[0].parse().unwrap();
    if y == 0 {
        return false;
    }
    if a.len() == 1 {
        return true;
    }
    let m: u8 = a[1].parse().unwrap();
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    a.len() == 2 || matches!(a[2].parse::<u8>(),Ok(d) if (1..=days).contains(&d))
}
const NAMES: &str = "Genesis|Exodus|Leviticus|Numbers|Deuteronomy|Joshua|Judges|Ruth|1 Samuel|2 Samuel|1 Kings|2 Kings|1 Chronicles|2 Chronicles|Ezra|Nehemiah|Esther|Job|Psalms|Proverbs|Ecclesiastes|Song of Solomon|Isaiah|Jeremiah|Lamentations|Ezekiel|Daniel|Hosea|Joel|Amos|Obadiah|Jonah|Micah|Nahum|Habakkuk|Zephaniah|Haggai|Zechariah|Malachi|Matthew|Mark|Luke|John|Acts|Romans|1 Corinthians|2 Corinthians|Galatians|Ephesians|Philippians|Colossians|1 Thessalonians|2 Thessalonians|1 Timothy|2 Timothy|Titus|Philemon|Hebrews|James|1 Peter|2 Peter|1 John|2 John|3 John|Jude|Revelation";
const OSIS: &str = "Gen Exod Lev Num Deut Josh Judg Ruth 1Sam 2Sam 1Kgs 2Kgs 1Chr 2Chr Ezra Neh Esth Job Ps Prov Eccl Song Isa Jer Lam Ezek Dan Hos Joel Amos Obad Jonah Mic Nah Hab Zeph Hag Zech Mal Matt Mark Luke John Acts Rom 1Cor 2Cor Gal Eph Phil Col 1Thess 2Thess 1Tim 2Tim Titus Phlm Heb Jas 1Pet 2Pet 1John 2John 3John Jude Rev";
fn valid_osis(s: &str) -> bool {
    let mut p = s.split('.');
    let Some(book) = p.next() else { return false };
    OSIS.split_whitespace().any(|b| b == book)
        && p.next().is_some_and(pos)
        && p.next().is_some_and(pos)
        && p.next().is_none()
}
fn pos(s: &str) -> bool {
    !s.starts_with('0')
        && !s.is_empty()
        && s.bytes().all(|b| b.is_ascii_digit())
        && s.parse::<u16>().is_ok()
}
fn passage_key(p: &Passage) -> Option<String> {
    let book = if p.book.eq_ignore_ascii_case("Psalm") {
        "Psalms"
    } else {
        &p.book
    };
    let idx = NAMES
        .split('|')
        .position(|n| n.eq_ignore_ascii_case(book))?;
    Some(format!(
        "{}.{}.{}",
        OSIS.split_whitespace().nth(idx)?,
        p.chapter,
        p.verse
    ))
}
impl Evidence {
    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX {
            return Err("Evidence pack exceeds 256 KiB".into());
        }
        let pack: Pack = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if pack.version != 1 || pack.records.is_empty() || pack.records.len() > 128 {
            return Err("Unsupported version or record count".into());
        }
        let mut ids = BTreeSet::new();
        let mut links = BTreeMap::<String, Vec<usize>>::new();
        for (i, r) in pack.records.iter().enumerate() {
            let s = &r.source;
            if !text(&r.id, 80)
                || !r.id.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
                || !r
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !ids.insert(&r.id)
                || !text(&s.title, 256)
                || !text(&s.publisher, 128)
                || !secure_url(&s.url)
                || !date(&s.date)
                || s.license.as_ref().is_some_and(|x| !text(x, 100))
                || (s.redistribution == Reuse::AttributionRequired
                    && !matches!(s.license.as_deref(), Some("CC-BY-3.0" | "CC-BY-4.0")))
                || ![&r.observation, &r.interpretation, &r.uncertainty]
                    .iter()
                    .all(|x| text(x, 1500))
                || r.links.is_empty()
                || r.links.len() > 32
            {
                return Err(format!("Invalid provenance or fields in record {}", i + 1));
            }
            let mut seen = BTreeSet::new();
            for l in &r.links {
                if !valid_osis(&l.osis) || !text(&l.basis, 400) || !seen.insert(&l.osis) {
                    return Err(format!("Invalid passage link in record {}", i + 1));
                }
                links.entry(l.osis.clone()).or_default().push(i)
            }
        }
        Ok(Self {
            records: pack.records,
            links,
        })
    }
    pub fn available_anchors(catalog: &Catalog, r: &Record) -> Vec<Passage> {
        let Some(first) = catalog.first() else {
            return vec![];
        };
        r.links
            .iter()
            .filter_map(|link| {
                let mut parts = link.osis.split('.');
                let osis = parts.next()?;
                let i = OSIS.split_whitespace().position(|b| b == osis)?;
                let book = NAMES.split('|').nth(i)?;
                let p = Passage::new(
                    book,
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                    &first.address.edition,
                )
                .ok()?;
                catalog.lookup(&p).is_some().then_some(p)
            })
            .collect()
    }
    // Only contextual relationships are representable; none asserts that an event occurred.
    pub fn by_passage(&self, catalog: &Catalog, p: &Passage) -> Vec<&Record> {
        if catalog.lookup(p).is_none() {
            return vec![];
        }
        passage_key(p)
            .and_then(|key| self.links.get(&key))
            .into_iter()
            .flatten()
            .map(|i| &self.records[*i])
            .collect()
    }
    pub fn search(&self, catalog: &Catalog, q: &str) -> Vec<&Record> {
        let q = q.trim().to_lowercase();
        if !text(&q, 128) {
            return vec![];
        }
        self.records
            .iter()
            .filter(|r| !Self::available_anchors(catalog, r).is_empty())
            .filter(|r| {
                [
                    &r.id,
                    &r.source.title,
                    &r.source.publisher,
                    &r.observation,
                    &r.interpretation,
                    &r.uncertainty,
                ]
                .iter()
                .any(|s| s.to_lowercase().contains(&q))
            })
            .take(32)
            .collect()
    }
}

/// Private registration records only an explicitly chosen source identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalRegistration {
    pub version: u8,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub source_records: usize,
    pub provenance: String,
}
const PROVENANCE: &str =
    "User-selected local v1 evidence; declared source metadata is pinned by the file digest.";
fn lexical_path(source: &str) -> Result<std::path::PathBuf, String> {
    use std::path::Path;
    let s = source.trim().trim_matches('"');
    if s.replace('/', "\\").starts_with("\\\\") {
        return Err("Network or device path not permitted.".into());
    }
    let p = std::path::absolute(Path::new(s)).map_err(|e| e.to_string())?;
    if !p
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        || p.to_str().is_none()
    {
        return Err("Choose a local Unicode .json file path.".into());
    }
    Ok(p)
}
fn checked_local(path: &std::path::Path) -> Result<(), String> {
    for parent in path.ancestors() {
        let m = std::fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
        if m.file_type().is_symlink() {
            return Err("Linked paths are not supported for evidence.".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return Err("Reparse paths are not supported for evidence.".into());
            }
        }
    }
    let p = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    if p.to_string_lossy()
        .to_ascii_uppercase()
        .starts_with("\\\\?\\UNC\\")
    {
        return Err("Network evidence files are not permitted.".into());
    }
    #[cfg(not(windows))]
    let _ = p;
    Ok(())
}
impl LocalRegistration {
    /// Validate the metadata independently of availability, to keep missing files registered.
    pub fn validate(&self) -> Result<(), String> {
        let p = lexical_path(&self.path)?;
        if !std::path::Path::new(&self.path).is_absolute()
            || p.to_str() != Some(self.path.as_str())
            || self.version != 1
            || self.bytes == 0
            || self.bytes > MAX as u64
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'A'..=b'F').contains(&c))
            || self.source_records == 0
            || self.source_records > 128
            || self.provenance != PROVENANCE
        {
            return Err("Invalid saved evidence registration.".into());
        }
        Ok(())
    }
    /// Load one explicitly supplied trusted local file. Hash precisely the bytes that are parsed.
    pub fn inspect(source: &str) -> Result<(Self, Evidence), String> {
        use sha2::{Digest, Sha256};
        use std::io::Read;
        let path = lexical_path(source)?;
        checked_local(&path)?;
        let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("Expected a regular evidence file.".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let evidence = Evidence::load(&bytes)?;
        let registration = Self {
            version: 1,
            path: path.to_str().expect("Unicode checked").to_owned(),
            bytes: bytes.len() as u64,
            sha256: format!("{:X}", Sha256::digest(&bytes)),
            source_records: evidence.records.len(),
            provenance: PROVENANCE.into(),
        };
        Ok((registration, evidence))
    }
    pub fn reopen(&self) -> Result<Evidence, String> {
        self.reattach(&self.path).map(|(_, data)| data)
    }
    pub fn reattach(&self, source: &str) -> Result<(Self, Evidence), String> {
        self.validate()?;
        let (candidate, evidence) = Self::inspect(source)?;
        if candidate.bytes != self.bytes
            || candidate.sha256 != self.sha256
            || candidate.source_records != self.source_records
        {
            return Err("Evidence file bytes changed. Restore the exact collection or explicitly forget its registration before importing a different collection.".into());
        }
        Ok((candidate, evidence))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        br#"{"version":1,"records":[{"id":"fictional-place-check","kind":"historical_geography","source":{"title":"Synthetic location","publisher":"Fixture","url":"https://example.org/reference","date":"2024-02-29","role":"gazetteer","license":"CC-BY-4.0","redistribution":"attribution_required"},"observation":"Synthetic place observation","interpretation":"Context only","uncertainty":"Not proof","links":[{"osis":"Josh.6.1","relation":"mentions_place","basis":"Fixture anchor"}]}]}"#.to_vec()
    }
    #[test]
    fn verifies_passage_availability_and_rejects_bad_fields() {
        let c = Catalog::parse(
            "edition\tbook\tchapter\tverse\ttext\nWORK\tJoshua\t6\t1\tFictional text\n",
        )
        .unwrap();
        let p = Passage::new("Joshua", 6, 1, "WORK").unwrap();
        let e = Evidence::load(&fixture()).unwrap();
        assert_eq!(e.by_passage(&c, &p).len(), 1);
        assert_eq!(e.search(&c, "place").len(), 1);
        assert!(e.by_passage(&Catalog::demo(), &p).is_empty());
        assert!(e.search(&Catalog::demo(), "place").is_empty());
        let original: serde_json::Value = serde_json::from_slice(&fixture()).unwrap();
        for (path, val) in [
            ("/records/0/source/url", "javascript:alert(1)"),
            (
                "/records/0/source/url",
                "https://real.example@wrong.example/",
            ),
            ("/records/0/source/title", ""),
            ("/records/0/links/0/relation", "proves_event"),
            ("/records/0/links/0/osis", "Josh.0.1"),
        ] {
            let mut invalid = original.clone();
            *invalid.pointer_mut(path).unwrap() = val.into();
            assert!(Evidence::load(&serde_json::to_vec(&invalid).unwrap()).is_err());
        }
    }
}
