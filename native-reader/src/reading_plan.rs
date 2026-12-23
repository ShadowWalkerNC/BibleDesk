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
