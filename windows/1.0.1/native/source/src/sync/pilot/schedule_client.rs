//! Private same-pilot sermon client. Reuses existing native bounded HTTP framing.
//! No account creation, public/remote address, desktop endpoint swapping, or
//! credentials sourced from a UI form. Only the trusted private pilot supplies a
//! verified live session. Every operation is independently authorized by the server.
use super::{ChurchPilot,Refusal,schedule::valid};
pub(crate) use super::schedule::Sermon as ScheduleRow;
use crate::sync::native::exchange_church_sermons;
use serde::Deserialize;
use serde_json::{Value,json};
use std::{collections::BTreeSet,net::{Ipv4Addr,SocketAddr},time::{SystemTime,UNIX_EPOCH}};
use zeroize::Zeroizing;

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(crate) enum ScheduleError {
    Unverified, Forbidden, Invalid, RefreshRequired,
    // Timeouts, storage errors and ambiguous acknowledgements require refresh;
    // the client never retries a write automatically or claims success.
    Unavailable,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancelled {id:u64,revision:u64,cancelled:bool}

pub(crate) struct ScheduleClient {
    addr:SocketAddr,
    authorization:Option<Zeroizing<String>>,
    expiry:u64,
    rows:Option<Vec<ScheduleRow>>,
    reviewed:Option<(u64,u64)>,
}
impl ScheduleClient {
    /// Trusted same-pilot in-process handoff only. The host binds its actual
    /// loopback server address. Not a remote issuer nor a public constructor.
    pub(crate) fn from_verified_pilot(addr:SocketAddr,pilot:&ChurchPilot,authorization:&str)->Result<Self,Refusal>{
        if addr.ip()!=Ipv4Addr::LOCALHOST||addr.port()==0{return Err(Refusal::Invalid);}
        let session=pilot.verifier.authenticate(&[authorization])?;
        pilot.role(&[authorization])?;
        let expiry=pilot.verifier.sessions.get(&session.session_id).ok_or(Refusal::Unverified)?.expiry;
        Ok(Self{addr,authorization:Some(Zeroizing::new(authorization.to_owned())),expiry,rows:None,reviewed:None})
    }
    pub(crate) fn detach(&mut self){self.authorization=None;self.rows=None;self.reviewed=None;}
    pub(crate) fn rows(&self)->Option<&[ScheduleRow]>{self.rows.as_deref()}
    fn active(&self)->Result<&str,ScheduleError>{
        let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|ScheduleError::Unverified)?.as_secs();
        self.authorization.as_ref().filter(|_|now<self.expiry).map(|v|v.as_str()).ok_or(ScheduleError::Unverified)
    }
    fn send(&mut self,request:&Value)->Result<Value,ScheduleError>{
        let result=exchange_church_sermons(self.addr,self.active()?,request);
        let (status,body)=result.map_err(|_|ScheduleError::Unavailable)?;
        self.active()?;
        match status {
            200=>Ok(body),
            401=>{self.detach();Err(ScheduleError::Unverified)},
            403=>Err(ScheduleError::Forbidden),
            409=>Err(ScheduleError::RefreshRequired),
            400=>Err(ScheduleError::Invalid),
            _=>Err(ScheduleError::Unavailable),
        }
    }
    /// Exact wire must include current revision and cancellation flag; legacy
    /// defaults are only for disk compatibility, never missing wire fields.
    fn row(value:Value)->Result<ScheduleRow,ScheduleError>{
        if value.get("revision").is_none()||value.get("cancelled").is_none(){return Err(ScheduleError::Unavailable);}
        let row:ScheduleRow=serde_json::from_value(value).map_err(|_|ScheduleError::Unavailable)?;
        if !valid(&row)||row.cancelled{return Err(ScheduleError::Unavailable);}
        Ok(row)
    }
    pub(crate) fn refresh(&mut self)->Result<(),ScheduleError>{
        self.rows=None;self.reviewed=None;
        let mut result=self.send(&json!({"action":"list"}))?;
        if result.as_object().is_none_or(|fields|fields.len()!=1){return Err(ScheduleError::Unavailable);}
        let values=result["sermons"].take();let rows=values.as_array().filter(|v|v.len()<=100).ok_or(ScheduleError::Unavailable)?;
        let mut seen=BTreeSet::new();let mut verified=Vec::with_capacity(rows.len());
        for value in rows{
            let row=Self::row(value.clone())?;
            if !seen.insert(row.id)||verified.last().is_some_and(|old:&ScheduleRow|(old.scheduled_at,old.id)>(row.scheduled_at,row.id)){
                return Err(ScheduleError::Unavailable);
            }
            verified.push(row);
        }
        self.rows=Some(verified);Ok(())
    }
    pub(crate) fn review(&mut self,id:u64)->bool{
        self.reviewed=self.rows.as_ref().and_then(|v|v.iter().find(|r|r.id==id)).map(|r|(r.id,r.revision));
        self.reviewed.is_some()
    }
    pub(crate) fn cancel_review(&mut self){self.reviewed=None;}
    fn take_review(&mut self,confirmed:bool)->Result<ScheduleRow,ScheduleError>{
        if !confirmed{return Err(ScheduleError::Invalid);}
        let (id,revision)=self.reviewed.take().ok_or(ScheduleError::RefreshRequired)?;
        let row=self.rows.take().and_then(|rows|rows.into_iter().find(|r|r.id==id&&r.revision==revision)).ok_or(ScheduleError::RefreshRequired)?;
        Ok(row)
    }
    fn one_sermon(mut response:Value)->Result<ScheduleRow,ScheduleError>{
        if response.as_object().is_none_or(|fields|fields.len()!=1){return Err(ScheduleError::Unavailable);}
        Self::row(response["sermon"].take())
    }
    // Explicit publishing action, never triggered by editing/refresh. Returned
    // row must match exact input; fresh list is required before another review.
    pub(crate) fn publish(&mut self,title:String,body:String,scheduled_at:i64,confirmed:bool)->Result<ScheduleRow,ScheduleError>{
        if !confirmed{return Err(ScheduleError::Invalid);}
        self.rows=None;self.reviewed=None;
        let row=Self::one_sermon(self.send(&json!({"action":"publish","title":title,"body":body,"scheduled_at":scheduled_at}))?)?;
        if row.revision!=1||row.title!=title||row.body!=body||row.scheduled_at!=scheduled_at{return Err(ScheduleError::Unavailable);}
        Ok(row)
    }
    pub(crate) fn reschedule_reviewed(&mut self,scheduled_at:i64,confirmed:bool)->Result<ScheduleRow,ScheduleError>{
        let prior=self.take_review(confirmed)?;
        let row=Self::one_sermon(self.send(&json!({"action":"reschedule","id":prior.id,"expected_revision":prior.revision,"scheduled_at":scheduled_at}))?)?;
        if row.id!=prior.id||Some(row.revision)!=prior.revision.checked_add(1)||row.scheduled_at!=scheduled_at||row.title!=prior.title||row.body!=prior.body {
            return Err(ScheduleError::Unavailable);
        }
        Ok(row)
    }
    pub(crate) fn cancel_reviewed(&mut self,confirmed:bool)->Result<(),ScheduleError>{
        let row=self.take_review(confirmed)?;
        let result=self.send(&json!({"action":"cancel","id":row.id,"expected_revision":row.revision,"confirmed":true}))?;
        let ack:Cancelled=serde_json::from_value(result).map_err(|_|ScheduleError::Unavailable)?;
        if ack.id!=row.id||Some(ack.revision)!=row.revision.checked_add(1)||!ack.cancelled{return Err(ScheduleError::Unavailable);}
        Ok(())
    }
}
