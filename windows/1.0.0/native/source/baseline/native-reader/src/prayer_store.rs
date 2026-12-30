//! Private local prayer domain and versioned JSON repository.
//! A writer must hold the existing exclusive ProfileLock for the session.
use crate::local_json::{read_snapshot, replace_snapshot};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};
use std::{
    io,
    path::{Path, PathBuf},
};
pub const CATEGORIES: [&str; 4] = ["Personal", "Family", "Community", "Country / mission"];
pub fn status(answered: bool) -> &'static str {
    if answered { "Answered" } else { "Active" }
}
// Convert whole UTC days since 1970 using Gregorian year lengths.
pub fn stamp(seconds: u64) -> String {
    let mut days = seconds / 86400;
    let mut year = 1970;
    let leap = |y: u64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    loop {
        let len = if leap(year) { 366 } else { 365 };
        if days < len {
            break;
        }
        days -= len;
        year += 1;
    }
    let mut month = 1;
    for len in [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ] {
        if days < len {
            break;
        }
        days -= len;
        month += 1;
    }
    format!(
        "{year:04}-{month:02}-{:02} {:02}:{:02} UTC",
        days + 1,
        seconds / 3600 % 24,
        seconds / 60 % 60
    )
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Update {
    pub date: String,
    pub answered: bool,
    pub entry: String,
}
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub name: String,
    pub category: usize,
    pub region: String,
    pub details: String,
    pub answered: bool,
    pub citation: Option<String>,
    pub history: Vec<Update>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Collection {
    version: u8,
    requests: Vec<Request>,
}
impl Default for Collection {
    fn default() -> Self {
        Self {
            version: 1,
            requests: Vec::new(),
        }
    }
}

/// Parse the stored exact legacy display label; do not substitute another edition.
pub fn linked_passage(label: &str) -> Option<crate::Passage> {
    let (reference, edition) = label.rsplit_once(" (")?;
    let edition = edition.strip_suffix(')')?;
    let (book, numbers) = reference.rsplit_once(' ')?;
    let (chapter, verse) = numbers.split_once(':')?;
    let p = crate::Passage::new(book, chapter.parse().ok()?, verse.parse().ok()?, edition).ok()?;
    (format!("{} {}:{} ({})", p.book, p.chapter, p.verse, p.edition) == label).then_some(p)
}

const LIMIT: u64 = 32 * 1024 * 1024;
const MAX_REQUESTS: usize = 10_000;
const MAX_HISTORY: usize = 10_000;
impl Collection {
    fn validate(&self) -> io::Result<()> {
        if self.version != 1
            || self.requests.len() > MAX_REQUESTS
            || self.requests.iter().any(|r| {
                r.name.trim().is_empty()
                    || r.category >= CATEGORIES.len()
                    || r.history.len() > MAX_HISTORY
                    || r.history.last().map(|h| h.answered) != Some(r.answered)
            })
        {
            return Err(io::Error::other(
                "Unknown or invalid Prayer Atlas format. File left unchanged.",
            ));
        }
        Ok(())
    }
}
pub fn prayer_path(journal: &Path) -> PathBuf {
    journal.with_extension("state.prayers.json")
}
pub struct PrayerRepository {
    // None is an explicitly fictional in-memory repository. It has no disk target.
    path: Option<PathBuf>,
    snapshot: Option<Vec<u8>>,
    data: Collection,
}
impl PrayerRepository {
    pub fn open(journal: &Path) -> io::Result<Self> {
        let path = prayer_path(journal);
        let snapshot = read_snapshot(&path, LIMIT)?;
        let data = match &snapshot {
            None => Collection::default(),
            Some(bytes) => serde_json::from_slice(bytes)?,
        };
        data.validate()?;
        Ok(Self {
            path:Some(path),
            snapshot,
            data,
        })
    }
    /// Isolated fictional fixtures; never reads or writes any profile path.
    pub fn fictional_demo()->Self{
        let requests=[
            ("Sample family",1,"Canada","Fictional family moving to a new home.",false),
            ("Sample community pantry",2,"United States","Fictional volunteers organizing a food pantry.",true),
            ("Sample mission group",3,"Kenya","Fictional group planning a community visit.",false),
            ("Sample personal reflection",0,"","Fictional private request without a location.",false),
        ].into_iter().map(|(name,category,region,details,answered)|Request{name:name.into(),category,region:region.into(),details:details.into(),answered,citation:None,history:vec![Update{date:"Fictional sample".into(),answered,entry:"Illustration only; not a real prayer request.".into()}]}).collect();
        Self{path:None,snapshot:None,data:Collection{version:1,requests}}
    }
    pub fn requests(&self) -> &[Request] {
        &self.data.requests
    }
    pub fn save(
        &mut self,
        i: Option<usize>,
        mut item: Request,
        update: &str,
        now: u64,
    ) -> io::Result<()> {
        item.name = item.name.trim().into();
        item.region = item.region.trim().into();
        if item.name.is_empty() {
            return Err(io::Error::other("Enter a request name."));
        }
        if item.category >= CATEGORIES.len() {
            return Err(io::Error::other("Select a valid category."));
        }
        // The repository owns history; a draft cannot rewrite it.
        item.history = match i {
            Some(i) => self
                .data
                .requests
                .get(i)
                .ok_or_else(|| io::Error::other("Request not found. Reopen Prayer Atlas."))?
                .history
                .clone(),
            None => Vec::new(),
        };
        item.history.push(Update {
            date: stamp(now),
            answered: item.answered,
            entry: update.trim().into(),
        });
        let mut next = self.data.clone();
        if let Some(i) = i {
            next.requests[i] = item;
        } else {
            next.requests.push(item);
        }
        next.validate()?;
        let mut bytes = serde_json::to_vec_pretty(&next)?;
        bytes.push(b'\n');
        if let Some(path)=&self.path {
            replace_snapshot(path, LIMIT, self.snapshot.as_deref(), &bytes)?;
            self.snapshot=Some(bytes);
        }else if bytes.len() as u64>LIMIT{return Err(io::Error::other("Fictional demo exceeds request limit"));}
        self.data = next;
        Ok(())
    }
    pub fn results(
        &self,
        category: Option<usize>,
        answered: Option<bool>,
        query: &str,
    ) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        let mut hits: Vec<_> = self
            .data
            .requests
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                category.is_none_or(|cat| cat == r.category)
                    && answered.is_none_or(|a| a == r.answered)
                    && (q.is_empty()
                        || [
                            r.name.as_str(),
                            &r.details,
                            &r.region,
                            CATEGORIES[r.category],
                            r.citation.as_deref().unwrap_or(""),
                        ]
                        .iter()
                        .any(|x| x.to_lowercase().contains(&q))
                        || r.history.iter().any(|h| {
                            h.entry.to_lowercase().contains(&q)
                                || h.date.to_lowercase().contains(&q)
                        }))
            })
            .map(|(i, _)| i)
            .collect();
        hits.sort_by_cached_key(|&i| self.data.requests[i].region.to_lowercase());
        hits
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_roundtrip_stale_and_invalid_history() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("bd-prayer-repo-{}-{unique}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let journal = dir.join("fixture.state");
        let path = prayer_path(&journal);
        let legacy=br#"{"version":1,"requests":[{"name":"Case A","category":0,"region":"Local","details":"Fixture","answered":false,"citation":null,"history":[{"date":"2024-01-01 00:00 UTC","answered":false,"entry":"Original"}]}]}"#;
        fs::write(&path, legacy).unwrap();
        let mut repository = PrayerRepository::open(&journal).unwrap();
        let mut draft = repository.requests()[0].clone();
        draft.history.clear();
        draft.answered = true;
        repository
            .save(Some(0), draft, "Follow-up", 1709164800)
            .unwrap();
        let reopened = PrayerRepository::open(&journal).unwrap();
        assert_eq!(reopened.results(Some(0), Some(true), "original"), vec![0]);
        assert_eq!(reopened.requests()[0].history.len(), 2);
        assert_eq!(
            reopened.requests()[0].history[1].date,
            "2024-02-29 00:00 UTC"
        );
        let mut stale = reopened;
        let bytes = fs::read(&path).unwrap();
        let next = String::from_utf8(bytes.clone())
            .unwrap()
            .replace("Case A", "Case B")
            .into_bytes();
        assert_eq!(bytes.len(), next.len());
        fs::write(&path, &next).unwrap();
        assert!(
            stale
                .save(
                    Some(0),
                    stale.requests()[0].clone(),
                    "Would overwrite",
                    1709164800
                )
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), next);
        let corrupt = String::from_utf8(next)
            .unwrap()
            .replace("\"version\": 1", "\"version\": 2");
        fs::write(&path, &corrupt).unwrap();
        assert!(PrayerRepository::open(&journal).is_err());
        assert_eq!(fs::read(&path).unwrap(), corrupt.as_bytes());
    }
}
