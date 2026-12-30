//! Shared guest router with an optional, separately enabled local sync boundary.
use crate::{Chapter, ReadError, Reader, API, SCHEMA};
use axum::{
    extract::{Path, Request, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{io, sync::Arc};

#[cfg(feature = "private-web-study")]
mod web_study;

pub(crate) struct App {
    pub(crate) reader: Reader,
    #[cfg(feature = "sync-http")]
    pub(crate) store: Option<std::sync::Mutex<crate::sync::Store>>,
    #[cfg(feature = "church-pilot")]
    pub(crate) church: Option<crate::sync::pilot::Instance>,
    authority: String,
    identity: Value,
}
pub(crate) type Shared = Arc<App>;
pub(crate) type Failure = (StatusCode, Json<Value>);
pub(crate) fn error(status: StatusCode, code: &str) -> Failure {
    (status, Json(json!({"api":API,"error":code})))
}
async fn only_local(State(app): State<Shared>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    #[cfg(feature = "sync-http")]
    let is_sync = app.store.is_some()
        && crate::sync::http::PATHS.contains(&req.uri().path())
        && req.method() == axum::http::Method::POST;
    #[cfg(not(feature = "sync-http"))]
    let is_sync = false;
    #[cfg(feature = "church-pilot")]
    let may_authenticate = is_sync
        || (app.church.is_some()
            && matches!(req.uri().path(), crate::sync::pilot::MEMBERSHIP | crate::sync::pilot::SERMONS | crate::sync::pilot::PRAYERS)
            && req.method() == axum::http::Method::POST);
    #[cfg(not(feature = "church-pilot"))]
    let may_authenticate = is_sync;
    let response = if headers.get(header::HOST).and_then(|v| v.to_str().ok())
        != Some(app.authority.as_str())
        || headers
            .get_all(header::ORIGIN)
            .iter()
            .any(|v| v != format!("http://{}", app.authority).as_str())
        || (!may_authenticate && headers.contains_key(header::AUTHORIZATION))
    {
        error(StatusCode::FORBIDDEN, "local_guest_only").into_response()
    } else if let Some(query) = req.uri().query() {
        #[cfg(feature = "public-web-only")]
        {
            let is_compare = query
                .split('&')
                .any(|tok| tok == "compare" || tok.starts_with("compare="));
            let code = if is_compare {
                "compare_not_admitted"
            } else {
                "unexpected_query"
            };
            error(StatusCode::BAD_REQUEST, code).into_response()
        }
        #[cfg(not(feature = "public-web-only"))]
        {
            let _ = query;
            error(StatusCode::BAD_REQUEST, "unexpected_query").into_response()
        }
    } else {
        next.run(req).await
    };
    let mut response = response;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}
async fn health(State(app): State<Shared>) -> Json<Value> {
    Json(app.identity.clone())
}
async fn catalog(State(app): State<Shared>) -> Json<Value> {
    #[cfg(feature = "public-web-only")]
    {
        Json(json!({
            "api": API,
            "schema": SCHEMA,
            "edition_profile": "public-web-only",
            "compare_enabled": false,
            "catalog_sha256": app.identity["catalog_sha256"],
            "scope": "public-web-only-66-book",
            "editions": app.reader.editions()
        }))
    }
    #[cfg(not(feature = "public-web-only"))]
    {
        Json(
            json!({"api":API,"schema":SCHEMA,"catalog_sha256":app.identity["catalog_sha256"],
            "scope":"local-review-only","editions":app.reader.editions()}),
        )
    }
}
async fn chapter(
    State(app): State<Shared>,
    Path((edition, book, n)): Path<(String, String, String)>,
) -> Result<Json<Chapter>, Failure> {
    let invalid = || error(StatusCode::BAD_REQUEST, "invalid_reference");
    if n.starts_with('0') || !n.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    let number = n.parse::<u16>().map_err(|_| invalid())?;
    app.reader
        .chapter(&edition, &book, number)
        .map(Json)
        .map_err(|e| match e {
            ReadError::Invalid => invalid(),
            ReadError::Missing => error(StatusCode::NOT_FOUND, "not_in_catalog"),
            #[cfg(feature = "public-web-only")]
            ReadError::ForbiddenEdition => error(StatusCode::NOT_FOUND, "edition_not_admitted"),
        })
}
// A single deployment choice prevents accidental registration of personal
// sync endpoints on a church instance.
pub(crate) enum Deployment {
    LocalSingleUser,
    #[cfg(feature = "mobile-preview")]
    MobileFixture,
    #[cfg(feature = "sync-http")]
    PrivateSync(crate::sync::Store),
    #[cfg(feature = "church-pilot")]
    Church(crate::sync::pilot::Instance),
}

pub fn router(
    reader: Reader,
    authority: String,
    #[cfg(feature = "sync-http")] store: Option<crate::sync::Store>,
) -> io::Result<Router> {
    #[cfg(feature = "sync-http")]
    let mode = store.map_or(Deployment::LocalSingleUser, Deployment::PrivateSync);
    #[cfg(not(feature = "sync-http"))]
    let mode = Deployment::LocalSingleUser;
    configured_router(reader, authority, mode)
}

pub(crate) fn configured_router(
    reader: Reader,
    authority: String,
    mode: Deployment,
) -> io::Result<Router> {
    #[cfg(feature = "mobile-preview")]
    let mobile = matches!(&mode, Deployment::MobileFixture);
    let label = match &mode {
        Deployment::LocalSingleUser => "loopback-read-only",
        #[cfg(feature = "mobile-preview")]
        Deployment::MobileFixture => "loopback-mobile-fixture",
        #[cfg(feature = "sync-http")]
        Deployment::PrivateSync(_) => "loopback-private-sync",
        #[cfg(feature = "church-pilot")]
        Deployment::Church(_) => "loopback-church-pilot",
    };
    #[cfg(feature = "church-pilot")]
    let church = if let Deployment::Church(church) = &mode {
        Some(church.clone())
    } else {
        None
    };
    #[cfg(feature = "sync-http")]
    let store = if let Deployment::PrivateSync(store) = mode {
        Some(store)
    } else {
        None
    };
    #[cfg(feature = "sync-http")]
    let sync_enabled = store.is_some();
    #[cfg(not(feature = "sync-http"))]
    let sync_enabled = false;
    let release: Value = serde_json::from_str(crate::RELEASE_JSON)?;
    let mut hash = Sha256::new();
    io::copy(
        &mut std::fs::File::open(std::env::current_exe()?)?,
        &mut hash,
    )?;
    #[cfg(feature = "public-web-only")]
    let identity = json!({
        "api":API,"schema":SCHEMA,"backend":"bibledesk-rust-axum",
        "version":env!("CARGO_PKG_VERSION"),"artifact_sha256":format!("{:x}",hash.finalize()),
        "catalog_sha256":reader.catalog_sha256,"ready":true,"release":release,
        "mode":label,
        "edition_profile":"public-web-only",
        "editions":["WEB"],
        "asv_embedded":false,
        "compare_enabled":false,
        "sync_routes":sync_enabled, "hosted_issuer":false
    });
    #[cfg(not(feature = "public-web-only"))]
    let identity = json!({
        "api":API,"schema":SCHEMA,"backend":"bibledesk-rust-axum",
        "version":env!("CARGO_PKG_VERSION"),"artifact_sha256":format!("{:x}",hash.finalize()),
        "catalog_sha256":reader.catalog_sha256,"ready":true,"release":release,
        "mode":label,
        "sync_routes":sync_enabled, "hosted_issuer":false
    });
    let state = Arc::new(App {
        reader,
        authority,
        identity,
        #[cfg(feature = "sync-http")]
        store: store.map(std::sync::Mutex::new),
        #[cfg(feature = "church-pilot")]
        church,
    });
    #[allow(unused_mut)]
    let mut routes = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/ready", get(health))
        .route("/api/v1/catalog", get(catalog))
        .route("/api/v1/chapters/{edition}/{book}/{chapter}", get(chapter));
    #[cfg(feature = "private-web-study")]
    {
        routes = routes.route(
            "/api/v1/study/{edition}/{book}/{chapter}/{verse}",
            get(web_study::sheet),
        );
    }
    #[cfg(feature = "public-web-only")]
    {
        routes = routes
            .route(
                "/api/v1/compare",
                axum::routing::any(|| async {
                    error(StatusCode::NOT_FOUND, "compare_not_admitted")
                }),
            )
            .route(
                "/api/v1/compare/{*rest}",
                axum::routing::any(|| async {
                    error(StatusCode::NOT_FOUND, "compare_not_admitted")
                }),
            );
    }
    #[cfg(feature = "sync-http")]
    if state.store.is_some() {
        for path in crate::sync::http::PATHS {
            routes = routes.route(path, axum::routing::post(crate::sync::http::handle));
        }
    }
    #[cfg(feature = "church-pilot")]
    if state.church.is_some() {
        routes = routes.route(
            crate::sync::pilot::MEMBERSHIP,
            axum::routing::post(crate::sync::pilot::membership),
        ).route(crate::sync::pilot::SERMONS, axum::routing::post(crate::sync::pilot::sermons)).route(crate::sync::pilot::PRAYERS, axum::routing::post(crate::sync::pilot::shared_prayers));
    }
    #[cfg(feature = "mobile-preview")]
    if mobile {
        routes = crate::mobile::mount(routes);
    }
    Ok(routes
        .fallback(|| async { error(StatusCode::NOT_FOUND, "unknown_route") })
        .layer(middleware::from_fn_with_state(state.clone(), only_local))
        .with_state(state))
}
