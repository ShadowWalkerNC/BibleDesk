//! Internal admission for the existing personal sync store. No HTTP route,
//! legacy JWT/bearer credential, cached assertion, or production issuer here.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};
pub(crate) mod transport;
pub(crate) mod outbox;
pub(crate) mod ui_controller;
pub(crate) mod device_manager;
pub(crate) mod unified_owner;
#[cfg(feature = "private-desktop-host")]
pub(crate) mod host;
const ORIGIN:&str="https://bibledesk.up.railway.app";
const AUDIENCE:&str="bibledesk-rust-personal-sync-v1";
const TENANT:&str="native-authority-personal-v1";
const MAX_SAFE:u64=9_007_199_254_740_991;
const MAX_SESSION_TTL:u64=3600;

#[derive(Clone)]
pub(crate) struct Config { deployment:String }
#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
struct ConsentSnapshot {notes:bool,bookmarks:bool,position:bool}
/// Exact internal `createNativeSessionAuthority(...).check()` result. It is
/// not a public response or an assertion that may be supplied by a client.
#[derive(Clone,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct AuthorityReceipt {
    subject:String,deployment:String,audience:String,device_digest:String,session_digest:String,
    expires:u64,consent_revision:u64,consent:ConsentSnapshot,
}
/// Trusted internal implementer must query the current authority each invocation
/// with BOTH credentials and expected account, returning null on any failure.
/// Do not implement using client-supplied JSON, cached success, or legacy JWT.
pub(crate) trait AuthorityCheck {
    fn check(&mut self, grant:&str, device_proof:&str, expected_account:Option<&str>) -> Result<Option<AuthorityReceipt>,Refusal>;
}
/// Opaque queue binding established only from a successful internal check.
/// Persisting this in the protected native outbox is a later transport task.
#[derive(Clone,PartialEq,Eq)]
pub(crate) struct ConnectedBinding { device:Device, session_digest:String, consent_revision:u64 }

pub(crate) enum ConnectedOperation {
    Push {binding:ConnectedBinding, mutation:Mutation},
    Pull {binding:ConnectedBinding, collection:Collection,target:Target},
}
pub(crate) enum ConnectedResult { Push(Ack),Pull(Option<Record>) }
fn id(v:&str)->bool{!v.is_empty()&&v.len()<=128&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-')}
fn token(v:&str)->bool{v.len()==64&&v.bytes().all(|b|matches!(b,b'0'..=b'9'|b'a'..=b'f'))&&v.bytes().any(|b|b!=v.as_bytes()[0])}
fn digest(v:&str)->String{format!("{:x}",Sha256::digest(v.as_bytes()))}
fn now()->Result<u64,Refusal>{SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|Refusal::Unverified).map(|d|d.as_secs())}
impl AuthorityReceipt {
    fn enabled(&self,c:Collection)->bool{match c{Collection::Notes=>self.consent.notes,Collection::Bookmarks=>self.consent.bookmarks,Collection::Position=>self.consent.position}}
    fn binding(&self,config:&Config,grant:&str,proof:&str)->Result<ConnectedBinding,Refusal>{
        let t=now()?;
        if !id(&self.subject)||self.deployment!=config.deployment||self.audience!=AUDIENCE||
            self.device_digest!=digest(proof)||self.session_digest!=digest(grant)||self.consent_revision>MAX_SAFE||
            t==0||t>=self.expires||self.expires>t.saturating_add(MAX_SESSION_TTL)||self.expires>MAX_SAFE{return Err(Refusal::Unverified);}
        Ok(ConnectedBinding{device:Device{owner:Owner{deployment:config.deployment.clone(),tenant:TENANT.into(),subject:self.subject.clone()},id:self.device_digest.clone()},session_digest:self.session_digest.clone(),consent_revision:self.consent_revision})
    }
}
impl Store {
    /// Trusted wiring only. Require explicit deployment and exact site origin
    /// plus a persistent separate Store. Existing legacy data/session rows are
    /// not admitted; a connected store cannot serve the local bearer-only API.
    pub(crate) fn enable_connected(&mut self,origin:&str,audience:&str,deployment:&str)->Result<(),Refusal>{
        if origin!=ORIGIN||audience!=AUDIENCE||!id(deployment)||self.connected.is_some()||
            self.disk.as_ref().is_none_or(|d|d.deployment!=deployment)||!self.sessions.is_empty()||!self.grants.is_empty()||
            self.rows.keys().any(|k|k.owner.tenant!=TENANT||k.owner.deployment!=deployment)||
            self.receipts.keys().any(|(d,_)|d.owner.tenant!=TENANT||d.owner.deployment!=deployment){return Err(Refusal::Unverified);}
        self.connected=Some(Config{deployment:deployment.into()});Ok(())
    }
    fn connected_check(&self,authority:&mut impl AuthorityCheck,grant:&str,proof:&str,expected:Option<&ConnectedBinding>)->Result<(ConnectedBinding,AuthorityReceipt),Refusal>{
        let config=self.connected.as_ref().ok_or(Refusal::Unverified)?;
        if !token(grant)||!token(proof)||grant==proof{return Err(Refusal::Unverified);}
        let receipt=authority.check(grant,proof,expected.map(|b|b.device.owner.subject.as_str()))?.ok_or(Refusal::Unverified)?;
        let binding=receipt.binding(config,grant,proof)?;
        if let Some(old)=expected{
            if binding.device!=old.device||binding.session_digest!=old.session_digest{return Err(Refusal::Unverified);}
            if binding.consent_revision!=old.consent_revision{return Err(Refusal::ConsentRequired);}
        }
        Ok((binding,receipt))
    }
    /// Called at enrollment/explicit queue preparation, not as a future grant.
    pub(crate) fn connected_binding(&self,authority:&mut impl AuthorityCheck,grant:&str,proof:&str)->Result<ConnectedBinding,Refusal>{
        self.connected_check(authority,grant,proof,None).map(|(b,_)|b)
    }
    /// Every protected operation rechecks both secrets, expiry, subject, scope,
    /// consent revision and exact current collection consent immediately before
    /// operating on the same locked store. No legacy session/grant cache is used.
    pub(crate) fn connected_request(&mut self,reader:&Reader,authority:&mut impl AuthorityCheck,grant:&str,proof:&str,operation:ConnectedOperation)->Result<ConnectedResult,Refusal>{
        let (expected,collection)=match &operation{
            ConnectedOperation::Push{binding,mutation}=>(binding,mutation.change.collection()),
            ConnectedOperation::Pull{binding,collection,..}=>(binding,*collection),
        };
        let (binding,receipt)=self.connected_check(authority,grant,proof,Some(expected))?;
        if !receipt.enabled(collection){return Err(Refusal::ConsentRequired);}
        match operation{
            ConnectedOperation::Push{mutation,..}=>self.apply_scoped(reader,&binding.device,collection,&mutation).map(ConnectedResult::Push),
            ConnectedOperation::Pull{target,..}=>{
                let key=Self::scoped_key(reader,&binding.device.owner,collection,&target)?;
                Ok(ConnectedResult::Pull(self.rows.get(&key).cloned()))
            }
        }
    }
}

#[cfg(all(test,feature="sync-http"))]
mod tests {
    use super::*;
    use crate::sync::http::loopback::fixture;
    struct FakeAuthority {current:Option<AuthorityReceipt>,calls:usize}
    impl AuthorityCheck for FakeAuthority {
        fn check(&mut self,g:&str,p:&str,account:Option<&str>)->Result<Option<AuthorityReceipt>,Refusal>{
            self.calls+=1;
            Ok(self.current.clone().filter(|r|r.session_digest==digest(g)&&r.device_digest==digest(p)&&account.is_none_or(|a|a==r.subject)))
        }
    }
    fn receipt(g:&str,p:&str,subject:&str)->AuthorityReceipt{
        AuthorityReceipt{subject:subject.into(),deployment:"fictional-deployment".into(),audience:AUDIENCE.into(),device_digest:digest(p),session_digest:digest(g),expires:now().unwrap()+60,consent_revision:1,consent:ConsentSnapshot{notes:true,bookmarks:false,position:false}}
    }
    fn refused(result:Result<ConnectedResult,Refusal>,reason:Refusal){match result{Err(e)=>assert_eq!(e,reason),Ok(_)=>panic!("operation unexpectedly admitted")}}
    #[test]
    fn connected_sync_checks_every_operation_without_legacy_session_rows(){
        let root=std::env::temp_dir().join(format!("bibledesk-connected-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        let reader=fixture();let mut db=Store::create_local(&root,"fictional-deployment").unwrap();
        assert!(db.enable_connected("https://wrong.invalid",AUDIENCE,"fictional-deployment").is_err());
        assert!(db.enable_connected(ORIGIN,"wrong-audience","fictional-deployment").is_err());
        assert!(db.enable_connected(ORIGIN,AUDIENCE,"foreign").is_err());
        db.enable_connected(ORIGIN,AUDIENCE,"fictional-deployment").unwrap();
        let g="ab".repeat(32);let p="cd".repeat(32);let g2="ef".repeat(32);let p2="19".repeat(32);
        let good=receipt(&g,&p,"fictional-account");let mut a=FakeAuthority{current:Some(good.clone()),calls:0};
        let b=db.connected_binding(&mut a,&g,&p).unwrap();
        assert!(db.authenticate(&[&format!("Bearer {g}")]).is_err());assert!(db.sessions.is_empty());
        let target=Target{edition:"QA".into(),pack_sha256:reader.chapter("QA","Workshop",1).unwrap().pack_sha256,book:"Workshop".into(),chapter:1,verse:1};
        let mutation=Mutation{operation_id:format!("{:032x}",1),base_revision:0,target:target.clone(),change:Change::SaveNote{text:"Fictional note".into()}};
        let push=||ConnectedOperation::Push{binding:b.clone(),mutation:mutation.clone()};
        let pull=||ConnectedOperation::Pull{binding:b.clone(),collection:Collection::Notes,target:target.clone()};
        refused(db.connected_request(&reader,&mut a,&g,&p2,push()),Refusal::Unverified);
        assert!(db.rows.is_empty());
        a.current=None;refused(db.connected_request(&reader,&mut a,&g,&p,push()),Refusal::Unverified);
        a.current=Some(good.clone());a.current.as_mut().unwrap().expires=now().unwrap();refused(db.connected_request(&reader,&mut a,&g,&p,push()),Refusal::Unverified);
        a.current=Some(good.clone());a.current.as_mut().unwrap().deployment="other-deployment".into();refused(db.connected_request(&reader,&mut a,&g,&p,push()),Refusal::Unverified);
        a.current=Some(good.clone());a.current.as_mut().unwrap().subject="other-account".into();refused(db.connected_request(&reader,&mut a,&g,&p,push()),Refusal::Unverified);
        a.current=Some(good.clone());a.current.as_mut().unwrap().consent.notes=false;refused(db.connected_request(&reader,&mut a,&g,&p,push()),Refusal::ConsentRequired);
        assert!(db.rows.is_empty());a.current=Some(good.clone());
        let before=a.calls;
        for _ in 0..2 {match db.connected_request(&reader,&mut a,&g,&p,push()).unwrap(){ConnectedResult::Push(ack)=>assert_eq!(ack.revision,1),_=>panic!("expected push")}}
        assert_eq!(a.calls,before+2);assert_eq!(db.rows.len(),1);assert_eq!(db.receipts.len(),1);
        match db.connected_request(&reader,&mut a,&g,&p,pull()).unwrap(){ConnectedResult::Pull(Some(r))=>assert_eq!(r.revision,1),_=>panic!("expected persisted note")}
        let mut reused=mutation.clone();reused.change=Change::SaveNote{text:"Changed synthetic request".into()};
        refused(db.connected_request(&reader,&mut a,&g,&p,ConnectedOperation::Push{binding:b.clone(),mutation:reused}),Refusal::IdReused);
        let mut conflict=mutation.clone();conflict.operation_id=format!("{:032x}",2);
        refused(db.connected_request(&reader,&mut a,&g,&p,ConnectedOperation::Push{binding:b.clone(),mutation:conflict}),Refusal::Conflict{current_revision:1});
        refused(db.connected_request(&reader,&mut a,&g,&p,ConnectedOperation::Pull{binding:b.clone(),collection:Collection::Bookmarks,target:target.clone()}),Refusal::ConsentRequired);
        a.current.as_mut().unwrap().consent_revision=3; // disable/re-enable: stale queue remains stale
        refused(db.connected_request(&reader,&mut a,&g,&p,pull()),Refusal::ConsentRequired);
        a.current=Some(receipt(&g2,&p2,"fictional-account"));
        refused(db.connected_request(&reader,&mut a,&g2,&p2,pull()),Refusal::Unverified);
        let new_device=db.connected_binding(&mut a,&g2,&p2).unwrap();
        match db.connected_request(&reader,&mut a,&g2,&p2,ConnectedOperation::Pull{binding:new_device,collection:Collection::Notes,target:target.clone()}).unwrap(){ConnectedResult::Pull(Some(r))=>assert_eq!(r.revision,1),_=>panic!("same verified account must see own note")}
        a.current=Some(receipt(&g2,&p2,"different-account"));let foreign=db.connected_binding(&mut a,&g2,&p2).unwrap();
        match db.connected_request(&reader,&mut a,&g2,&p2,ConnectedOperation::Pull{binding:foreign,collection:Collection::Notes,target:target.clone()}).unwrap(){ConnectedResult::Pull(None)=>{},_=>panic!("foreign account saw note")}
        assert!(db.sessions.is_empty()&&db.grants.is_empty());drop(db);
        let mut db=Store::reopen_local(&root,"fictional-deployment",&reader).unwrap();
        db.enable_connected(ORIGIN,AUDIENCE,"fictional-deployment").unwrap();a.current=None;
        refused(db.connected_request(&reader,&mut a,&g,&p,pull()),Refusal::Unverified);
        a.current=Some(good);match db.connected_request(&reader,&mut a,&g,&p,pull()).unwrap(){ConnectedResult::Pull(Some(r))=>assert_eq!(r.revision,1),_=>panic!("existing row unavailable")}
        drop(db);std::fs::remove_dir_all(root).unwrap();
    }
}
