//! Explicit trusted operator-only local membership storage. No authentication
//! data, raw invites, user-selected tenant or HTTP operator endpoint.
use super::{ChurchPilot,Instance,Refusal};
use crate::church::{AccountId,ChurchId,Denied,Directory,InviteDigest,InvitePreview,Role};
use crate::local_json::{read_snapshot,replace_snapshot};
use bibledesk_native_reader::profile_lock::ProfileLock;
use serde::{Deserialize,Serialize};
use std::{io,path::{Path,PathBuf},time::{SystemTime,UNIX_EPOCH}};
const SCHEMA:&str="bibledesk.church-directory.v1";
const LIMIT:u64=4*1024*1024;
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {schema:String,deployment:String,tenant:String,directory:Directory}
pub(super) struct DirectoryDisk{path:PathBuf,expected:Vec<u8>,_lock:ProfileLock}
fn invalid()->io::Error{io::Error::other("Invalid church directory snapshot; original retained")}
fn now()->Result<u64,Refusal>{SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|Refusal::Storage).map(|d|d.as_secs())}
impl DirectoryDisk {
    fn lock(dir:&Path)->io::Result<Self>{
        let path=dir.canonicalize()?.join("church-directory-v1.state");let lock=ProfileLock::acquire(&path)?;
        Ok(Self{path,expected:vec![],_lock:lock})
    }
    fn encode(directory:&Directory,deployment:u128,tenant:ChurchId)->io::Result<Vec<u8>>{
        if deployment==0||!directory.valid_pilot_snapshot(tenant){return Err(invalid());}
        // Domain clone through its existing exact serde contract, not a new
        // role model or account authority.
        let directory:Directory=serde_json::from_slice(&serde_json::to_vec(directory)?).map_err(|_|invalid())?;
        Ok(serde_json::to_vec(&Snapshot{schema:SCHEMA.into(),deployment:format!("{deployment:032x}"),tenant:format!("{:032x}",tenant.0),directory})?)
    }
    fn create(dir:&Path,deployment:u128,tenant:ChurchId,directory:&Directory)->io::Result<Self>{
        let mut disk=Self::lock(dir)?;
        if read_snapshot(&disk.path,LIMIT)?.is_some(){return Err(io::ErrorKind::AlreadyExists.into());}
        let bytes=Self::encode(directory,deployment,tenant)?;replace_snapshot(&disk.path,LIMIT,None,&bytes)?;disk.expected=bytes;Ok(disk)
    }
    fn reopen(dir:&Path,deployment:u128,tenant:ChurchId)->io::Result<(Self,Directory)>{
        let mut disk=Self::lock(dir)?;let bytes=read_snapshot(&disk.path,LIMIT)?.ok_or(io::ErrorKind::NotFound)?;
        let snapshot:Snapshot=serde_json::from_slice(&bytes).map_err(|_|invalid())?;
        if snapshot.schema!=SCHEMA||snapshot.deployment!=format!("{deployment:032x}")||snapshot.tenant!=format!("{:032x}",tenant.0)||
            Self::encode(&snapshot.directory,deployment,tenant)?!=bytes{return Err(invalid());}
        // Canonical round-trip rejects unknown nested fields and noncanonical
        // serialization; map_pairs independently rejects duplicate keys.
        disk.expected=bytes;Ok((disk,snapshot.directory))
    }
    fn replace(&mut self,directory:&Directory,deployment:u128,tenant:ChurchId)->Result<(),Refusal>{
        let bytes=Self::encode(directory,deployment,tenant).map_err(|_|Refusal::Storage)?;
        replace_snapshot(&self.path,LIMIT,Some(&self.expected),&bytes).map_err(|_|Refusal::Storage)?;
        self.expected=bytes;Ok(())
    }
}
impl ChurchPilot {
    /// Initial creation is explicit and only from the already-proven pinned
    /// domain owner fixture/authority. Never overwrite an existing directory.
    pub(crate) fn create_directory_local(&mut self,dir:&Path)->io::Result<()> {
        if self.directory_disk.is_some(){return Err(io::ErrorKind::AlreadyExists.into());}
        self.directory_disk=Some(DirectoryDisk::create(dir,self.deployment,self.tenant,&self.directory)?);Ok(())
    }
    /// Restart uses the exact trusted tenant binding, and never seeds a fallback
    /// owner or restores sessions. A missing/invalid snapshot prevents launch.
    pub(crate) fn reopen_directory_local(dir:&Path,deployment:u128,tenant:ChurchId)->io::Result<Instance>{
        let (disk,directory)=DirectoryDisk::reopen(dir,deployment,tenant)?;
        let instance=Self::new(deployment,tenant,directory).map_err(|_|invalid())?;
        instance.lock().map_err(|_|invalid())?.directory_disk=Some(disk);Ok(instance)
    }
    pub(super) fn mutate_directory<T>(&mut self,f:impl FnOnce(&mut Directory,ChurchId)->Result<T,Denied>)->Result<T,Refusal>{
        let disk=self.directory_disk.as_mut().ok_or(Refusal::Storage)?;
        let mut next:Directory=serde_json::from_slice(&serde_json::to_vec(&self.directory).map_err(|_|Refusal::Storage)?).map_err(|_|Refusal::Storage)?;
        let value=f(&mut next,self.tenant).map_err(|_|Refusal::ConsentRequired)?;
        disk.replace(&next,self.deployment,self.tenant)?;
        self.directory=next;Ok(value)
    }
    // Trusted operator resolves recipient account/digest before invoking this.
    // Role is chosen by the verified issuer and the pinned domain enforces it;
    // no HTTP caller-selected role is accepted by this adapter.
    pub(crate) fn issue_invite_local(&mut self,headers:&[&str],recipient:AccountId,role:Role,digest:InviteDigest,expires:u64)->Result<(),Refusal>{
        let actor=self.account(headers)?;let t=now()?;
        self.mutate_directory(|d,id|d.issue_invite(&actor,id,recipient,role,digest,t,expires))
    }
    pub(crate) fn preview_invite_local(&self,headers:&[&str],digest:InviteDigest)->Result<InvitePreview,Refusal>{
        if self.directory_disk.is_none(){return Err(Refusal::Storage);}
        let actor=self.account(headers)?;self.directory.preview_invite(&actor,self.tenant,digest,now()?).map_err(|_|Refusal::ConsentRequired)
    }
    pub(crate) fn redeem_invite_local(&mut self,headers:&[&str],digest:InviteDigest,accepted:bool)->Result<Role,Refusal>{
        let actor=self.account(headers)?;let t=now()?;
        self.mutate_directory(|d,id|d.redeem_invite(&actor,id,digest,t,accepted))
    }
    pub(crate) fn decline_invite_local(&mut self,headers:&[&str],digest:InviteDigest)->Result<(),Refusal>{
        let actor=self.account(headers)?;let t=now()?;
        self.mutate_directory(|d,id|d.decline_invite(&actor,id,digest,t))
    }
    pub(crate) fn revoke_invite_local(&mut self,headers:&[&str],digest:InviteDigest)->Result<(),Refusal>{
        let actor=self.account(headers)?;self.mutate_directory(|d,id|d.revoke_invite(&actor,id,digest))
    }
    pub(crate) fn set_published_local(&mut self,headers:&[&str],published:bool)->Result<(),Refusal>{
        let actor=self.account(headers)?;self.mutate_directory(|d,id|d.set_published(&actor,id,published))
    }
}
