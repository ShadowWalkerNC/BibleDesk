//! One explicit saved item. No directory scanning, draft import or inferred deletion.
use crate::{study::StudyRepository, Passage};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Note,
    Bookmark,
    Position,
}

#[derive(PartialEq, Eq)]
pub struct Selection {
    journal: PathBuf,
    at: Passage,
    pack: String,
    item: Item,
    note: Option<String>,
}

impl Selection {
    /// The caller owns the native profile lock and provides the loaded edition's digest.
    pub fn saved(journal: &Path, at: &Passage, pack: &str, item: Item) -> io::Result<Self> {
        let missing = || io::Error::other("No matching saved item in this edition");
        if pack.len() != 64 || !pack.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(missing());
        }
        let note = match item {
            Item::Position => {
                // Resume may skip a broken tail. Never upload its fallback as a new position.
                let expected = crate::position_record(at)?;
                let mut file = File::open(journal)?;
                let mut tail = vec![0; expected.len()];
                file.seek(SeekFrom::End(-(tail.len() as i64)))?;
                file.read_exact(&mut tail)?;
                if tail != expected.as_bytes() {
                    return Err(missing());
                }
                None
            }
            Item::Note | Item::Bookmark => {
                let entry = StudyRepository::open(journal)?.entry(at);
                match item {
                    Item::Note if !entry.note.trim().is_empty() && entry.note.len() <= 8000 => {
                        Some(entry.note)
                    }
                    Item::Bookmark if entry.marked => None,
                    _ => return Err(missing()),
                }
            }
        };
        Ok(Self {
            journal: journal.into(),
            at: at.clone(),
            pack: pack.into(),
            item,
            note,
        })
    }

    pub fn passage(&self) -> &Passage {
        &self.at
    }
    pub fn pack(&self) -> &str {
        &self.pack
    }
    pub fn item(&self) -> Item {
        self.item
    }
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn recheck(&self) -> io::Result<()> {
        if &Self::saved(&self.journal, &self.at, &self.pack, self.item)? != self {
            return Err(io::Error::other("Saved item changed. Review it again."));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{profile_lock::ProfileLock, remember, study::Entry};
    use std::{fs, io::Write};

    #[test]
    fn saved_item_boundary() {
        let dir = std::env::temp_dir().join(format!("BD journal selection {}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let journal = dir.join("reading.state");
        let _lock = ProfileLock::acquire(&journal).unwrap();
        let at = Passage::new("Workshop", 1, 1, "QA").unwrap();
        let other = Passage::new("Workshop", 1, 1, "QB").unwrap();
        let pick = |p, kind| Selection::saved(&journal, p, &"a".repeat(64), kind);
        let mut repo = StudyRepository::open(&journal).unwrap();
        assert!(pick(&at, Item::Note).is_err());
        assert!(pick(&at, Item::Bookmark).is_err());
        assert!(pick(&at, Item::Position).is_err());
        assert!(!journal.exists() && !crate::study::study_path(&journal).exists());
        repo.save(
            &at,
            Entry {
                marked: true,
                note: "Sample %25\nline two".into(),
            },
        )
        .unwrap();
        let note = pick(&at, Item::Note).unwrap();
        assert_eq!(note.note(), Some("Sample %25\nline two"));
        assert!(pick(&other, Item::Note).is_err());
        let bookmark = pick(&at, Item::Bookmark).unwrap();
        assert_eq!(bookmark.note(), None);
        repo.save(
            &at,
            Entry {
                marked: true,
                note: "Replacement".into(),
            },
        )
        .unwrap();
        assert!(note.recheck().is_err());
        bookmark.recheck().unwrap();
        repo.save(&at, Entry::default()).unwrap();
        assert!(bookmark.recheck().is_err());
        remember(&journal, &at).unwrap();
        let spot = pick(&at, Item::Position).unwrap();
        assert_eq!(spot.note(), None);
        remember(&journal, &other).unwrap();
        assert!(spot.recheck().is_err());
        let current = pick(&other, Item::Position).unwrap();
        fs::OpenOptions::new()
            .append(true)
            .open(&journal)
            .unwrap()
            .write_all(b"\nv1\tbroken")
            .unwrap();
        assert!(current.recheck().is_err());
    }
}
