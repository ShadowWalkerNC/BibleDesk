//! A church instance owns an independent identity namespace. No personal
//! Store, legacy login or client-selected tenant can be attached here.
use super::{Refusal, Store};
use crate::church::{AccountId, ChurchId, Directory, Role, VerifiedAccount};
use crate::server::{error, Failure, Shared};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::{header, StatusCode},
    Json,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

mod schedule;
pub(crate) mod schedule_client;
mod prayers;
mod directory_disk;
pub(crate) const PRAYERS: &str = "/api/v1/church/prayers";
pub(crate) const SERMONS: &str = "/api/v1/church/sermons";
pub(crate) const MEMBERSHIP: &str = "/api/v1/church/membership";
pub(crate) type Instance = Arc<Mutex<ChurchPilot>>;

pub(crate) struct ChurchPilot {
    deployment: u128,
    tenant: ChurchId,
    verifier: Store,
    directory: Directory,
    directory_disk: Option<directory_disk::DirectoryDisk>,
    schedule: Option<schedule::Schedule>,
    prayers: Option<prayers::Prayers>,
}

// Account and tenant keys must exactly match the existing church service's
// nonzero 32-digit lowercase representation. No anonymous or demo aliases.
fn canonical(s: &str) -> Result<u128, Refusal> {
    let n = u128::from_str_radix(s, 16).map_err(|_| Refusal::Unverified)?;
    if n == 0 || format!("{n:032x}") != s {
        return Err(Refusal::Unverified);
    }
    Ok(n)
}

impl ChurchPilot {
    pub(crate) fn new(
        deployment: u128,
        tenant: ChurchId,
        directory: Directory,
    ) -> Result<Instance, Refusal> {
        if deployment == 0
            || tenant.0 == 0
            || directory.church_ids().len() != 1
            || !directory.has_church_record(tenant)
        {
            return Err(Refusal::Invalid);
        }
        Ok(Arc::new(Mutex::new(Self {
            deployment,
            tenant,
            verifier: Store::default(),
            directory,
            directory_disk: None,
            schedule: None,
            prayers: None,
        })))
    }

    fn account(&self, headers: &[&str]) -> Result<VerifiedAccount, Refusal> {
        let verified = self.verifier.authenticate(headers)?;
        let scope = &verified.device.owner;
        if canonical(&scope.deployment)? != self.deployment
            || canonical(&scope.tenant)? != self.tenant.0
        {
            return Err(Refusal::Unverified);
        }
        VerifiedAccount::from_verified_session(AccountId(canonical(&scope.subject)?))
            .map_err(|_| Refusal::Unverified)
    }

    fn role(&self, headers: &[&str]) -> Result<Role, Refusal> {
        // A published directory entry is never proof of private membership.
        self.directory
            .role(&self.account(headers)?, self.tenant)
            .map_err(|_| Refusal::ConsentRequired)
    }

    // Called only by a trusted operator adapter. No HTTP administration surface.
    pub(crate) fn revoke_member(
        &mut self,
        headers: &[&str],
        target: AccountId,
    ) -> Result<(), Refusal> {
        let actor = self.account(headers)?;
        if self.directory_disk.is_some() {
            self.mutate_directory(|directory, tenant| directory.revoke_member(&actor, tenant, target))?;
        } else {
            // Retain the prior disposable in-memory pilot contract, but no
            // durable operator route accepts it as persistent membership.
            self.directory.revoke_member(&actor, self.tenant, target)
                .map_err(|_| Refusal::ConsentRequired)?;
        }
        self.verifier
            .sessions
            .retain(|_, row| canonical(&row.device.owner.subject) != Ok(target.0));
        Ok(())
    }
}

pub(crate) async fn membership(
    State(app): State<Shared>,
    request: Request,
) -> Result<Json<Value>, Failure> {
    let unavailable = || error(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    let denied = || error(StatusCode::UNAUTHORIZED, "unverified");
    let (parts, body) = request.into_parts();
    let values = parts.headers.get_all(header::AUTHORIZATION);
    let mut all = values.iter();
    let bearer = all
        .next()
        .and_then(|v| v.to_str().ok())
        .ok_or_else(denied)?;
    if all.next().is_some() {
        return Err(denied());
    }
    if parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split(';').next())
        .is_none_or(|s| !s.trim().eq_ignore_ascii_case("application/json"))
    {
        return Err(error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required"));
    }
    let bytes = to_bytes(body, 256)
        .await
        .map_err(|_| error(StatusCode::PAYLOAD_TOO_LARGE, "body_limit"))?;
    if !matches!(serde_json::from_slice::<Value>(&bytes),Ok(Value::Object(fields)) if fields.is_empty())
    {
        return Err(error(StatusCode::BAD_REQUEST, "empty_object_required"));
    }
    let pilot = app
        .church
        .as_ref()
        .ok_or_else(unavailable)?
        .try_lock()
        .map_err(|_| unavailable())?;
    let role = pilot.role(&[bearer]).map_err(|e| match e {
        Refusal::ConsentRequired => error(StatusCode::FORBIDDEN, "membership_required"),
        _ => denied(),
    })?;
    Ok(Json(
        json!({"api":crate::API,"church":format!("{:032x}",pilot.tenant.0),"role":role}),
    ))
}

#[derive(serde::Deserialize)]
#[serde(tag="action", rename_all="snake_case", deny_unknown_fields)]
enum SermonRequest {
    List {},
    Publish {title:String, body:String, scheduled_at:i64},
    Reschedule {id:u64, expected_revision:u64, scheduled_at:i64},
    Cancel {id:u64, expected_revision:u64, confirmed:bool},
}

pub(crate) async fn sermons(State(app): State<Shared>, request: Request) -> Result<Json<Value>,Failure> {
    let denied=||error(StatusCode::UNAUTHORIZED,"unverified");
    let unavailable=||error(StatusCode::SERVICE_UNAVAILABLE,"schedule_unavailable");
    let (parts,body)=request.into_parts();
    let auth_values=parts.headers.get_all(header::AUTHORIZATION);
    let mut values=auth_values.iter();
    let bearer=values.next().and_then(|h|h.to_str().ok()).ok_or_else(denied)?;
    if values.next().is_some(){return Err(denied());}
    if parts.headers.get(header::CONTENT_TYPE).and_then(|h|h.to_str().ok())
        .and_then(|s|s.split(';').next()).is_none_or(|s|!s.trim().eq_ignore_ascii_case("application/json")) {
        return Err(error(StatusCode::UNSUPPORTED_MEDIA_TYPE,"json_required"));
    }
    let bytes=to_bytes(body,8192).await.map_err(|_|error(StatusCode::PAYLOAD_TOO_LARGE,"body_limit"))?;
    let command: SermonRequest=serde_json::from_slice(&bytes).map_err(|_|error(StatusCode::BAD_REQUEST,"invalid_schedule_request"))?;
    let mut pilot=app.church.as_ref().ok_or_else(unavailable)?.try_lock().map_err(|_|unavailable())?;
    let result=match command {
        SermonRequest::List {}=>pilot.scheduled_sermons(&[bearer]).map(|rows|json!({"sermons":rows})),
        SermonRequest::Publish{title,body,scheduled_at}=>pilot.publish_sermon(&[bearer],title,body,scheduled_at).map(|row|json!({"sermon":row})),
        SermonRequest::Reschedule{id,expected_revision,scheduled_at}=>pilot.reschedule_sermon(&[bearer],id,expected_revision,scheduled_at).map(|row|json!({"sermon":row})),
        SermonRequest::Cancel{id,expected_revision,confirmed}=>pilot.cancel_sermon(&[bearer],id,expected_revision,confirmed).map(|row|json!({"id":row.id,"revision":row.revision,"cancelled":true})),
    }.map_err(|e|match e {
        Refusal::Unverified=>denied(),
        Refusal::ConsentRequired=>error(StatusCode::FORBIDDEN,"church_permission_required"),
        Refusal::Invalid=>error(StatusCode::BAD_REQUEST,"invalid_sermon"),
        Refusal::QueueFull=>error(StatusCode::CONFLICT,"schedule_limit"),
        Refusal::Conflict{..}=>error(StatusCode::CONFLICT,"sermon_changed_refresh"),
        _=>unavailable(),
    })?;
    Ok(Json(result))
}

#[derive(serde::Deserialize)]
#[serde(tag="action",rename_all="snake_case",deny_unknown_fields)]
enum PrayerRequest {
    List {},
    Share {title:String,body:String,consent:bool},
    Withdraw {id:u64},
    SetStatus {id:u64, expected_revision:u64, status:prayers::PrayerStatus, confirmed:bool},
}
pub(crate) async fn shared_prayers(State(app): State<Shared>,request:Request)->Result<Json<Value>,Failure>{
    let denied=||error(StatusCode::UNAUTHORIZED,"unverified");
    let unavailable=||error(StatusCode::SERVICE_UNAVAILABLE,"prayer_store_unavailable");
    let (parts,body)=request.into_parts();
    let auth_values=parts.headers.get_all(header::AUTHORIZATION);let mut values=auth_values.iter();
    let bearer=values.next().and_then(|h|h.to_str().ok()).ok_or_else(denied)?;
    if values.next().is_some(){return Err(denied());}
    if parts.headers.get(header::CONTENT_TYPE).and_then(|h|h.to_str().ok()).and_then(|s|s.split(';').next()).is_none_or(|s|!s.trim().eq_ignore_ascii_case("application/json")){
        return Err(error(StatusCode::UNSUPPORTED_MEDIA_TYPE,"json_required"));
    }
    let bytes=to_bytes(body,4096).await.map_err(|_|error(StatusCode::PAYLOAD_TOO_LARGE,"body_limit"))?;
    let command:PrayerRequest=serde_json::from_slice(&bytes).map_err(|_|error(StatusCode::BAD_REQUEST,"invalid_prayer_request"))?;
    let mut pilot=app.church.as_ref().ok_or_else(unavailable)?.try_lock().map_err(|_|unavailable())?;
    let result=match command {
        PrayerRequest::List {}=>pilot.shared_prayers(&[bearer]),
        PrayerRequest::Share{title,body,consent}=>pilot.share_prayer(&[bearer],title,body,consent).map(|id|json!({"id":id,"scope":"church"})),
        PrayerRequest::Withdraw{id}=>pilot.withdraw_prayer(&[bearer],id).map(|_|json!({"withdrawn":true})),
        PrayerRequest::SetStatus{id,expected_revision,status,confirmed}=>pilot.set_prayer_status(&[bearer],id,expected_revision,status,confirmed).map(|revision|json!({"id":id,"revision":revision,"status":status})),
    }.map_err(|e|match e{
        Refusal::Unverified=>denied(),
        Refusal::ConsentRequired=>error(StatusCode::FORBIDDEN,"church_permission_or_consent_required"),
        Refusal::Invalid=>error(StatusCode::BAD_REQUEST,"invalid_prayer"),
        Refusal::QueueFull=>error(StatusCode::CONFLICT,"prayer_limit"),
        Refusal::Conflict{..}=>error(StatusCode::CONFLICT,"prayer_changed_refresh"),
        _=>unavailable(),
    })?;Ok(Json(result))
}

#[cfg(test)]
mod tests;
