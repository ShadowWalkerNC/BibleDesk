pub mod cross_references;
pub mod study;
pub mod journal_selection;
pub mod reference;
pub mod profile_lock;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Passage {
    pub book: String,
    pub chapter: u16,
    pub verse: u16,
    pub edition: String,
}

fn valid_id(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 80
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '_')
}

impl Passage {
    pub fn new(book: &str, chapter: u16, verse: u16, edition: &str) -> io::Result<Self> {
        if !valid_id(book) || !valid_id(edition) || chapter == 0 || verse == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid passage address"));
        }
        Ok(Self { book: book.into(), chapter, verse, edition: edition.into() })
    }
    fn parse(line: &str) -> Option<Self> {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 5 || fields[0] != "v1" { return None; }
        Self::new(fields[1], fields[2].parse().ok()?, fields[3].parse().ok()?, fields[4]).ok()
    }
}

fn position_record(passage: &Passage) -> io::Result<String> {
    let validated = Passage::new(&passage.book, passage.chapter, passage.verse, &passage.edition)?;
    Ok(format!("\nv1\t{}\t{}\t{}\t{}\n",
        validated.book, validated.chapter, validated.verse, validated.edition))
}

/// Append only the address, never Scripture text or a study note.
/// A leading newline separates a previously interrupted record.
pub fn remember(path: &Path, passage: &Passage) -> io::Result<()> {
    let record = position_record(passage)?;
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(record.as_bytes())?;
    file.sync_data()
}

/// A native reader supplies its installed-catalog lookup here.
/// Missing/removed addresses fall back to the newest available complete record;
/// damaged records are skipped. Other I/O failures are returned, not hidden.
pub fn resume(path: &Path, available: impl Fn(&Passage) -> bool) -> io::Result<Option<Passage>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    // An unterminated last line is not a completed journal record.
    let complete = match bytes.iter().rposition(|b| *b == b'\n') {
        Some(end) => &bytes[..end],
        None => return Ok(None),
    };
    Ok(complete.rsplit(|b| *b == b'\n')
        .filter_map(|line| std::str::from_utf8(line).ok())
        .filter_map(Passage::parse)
        .find(available))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    fn fixture() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("bibledesk-native-test-{}-{}",
            std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
    }
    #[test]
    fn restores_exact_address_after_reopen() {
        let path = fixture();
        let first = Passage::new("Sample Book", 2, 4, "demo").unwrap();
        let second = Passage::new("Sample Book", 3, 7, "demo").unwrap();
        remember(&path, &first).unwrap();
        remember(&path, &second).unwrap();
        assert_eq!(resume(&path, |_| true).unwrap(), Some(second));
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn missing_catalog_and_corruption_fall_back() {
        let path = fixture();
        let first = Passage::new("Sample Book", 2, 4, "demo").unwrap();
        let second = Passage::new("Missing Book", 3, 7, "demo").unwrap();
        remember(&path, &first).unwrap();
        remember(&path, &second).unwrap();
        OpenOptions::new().append(true).open(&path).unwrap().write_all(b"invalid\nv1\tBroken\t1\t2\tdemo").unwrap();
        assert_eq!(resume(&path, |p| p.book == "Sample Book").unwrap(), Some(first));
        assert_eq!(resume(&path, |_| false).unwrap(), None);
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn absent_and_invalid_inputs() {
        assert_eq!(resume(&fixture(), |_| true).unwrap(), None);
        assert!(Passage::new("sample", 0, 1, "demo").is_err());
        assert!(Passage::new("injected\nrecord", 1, 1, "demo").is_err());
    }
}
pub mod catalog;
pub mod documents;
pub mod search;


#[test]
fn windows_journal_record() {
    let p = Passage::parse("v1\tRevelation\t22\t21\tWEB\r").unwrap();
    assert_eq!(p, Passage::new("Revelation", 22, 21, "WEB").unwrap());
}

#[cfg(feature = "local-study-json")]
pub mod prayer_store;

#[cfg(feature = "local-study-json")]
mod local_json;
#[cfg(feature = "local-study-json")]
pub mod reading_plan;

#[cfg(feature = "local-study-json")]
pub mod evidence;

#[cfg(feature = "local-study-json")]
pub mod study_context;

#[cfg(feature = "local-study-json")]
pub mod document_store;

#[cfg(feature = "local-study-json")]
pub mod publisher;
