//! Explicit, church-only shared requests. The local Prayer Atlas is not read,
//! imported, synchronized, or stored by this pilot. No global/group sharing.
use super::{canonical, ChurchPilot, Refusal};
use crate::church::AccountId;
use crate::local_json::{read_snapshot, replace_snapshot};
use bibledesk_native_reader::profile_lock::ProfileLock;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{io, path::{Path, PathBuf}};

const SCHEMA: &str="bibledesk.church-shared-prayers.v1";
const LIMIT:u64=1024*1024;
const MAX_ROWS:usize=100;
const MAX_REVISION:u64=u32::MAX as u64;
fn initial_revision()->u64{1}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(super) enum PrayerStatus {
    #[default]
    Active,
    Answered,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry { id:u64, author:String, title:String, body:String,
    #[serde(default="initial_revision")] revision:u64,
    #[serde(default)] status:PrayerStatus,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {schema:String,deployment:String,tenant:String,last_id:u64,entries:Vec<Entry>}
pub(super) struct Prayers { path:PathBuf,expected:Vec<u8>,snapshot:Snapshot,_lock:ProfileLock }
fn invalid()->io::Error{io::Error::other("Invalid shared-prayer snapshot; original retained")}
fn valid_text(v:&str,max:usize)->bool{!v.trim().is_empty()&&v.len()<=max&&!v.chars().any(|c|c.is_control()&&c!='\n')}
fn valid(e:&Entry)->bool{e.id>0&&canonical(&e.author).is_ok()&&valid_text(&e.title,160)&&!e.title.contains('\n')&&valid_text(&e.body,2048)&&(1..=MAX_REVISION).contains(&e.revision)&&(e.status==PrayerStatus::Active||e.revision>1)}
impl Prayers {
    fn open(dir:&Path,deployment:u128,tenant:u128,initialize:bool)->io::Result<Self>{
        let path=dir.canonicalize()?.join("church-prayers-v1.state");
        let lock=ProfileLock::acquire(&path)?;
        let deployment=format!("{deployment:032x}");let tenant=format!("{tenant:032x}");
        let (expected,snapshot)=match(initialize,read_snapshot(&path,LIMIT)?){
            (true,Some(_))=>return Err(io::ErrorKind::AlreadyExists.into()),
            (false,None)=>return Err(io::ErrorKind::NotFound.into()),
            (true,None)=>{
                let data=Snapshot{schema:SCHEMA.into(),deployment,tenant,last_id:0,entries:vec![]};
                let bytes=serde_json::to_vec(&data)?;replace_snapshot(&path,LIMIT,None,&bytes)?;(bytes,data)
            }
            (false,Some(bytes))=>{
                let data:Snapshot=serde_json::from_slice(&bytes).map_err(|_|invalid())?;
                if data.schema!=SCHEMA||data.deployment!=deployment||data.tenant!=tenant||data.entries.len()>MAX_ROWS||
                    data.entries.iter().any(|e|!valid(e)||e.id>data.last_id)||data.entries.windows(2).any(|w|w[0].id>=w[1].id){return Err(invalid());}
                (bytes,data)
            }
        };
        Ok(Self{path,expected,snapshot,_lock:lock})
    }
    fn commit(&mut self,next:Snapshot)->Result<(),Refusal>{
        let bytes=serde_json::to_vec(&next).map_err(|_|Refusal::Storage)?;
        replace_snapshot(&self.path,LIMIT,Some(&self.expected),&bytes).map_err(|_|Refusal::Storage)?;
        self.snapshot=next;self.expected=bytes;Ok(())
    }
    fn share(&mut self,author:String,title:String,body:String,consent:bool)->Result<u64,Refusal>{
        if !consent{return Err(Refusal::ConsentRequired);}
        if self.snapshot.entries.len()>=MAX_ROWS{return Err(Refusal::QueueFull);}
        let id=self.snapshot.last_id.checked_add(1).ok_or(Refusal::Storage)?;
        let entry=Entry{id,author,title,body,revision:initial_revision(),status:PrayerStatus::Active};if !valid(&entry){return Err(Refusal::Invalid);}
        let mut next=self.snapshot.clone();next.last_id=id;next.entries.push(entry);self.commit(next)?;Ok(id)
    }
    fn set_status(&mut self,author:&str,id:u64,expected_revision:u64,status:PrayerStatus,confirmed:bool)->Result<u64,Refusal>{
        if !confirmed{return Err(Refusal::ConsentRequired);}
        if !(1..=MAX_REVISION).contains(&expected_revision)||id==0{return Err(Refusal::Invalid);}
        // Not even the church owner can change another author's request.
        let old=self.snapshot.entries.iter().find(|e|e.id==id&&e.author==author).ok_or(Refusal::ConsentRequired)?;
        if old.revision!=expected_revision{return Err(Refusal::Conflict{current_revision:old.revision});}
        if old.status==status||old.revision>=MAX_REVISION{return Err(Refusal::Invalid);}
        let revision=old.revision+1;
        let mut next=self.snapshot.clone();
        let row=next.entries.iter_mut().find(|e|e.id==id&&e.author==author).ok_or(Refusal::Storage)?;
        row.status=status;row.revision=revision;
        if !valid(row){return Err(Refusal::Invalid);}
        self.commit(next)?;Ok(revision)
    }
    fn withdraw(&mut self,author:&str,id:u64)->Result<(),Refusal>{
        let mut next=self.snapshot.clone();let before=next.entries.len();
        next.entries.retain(|e|!(e.id==id&&e.author==author));
        if next.entries.len()==before{return Err(Refusal::ConsentRequired);}
        self.commit(next)
    }
}
impl ChurchPilot {
    /// Explicit trusted local operator only, never an HTTP path or private reader profile.
    pub(crate) fn attach_prayers_local(&mut self,dir:&Path,initialize:bool)->io::Result<()>{
        if self.prayers.is_some(){return Err(io::ErrorKind::AlreadyExists.into());}
        self.prayers=Some(Prayers::open(dir,self.deployment,self.tenant.0,initialize)?);Ok(())
    }
    pub(super) fn shared_prayers(&self,headers:&[&str])->Result<Value,Refusal>{
        let actor=self.account(headers)?;
        self.directory.role(&actor,self.tenant).map_err(|_|Refusal::ConsentRequired)?;
        let author=format!("{:032x}",actor.account_id().0);
        let rows=self.prayers.as_ref().ok_or(Refusal::Storage)?.snapshot.entries.iter()
            .filter(|e|canonical(&e.author).is_ok_and(|id|self.directory.has_current_membership(self.tenant,AccountId(id))))
            .map(|e|json!({"id":e.id,"title":e.title,"body":e.body,"mine":e.author==author,"revision":e.revision,"status":e.status})).collect::<Vec<_>>();
        Ok(json!({"scope":"church","prayers":rows}))
    }
    pub(super) fn share_prayer(&mut self,headers:&[&str],title:String,body:String,consent:bool)->Result<u64,Refusal>{
        let actor=self.account(headers)?;
        self.directory.role(&actor,self.tenant).map_err(|_|Refusal::ConsentRequired)?;
        self.prayers.as_mut().ok_or(Refusal::Storage)?.share(format!("{:032x}",actor.account_id().0),title,body,consent)
    }
    pub(super) fn set_prayer_status(&mut self,headers:&[&str],id:u64,expected_revision:u64,status:PrayerStatus,confirmed:bool)->Result<u64,Refusal>{
        let actor=self.account(headers)?;
        self.directory.role(&actor,self.tenant).map_err(|_|Refusal::ConsentRequired)?;
        self.prayers.as_mut().ok_or(Refusal::Storage)?.set_status(&format!("{:032x}",actor.account_id().0),id,expected_revision,status,confirmed)
    }
    // After membership removal, an independently reverified same-tenant owner
    // may still withdraw their own request. This grants no membership or read access.
    pub(super) fn withdraw_prayer(&mut self,headers:&[&str],id:u64)->Result<(),Refusal>{
        let actor=self.account(headers)?;
        self.prayers.as_mut().ok_or(Refusal::Storage)?.withdraw(&format!("{:032x}",actor.account_id().0),id)
    }
}
