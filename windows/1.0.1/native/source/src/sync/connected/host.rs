//! Private opt-in host boundary for a native GUI render loop. Not a login route.
//! The supervisor must deliver this boot capability IN PROCESS, not via URL,
//! command-line, environment, prefs or untrusted renderer. No credential field
//! is returned to the GUI. Origin/deployment and peer socket are fixed below.
use super::{ORIGIN,AUDIENCE,transport::{LoopbackAuthorityConfig,LoopbackAuthorityClient,PendingEnrollment,EnrolledSession},
    unified_owner::{TrustedSessionOwner,TrustedProtection,OwnerStatus,LifecycleReply,NotebookRequest,NotebookReply},
    ui_controller::ControllerOutcome,device_manager::DeviceStatus};
use crate::{Reader,sync::{Collection,Store,Refusal}};
use std::{path::PathBuf,thread,sync::mpsc::{self,Receiver,TryRecvError}};
use zeroize::Zeroizing;

pub struct SupervisorBoot {config:LoopbackAuthorityConfig,deployment:String}
impl SupervisorBoot {
    /// Read only the bounded inherited one-shot bootstrap pipe. Never accepts
    /// authority keys in command arguments, environment, URL or a profile file.
    pub fn read_private_pipe(mut input:impl std::io::Read)->Result<Self,Refusal>{
        use std::io::Read;
        let mut bytes=Zeroizing::new(Vec::new());
        (&mut input).take(236).read_to_end(&mut bytes).map_err(|_|Refusal::Storage)?;
        if bytes.len()<108||bytes.len()>235||&bytes[..8]!=b"BDBOOT1\0"{return Err(Refusal::Unverified);}
        let port=u16::from_be_bytes([bytes[8],bytes[9]]);
        let mut key=Zeroizing::new([0u8;32]);key.copy_from_slice(&bytes[10..42]);
        let instance=std::str::from_utf8(&bytes[42..106]).map_err(|_|Refusal::Unverified)?.to_owned();
        let n=bytes[106] as usize;
        if n==0||n>128||bytes.len()!=107+n{return Err(Refusal::Unverified);}
        let deployment=std::str::from_utf8(&bytes[107..]).map_err(|_|Refusal::Unverified)?.to_owned();
        Self::from_private_supervisor(port,instance,*key,deployment,true)
    }
    pub fn deployment(&self)->&str{&self.deployment}
    /// Explicit trusted in-process supervisor handoff for ONE boot.
    pub fn from_private_supervisor(port:u16,instance:String,key:[u8;32],deployment:String,confirmed_private:bool)->Result<Self,Refusal>{
        let mut key=Zeroizing::new(key);
        if !confirmed_private{return Err(Refusal::Unverified);}
        let result=LoopbackAuthorityConfig::new(port,instance,*key,deployment.clone());
        key.fill(0);
        Ok(Self{config:result?,deployment})
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum HostStatus {Held,ReadyForAccount,VerifyingAccount,ReviewDeviceEnrollment,Completing,Attaching,Connected,Unavailable,RemoteSignedOut,RemoteSignOutUnknown}
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub enum ConsentResult {Changed,Unknown}
#[derive(Clone,Debug,PartialEq,Eq)] pub struct DeviceView {pub current:bool,pub issued_at:u64,pub expires_at:u64,pub notes:bool,pub bookmarks:bool,pub position:bool}
#[derive(Clone,Debug,PartialEq,Eq)] pub enum DeviceViewStatus {Held,Idle,Refreshing,Ready,ConfirmOther{row:usize},Revoking,Revoked,Reconcile,Unavailable}
#[derive(Clone,Debug,PartialEq,Eq)] pub enum QueueResult {Ready,Staged,Sent{revision:u64},Denied,ConsentRequired,AmbiguousRetry,Conflict{current_revision:u64},Unavailable,Invalid,ReviewEmpty,Review{base_revision:u64,ambiguous_retry:bool}}
enum WorkResult {Pending(Result<PendingEnrollment,Refusal>),Complete(Result<EnrolledSession,Refusal>)}
struct Resources {reader:Reader,store:Store,queue_dir:PathBuf}
pub struct PrivateHost {
    state:HostStatus, boot:Option<SupervisorBoot>, resources:Option<Resources>,
    pending:Option<PendingEnrollment>, worker:Option<Receiver<WorkResult>>,
    owner:TrustedSessionOwner, consent_result:Option<ConsentResult>,
}
impl Default for PrivateHost {
    fn default()->Self{Self{state:HostStatus::Held,boot:None,resources:None,pending:None,worker:None,owner:Default::default(),consent_result:None}}
}
impl PrivateHost {
    pub fn status(&self)->HostStatus{self.state}
    pub fn lifecycle_busy(&self)->bool{self.owner.lifecycle_busy()}
    /// Trusted supervisor profile path preflight, BEFORE any private Store write.
    pub fn validate_profile_dir(path:&std::path::Path)->Result<(),Refusal>{
        #[cfg(windows)] verify_windows_profile(path)?;
        if !path.is_absolute()||!path.is_dir(){return Err(Refusal::Storage);}
        Ok(())
    }
    /// Caller supplies separately locked private Store and trusted dedicated
    /// queue directory; never create/reset Store implicitly from a login action.
    pub fn arm(&mut self,boot:SupervisorBoot,reader:Reader,mut store:Store,queue_dir:PathBuf,deployment:&str)->Result<(),Refusal>{
        if self.state!=HostStatus::Held||self.worker.is_some()||self.owner.is_draining(){return Err(Refusal::Unverified);}
        #[cfg(windows)] verify_windows_profile(&queue_dir)?;
        let dir=queue_dir.canonicalize().map_err(|_|Refusal::Storage)?;
        #[cfg(windows)] verify_windows_profile(&dir)?;
        if !dir.is_dir(){return Err(Refusal::Storage);}
        if boot.deployment!=deployment{return Err(Refusal::Unverified);}
        store.enable_connected(ORIGIN,AUDIENCE,deployment)?;
        self.resources=Some(Resources{reader,store,queue_dir:dir});self.boot=Some(boot);self.state=HostStatus::ReadyForAccount;Ok(())
    }
    /// Receives the trusted host's actual password entry in a zeroizing buffer,
    /// not a token. Never persists or returns it; one bounded worker.
    pub fn submit_account(&mut self,email:String,password:Zeroizing<String>)->bool{
        if self.state!=HostStatus::ReadyForAccount||self.worker.is_some(){return false;}
        let Some(boot)=self.boot.take() else{return false;};
        let (tx,rx)=mpsc::sync_channel(1);
        if thread::Builder::new().name("bibledesk-private-enrollment".into()).spawn(move||{
            let result=LoopbackAuthorityClient::new(boot.config).begin_enrollment(&email,password);
            let _=tx.send(WorkResult::Pending(result));
        }).is_err(){self.state=HostStatus::Unavailable;self.resources=None;return false;}
        self.worker=Some(rx);self.state=HostStatus::VerifyingAccount;true
    }
    /// Explicit user review of this one device, NOT consent to sync collections.
    pub fn confirm_device(&mut self,confirmed:bool)->bool{
        if !confirmed||self.state!=HostStatus::ReviewDeviceEnrollment||self.worker.is_some(){return false;}
        let Some(pending)=self.pending.take() else{return false;};
        let(tx,rx)=mpsc::sync_channel(1);
        if thread::Builder::new().name("bibledesk-private-completion".into()).spawn(move||{
            let _=tx.send(WorkResult::Complete(pending.complete(true)));
        }).is_err(){self.state=HostStatus::Unavailable;self.resources=None;return false;}
        self.worker=Some(rx);self.state=HostStatus::Completing;true
    }
    /// Poll from ordinary app update; no network/disk work or wait on render thread.
    pub fn poll(&mut self)->HostStatus{
        let reply=self.worker.as_ref().map(|rx|rx.try_recv());
        match reply{
            Some(Ok(WorkResult::Pending(Ok(p)))) if self.state==HostStatus::VerifyingAccount=>{
                self.worker=None;self.pending=Some(p);self.state=HostStatus::ReviewDeviceEnrollment;
            }
            Some(Ok(WorkResult::Complete(Ok(session)))) if self.state==HostStatus::Completing=>{
                self.worker=None;
                if let Some(res)=self.resources.take(){
                    self.state=if session.into_owner(&mut self.owner,res.reader,res.store,res.queue_dir,TrustedProtection::WindowsProfile).is_ok(){HostStatus::Attaching}else{HostStatus::Unavailable};
                }else{self.state=HostStatus::Unavailable;}
            }
            Some(Ok(_))|Some(Err(TryRecvError::Disconnected))=>{
                self.worker=None;self.resources=None;self.pending=None;
                if self.state!=HostStatus::Held{self.state=HostStatus::Unavailable;}
            }
            _=>{}
        }
        match self.owner.poll(){
            OwnerStatus::Ready if self.state==HostStatus::Attaching=>self.state=HostStatus::Connected,
            OwnerStatus::Unavailable if matches!(self.state,HostStatus::Attaching|HostStatus::Connected)=>self.state=HostStatus::Unavailable,
            _=>{}
        }
        if let Some(reply)=self.owner.take_lifecycle_reply(){
            match reply{
                LifecycleReply::RemoteSignedOut=>self.state=HostStatus::RemoteSignedOut,
                LifecycleReply::RemoteSignOutUnknown=>self.state=HostStatus::RemoteSignOutUnknown,
                _=>self.last_consent_result(reply),
            }
        }
        self.state
    }
    // Consent result does not assert a successful queue unlock; explicit
    // protected operation will freshly verify exact authority and scope.
    fn last_consent_result(&mut self,reply:LifecycleReply){
        // Unknown mutation status deliberately holds the account until explicit restart.
        if reply==LifecycleReply::ConsentUnknown{self.owner.detach();self.state=HostStatus::Unavailable;self.consent_result=Some(ConsentResult::Unknown);}
        else if reply==LifecycleReply::ConsentChanged{self.consent_result=Some(ConsentResult::Changed);}
    }
    pub fn set_consent(&mut self,collection:Collection,enabled:bool,confirmed:bool)->bool{
        self.state==HostStatus::Connected&&self.consent_result.is_none()&&self.owner.set_collection_consent(collection,enabled,confirmed)
    }
    pub fn take_consent_result(&mut self)->Option<ConsentResult>{self.consent_result.take()}
    pub fn device_status(&self)->DeviceViewStatus{
        match self.owner.device_status(){
            DeviceStatus::Held=>DeviceViewStatus::Held,DeviceStatus::Idle=>DeviceViewStatus::Idle,
            DeviceStatus::Refreshing=>DeviceViewStatus::Refreshing,DeviceStatus::Ready=>DeviceViewStatus::Ready,
            DeviceStatus::ConfirmOtherDevice{row}=>DeviceViewStatus::ConfirmOther{row},DeviceStatus::Revoking=>DeviceViewStatus::Revoking,
            DeviceStatus::RevokedAndRefreshed=>DeviceViewStatus::Revoked,DeviceStatus::ReconcileRequired=>DeviceViewStatus::Reconcile,
            DeviceStatus::Unavailable=>DeviceViewStatus::Unavailable,
        }
    }
    pub fn devices(&self)->Vec<DeviceView>{self.owner.device_rows().iter().map(|r|DeviceView{current:r.current,issued_at:r.issued_at,expires_at:r.expires_at,notes:r.notes,bookmarks:r.bookmarks,position:r.position}).collect()}
    pub fn refresh_devices(&mut self)->bool{self.state==HostStatus::Connected&&self.owner.refresh_devices()}
    pub fn review_other_device(&mut self,row:usize)->bool{self.state==HostStatus::Connected&&self.owner.review_other_device(row)}
    pub fn cancel_device_review(&mut self)->bool{self.state==HostStatus::Connected&&self.owner.cancel_device_review()}
    pub fn confirm_other_revoke(&mut self,confirmed:bool)->bool{confirmed&&self.state==HostStatus::Connected&&self.owner.confirm_other_device_revoke()}
    pub fn prepare_queue(&mut self,collection:Collection,edition:String,pack_sha256:String,create:bool,confirmed:bool)->bool{
        if !confirmed||self.state!=HostStatus::Connected{return false;}
        let request=if create{NotebookRequest::OptIn{collection,edition,pack_sha256}}else{NotebookRequest::Reopen{collection,edition,pack_sha256}};
        self.owner.submit_notebook(request)
    }
    pub fn stage_saved(&mut self,selection:bibledesk_native_reader::journal_selection::Selection,base_revision:u64)->bool{
        self.state==HostStatus::Connected&&self.owner.submit_notebook(NotebookRequest::Stage{selection,base_revision})
    }
    pub fn review_saved(&mut self)->bool{self.state==HostStatus::Connected&&self.owner.submit_notebook(NotebookRequest::Review)}
    pub fn send_reviewed(&mut self,selection:bibledesk_native_reader::journal_selection::Selection,confirmed:bool)->bool{
        confirmed&&self.state==HostStatus::Connected&&self.owner.submit_notebook(NotebookRequest::Send{selection})
    }
    pub fn queue_busy(&self)->bool{self.owner.notebook_busy()}
    pub fn take_queue_result(&mut self)->Option<QueueResult>{
        fn map(v:ControllerOutcome)->QueueResult{match v{
            ControllerOutcome::Ready=>QueueResult::Ready,ControllerOutcome::Staged=>QueueResult::Staged,
            ControllerOutcome::Sent{revision}=>QueueResult::Sent{revision},ControllerOutcome::Denied=>QueueResult::Denied,
            ControllerOutcome::ConsentRequired=>QueueResult::ConsentRequired,ControllerOutcome::AmbiguousRetry=>QueueResult::AmbiguousRetry,
            ControllerOutcome::Conflict{current_revision}=>QueueResult::Conflict{current_revision},
            ControllerOutcome::Unavailable=>QueueResult::Unavailable,ControllerOutcome::Invalid=>QueueResult::Invalid}}
        self.owner.take_notebook_reply().map(|r|match r{
            NotebookReply::Outcome(v)=>map(v),NotebookReply::Preview(Err(v))=>map(v),
            NotebookReply::Preview(Ok(None))=>QueueResult::ReviewEmpty,
            NotebookReply::Preview(Ok(Some(v)))=>QueueResult::Review{base_revision:v.base_revision,ambiguous_retry:v.ambiguous_retry}})
    }
    pub fn sign_out(&mut self,confirmed:bool)->bool{
        self.state==HostStatus::Connected&&self.owner.sign_out_remote(confirmed)
    }
    /// Local cancellation is not remote sign-out. If completion is in flight,
    /// retain receiver until it finishes, discard reply; never re-arm early.
    pub fn cancel_local(&mut self){
        self.pending=None;self.boot=None;self.resources=None;self.owner.detach();self.consent_result=None;self.state=HostStatus::Held;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature="sync-http")]
    #[test]
    #[ignore="requires actual separate private synthetic authority fixture"]
    fn actual_async_host_enrollment_and_no_dpapi_fail_closed(){
        use super::super::transport::decode_hex32_for_host_test;
        fn var(k:&str)->String{std::env::var(k).expect("synthetic fixture required")}
        assert_eq!(var("BD_ENROLL_QA"),"1");
        let key=decode_hex32_for_host_test(&var("BD_DEVICE_QA_KEY")).unwrap();
        let boot=SupervisorBoot::from_private_supervisor(var("BD_DEVICE_QA_PORT").parse().unwrap(),var("BD_DEVICE_QA_INSTANCE"),key,"transport-fixture".into(),true).unwrap();
        let root=std::env::temp_dir().join(format!("bd-host-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        let reader=crate::sync::http::loopback::fixture();
        let pack=reader.chapter("QA","Workshop",1).unwrap().pack_sha256;
        let store=Store::create_local(&root,"transport-fixture").unwrap();
        let mut host=PrivateHost::default();
        host.arm(boot,reader,store,root.clone(),"transport-fixture").unwrap();
        assert!(host.submit_account("transport-reader@example.invalid".into(),Zeroizing::new("fictional transport password".into())));
        assert!(!host.confirm_device(true));
        let wait=|h:&mut PrivateHost,expected:HostStatus|{let end=std::time::Instant::now()+std::time::Duration::from_secs(8);while h.poll()!=expected{assert!(std::time::Instant::now()<end);std::thread::sleep(std::time::Duration::from_millis(5));}};
        wait(&mut host,HostStatus::ReviewDeviceEnrollment);
        assert!(!host.confirm_device(false));assert!(host.confirm_device(true));wait(&mut host,HostStatus::Connected);
        assert!(host.prepare_queue(Collection::Notes,"QA".into(),pack.clone(),true,true));
        let result=|h:&mut PrivateHost|{let end=std::time::Instant::now()+std::time::Duration::from_secs(8);loop{h.poll();if let Some(v)=h.take_queue_result(){break v;}assert!(std::time::Instant::now()<end);std::thread::sleep(std::time::Duration::from_millis(5));}};
        assert_eq!(result(&mut host),QueueResult::ConsentRequired);
        assert!(host.set_consent(Collection::Notes,true,true));let end=std::time::Instant::now()+std::time::Duration::from_secs(8);
        loop{host.poll();if let Some(v)=host.take_consent_result(){assert_eq!(v,ConsentResult::Changed);break;}assert!(std::time::Instant::now()<end);std::thread::sleep(std::time::Duration::from_millis(5));}
        assert!(host.prepare_queue(Collection::Notes,"QA".into(),pack,true,true));
        #[cfg(not(windows))] assert_eq!(result(&mut host),QueueResult::Unavailable);
        #[cfg(windows)] assert_eq!(result(&mut host),QueueResult::Ready);
        #[cfg(windows)] {
            let names=std::fs::read_dir(&root).unwrap().map(|x|x.unwrap().file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
            assert_eq!(names.iter().filter(|n|n.ends_with(".dpapi")).count(),1);
            assert_eq!(names.iter().filter(|n|n.starts_with("connected-outbox-")&&n.ends_with(".state")).count(),1);
        }
        #[cfg(not(windows))] assert!(std::fs::read_dir(&root).unwrap().all(|v|{let n=v.unwrap().file_name();let n=n.to_string_lossy();!n.ends_with(".dpapi")&&!(n.starts_with("connected-outbox-")&&n.ends_with(".state"))}));
        assert!(host.sign_out(true));wait(&mut host,HostStatus::RemoteSignedOut);
        host.cancel_local();let end=std::time::Instant::now()+std::time::Duration::from_secs(8);while host.owner.is_draining(){assert!(std::time::Instant::now()<end);std::thread::sleep(std::time::Duration::from_millis(5));}
        drop(host);std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn one_shot_boot_pipe_checks_exact_shape(){
        let mut bytes=Vec::from(&b"BDBOOT1\0"[..]);bytes.extend_from_slice(&1234u16.to_be_bytes());
        bytes.extend(0u8..32);bytes.extend_from_slice("0123456789abcdef".repeat(4).as_bytes());
        bytes.push(7);bytes.extend_from_slice(b"fixture");
        assert_eq!(SupervisorBoot::read_private_pipe(bytes.as_slice()).unwrap().deployment(),"fixture");
        let mut extra=bytes.clone();extra.push(0);assert!(SupervisorBoot::read_private_pipe(extra.as_slice()).is_err());
        assert!(SupervisorBoot::read_private_pipe(&bytes[..bytes.len()-1]).is_err());
        bytes[8]=0;bytes[9]=0;assert!(SupervisorBoot::read_private_pipe(bytes.as_slice()).is_err());
    }
    #[test]
    fn default_and_cancel_never_admit_private_actions(){
        let mut host=PrivateHost::default();
        assert_eq!(host.poll(),HostStatus::Held);assert!(!host.submit_account("fixture".into(),Zeroizing::new("fixture".into())));
        assert!(!host.confirm_device(true));assert!(!host.set_consent(Collection::Notes,true,true));assert!(!host.sign_out(true));
        assert!(SupervisorBoot::from_private_supervisor(1234,"0123456789abcdef".repeat(4),[1;32],"fixture".into(),false).is_err());
        host.cancel_local();assert_eq!(host.poll(),HostStatus::Held);
    }
}

#[cfg(windows)]
fn verify_windows_profile(path:&std::path::Path)->Result<(),Refusal>{
    use std::{os::windows::fs::MetadataExt,path::{Component,Prefix}};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let disk=match path.components().next(){Some(Component::Prefix(p))=>match p.kind(){Prefix::Disk(d)|Prefix::VerbatimDisk(d)=>d,_=>return Err(Refusal::Storage)},_=>return Err(Refusal::Storage)};
    if !path.is_absolute(){return Err(Refusal::Storage);}
    let drive=[disk as u16,b':' as u16,b'\\' as u16,0];
    // DRIVE_FIXED (3) only; no UNC, removable or mapped network drive.
    if unsafe{GetDriveTypeW(drive.as_ptr())}!=3{return Err(Refusal::Storage);}
    for a in path.ancestors(){
        let m=std::fs::symlink_metadata(a).map_err(|_|Refusal::Storage)?;
        if m.file_attributes()&0x400!=0{return Err(Refusal::Storage);}
    }
    Ok(())
}
