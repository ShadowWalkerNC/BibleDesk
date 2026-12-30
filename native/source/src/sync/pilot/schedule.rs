//! Private pilot sermon schedule. A trusted operator must explicitly attach a
//! tenant-bound, exclusive local snapshot; absence is not an empty schedule.
use super::{ChurchPilot, Refusal};
use crate::local_json::{read_snapshot, replace_snapshot};
use bibledesk_native_reader::profile_lock::ProfileLock;
use serde::{Deserialize, Serialize};
use std::{io, path::{Path, PathBuf}};

const SCHEMA: &str = "bibledesk.church-sermons.v1";
const LIMIT: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 100;
const MAX_REVISION: u64 = u32::MAX as u64;
fn initial_revision() -> u64 { 1 }
const MIN_UTC: i64 = -2_208_988_800;
const MAX_UTC: i64 = 4_133_980_799;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sermon {
    pub(crate) id: u64,
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) scheduled_at: i64,
    // Absent only in historical v1 snapshots, which start at revision one.
    #[serde(default = "initial_revision")]
    pub(crate) revision: u64,
    #[serde(default)]
    pub(crate) cancelled: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    schema: String,
    deployment: String,
    tenant: String,
    sermons: Vec<Sermon>,
}
pub(super) struct Schedule {
    path: PathBuf,
    expected: Vec<u8>,
    snapshot: Snapshot,
    _lock: ProfileLock,
}
fn invalid() -> io::Error { io::Error::other("Invalid church schedule snapshot; original retained") }
fn text_ok(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max &&
        !s.chars().any(|c| c.is_control() && c != '\n')
}
pub(super) fn valid(s: &Sermon) -> bool {
    s.id > 0 && text_ok(&s.title,160) && !s.title.contains('\n') &&
        text_ok(&s.body,4096) && (MIN_UTC..=MAX_UTC).contains(&s.scheduled_at) &&
        (1..=MAX_REVISION).contains(&s.revision) && (!s.cancelled || s.revision>1)
}
impl Schedule {
    fn open(dir: &Path, deployment: u128, tenant: u128, initialize: bool) -> io::Result<Self> {
        let path = dir.canonicalize()?.join("church-sermons-v1.state");
        let lock = ProfileLock::acquire(&path)?;
        let existing = read_snapshot(&path,LIMIT)?;
        let deployment = format!("{deployment:032x}");
        let tenant = format!("{tenant:032x}");
        let (expected, snapshot) = match (initialize, existing) {
            (true, Some(_)) => return Err(io::ErrorKind::AlreadyExists.into()),
            (false, None) => return Err(io::ErrorKind::NotFound.into()),
            (true, None) => {
                let data = Snapshot {schema:SCHEMA.into(),deployment,tenant,sermons:vec![]};
                let bytes = serde_json::to_vec(&data)?;
                replace_snapshot(&path,LIMIT,None,&bytes)?;
                (bytes,data)
            }
            (false, Some(bytes)) => {
                let data: Snapshot = serde_json::from_slice(&bytes).map_err(|_|invalid())?;
                if data.schema != SCHEMA || data.deployment != deployment || data.tenant != tenant ||
                    data.sermons.len() > MAX_ENTRIES || data.sermons.iter().enumerate().any(|(i,s)| !valid(s) || s.id != i as u64 + 1) {
                    return Err(invalid());
                }
                (bytes,data)
            }
        };
        Ok(Self{path,expected,snapshot,_lock:lock})
    }
    fn publish(&mut self, title:String,body:String,scheduled_at:i64) -> Result<Sermon,Refusal> {
        if self.snapshot.sermons.len() == MAX_ENTRIES {return Err(Refusal::QueueFull);}
        let row = Sermon{id:self.snapshot.sermons.len() as u64+1,title,body,scheduled_at,revision:initial_revision(),cancelled:false};
        if !valid(&row) {return Err(Refusal::Invalid);}
        let mut next = self.snapshot.clone();
        next.sermons.push(row.clone());
        self.commit(next)?;
        Ok(row)
    }
    fn commit(&mut self,next:Snapshot)->Result<(),Refusal>{
        let bytes = serde_json::to_vec(&next).map_err(|_|Refusal::Storage)?;
        replace_snapshot(&self.path,LIMIT,Some(&self.expected),&bytes).map_err(|_|Refusal::Storage)?;
        self.snapshot=next;self.expected=bytes;Ok(())
    }
    // Only the existing publisher-authorized caller can enter this transition.
    // Never revive a cancellation, renumber a row, or overwrite a changed revision.
    fn change(&mut self,id:u64,expected_revision:u64,scheduled_at:Option<i64>)->Result<Sermon,Refusal>{
        if !(1..=MAX_REVISION).contains(&expected_revision)||scheduled_at.is_some_and(|t|!(MIN_UTC..=MAX_UTC).contains(&t)){
            return Err(Refusal::Invalid);
        }
        let index=usize::try_from(id.checked_sub(1).ok_or(Refusal::Invalid)?).map_err(|_|Refusal::Invalid)?;
        let old=self.snapshot.sermons.get(index).filter(|r|r.id==id).ok_or(Refusal::Invalid)?;
        if old.revision!=expected_revision{return Err(Refusal::Conflict{current_revision:old.revision});}
        if old.cancelled||old.revision>=MAX_REVISION{return Err(Refusal::Invalid);}
        let mut changed=old.clone();
        changed.revision+=1;
        match scheduled_at {Some(time)=>changed.scheduled_at=time,None=>changed.cancelled=true}
        if !valid(&changed){return Err(Refusal::Invalid);}
        let mut next=self.snapshot.clone();next.sermons[index]=changed.clone();
        self.commit(next)?;Ok(changed)
    }
}
impl ChurchPilot {
    // No wire path, credentials, sessions, or member directory written here.
    // Trusted synthetic operator prepares this private fixture directory.
    pub(crate) fn attach_schedule_local(&mut self, dir:&Path, initialize:bool) -> io::Result<()> {
        if self.schedule.is_some() {return Err(io::ErrorKind::AlreadyExists.into());}
        self.schedule=Some(Schedule::open(dir,self.deployment,self.tenant.0,initialize)?);
        Ok(())
    }
    pub(super) fn scheduled_sermons(&self, headers:&[&str]) -> Result<Vec<Sermon>,Refusal> {
        self.role(headers)?;
        let mut rows=self.schedule.as_ref().ok_or(Refusal::Storage)?.snapshot.sermons.iter().filter(|r|!r.cancelled).cloned().collect::<Vec<_>>();
        rows.sort_by_key(|s|(s.scheduled_at,s.id));
        Ok(rows)
    }
    pub(super) fn publish_sermon(&mut self, headers:&[&str], title:String,body:String,scheduled_at:i64) -> Result<Sermon,Refusal> {
        let actor=self.account(headers)?;
        if !self.directory.can_publish(&actor,self.tenant) {return Err(Refusal::ConsentRequired);}
        self.schedule.as_mut().ok_or(Refusal::Storage)?.publish(title,body,scheduled_at)
    }
    pub(super) fn reschedule_sermon(&mut self,headers:&[&str],id:u64,expected_revision:u64,scheduled_at:i64)->Result<Sermon,Refusal>{
        let actor=self.account(headers)?;
        if !self.directory.can_publish(&actor,self.tenant){return Err(Refusal::ConsentRequired);}
        self.schedule.as_mut().ok_or(Refusal::Storage)?.change(id,expected_revision,Some(scheduled_at))
    }
    pub(super) fn cancel_sermon(&mut self,headers:&[&str],id:u64,expected_revision:u64,confirmed:bool)->Result<Sermon,Refusal>{
        let actor=self.account(headers)?;
        if !self.directory.can_publish(&actor,self.tenant)||!confirmed{return Err(Refusal::ConsentRequired);}
        self.schedule.as_mut().ok_or(Refusal::Storage)?.change(id,expected_revision,None)
    }
}
