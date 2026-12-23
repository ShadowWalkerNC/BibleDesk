//! The native notes/bookmarks journal. No GUI, network, or provider dependency.
//! Callers that write a profile must hold the corresponding ProfileLock for
//! the entire session. This narrower file lock and exact snapshot check help
//! reject competing writes; neither is protection from malicious file edits.
use crate::Passage;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

const MAX_JOURNAL_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Default, Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    pub marked: bool,
    pub note: String,
}

pub fn study_path(journal: &Path) -> PathBuf {
    let mut name = journal.as_os_str().to_owned();
    name.push(".study");
    name.into()
}

pub struct StudyRepository {
    path: PathBuf,
    entries: Vec<(Passage, Entry)>,
    snapshot: Vec<u8>,
}

fn bounded_read(file: &mut File) -> io::Result<Vec<u8>> {
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Expected a regular study file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_JOURNAL_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_JOURNAL_BYTES {
        return Err(io::Error::other(
            "Study journal exceeds 32 MiB; back it up before continuing",
        ));
    }
    Ok(bytes)
}
fn update(entries: &mut Vec<(Passage, Entry)>, p: Passage, e: Entry) {
    entries.retain(|(a, _)| a != &p);
    if e.marked || !e.note.is_empty() {
        entries.push((p, e));
    }
}
fn decode(bytes: &[u8]) -> io::Result<Vec<(Passage, Entry)>> {
    let data =
        std::str::from_utf8(bytes).map_err(|_| io::Error::other("Invalid UTF-8 study journal"))?;
    if !data.is_empty() && !data.ends_with('\n') {
        return Err(io::Error::other("Incomplete final record."));
    }
    let mut entries = Vec::new();
    for (i, line) in data.lines().enumerate() {
        let invalid = || io::Error::other(format!("Invalid record on line {}.", i + 1));
        let fields: Vec<_> = line.splitn(7, '\t').collect();
        let ["study1", edition, book, ch, v, flag, text] = fields.as_slice() else {
            return Err(invalid());
        };
        let p = Passage::new(
            book,
            ch.parse().map_err(|_| invalid())?,
            v.parse().map_err(|_| invalid())?,
            edition,
        )?;
        let marked = match *flag {
            "1" => true,
            "0" => false,
            _ => return Err(invalid()),
        };
        let note = text
            .replace("%0A", "\n")
            .replace("%0D", "\r")
            .replace("%25", "%");
        update(&mut entries, p, Entry { marked, note });
    }
    Ok(entries)
}

impl StudyRepository {
    /// Read existing legacy records without creating a file. Fail closed on
    /// malformed or interrupted records; do not erase or reconstruct history.
    pub fn open(journal: &Path) -> io::Result<Self> {
        let path = study_path(journal);
        let bytes = match File::open(&path) {
            Ok(mut f) => bounded_read(&mut f)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let entries = decode(&bytes)?;
        Ok(Self {
            path,
            entries,
            snapshot: bytes,
        })
    }
    pub fn entries(&self) -> &[(Passage, Entry)] {
        &self.entries
    }
    pub fn entry(&self, p: &Passage) -> Entry {
        self.entries
            .iter()
            .find(|(a, _)| a == p)
            .map(|(_, e)| e.clone())
            .unwrap_or_default()
    }
    pub fn belongs_to(&self, journal: &Path) -> bool {
        self.path == study_path(journal)
    }
    /// Append one validated record, including an empty/unmarked tombstone.
    /// A complete original byte snapshot detects same-length stale edits as
    /// well as appended data. Hold the application profile lock as documented.
    pub fn save(&mut self, p: &Passage, e: Entry) -> io::Result<()> {
        let p = Passage::new(&p.book, p.chapter, p.verse, &p.edition)?;
        let text = e
            .note
            .replace('%', "%25")
            .replace('\r', "%0D")
            .replace('\n', "%0A");
        let line = format!(
            "study1\t{}\t{}\t{}\t{}\t{}\t{}\n",
            p.edition,
            p.book,
            p.chapter,
            p.verse,
            u8::from(e.marked),
            text
        );
        if self.snapshot.len().saturating_add(line.len()) as u64 > MAX_JOURNAL_BYTES {
            return Err(io::Error::other(
                "Study journal exceeds 32 MiB; back it up before continuing",
            ));
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .read(true)
            .open(&self.path)?;
        file.try_lock()
            .map_err(|_| io::Error::other("Study file busy. Try again."))?;
        file.seek(SeekFrom::Start(0))?;
        if bounded_read(&mut file)? != self.snapshot {
            return Err(io::Error::other(
                "Study file changed. Copy your draft and reopen.",
            ));
        }
        file.write_all(line.as_bytes())?;
        file.sync_data()?;
        self.snapshot.extend_from_slice(line.as_bytes());
        update(&mut self.entries, p, e);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(id: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "bd-core-study-{id}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        root.join("fixture.state")
    }
    fn p() -> Passage {
        Passage::new("John", 3, 16, "ASV").unwrap()
    }
    #[test]
    fn legacy_roundtrip_and_tombstones() {
        let journal = fixture("roundtrip");
        let path = study_path(&journal);
        let _guard = crate::profile_lock::ProfileLock::acquire(&journal).unwrap();
        let mut repo = StudyRepository::open(&journal).unwrap();
        assert!(!path.exists());
        let entry = Entry {
            marked: true,
            note: "literal %0A and %25\nsecond\r\nUnicode: α\tcolumn".into(),
        };
        repo.save(&p(), entry.clone()).unwrap();
        assert_eq!(StudyRepository::open(&journal).unwrap().entry(&p()), entry);
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .starts_with("study1\tASV\tJohn\t3\t16\t1\t")
        );
        repo.save(&p(), Entry::default()).unwrap();
        assert!(
            StudyRepository::open(&journal)
                .unwrap()
                .entries()
                .is_empty()
        );
    }
    #[test]
    fn stale_equal_length_edit_refused() {
        let j = fixture("stale");
        let path = study_path(&j);
        let _guard = crate::profile_lock::ProfileLock::acquire(&j).unwrap();
        let mut repo = StudyRepository::open(&j).unwrap();
        repo.save(
            &p(),
            Entry {
                marked: true,
                note: "abc".into(),
            },
        )
        .unwrap();
        let old = std::fs::read_to_string(&path).unwrap();
        let changed = old.replace("abc", "xyz");
        assert_eq!(old.len(), changed.len());
        std::fs::write(&path, &changed).unwrap();
        assert!(repo.save(&p(), Entry::default()).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), changed);
        assert_eq!(repo.entry(&p()).note, "abc");
        assert_eq!(StudyRepository::open(&j).unwrap().entry(&p()).note, "xyz");
    }
    #[test]
    fn corrupt_and_oversized_journals_fail_closed() {
        let j = fixture("corrupt");
        let path = study_path(&j);
        let bad = b"study1\tASV\tJohn\t3\t16\t1\tcut";
        std::fs::write(&path, bad).unwrap();
        assert!(StudyRepository::open(&j).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bad);
        let file = File::options().write(true).open(&path).unwrap();
        file.set_len(MAX_JOURNAL_BYTES + 1).unwrap();
        assert!(StudyRepository::open(&j).is_err());
    }
}
