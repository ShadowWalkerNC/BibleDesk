//! A human-curated Gospel of John reading plan. No AI, network, or scripture extracts.
use crate::local_json::{read_snapshot, replace_snapshot};
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
};
pub const DAYS: usize = 21;
const LIMIT: u64 = 4096;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Current {
    version: u8,
    john: [bool; DAYS],
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Wire {
    Legacy([bool; 3]),
    Current(Current),
}
pub struct ReadingPlanRepository {
    path: PathBuf,
    snapshot: Option<Vec<u8>>,
    done: [bool; DAYS],
}
impl ReadingPlanRepository {
    pub fn open(journal: &Path) -> io::Result<Self> {
        let path = journal.with_extension("state.john-1-3.v1.json");
        let snapshot = read_snapshot(&path, LIMIT)?;
        let mut done = [false; DAYS];
        if let Some(bytes) = &snapshot {
            match serde_json::from_slice::<Wire>(bytes)? {
                Wire::Legacy(old) => done[..3].copy_from_slice(&old),
                Wire::Current(Current { version: 2, john }) => done = john,
                Wire::Current(_) => {
                    return Err(io::Error::other(
                        "Unknown reading plan version. File unchanged.",
                    ));
                }
            }
        }
        Ok(Self {
            path,
            snapshot,
            done,
        })
    }
    pub fn completed(&self, day: usize) -> bool {
        day.checked_sub(1)
            .and_then(|i| self.done.get(i))
            .copied()
            .unwrap_or(false)
    }
    pub fn total_completed(&self) -> usize {
        self.done.iter().filter(|x| **x).count()
    }
    pub fn next_day(&self) -> Option<usize> {
        self.done.iter().position(|x| !x).map(|i| i + 1)
    }
    pub fn set_completed(&mut self, day: usize, value: bool) -> io::Result<()> {
        let index = day
            .checked_sub(1)
            .filter(|i| *i < DAYS)
            .ok_or_else(|| io::Error::other("Select one of 21 chapters."))?;
        let mut next = self.done;
        if next[index] == value {
            return Ok(());
        }
        next[index] = value;
        // Keep the original 3-day on-disk format when later progress is blank.
        // The same known profile backup member is retained.
        let mut bytes = if next[3..].iter().all(|x| !*x) {
            serde_json::to_vec_pretty(&next[..3])?
        } else {
            serde_json::to_vec_pretty(&Current {
                version: 2,
                john: next,
            })?
        };
        bytes.push(b'\n');
        replace_snapshot(&self.path, LIMIT, self.snapshot.as_deref(), &bytes)?;
        self.snapshot = Some(bytes);
        self.done = next;
        Ok(())
    }
}
// Original prompts, not doctrinal claims or quotations.
pub fn reflection(day: usize) -> Option<&'static str> {
    const PROMPTS: [&str; DAYS] = [
        "What does this chapter say about the Word, light, and witness?",
        "What changes in the two scenes at Cana and the temple?",
        "What contrasts does Jesus draw in the conversation with Nicodemus?",
        "What do the conversations in this chapter show about invitation and response?",
        "How do the actions and testimony relate to each other?",
        "Which images or statements recur, and how does the crowd respond?",
        "What differing views of Jesus appear in the crowd?",
        "How are truth, freedom, and identity discussed?",
        "How do different witnesses interpret the healing?",
        "What does the shepherd imagery communicate in its context?",
        "How do the characters respond to grief and hope?",
        "What different ways of honoring or responding to Jesus appear?",
        "How does the washing of feet connect to the following teaching?",
        "Which promises and questions appear in the farewell conversation?",
        "What relationship is described through the vine imagery?",
        "How does the conversation frame sorrow and hope?",
        "What themes appear in Jesus' prayer?",
        "How do the responses of different people shape the narrative?",
        "Which details are emphasized during the trial and crucifixion?",
        "How do the witnesses react to what they see and hear?",
        "How does the closing conversation connect trust, care and following?",
    ];
    day.checked_sub(1).and_then(|i| PROMPTS.get(i)).copied()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_and_extended_progress_reopen() {
        let dir = std::env::temp_dir().join(format!(
            "bd-john-plan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let journal = dir.join("fixture.state");
        let path = journal.with_extension("state.john-1-3.v1.json");
        std::fs::write(&path, b"[true,true,false]").unwrap();
        let mut plan = ReadingPlanRepository::open(&journal).unwrap();
        assert_eq!(plan.next_day(), Some(3));
        assert_eq!(plan.total_completed(), 2);
        plan.set_completed(3, true).unwrap();
        assert_eq!(plan.next_day(), Some(4));
        plan.set_completed(4, true).unwrap();
        assert_eq!(plan.next_day(), Some(5));
        assert!(reflection(4).is_some());
        let mut reopened = ReadingPlanRepository::open(&journal).unwrap();
        assert_eq!(reopened.total_completed(), 4);
        let old = std::fs::read(&path).unwrap();
        let external = String::from_utf8(old)
            .unwrap()
            .replace("\"version\": 2", "\"version\": 9");
        std::fs::write(&path, &external).unwrap();
        assert!(reopened.set_completed(5, true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), external.as_bytes());
        assert!(ReadingPlanRepository::open(&journal).is_err());
    }
}
// Guided practice is separate from chapter completion and personal annotations.
// Only four known lesson/edition slots, no notes, answers, credentials or content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuidedStep { Read, Notice, Explore, Reflect, Completed }

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GuidedWire {
    version: u8,
    asv: [Option<GuidedStep>; 2],
    web: [Option<GuidedStep>; 2],
}

pub struct GuidedProgressRepository {
    path: PathBuf,
    snapshot: Option<Vec<u8>>,
    state: GuidedWire,
}

impl GuidedProgressRepository {
    pub fn open(journal: &Path) -> io::Result<Self> {
        let path = journal.with_extension("state.guided-practice.v1.json");
        // Do not follow an externally substituted symlink/reparse point.
        match std::fs::symlink_metadata(&path) {
            Ok(meta) => {
                #[cfg(windows)] {
                    use std::os::windows::fs::MetadataExt;
                    if meta.file_attributes() & 0x400 != 0 { return Err(io::Error::other("Linked practice file. Unchanged.")); }
                }
                if !meta.is_file() || meta.is_symlink() { return Err(io::Error::other("Expected a regular practice file. Unchanged.")); }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        let snapshot = read_snapshot(&path, LIMIT)?;
        let state = match &snapshot {
            Some(bytes) => serde_json::from_slice::<GuidedWire>(bytes)?,
            None => GuidedWire {version:1,asv:[None;2],web:[None;2]},
        };
        if state.version != 1 {return Err(io::Error::other("Unknown guided practice version. File unchanged."));}
        Ok(Self{path,snapshot,state})
    }
    pub fn checkpoint(&self) -> Option<[u8;32]> {
        use sha2::{Digest,Sha256};
        self.snapshot.as_ref().map(|b|Sha256::digest(b).into())
    }
    fn slot(lesson: &str) -> io::Result<usize> {
        match lesson {"read-and-source"=>Ok(0),"named-source"=>Ok(1),_=>Err(io::Error::other("Unknown guided lesson."))}
    }
    pub fn step(&self, edition: &str, lesson: &str) -> io::Result<Option<GuidedStep>> {
        let i=Self::slot(lesson)?;
        match edition {"ASV"=>Ok(self.state.asv[i]),"WEB"=>Ok(self.state.web[i]),_=>Err(io::Error::other("Unsupported guided edition."))}
    }
    pub fn set(&mut self, edition: &str, lesson: &str, step: GuidedStep, expected: Option<[u8;32]>) -> io::Result<Option<[u8;32]>> {
        if self.checkpoint()!=expected {return Err(io::Error::other("Practice changed. Reopen BibleDesk before making further changes."));}
        let i=Self::slot(lesson)?;
        let mut next=GuidedWire{version:1,asv:self.state.asv,web:self.state.web};
        match edition {"ASV"=>next.asv[i]=Some(step),"WEB"=>next.web[i]=Some(step),_=>return Err(io::Error::other("Unsupported guided edition."))}
        let mut bytes=serde_json::to_vec_pretty(&next)?;bytes.push(b'\n');
        // Existing profile-lock + expected-snapshot + temp/sync/rename protocol.
        // Confirm current file still matches even if requested progress repeats.
        replace_snapshot(&self.path,LIMIT,self.snapshot.as_deref(),&bytes)?;
        self.snapshot=Some(bytes);self.state=next;Ok(self.checkpoint())
    }
}

#[test]
fn guided_progress_stale_invalid_oversize_and_edition_isolation() {
    let dir=std::env::temp_dir().join(format!("bd-guided-progress-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let path=journal.with_extension("state.guided-practice.v1.json");
    let mut first=GuidedProgressRepository::open(&journal).unwrap();
    let mut stale=GuidedProgressRepository::open(&journal).unwrap();
    let a=first.set("ASV","read-and-source",GuidedStep::Explore,None).unwrap();
    let initial=std::fs::read(&path).unwrap();
    assert!(stale.set("WEB","named-source",GuidedStep::Notice,None).is_err());
    assert_eq!(std::fs::read(&path).unwrap(),initial);
    let mut again=GuidedProgressRepository::open(&journal).unwrap();
    assert_eq!(again.step("ASV","read-and-source").unwrap(),Some(GuidedStep::Explore));
    assert_eq!(again.step("WEB","read-and-source").unwrap(),None);
    assert!(again.set("KJV","read-and-source",GuidedStep::Read,a).is_err());
    assert!(again.set("ASV","unknown",GuidedStep::Read,a).is_err());
    assert!(again.set("ASV","named-source",GuidedStep::Read,None).is_err());
    assert_eq!(std::fs::read(&path).unwrap(),initial);
    let bads=[b"{broken".to_vec(),b"{\"version\":9,\"asv\":[null,null],\"web\":[null,null]}".to_vec(),vec![b'x';LIMIT as usize+1]];
    for bad in bads {
        std::fs::write(&path,&bad).unwrap();
        assert!(GuidedProgressRepository::open(&journal).is_err());
        assert!(again.set("ASV","read-and-source",GuidedStep::Completed,a).is_err());
        assert_eq!(std::fs::read(&path).unwrap(),bad);
    }
}
