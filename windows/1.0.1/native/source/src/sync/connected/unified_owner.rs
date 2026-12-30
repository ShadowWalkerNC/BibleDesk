//! Private trusted host lifecycle. One worker owns the only credentials and
//! authority client for both device management and explicit saved-item sync.
//! No enrollment UI, public route, credential persistence, or automatic retry.
use super::{device_manager::{DeviceAccess,DeviceManager,DeviceStatus,DeviceRow,Request as DeviceRequest,Reply as DeviceReply},
    outbox::ConnectedCredentials,transport::LoopbackAuthorityClient,
    ui_controller::{ConnectedSyncController,ControllerOutcome,ControllerPreview,ControllerStatus}};
use crate::{Reader,sync::{Collection,Store,Refusal,native::protection::OutboxProtection}};
use bibledesk_native_reader::journal_selection::Selection;
use std::{path::PathBuf,sync::{Arc,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,SyncSender,TryRecvError}},thread};
use zeroize::Zeroizing;

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(crate) enum OwnerStatus {Held, Verifying, Ready, Unavailable}
/// The host supplies this previously enrolled protected blob. No UI field,
/// file path, key derivation, or fallback may create it.
pub(crate) enum TrustedProtection {
    WindowsUser(Zeroizing<Vec<u8>>),
    WindowsProfile,
    #[cfg(test)]
    Synthetic(Zeroizing<[u8;32]>),
}
impl TrustedProtection {
    fn source(&self)->OutboxProtection<'_> {match self {
        Self::WindowsUser(blob)=>OutboxProtection::WindowsUser(blob.as_slice()),
        Self::WindowsProfile=>OutboxProtection::WindowsProfile,
        #[cfg(test)]
        Self::Synthetic(key)=>OutboxProtection::Synthetic(key),
    }}
}
/// Requests carry only explicit local saved-item selections and scope; they
/// never contain grants, device proofs, authority keys, or raw account IDs.
pub(crate) enum NotebookRequest {
    OptIn{collection:Collection,edition:String,pack_sha256:String},
    Reopen{collection:Collection,edition:String,pack_sha256:String},
    Stage{selection:Selection,base_revision:u64},
    Review,
    Send{selection:Selection},
}
pub(crate) enum NotebookReply {
    Outcome(ControllerOutcome),
    Preview(Result<Option<ControllerPreview>,ControllerOutcome>),
}
enum Command {Device(DeviceRequest),Notebook(NotebookRequest),Consent(Collection,bool),SignOut}
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub(crate) enum LifecycleReply {ConsentChanged,ConsentUnknown,RemoteSignedOut,RemoteSignOutUnknown}
enum HostReply {Verified(bool), Notebook(NotebookReply,ControllerStatus),Lifecycle(LifecycleReply,ControllerStatus)}
struct SessionWorker {
    commands:SyncSender<Command>,
    replies:Receiver<HostReply>,
    device_replies:Option<Receiver<DeviceReply>>,
    cancel:Arc<AtomicBool>,
    done:Arc<AtomicBool>,
}
impl Drop for SessionWorker {fn drop(&mut self){self.cancel.store(true,Ordering::SeqCst);}}
/// A single owner is intended to be driven by a trusted private host thread.
/// Default public state is Held; attaching does not provision user sessions.
pub(crate) struct TrustedSessionOwner {
    worker:Option<SessionWorker>,
    owner_status:OwnerStatus,
    devices:DeviceManager,
    notebook_status:ControllerStatus,
    notebook_busy:bool,
    notebook_reply:Option<NotebookReply>,
    draining:Option<Arc<AtomicBool>>,
    lifecycle_busy:bool, lifecycle_reply:Option<LifecycleReply>,
}
impl Default for TrustedSessionOwner {
    fn default()->Self {Self{worker:None,owner_status:OwnerStatus::Held,devices:DeviceManager::default(),
        notebook_status:ControllerStatus::HeldUnavailable,notebook_busy:false,notebook_reply:None,draining:None,lifecycle_busy:false,lifecycle_reply:None}}
}
impl TrustedSessionOwner {
    pub(crate) fn status(&self)->OwnerStatus {self.owner_status}
    pub(crate) fn notebook_status(&self)->&ControllerStatus {&self.notebook_status}
    pub(crate) fn lifecycle_busy(&self)->bool{self.lifecycle_busy}
    pub(crate) fn notebook_busy(&self)->bool {self.notebook_busy}
    pub(crate) fn device_status(&self)->DeviceStatus {self.devices.status()}
    pub(crate) fn device_rows(&self)->&[DeviceRow] {self.devices.rows()}
    /// Inputs come only from an already-authenticated trusted lifecycle and the
    /// actual locked private store. One in-memory pair is moved, not cloned.
    /// Initial verification occurs off the UI thread before any action is admitted.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn attach(&mut self,authority:LoopbackAuthorityClient,creds:ConnectedCredentials,
        reader:Reader,store:Store,queue_dir:PathBuf,protection:TrustedProtection)->Result<(),Refusal> {
        self.detach();
        if self.is_draining(){return Err(Refusal::Storage);}
        self.draining=None;
        let (commands,receive)=mpsc::sync_channel(1);
        let (send,replies)=mpsc::sync_channel(1);
        let (device_send,device_replies)=mpsc::sync_channel(1);
        let cancel=Arc::new(AtomicBool::new(false));let worker_cancel=cancel.clone();
        let done=Arc::new(AtomicBool::new(false));let finished=done.clone();
        thread::Builder::new().name("bibledesk-private-connected-owner".into()).spawn(move||{
            struct Finish(Arc<AtomicBool>);
            impl Drop for Finish {fn drop(&mut self){self.0.store(true,Ordering::SeqCst);}}
            let _finished=Finish(finished);
            run_owner(authority,creds,reader,store,queue_dir,protection,receive,send,device_send,worker_cancel)
        }).map_err(|_|Refusal::Storage)?;
        self.worker=Some(SessionWorker{commands,replies,device_replies:Some(device_replies),cancel,done});
        self.owner_status=OwnerStatus::Verifying;
        Ok(())
    }
    /// Local detach is intentionally NOT a claimed remote sign-out/revocation.
    /// In-flight expressly authorized operations may finish; discard all stale
    /// results and queued work. The only credential pair is dropped by its worker.
    pub(crate) fn detach(&mut self) {
        if let Some(w)=self.worker.as_ref(){w.cancel.store(true,Ordering::SeqCst);self.draining=Some(w.done.clone());}
        self.devices.detach();self.worker=None;self.owner_status=OwnerStatus::Held;
        self.notebook_status=ControllerStatus::HeldUnavailable;self.notebook_busy=false;self.notebook_reply=None;self.lifecycle_busy=false;self.lifecycle_reply=None;
    }
    pub(crate) fn is_draining(&self)->bool {self.draining.as_ref().is_some_and(|d|!d.load(Ordering::SeqCst))}
    fn unavailable(&mut self){self.detach();self.owner_status=OwnerStatus::Unavailable;}
    /// Call from ordinary private host update/poll. Zero automatic socket work.
    pub(crate) fn poll(&mut self)->OwnerStatus {
        let result=self.worker.as_ref().map(|w|w.replies.try_recv());
        match result {
            Some(Ok(HostReply::Verified(true))) if self.owner_status==OwnerStatus::Verifying=>{
                let w=self.worker.as_mut().unwrap();
                let Some(replies)=w.device_replies.take() else {self.unavailable();return self.owner_status;};
                let tx=w.commands.clone();
                self.devices.attach_owner(Box::new(move|req|tx.try_send(Command::Device(req)).is_ok()),replies,w.cancel.clone());
                self.owner_status=OwnerStatus::Ready;
                // Controller's legacy SignedOut label means authenticated but queue closed.
                self.notebook_status=ControllerStatus::SignedOut;
            }
            Some(Ok(HostReply::Verified(false)))=>self.unavailable(),
            Some(Ok(HostReply::Notebook(reply,status))) if self.owner_status==OwnerStatus::Ready && self.notebook_busy=>{
                self.notebook_reply=Some(reply);self.notebook_status=status;self.notebook_busy=false;
            }
            Some(Ok(HostReply::Lifecycle(reply,status))) if self.lifecycle_busy=>{
                let remote=matches!(reply,LifecycleReply::RemoteSignedOut|LifecycleReply::RemoteSignOutUnknown);
                if remote {self.detach();}
                else {self.notebook_status=status;self.lifecycle_busy=false;}
                self.lifecycle_reply=Some(reply);
            }
            Some(Ok(_))|Some(Err(TryRecvError::Disconnected))=>self.unavailable(),
            _=>{}
        }
        if self.owner_status==OwnerStatus::Ready {self.devices.poll();}
        self.owner_status
    }
    fn device_busy(&self)->bool {matches!(self.devices.status(),DeviceStatus::Refreshing|DeviceStatus::Revoking)}
    pub(crate) fn refresh_devices(&mut self)->bool {self.owner_status==OwnerStatus::Ready && !self.notebook_busy && !self.lifecycle_busy && self.lifecycle_reply.is_none() && self.devices.refresh()}
    pub(crate) fn review_other_device(&mut self,row:usize)->bool {self.owner_status==OwnerStatus::Ready && !self.notebook_busy && !self.lifecycle_busy && self.lifecycle_reply.is_none() && self.devices.review_other(row)}
    pub(crate) fn cancel_device_review(&mut self)->bool {self.owner_status==OwnerStatus::Ready && self.devices.cancel_review()}
    pub(crate) fn confirm_other_device_revoke(&mut self)->bool {self.owner_status==OwnerStatus::Ready && !self.notebook_busy && !self.lifecycle_busy && self.lifecycle_reply.is_none() && self.devices.confirm_revoke()}
    /// Notebook uses the existing opt-in/stage/review/send state machine on the
    /// exact same worker. Refuse simultaneous or unconsumed requests.
    pub(crate) fn submit_notebook(&mut self,request:NotebookRequest)->bool {
        if self.owner_status!=OwnerStatus::Ready||self.device_busy()||self.notebook_busy||self.lifecycle_busy||self.lifecycle_reply.is_some()||self.notebook_reply.is_some()||matches!(self.devices.status(),DeviceStatus::ConfirmOtherDevice{..}){return false;}
        let sent=self.worker.as_ref().is_some_and(|w|w.commands.try_send(Command::Notebook(request)).is_ok());
        self.notebook_busy=sent;sent
    }
    fn submit_lifecycle(&mut self,command:Command,confirmed:bool)->bool{
        if !confirmed||self.owner_status!=OwnerStatus::Ready||self.notebook_busy||self.notebook_reply.is_some()||self.lifecycle_busy||self.lifecycle_reply.is_some()||self.device_busy()||matches!(self.devices.status(),DeviceStatus::ConfirmOtherDevice{..}){return false;}
        let sent=self.worker.as_ref().is_some_and(|w|w.commands.try_send(command).is_ok());
        self.lifecycle_busy=sent;if sent{self.devices.invalidate_view();}sent
    }
    pub(crate) fn set_collection_consent(&mut self,collection:Collection,enabled:bool,confirmed:bool)->bool{self.submit_lifecycle(Command::Consent(collection,enabled),confirmed)}
    pub(crate) fn sign_out_remote(&mut self,confirmed:bool)->bool{self.submit_lifecycle(Command::SignOut,confirmed)}
    pub(crate) fn take_lifecycle_reply(&mut self)->Option<LifecycleReply>{self.lifecycle_reply.take()}
    pub(crate) fn take_notebook_reply(&mut self)->Option<NotebookReply>{self.notebook_reply.take()}
}
impl Drop for TrustedSessionOwner {fn drop(&mut self){self.detach();}}

#[allow(clippy::too_many_arguments)]
fn run_owner(mut authority:LoopbackAuthorityClient,creds:ConnectedCredentials,reader:Reader,mut store:Store,
    queue_dir:PathBuf,protection:TrustedProtection,receive:Receiver<Command>,send:SyncSender<HostReply>,
    device_send:SyncSender<DeviceReply>,cancel:Arc<AtomicBool>) {
    // Verify exact authenticated subject/device/session/consent against the
    // already-configured private store; no assumed account supplied by the GUI.
    if cancel.load(Ordering::SeqCst){return;}
    let binding=match store.connected_binding(&mut authority,creds.grant(),creds.device_proof()) {
        Ok(b)=>b,
        Err(_)=>{let _=send.send(HostReply::Verified(false));return;}
    };
    if cancel.load(Ordering::SeqCst){return;}
    let mut devices=DeviceAccess::new(Some(binding.device.owner.subject.clone()));
    let mut notebook=ConnectedSyncController::new(authority);
    notebook.attach_session(creds);
    if send.send(HostReply::Verified(true)).is_err(){return;}
    while let Ok(command)=receive.recv(){
        if cancel.load(Ordering::SeqCst){break;}
        match command {
            Command::Device(req)=>{
                let reply=notebook.with_trusted_session(|authority,creds|devices.execute(authority,creds,req)).unwrap_or(DeviceReply::Unavailable);
                if cancel.load(Ordering::SeqCst)||device_send.send(reply).is_err(){break;}
            }
            Command::Consent(collection,enabled)=>{
                notebook.hold_queue();
                let ok=notebook.with_trusted_session(|authority,creds|authority.change_consent(creds,&binding.device.owner.subject,collection,enabled)).is_some_and(|v|v.is_ok());
                let reply=if ok{LifecycleReply::ConsentChanged}else{LifecycleReply::ConsentUnknown};
                if cancel.load(Ordering::SeqCst)||send.send(HostReply::Lifecycle(reply,notebook.status())).is_err(){break;}
            }
            Command::SignOut=>{
                let ok=notebook.with_trusted_session(|authority,creds|authority.remote_sign_out(creds,&binding.device.owner.subject)).is_some_and(|v|v.is_ok());
                notebook.sign_out();
                let reply=if ok{LifecycleReply::RemoteSignedOut}else{LifecycleReply::RemoteSignOutUnknown};
                if !cancel.load(Ordering::SeqCst){let _=send.send(HostReply::Lifecycle(reply,notebook.status()));}
                break;
            }
            Command::Notebook(req)=>{
                let reply=match req {
                    NotebookRequest::OptIn{collection,edition,pack_sha256}=>NotebookReply::Outcome(notebook.opt_in_create(&queue_dir,&reader,&store,collection,&edition,&pack_sha256,protection.source())),
                    NotebookRequest::Reopen{collection,edition,pack_sha256}=>NotebookReply::Outcome(notebook.reopen(&queue_dir,&reader,&store,collection,&edition,&pack_sha256,protection.source())),
                    NotebookRequest::Stage{selection,base_revision}=>NotebookReply::Outcome(notebook.stage_saved(&reader,&store,&selection,base_revision)),
                    NotebookRequest::Review=>NotebookReply::Preview(notebook.review_next(&store)),
                    NotebookRequest::Send{selection}=>NotebookReply::Outcome(notebook.approve_and_send(&reader,&mut store,&selection)),
                };
                if cancel.load(Ordering::SeqCst)||send.send(HostReply::Notebook(reply,notebook.status())).is_err(){break;}
            }
        }
    }
    notebook.sign_out();
}
#[cfg(all(test,feature="sync-http"))]
mod tests {
    use super::*;
    fn wait_until(owner:&mut TrustedSessionOwner, mut done:impl FnMut(&TrustedSessionOwner)->bool){
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(10);
        loop {owner.poll();if done(owner){break;}
            assert!(std::time::Instant::now()<deadline,"private owner fixture stalled");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    #[test] fn held_owner_never_admits_notebook_or_device_actions(){
        let mut owner=TrustedSessionOwner::default();
        assert_eq!(owner.poll(),OwnerStatus::Held);
        assert!(!owner.refresh_devices());assert!(!owner.review_other_device(0));
        assert!(!owner.confirm_other_device_revoke());assert!(!owner.submit_notebook(NotebookRequest::Review));
        assert!(owner.take_notebook_reply().is_none());assert!(owner.device_rows().is_empty());
        owner.detach();assert_eq!(owner.status(),OwnerStatus::Held);assert!(!owner.is_draining());
    }
    #[test]
    #[ignore="requires real separate synthetic Node/PGlite authority fixture"]
    fn actual_joined_unified_owner(){
        use crate::sync::connected::{ORIGIN,AUDIENCE,transport::LoopbackAuthorityConfig};
        use crate::sync::http::loopback::fixture;
        use bibledesk_native_reader::{Passage,journal_selection::Item,profile_lock::ProfileLock,study::{StudyRepository,Entry}};
        fn var(key:&str)->String{std::env::var(key).expect("synthetic joined fixture required")}
        assert_eq!(std::env::var("BD_DEVICE_JOINED_QA").as_deref(),Ok("1"));
        let hex=var("BD_DEVICE_QA_KEY");let mut key=[0;32];
        for (i,b) in key.iter_mut().enumerate(){*b=u8::from_str_radix(&hex[2*i..2*i+2],16).unwrap();}
        let config=LoopbackAuthorityConfig::new(var("BD_DEVICE_QA_PORT").parse().unwrap(),var("BD_DEVICE_QA_INSTANCE"),key,"transport-fixture".into()).unwrap();
        let creds=ConnectedCredentials::new(var("BD_DEVICE_QA_GRANT"),var("BD_DEVICE_QA_PROOF")).ok().unwrap();
        let root=std::env::temp_dir().join(format!("bd-unified-owner-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        let reader=fixture();
        let pack=reader.chapter("QA","Workshop",1).unwrap().pack_sha256;
        let journal=root.join("reading.state");
        let jlock=ProfileLock::acquire(&journal).unwrap();
        let at=Passage::new("Workshop",1,1,"QA").unwrap();
        StudyRepository::open(&journal).unwrap().save(&at,Entry{marked:false,note:"Synthetic unified owner note".into()}).unwrap();
        let selection=||Selection::saved(&journal,&at,&pack,Item::Note).unwrap();
        let mut store=Store::create_local(&root,"transport-fixture").unwrap();
        store.enable_connected(ORIGIN,AUDIENCE,"transport-fixture").unwrap();
        let mut owner=TrustedSessionOwner::default();
        owner.attach(LoopbackAuthorityClient::new(config),creds,reader,store,root.clone(),TrustedProtection::Synthetic(Zeroizing::new([11u8;32]))).unwrap();
        assert_eq!(owner.status(),OwnerStatus::Verifying);assert!(!owner.refresh_devices());assert!(!owner.submit_notebook(NotebookRequest::Review));
        wait_until(&mut owner,|o|o.status()!=OwnerStatus::Verifying);assert_eq!(owner.status(),OwnerStatus::Ready);
        assert!(owner.refresh_devices());assert!(!owner.submit_notebook(NotebookRequest::Review));
        wait_until(&mut owner,|o|o.device_status()!=DeviceStatus::Refreshing);
        assert_eq!(owner.device_status(),DeviceStatus::Ready);assert_eq!(owner.device_rows().len(),3);
        let current=owner.device_rows().iter().position(|d|d.current).unwrap();
        let other=owner.device_rows().iter().position(|d|!d.current).unwrap();
        assert!(!owner.review_other_device(current));assert!(owner.review_other_device(other));
        assert!(!owner.submit_notebook(NotebookRequest::Review));
        assert!(owner.cancel_device_review());assert!(!owner.confirm_other_device_revoke());
        assert!(owner.review_other_device(other));assert!(owner.confirm_other_device_revoke());
        wait_until(&mut owner,|o|o.device_status()!=DeviceStatus::Revoking);
        assert_eq!(owner.device_status(),DeviceStatus::RevokedAndRefreshed);assert_eq!(owner.device_rows().len(),2);
        assert!(owner.submit_notebook(NotebookRequest::OptIn{collection:Collection::Notes,edition:"QA".into(),pack_sha256:pack.clone()}));
        wait_until(&mut owner,|o|!o.notebook_busy());
        assert!(matches!(owner.take_notebook_reply(),Some(NotebookReply::Outcome(ControllerOutcome::Ready))));
        assert!(owner.submit_notebook(NotebookRequest::Stage{selection:selection(),base_revision:0}));
        wait_until(&mut owner,|o|!o.notebook_busy());
        assert!(matches!(owner.take_notebook_reply(),Some(NotebookReply::Outcome(ControllerOutcome::Staged))));
        assert!(owner.submit_notebook(NotebookRequest::Send{selection:selection()}));
        wait_until(&mut owner,|o|!o.notebook_busy());
        assert!(matches!(owner.take_notebook_reply(),Some(NotebookReply::Outcome(ControllerOutcome::Invalid))));
        assert!(owner.submit_notebook(NotebookRequest::Review));
        wait_until(&mut owner,|o|!o.notebook_busy());
        assert!(matches!(owner.take_notebook_reply(),Some(NotebookReply::Preview(Ok(Some(_))))));
        assert!(owner.submit_notebook(NotebookRequest::Send{selection:selection()}));
        wait_until(&mut owner,|o|!o.notebook_busy());
        assert!(matches!(owner.take_notebook_reply(),Some(NotebookReply::Outcome(ControllerOutcome::Sent{revision:1}))));
        assert!(owner.refresh_devices());owner.detach();
        assert_eq!(owner.status(),OwnerStatus::Held);assert!(!owner.refresh_devices());assert!(owner.take_notebook_reply().is_none());
        wait_until(&mut owner,|o|!o.is_draining());drop(jlock);drop(owner);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

