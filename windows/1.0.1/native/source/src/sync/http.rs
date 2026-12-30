//! No session creation, credentials in JSON, or unsolicited push.
use super::*;
use crate::server::{error, Failure, Shared};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::{header, StatusCode},
    Json,
};
use serde_json::{json, Value};

pub(super) const CONSENT: &str = "/api/v1/sync/consent";
pub(super) const PUSH: &str = "/api/v1/sync/push";
pub(super) const PULL: &str = "/api/v1/sync/pull";
pub(crate) const PATHS: [&str; 3] = [CONSENT, PUSH, PULL];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Choice {
    pub(super) collection: Collection,
    pub(super) enabled: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Push {
    pub(super) generation: u64,
    pub(super) mutation: Mutation,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pull {
    pub(super) generation: u64,
    pub(super) collection: Collection,
    pub(super) target: Target,
}

fn refusal(reason: Refusal) -> Failure {
    use StatusCode as S;
    match reason {
        Refusal::Unverified => error(S::UNAUTHORIZED, "unverified"),
        Refusal::ConsentRequired => error(S::FORBIDDEN, "consent_required"),
        Refusal::Conflict { current_revision } => (
            S::CONFLICT,
            Json(json!({
                "api":crate::API,"error":"conflict","current_revision":current_revision
            })),
        ),
        Refusal::IdReused => error(S::CONFLICT, "operation_reused"),
        Refusal::Invalid => error(S::BAD_REQUEST, "invalid_request"),
        Refusal::Storage | Refusal::QueueFull => error(S::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

impl Store {
    fn current_grant(
        &self,
        session: &VerifiedSession,
        kind: Collection,
        generation: u64,
    ) -> Result<Consent, Refusal> {
        let grant = self
            .grants
            .get(&(session.device.clone(), kind))
            .filter(|g| g.0.generation == generation)
            .ok_or(Refusal::ConsentRequired)?;
        self.authorize(Some(session), grant)?;
        Ok(grant.clone())
    }

    fn request(
        &mut self,
        reader: &Reader,
        session: &VerifiedSession,
        path: &str,
        raw: &[u8],
    ) -> Result<Value, Refusal> {
        self.active(Some(session))?;
        match path {
            CONSENT => {
                let choice: Choice = serde_json::from_slice(raw).map_err(|_| Refusal::Invalid)?;
                if choice.enabled {
                    let grant = self.opt_in(Some(session), choice.collection)?;
                    Ok(json!({"enabled":true,"generation":grant.0.generation}))
                } else {
                    self.revoke(Some(session), choice.collection)?;
                    Ok(json!({"enabled":false}))
                }
            }
            PUSH => {
                let Push {
                    generation,
                    mutation,
                } = serde_json::from_slice(raw).map_err(|_| Refusal::Invalid)?;
                let grant =
                    self.current_grant(session, mutation.change.collection(), generation)?;
                let ack = self.apply(reader, Some(session), &grant, &mutation)?;
                Ok(json!({"ack":ack}))
            }
            PULL => {
                let Pull {
                    generation,
                    collection,
                    target,
                } = serde_json::from_slice(raw).map_err(|_| Refusal::Invalid)?;
                let grant = self.current_grant(session, collection, generation)?;
                let record = self.lookup(reader, Some(session), &grant, &target)?;
                Ok(json!({"record":record}))
            }
            _ => Err(Refusal::Invalid),
        }
    }
}

pub(crate) async fn handle(
    State(app): State<Shared>,
    request: Request,
) -> Result<Json<Value>, Failure> {
    let (parts, body) = request.into_parts();
    let session = {
        let all = parts.headers.get_all(header::AUTHORIZATION);
        let headers = all
            .iter()
            .map(|h| h.to_str().unwrap_or(""))
            .collect::<Vec<_>>();
        let db = app
            .store
            .as_ref()
            .ok_or_else(|| refusal(Refusal::Storage))?
            .try_lock()
            .map_err(|_| refusal(Refusal::Storage))?;
        if db.disk.is_none() {
            return Err(refusal(Refusal::Storage));
        }
        db.authenticate(&headers).map_err(refusal)?
    };
    let kind = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split(';').next())
        .unwrap_or("")
        .trim();
    if !kind.eq_ignore_ascii_case("application/json") {
        return Err(error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required"));
    }
    let bytes = to_bytes(body, 64 * 1024)
        .await
        .map_err(|_| error(StatusCode::PAYLOAD_TOO_LARGE, "body_limit"))?;
    // Never hold the file writer across body reads or block the async runtime on fsync.
    let result = tokio::task::spawn_blocking(move || {
        let mut db = app
            .store
            .as_ref()
            .ok_or(Refusal::Storage)?
            .lock()
            .map_err(|_| Refusal::Storage)?;
        db.request(&app.reader, &session, parts.uri.path(), &bytes)
    })
    .await
    .map_err(|_| refusal(Refusal::Storage))?
    .map_err(refusal)?;
    Ok(Json(
        json!({"api":crate::API,"schema":SCHEMA,"result":result}),
    ))
}

#[cfg(test)]
pub(in crate::sync) mod loopback;
