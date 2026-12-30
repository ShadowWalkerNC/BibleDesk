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

impl Document {
    /// Produce a new private worksheet from the active public context only.
    /// No raw link labels, quoted text, personal entries, paths or alternate editions.
    pub fn worksheet(
        context: &crate::study_context::PublicStudyContext<'_>,
        edition: &str,
        digest: &str,
    ) -> io::Result<Self> {
        let at = &context.scripture.address;
        if at.edition != edition
            || digest.len() != 64
            || !digest.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err(io::Error::other("Worksheet source unavailable"));
        }
        let citation = format!("{edition} {} {}:{}", at.book, at.chapter, at.verse);
        let mut lines = vec![
            citation.clone(),
            format!("Local edition SHA-256 {digest}"),
            "Private reference exercise. No redistribution rights implied.".into(),
            String::new(),
        ];
        if !context.scripture_links_loaded {
            lines.push("No cross-reference list loaded.".into());
        } else if context.scripture_links.is_empty() {
            lines.push("No links for this passage in the local list.".into());
        } else {
            lines.push("Local cross-references (editorial links, unverified)".into());
            for link in &context.scripture_links {
                match &link.result {
                    Ok((a, b)) if a.edition == edition && b.edition == edition => {
                        let range = if a == b {
                            String::new()
                        } else {
                            format!("-{}", b.verse)
                        };
                        lines.push(format!(
                            "{edition} {} {}:{}{range}",
                            a.book, a.chapter, a.verse
                        ));
                    }
                    _ => lines.push("Link unavailable in this edition.".into()),
                }
            }
            if context.more_scripture_links {
                lines.push("More links are available in the local list.".into());
            }
        }
        Ok(Self {
            kind: 1,
            title: format!("Study worksheet · {citation}"),
            sections: [
                lines.join("\n"),
                String::new(),
                "Which details stand out? Write down the words that support your observation."
                    .into(),
            ],
            ..Self::default()
        })
    }
}

#[cfg(test)]
#[test]
fn worksheet_stays_with_the_selected_edition() {
    use crate::{
        catalog::Catalog, cross_references::Target, study_context::PublicStudyContext, Passage,
    };
    let catalog=Catalog::parse("edition\tbook\tchapter\tverse\ttext\nQA\tWorkshop\t1\t1\tSample words\nQA\tWorkshop\t1\t2\tOther words\n").unwrap();
    let at = Passage::new("Workshop", 1, 1, "QA").unwrap();
    let dest = Passage::new("Workshop", 1, 2, "QA").unwrap();
    let foreign = Passage::new("Workshop", 1, 2, "QB").unwrap();
    let link = |p: Passage| Target {
        label: "PRIVATE_LABEL".into(),
        result: Ok((p.clone(), p)),
    };
    let first = PublicStudyContext::compose(
        &catalog,
        None,
        Some(vec![link(dest.clone()), link(foreign)]),
        None,
        &at,
    )
    .unwrap();
    let pin = "b".repeat(64);
    assert!(Document::worksheet(&first, "QB", &pin).is_err());
    let draft = Document::worksheet(&first, "QA", &pin).unwrap();
    assert!(draft.scripture.is_empty());
    let dir = std::env::temp_dir().join(format!("BD references {}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("reader.state");
    let _guard = crate::profile_lock::ProfileLock::acquire(&file).unwrap();
    let saved = DocumentRepository::open(&file)
        .unwrap()
        .save(draft)
        .unwrap();
    let exported = fs::read_to_string(saved.export(&file).unwrap()).unwrap();
    assert!(exported.contains("QA Workshop 1:1") && exported.contains("QA Workshop 1:2"));
    assert!(exported.contains(&pin) && exported.contains("Link unavailable"));
    for forbidden in ["PRIVATE_LABEL", "Sample words", "Other words", "QB"] {
        assert!(!exported.contains(forbidden));
    }
    let next = PublicStudyContext::compose(&catalog, None, Some(vec![]), None, &dest).unwrap();
    let text = Document::worksheet(&next, "QA", &pin).unwrap().text();
    assert!(text.contains("No links") && !text.contains("Workshop 1:1"));
}
