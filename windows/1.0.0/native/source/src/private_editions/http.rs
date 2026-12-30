//! Explicit private read-only profile in the existing server binary. No public
//! route, gateway mode, account issuer, persistent credentials or external bind.
//! A trusted launching host supplies a fresh 32-byte capability via stdin.
use super::{PrivateEditionReader,PrivateReadError,MANIFEST_SHA};
use axum::{extract::{Path,Request,State},http::{header,Method,StatusCode},middleware::{self,Next},
    response::{IntoResponse,Response},routing::get,Json,Router};
use ring::hmac;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::{ffi::OsString,io::{self,Read},net::Ipv4Addr,path::Path as FsPath,sync::Arc};
use zeroize::Zeroizing;
mod optional_packs { pub(super) use crate::private_editions::packs::Store; }
use optional_packs::Store;

const PREFIX:&str="/internal/v1/private-editions";
const CHALLENGE:&[u8]=b"bibledesk-private-edition-review-capability-v1";
struct Capability { expected:hmac::Tag }
fn decode(raw:&[u8])->Option<Zeroizing<[u8;32]>>{
    if raw.len()!=64||!raw.iter().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return None;}
    let mut key=Zeroizing::new([0u8;32]);
    let n=|b:u8|if b.is_ascii_digit(){b-b'0'}else{b-b'a'+10};
    for (i,slot) in key.iter_mut().enumerate(){*slot=(n(raw[2*i])<<4)|n(raw[2*i+1]);}
    if key.iter().all(|b|*b==key[0]){return None;}
    Some(key)
}
impl Capability{
    fn new(raw:&[u8])->io::Result<Self>{
        let decoded=decode(raw).ok_or_else(||io::Error::other("Private reader capability unavailable"))?;
        let key=hmac::Key::new(hmac::HMAC_SHA256,decoded.as_ref());
        Ok(Self{expected:hmac::sign(&key,CHALLENGE)})
    }
    fn check(&self,raw:&[u8])->bool{
        let Some(decoded)=decode(raw) else{return false;};
        let key=hmac::Key::new(hmac::HMAC_SHA256,decoded.as_ref());
        hmac::verify(&key,CHALLENGE,self.expected.as_ref()).is_ok()
    }
}
struct App{reader:PrivateEditionReader,authority:String,capability:Capability,artifact_sha256:String,optional_packs:Option<Store>}
type Shared=Arc<App>;
type Failure=(StatusCode,Json<Value>);
fn err(status:StatusCode,code:&str)->Failure{(status,Json(json!({"api":"v1","error":code})))}
fn exact_header<'a>(headers:&'a axum::http::HeaderMap,name:&str)->Option<&'a str>{
    let all=headers.get_all(name);let mut values=all.iter();
    let first=values.next()?.to_str().ok()?;
    if values.next().is_some(){return None;}
    Some(first)
}
async fn private_boundary(State(app):State<Shared>,req:Request,next:Next)->Response{
    let h=req.headers();let host=exact_header(h,"host");
    // Local native client only. Browser/CORS, proxy forwarding, cookie or
    // query cannot accidentally become a trusted read capability.
    let forbidden=["origin","cookie","forwarded","x-forwarded-for","x-forwarded-host","x-forwarded-proto","x-real-ip","transfer-encoding","range","if-none-match","if-modified-since","if-match","if-unmodified-since"];
    let asset_prefix=format!("{PREFIX}/packs/");
    let canonical_asset=req.uri().path().strip_prefix(&asset_prefix).is_none_or(|v|v.len()==64&&v.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')));
    let valid=canonical_asset&&host==Some(app.authority.as_str())&&!forbidden.iter().any(|name|h.contains_key(*name))&&
        !h.keys().any(|name|name.as_str().starts_with("x-bd-geo-"))&&
        req.uri().query().is_none()&&matches!(*req.method(),Method::GET|Method::HEAD)&&
        (!h.contains_key(header::CONTENT_LENGTH)||exact_header(h,"content-length")==Some("0"));
    let authorized=exact_header(h,"authorization").and_then(|s|s.strip_prefix("Bearer ")).is_some_and(|s|app.capability.check(s.as_bytes()));
    let mut response=if !valid{err(StatusCode::FORBIDDEN,"private_request_only").into_response()}
        else if !authorized{err(StatusCode::UNAUTHORIZED,"private_capability_required").into_response()}
        else{next.run(req).await};
    response.headers_mut().insert(header::CACHE_CONTROL,header::HeaderValue::from_static("private, no-store, max-age=0"));
    response
}
fn identity(app:&App)->Value{
    json!({"api":"v1","schema":"bibledesk.private-edition-review.v1","profile":"private-us-edition-review-only",
        "catalog_sha256":app.reader.catalog_sha256(),"artifact_sha256":app.artifact_sha256,"ready":true,
        "public_distribution":false,"compare_enabled":true,"sync_routes":false,"hosted_issuer":false})
}
async fn health(State(app):State<Shared>)->Json<Value>{Json(identity(&app))}
async fn catalog(State(app):State<Shared>)->Json<Value>{
    Json(json!({"api":"v1","schema":"bibledesk.private-edition-review.v1","profile":"private-us-edition-review-only",
        "catalog_sha256":app.reader.catalog_sha256(),"public_distribution":false,
        "editions":app.reader.editions().collect::<Vec<_>>()}))
}
fn parse_chapter(s:&str)->Result<u16,Failure>{
    s.parse::<u16>().ok().filter(|n|*n>0&&n.to_string()==s).ok_or_else(||err(StatusCode::BAD_REQUEST,"invalid_reference"))
}
fn read_error(error:PrivateReadError)->Failure{
    match error{
        PrivateReadError::EditionNotAdmitted=>err(StatusCode::NOT_FOUND,"edition_not_admitted"),
        PrivateReadError::InvalidReference=>err(StatusCode::BAD_REQUEST,"invalid_reference"),
        PrivateReadError::MissingChapter=>err(StatusCode::NOT_FOUND,"missing_source_chapter"),
    }
}
async fn chapter(State(app):State<Shared>,Path((edition,book,n)):Path<(String,String,String)>)->Result<Json<crate::Chapter>,Failure>{
    app.reader.chapter(&edition,&book,parse_chapter(&n)?).map(Json).map_err(read_error)
}
async fn compare(State(app):State<Shared>,Path((ids,book,n)):Path<(String,String,String)>)->Result<Json<super::Comparison>,Failure>{
    if ids.len()>72{return Err(err(StatusCode::BAD_REQUEST,"invalid_reference"));}
    let editions=ids.split(',').collect::<Vec<_>>();
    app.reader.compare(&editions,&book,parse_chapter(&n)?).map(Json).map_err(read_error)
}
async fn optional_manifest(State(app):State<Shared>)->Result<Json<Value>,Failure>{
    let store=app.optional_packs.as_ref().ok_or_else(||err(StatusCode::NOT_FOUND,"optional_packs_not_enabled"))?;
    Ok(Json(serde_json::to_value(store.manifest()).map_err(|_|err(StatusCode::SERVICE_UNAVAILABLE,"optional_pack_unavailable"))?))
}
async fn optional_pack(State(app):State<Shared>,Path(digest):Path<String>)->Result<Response,Failure>{
    let store=app.optional_packs.as_ref().ok_or_else(||err(StatusCode::NOT_FOUND,"optional_packs_not_enabled"))?;
    let (entry,bytes)=store.get(&digest).map_err(|_|err(StatusCode::SERVICE_UNAVAILABLE,"optional_pack_integrity_failed"))?
        .ok_or_else(||err(StatusCode::NOT_FOUND,"optional_pack_not_admitted"))?;
    let mut res=bytes.into_response();
    res.headers_mut().insert(header::CONTENT_TYPE,header::HeaderValue::from_static("application/octet-stream"));
    res.headers_mut().insert(header::CONTENT_LENGTH,header::HeaderValue::from_str(&entry.bytes.to_string()).map_err(|_|err(StatusCode::SERVICE_UNAVAILABLE,"optional_pack_unavailable"))?);
    res.headers_mut().insert(header::CONTENT_DISPOSITION,header::HeaderValue::from_str(&format!("attachment; filename=\"{}\"",entry.filename)).map_err(|_|err(StatusCode::SERVICE_UNAVAILABLE,"optional_pack_unavailable"))?);
    Ok(res)
}
fn router(reader:PrivateEditionReader,authority:String,capability:Capability,optional_packs:Option<Store>)->io::Result<Router>{
    let mut hash=Sha256::new();io::copy(&mut std::fs::File::open(std::env::current_exe()?)?,&mut hash)?;
    let state=Arc::new(App{reader,authority,capability,artifact_sha256:format!("{:x}",hash.finalize()),optional_packs});
    // A distinct private path namespace and compile-time profile only; the
    // existing public /api/v1 guest router is never registered by this mode.
    Ok(Router::new().route(&format!("{PREFIX}/health"),get(health))
        .route(&format!("{PREFIX}/catalog"),get(catalog))
        .route(&format!("{PREFIX}/packs"),get(optional_manifest))
        .route(&format!("{PREFIX}/packs/{{digest}}"),get(optional_pack))
        .route(&format!("{PREFIX}/chapters/{{edition}}/{{book}}/{{chapter}}"),get(chapter))
        .route(&format!("{PREFIX}/compare/{{editions}}/{{book}}/{{chapter}}"),get(compare))
        .fallback(||async{err(StatusCode::NOT_FOUND,"private_route_not_found")})
        .with_state(state.clone()).layer(middleware::from_fn_with_state(state,private_boundary)))
}
pub async fn run(args:Vec<OsString>)->io::Result<()>{
    if matches!(args.as_slice(),[flag] if flag=="--version"){
        println!("{}",json!({"package_version":env!("CARGO_PKG_VERSION"),"profile":"private-us-edition-review-only",
            "catalog_sha256":MANIFEST_SHA,"public_distribution":false}));
        return Ok(());
    }
    let (flag,dir,optional_dir)=match args.as_slice(){
        [flag,dir] => (flag,dir,None),
        [flag,dir,opt,path] if opt=="--optional-packs" => (flag,dir,Some(path)),
        _=>return Err(io::Error::other("Expected explicit --private-editions-review <trusted folder> [--optional-packs <trusted folder>] and stdin capability"))
    };
    if flag!="--private-editions-review"{return Err(io::Error::other("Only the explicit private edition review mode is available"));}
    // No token in command line, environment, printed URL, or persisted config.
    let mut input=Zeroizing::new(Vec::with_capacity(65));io::stdin().lock().take(65).read_to_end(&mut input)?;
    let capability=Capability::new(&input)?;
    drop(input);
    let reader=PrivateEditionReader::open(FsPath::new(dir))?;
    let optional_packs=optional_dir.map(|p|Store::open(FsPath::new(p))).transpose()?;
    let listener=tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST,0)).await?;
    let authority=listener.local_addr()?.to_string();
    let app=router(reader,authority.clone(),capability,optional_packs)?;
    println!("http://{authority}{PREFIX}/");
    axum::serve(listener,app).await
}
