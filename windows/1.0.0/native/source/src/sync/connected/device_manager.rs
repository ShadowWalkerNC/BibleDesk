//! Private device-management UI controller. No enrollment, routing, or automatic
//! revocation. The trusted session owner supplies an in-memory existing credential
//! pair and actual loopback authority capability; account identity is derived from
//! its verified receipt, never from a UI field.
use super::{AuthorityCheck, outbox::ConnectedCredentials, transport::{LoopbackAuthorityClient, ManagedDevice}};
use crate::sync::Refusal;
use std::sync::{Arc, atomic::{AtomicBool,Ordering}, mpsc::{self,Receiver,SyncSender,TryRecvError}};
use std::thread;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DeviceStatus {
    Held,       // no trusted session attached
    Idle,       // attached; no network operation until explicit Refresh
    Refreshing,
    Ready,
    ConfirmOtherDevice { row: usize },
    Revoking,
    RevokedAndRefreshed,
    // Request may have reached the authority. Never silently retry or claim success.
    ReconcileRequired,
    // No verified list; allow explicit Refresh only, never use old rows.
    Unavailable,
}

/// Only display-safe fields and a local row index reach the UI. The session handle
/// is deliberately private; no grant, device proof, account ID or key in this view.
pub(crate) struct DeviceRow {
    handle: String,
    pub(crate) current: bool,
    pub(crate) issued_at: u64,
    pub(crate) expires_at: u64,
    pub(crate) consent_revision: u64,
    pub(crate) notes: bool,
    pub(crate) bookmarks: bool,
    pub(crate) position: bool,
}
impl From<ManagedDevice> for DeviceRow {
    fn from(item: ManagedDevice) -> Self {
        let notes=item.note_consent();let bookmarks=item.bookmark_consent();let position=item.position_consent();
        Self{handle:item.session_handle,current:item.current,issued_at:item.issued_at,expires_at:item.expires_at,
            consent_revision:item.consent_revision,notes,bookmarks,position}
    }
}

pub(super) enum Request { Refresh, Revocation {handle:String} }
pub(super) enum Reply { List(Vec<DeviceRow>), Revoked(Vec<DeviceRow>), Unavailable, Reconcile }
struct Worker {
    requests: Box<dyn Fn(Request)->bool + Send>,
    replies: Receiver<Reply>,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        // Not a remote sign-out. Closing the manager discards queued commands
        // and results; an already executing, expressly confirmed revoke may finish.
        self.cancelled.store(true,Ordering::SeqCst);
    }
}

/// UI thread calls show rows/review/confirm/poll. All bounded socket operations
/// occur on one background worker. There is no public constructor for a session.
pub(crate) struct DeviceManager {
    worker: Option<Worker>,
    status: DeviceStatus,
    rows: Vec<DeviceRow>,
}
impl Default for DeviceManager {
    fn default() -> Self {Self{worker:None,status:DeviceStatus::Held,rows:Vec::new()}}
}
impl DeviceManager {
    pub(crate) fn status(&self)->DeviceStatus {self.status}
    pub(crate) fn rows(&self)->&[DeviceRow] {
        if matches!(self.status,DeviceStatus::Ready|DeviceStatus::RevokedAndRefreshed|DeviceStatus::ConfirmOtherDevice{..}) {&self.rows} else {&[]}
    }
    /// Trusted lifecycle only. This transfers (does not clone) existing nonserializable
    /// session credentials into the private worker. Host must close this on sign-out.
    /// Attachment itself performs no socket or disk I/O.
    pub(crate) fn attach(&mut self, authority:LoopbackAuthorityClient, creds:ConnectedCredentials)->Result<(),Refusal> {
        self.detach();
        let (requests,receive)=mpsc::sync_channel(1);
        let (send,replies)=mpsc::sync_channel(1);
        let cancelled=Arc::new(AtomicBool::new(false));let cancel=cancelled.clone();
        thread::Builder::new().name("bibledesk-device-management".into()).spawn(move||{
            run_worker(authority,creds,receive,send,cancel)
        }).map_err(|_|Refusal::Storage)?;
        self.attach_owner(Box::new(move|req|requests.try_send(req).is_ok()),replies,cancelled);
        Ok(())
    }
    /// Private unified worker supplies an opaque command channel, not credentials.
    pub(super) fn attach_owner(&mut self, requests:Box<dyn Fn(Request)->bool+Send>,
        replies:Receiver<Reply>,cancelled:Arc<AtomicBool>) {
        self.detach();
        self.worker=Some(Worker{requests,replies,cancelled});
        self.status=DeviceStatus::Idle;
    }
    pub(crate) fn detach(&mut self) {self.worker=None;self.rows.clear();self.status=DeviceStatus::Held;}
    fn request(&mut self, req:Request, state:DeviceStatus)->bool {
        let sent=self.worker.as_ref().is_some_and(|w|(w.requests)(req));
        self.rows.clear();
        self.status=if sent {state}else{DeviceStatus::Unavailable};
        sent
    }
    /// Invalidate stale displayed consent following a lifecycle mutation.
    pub(super) fn invalidate_view(&mut self){
        self.rows.clear();
        if self.worker.is_some(){self.status=DeviceStatus::Idle;}
    }
    pub(crate) fn refresh(&mut self)->bool {
        if !matches!(self.status,DeviceStatus::Idle|DeviceStatus::Ready|DeviceStatus::RevokedAndRefreshed|DeviceStatus::Unavailable|DeviceStatus::ReconcileRequired)||self.worker.is_none(){return false;}
        self.request(Request::Refresh,DeviceStatus::Refreshing)
    }
    /// Index is accepted only from the currently verified list; not a raw handle.
    pub(crate) fn review_other(&mut self,row:usize)->bool {
        if !matches!(self.status,DeviceStatus::Ready|DeviceStatus::RevokedAndRefreshed){return false;}
        if self.rows.get(row).is_none_or(|item|item.current){return false;}
        self.status=DeviceStatus::ConfirmOtherDevice{row};
        true
    }
    pub(crate) fn cancel_review(&mut self)->bool {
        if !matches!(self.status,DeviceStatus::ConfirmOtherDevice{..}){return false;}
        self.status=DeviceStatus::Ready;true
    }
    /// No arbitrary target argument: exact handle from the still-reviewed list only.
    /// Callback is called only after an explicit affirmative user action.
    pub(crate) fn confirm_revoke(&mut self)->bool {
        let DeviceStatus::ConfirmOtherDevice{row}=self.status else {return false;};
        let Some(item)=self.rows.get(row).filter(|item|!item.current) else {return false;};
        let handle=item.handle.clone();
        self.request(Request::Revocation{handle},DeviceStatus::Revoking)
    }
    /// Nonblocking; call from ordinary render/update. No retries or automatic
    /// network refresh except the single read-only reconciliation after acknowledged revoke.
    pub(crate) fn poll(&mut self)->DeviceStatus {
        if !matches!(self.status,DeviceStatus::Refreshing|DeviceStatus::Revoking){return self.status;}
        let revoking=self.status==DeviceStatus::Revoking;
        let result=self.worker.as_ref().map(|w|w.replies.try_recv());
        match result {
            Some(Ok(Reply::List(rows))) if !revoking=>{self.rows=rows;self.status=DeviceStatus::Ready;}
            Some(Ok(Reply::Revoked(rows))) if revoking=>{self.rows=rows;self.status=DeviceStatus::RevokedAndRefreshed;}
            Some(Err(TryRecvError::Empty))=>{},
            Some(Ok(Reply::Unavailable)) if !revoking=>{self.rows.clear();self.status=DeviceStatus::Unavailable;}
            _=>{self.rows.clear();self.status=if revoking {DeviceStatus::ReconcileRequired}else{DeviceStatus::Unavailable};}
        }
        self.status
    }
}

/// Device request executor shared by the existing standalone QA controller
/// and the unified private worker, which owns the one actual session.
pub(super) struct DeviceAccess { account:Option<String> }
impl DeviceAccess {
    pub(super) fn new(account:Option<String>)->Self{Self{account}}
    pub(super) fn execute(&mut self,authority:&mut LoopbackAuthorityClient,creds:&ConnectedCredentials,req:Request)->Reply {
        let grant=creds.grant();let proof=creds.device_proof();
        match req {
            Request::Refresh=>{
                // A fresh verified check binds the first trusted account. Later
                // checks may only match that exact subject; never switch silently.
                let checked=authority.check(grant,proof,self.account.as_deref()).ok().flatten();
                if let Some(receipt)=checked {
                    let account=self.account.get_or_insert(receipt.subject);
                    match authority.list_devices(grant,proof,account) {
                        Ok(rows)=>Reply::List(rows.into_iter().map(DeviceRow::from).collect()),
                        Err(_)=>Reply::Unavailable,
                    }
                }else{Reply::Unavailable}
            }
            Request::Revocation{handle}=>{
                if let Some(account)=self.account.as_deref() {
                    // The transport rechecks durable credentials and exact handle.
                    // After explicit successful ack, reload list; an unknown outcome
                    // is never retried by this controller.
                    if authority.revoke_device(grant,proof,account,&handle,true).is_ok() {
                        match authority.list_devices(grant,proof,account) {
                            Ok(rows) if rows.iter().all(|row|row.session_handle!=handle)=>Reply::Revoked(rows.into_iter().map(DeviceRow::from).collect()),
                            _=>Reply::Reconcile,
                        }
                    }else{Reply::Reconcile}
                }else{Reply::Reconcile}
            }
        }
    }
}
fn run_worker(mut authority:LoopbackAuthorityClient,creds:ConnectedCredentials,receive:Receiver<Request>,
              send:SyncSender<Reply>,cancel:Arc<AtomicBool>){
    let mut access=DeviceAccess::new(None);
    while let Ok(req)=receive.recv(){
        if cancel.load(Ordering::SeqCst){break;}
        let reply=access.execute(&mut authority,&creds,req);
        if cancel.load(Ordering::SeqCst)||send.send(reply).is_err(){break;}
    }
}

#[cfg(all(test,feature="sync-http"))]
mod tests {
    use super::*;
    use crate::sync::connected::transport::LoopbackAuthorityConfig;
    use std::time::{Duration,Instant};
    fn wait(manager:&mut DeviceManager,pending:DeviceStatus)->DeviceStatus {
        let deadline=Instant::now()+Duration::from_secs(8);
        while manager.poll()==pending {
            assert!(Instant::now()<deadline,"device controller fixture stalled");
            thread::sleep(Duration::from_millis(5));
        }
        manager.status()
    }
    #[test]
    fn no_session_never_admits_requests() {
        let mut manager=DeviceManager::default();
        assert_eq!(manager.status(),DeviceStatus::Held);
        assert!(!manager.refresh());assert!(!manager.review_other(0));assert!(!manager.confirm_revoke());
        assert!(manager.rows().is_empty());manager.detach();
    }
    #[test]
    #[ignore = "requires separate synthetic Node/PGlite joined fixture"]
    fn actual_joined_device_manager() {
        fn var(key:&str)->String{std::env::var(key).expect("synthetic joined fixture required")}
        assert_eq!(std::env::var("BD_DEVICE_JOINED_QA").as_deref(),Ok("1"));
        let hex=var("BD_DEVICE_QA_KEY");
        let mut key=[0;32];
        for (i,b) in key.iter_mut().enumerate(){*b=u8::from_str_radix(&hex[2*i..2*i+2],16).unwrap();}
        let config=||LoopbackAuthorityConfig::new(var("BD_DEVICE_QA_PORT").parse().unwrap(),
            var("BD_DEVICE_QA_INSTANCE"),key,"transport-fixture".into()).ok().unwrap();
        let creds=ConnectedCredentials::new(var("BD_DEVICE_QA_GRANT"),var("BD_DEVICE_QA_PROOF")).ok().unwrap();
        let mut manager=DeviceManager::default();
        manager.attach(LoopbackAuthorityClient::new(config()),creds).ok().unwrap();
        assert_eq!(manager.status(),DeviceStatus::Idle);assert!(!manager.confirm_revoke());
        assert!(manager.refresh());assert!(!manager.refresh());assert!(manager.rows().is_empty());
        assert_eq!(wait(&mut manager,DeviceStatus::Refreshing),DeviceStatus::Ready);
        assert_eq!(manager.rows().len(),3);
        let old=super::super::digest(&var("BD_DEVICE_QA_TARGET_GRANT"));
        let stale=manager.rows().iter().position(|item|item.handle==old).unwrap();
        assert!(manager.review_other(stale));
        // A second trusted actor revokes this remote session after our review.
        let mut concurrent=LoopbackAuthorityClient::new(config());
        assert!(concurrent.revoke_device(&var("BD_DEVICE_QA_GRANT"),&var("BD_DEVICE_QA_PROOF"),
            &var("BD_DEVICE_QA_ACCOUNT"),&old,true).is_ok());
        assert!(manager.confirm_revoke());
        assert_eq!(wait(&mut manager,DeviceStatus::Revoking),DeviceStatus::ReconcileRequired);
        assert!(manager.rows().is_empty());assert!(!manager.confirm_revoke());
        assert!(manager.refresh());
        assert_eq!(wait(&mut manager,DeviceStatus::Refreshing),DeviceStatus::Ready);
        assert_eq!(manager.rows().len(),2);
        let other=manager.rows().iter().position(|item|!item.current).unwrap();
        let current=manager.rows().iter().position(|item|item.current).unwrap();
        assert!(!manager.review_other(current));assert!(manager.review_other(other));
        assert!(manager.cancel_review());assert!(!manager.confirm_revoke());
        assert_eq!(manager.rows().len(),2);assert!(manager.review_other(other));
        assert!(manager.confirm_revoke());assert!(!manager.confirm_revoke());assert!(!manager.refresh());
        assert_eq!(wait(&mut manager,DeviceStatus::Revoking),DeviceStatus::RevokedAndRefreshed);
        assert_eq!(manager.rows().len(),1);assert!(manager.rows()[0].current);
        assert!(!manager.review_other(0));
        manager.detach();assert_eq!(manager.status(),DeviceStatus::Held);assert!(!manager.refresh());assert!(manager.rows().is_empty());
    }
}
