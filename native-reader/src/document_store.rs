//! Shared private document shelf. The caller owns the profile lock and explicit export action.
use crate::local_json::{read_snapshot, replace_snapshot};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
pub const TYPES: [&str; 3] = ["Sermon", "Study guide", "Journal / topic"];
pub const SECTIONS: [&str; 3] = ["Outline", "Manuscript", "Questions and application"];

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub id: u64,
    pub kind: usize,
    pub title: String,
    pub sections: [String; 3],
    pub scripture: Vec<String>,
}
impl Document {
    pub fn text(&self) -> String {
        let mut text = format!("{}\n{}\n", self.title, TYPES[self.kind]);
        if !self.scripture.is_empty() {
            text.push_str("\nScripture\n\n");
            text.push_str(&self.scripture.join("\n\n"));
            text.push('\n');
        }
        for (name, body) in SECTIONS.iter().zip(&self.sections) {
            if !body.trim().is_empty() {
                text.push_str(&format!("\n{name}\n\n{body}\n"));
            }
        }
        text
    }
    pub fn export(&self, path: &Path) -> io::Result<PathBuf> {
        let dir = path.with_file_name("Document exports");
        fs::create_dir_all(&dir)?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let dest = dir.join(format!("BibleDesk-{}-{stamp}.txt", self.id));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)?;
        file.write_all(self.text().as_bytes())?;
        file.sync_all()?;
        Ok(dest)
    }
}
#[derive(Serialize, Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
struct Shelf {
    version: u8,
    items: Vec<Document>,
}
impl Default for Shelf {
    fn default() -> Self {
        Self {
            version: 1,
            items: vec![],
        }
    }
}
const LIMIT: u64 = 32 * 1024 * 1024;
impl Shelf {
    fn validate(&self) -> io::Result<()> {
        let mut ids = std::collections::HashSet::new();
        if self.version != 1
            || self.items.len() > 10_000
            || self.items.iter().any(|d| {
                d.kind >= TYPES.len() || d.title.trim().is_empty() || d.id == 0 || !ids.insert(d.id)
            })
        {
            return Err(io::Error::other(
                "Unsupported or damaged document collection. Original left intact.",
            ));
        }
        Ok(())
    }
}
pub struct DocumentRepository {
    path: PathBuf,
    snapshot: Option<Vec<u8>>,
    data: Shelf,
}
impl DocumentRepository {
    pub fn open(journal: &Path) -> io::Result<Self> {
        let path = journal.with_extension("state.documents.json");
        let snapshot = read_snapshot(&path, LIMIT)?;
        let data = match &snapshot {
            None => Shelf::default(),
            Some(bytes) => serde_json::from_slice(bytes)?,
        };
        data.validate()?;
        Ok(Self {
            path,
            snapshot,
            data,
        })
    }
    pub fn documents(&self) -> &[Document] {
        &self.data.items
    }
    pub fn save(&mut self, mut d: Document) -> io::Result<Document> {
        d.title = d.title.trim().into();
        if d.title.is_empty() {
            return Err(io::Error::other("Give the document a title."));
        }
        let mut next = self.data.clone();
        if d.id == 0 {
            d.id = next
                .items
                .iter()
                .map(|x| x.id)
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .ok_or_else(|| io::Error::other("Document ID limit reached"))?;
            next.items.push(d.clone());
        } else if let Some(old) = next.items.iter_mut().find(|x| x.id == d.id) {
            *old = d.clone();
        } else {
            return Err(io::Error::other("Document no longer present"));
        }
        next.validate()?;
        let mut bytes = serde_json::to_vec_pretty(&next)?;
        bytes.push(b'\n');
        replace_snapshot(&self.path, LIMIT, self.snapshot.as_deref(), &bytes)?;
        self.data = next;
        self.snapshot = Some(bytes);
        Ok(d)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_shelf_conflict_and_identity() {
        let dir = std::env::temp_dir().join(format!(
            "bd-docrepo-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let j = dir.join("fixture.state");
        let path = j.with_extension("state.documents.json");
        let lock = crate::profile_lock::ProfileLock::acquire(&j).unwrap();
        fs::write(&path,br#"{"version":1,"items":[{"id":5,"kind":1,"title":"Guide A","sections":["Outline","",""],"scripture":[]}]}"#).unwrap();
        let mut repo = DocumentRepository::open(&j).unwrap();
        let d = repo
            .save(Document {
                kind: 1,
                title: "Guide B".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(d.id, 6);
        let mut stale = DocumentRepository::open(&j).unwrap();
        let bytes = fs::read(&path).unwrap();
        let changed = String::from_utf8(bytes.clone())
            .unwrap()
            .replace("Guide A", "Guide C")
            .into_bytes();
        assert_eq!(changed.len(), bytes.len());
        fs::write(&path, &changed).unwrap();
        assert!(stale.save(d).is_err());
        assert_eq!(fs::read(&path).unwrap(), changed);
        assert_eq!(
            DocumentRepository::open(&j).unwrap().documents()[0].title,
            "Guide C"
        );
        drop(lock);
    }
}
