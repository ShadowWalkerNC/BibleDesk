#[path = "../../native-reader/desktop/src/bundled.rs"]
mod bundled;
mod auth_guard;
mod backup;
mod storage;
mod tls_loopback;
use storage::{db_open,operator_open,transact};
mod church;
mod church_content;
mod community;
use community::{Community,CommunityError,GroupId,PrayerId,Scope,PrayerStatus};
mod map_pairs;
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use bibledesk_native_reader::{catalog::Catalog, reference};
use church::{
    AccountId, ChurchId, Directory, InviteDigest, Role, VerifiedAccount, VerifiedChurchOwner,
};
use church_content::{ContentError, ContentId, Kind, Publications, ScheduleEdit, FeedCategory};
use rand::{rngs::OsRng, RngCore};
use rusqlite::Connection;
use scrypt::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Scrypt,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Account {
    id: AccountId,
    hash: String,
    #[serde(default)]
    disabled: bool,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Session {
    account: AccountId,
    expiry: u64,
}
#[derive(Clone, Serialize, Deserialize)]
struct VerseLink {
    edition: String,
    address: String,
}
struct BibleLibrary {
    asv: Catalog,
    web: Catalog,
}
impl BibleLibrary {
    fn load() -> R<Self> {
        Ok(Self {
            asv: bundled::edition("ASV").map_err(|_| internal())?,
            web: bundled::edition("WEB").map_err(|_| internal())?,
        })
    }
    fn catalog(&self, ed: &str) -> R<&Catalog> {
        match ed {
            "ASV" => Ok(&self.asv),
            "WEB" => Ok(&self.web),
            _ => Err(bad()),
        }
    }
    fn resolve(&self, ed: &str, input: &str) -> R<VerseLink> {
        let cat = self.catalog(ed)?;
        let p = reference::resolve(cat, input).map_err(|e| Error(StatusCode::BAD_REQUEST, e))?;
        Ok(VerseLink {
            edition: ed.to_owned(),
            address: format!("{} {}:{}", p.book, p.chapter, p.verse),
        })
    }
    fn read(&self, link: &VerseLink) -> R<Value> {
        let cat = self.catalog(&link.edition)?;
        let p = reference::resolve(cat, &link.address).map_err(|_| internal())?;
        let v = cat.lookup(&p).ok_or_else(internal)?;
        Ok(json!({"edition":link.edition,"address":link.address,"text":v.text}))
    }
}
#[derive(Default)]
struct Store {
    accounts: BTreeMap<String, Account>,
    sessions: BTreeMap<String, Session>,
    directory: Directory,
    publications: Publications,
    community: Community,
    references: BTreeMap<(ChurchId, ContentId), VerseLink>,
}
// Local review remains serialized; auth is typed, and v3 private community rows are church-scoped.
type Db = Arc<Mutex<Connection>>;
#[derive(Clone)]
struct App {
    db: Db,
    origin: String,
    library: Arc<BibleLibrary>,
    auth: Arc<Mutex<auth_guard::Throttle>>,
    gate: Arc<auth_guard::Gate>,
    auth_gate: Arc<auth_guard::Gate>,
    dummy_hash: Arc<String>,
}
#[derive(Debug)]
struct Error(StatusCode, &'static str);
type R<T> = Result<T, Error>;
fn denied() -> Error {
    Error(StatusCode::NOT_FOUND, "Not available.")
}
fn bad() -> Error {
    Error(StatusCode::BAD_REQUEST, "Check the supplied fields.")
}
fn internal() -> Error {
    Error(StatusCode::INTERNAL_SERVER_ERROR, "Storage is unavailable.")
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let mut out=(self.0, Json(json!({"error":self.1}))).into_response();
        if let Some(wait) = match self.0 {
            StatusCode::TOO_MANY_REQUESTS if self.1.starts_with("Too many sign-in") => Some("60"),
            StatusCode::SERVICE_UNAVAILABLE => Some("1"),
            _ => None,
        } {
            out.headers_mut().insert(header::RETRY_AFTER,wait.parse().unwrap());
        }
        out
    }
}
impl From<church::Denied> for Error {
    fn from(e: church::Denied) -> Self {
        match e {
            church::Denied::Invalid => bad(),
            _ => denied(),
        }
    }
}
impl From<ContentError> for Error {
    fn from(e: ContentError) -> Self {
        match e {
            ContentError::Invalid => bad(),
            ContentError::Conflict => Error(
                StatusCode::CONFLICT,
                "This item changed. Reload before trying again.",
            ),
            _ => denied(),
        }
    }
}
impl From<CommunityError> for Error {
    fn from(e:CommunityError)->Self {
        match e {CommunityError::Unavailable=>denied(),CommunityError::Invalid=>bad(),CommunityError::Conflict=>Error(StatusCode::CONFLICT,"This item changed or the local review limit was reached. Reload and try again.")}
    }
}
fn clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_secs()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn random() -> [u8; 32] {
    let mut b = [0; 32];
    OsRng.fill_bytes(&mut b);
    b
}
fn new_id() -> u128 {
    u128::from_be_bytes(random()[..16].try_into().unwrap())
}
fn digest(raw: &str) -> [u8; 32] {
    Sha256::digest(raw.as_bytes()).into()
}
fn id(s: &str) -> R<u128> {
    if s.len() != 32 {
        return Err(bad());
    };
    u128::from_str_radix(s, 16).map_err(|_| bad())
}
fn show(n: u128) -> String {
    format!("{n:032x}")
}
fn token(s: &str) -> R<()> {
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Err(denied())
    } else {
        Ok(())
    }
}
fn username(s: &str) -> R<String> {
    if !(3..=60).contains(&s.len())
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(bad());
    }
    Ok(s.to_ascii_lowercase())
}
fn pass(s: &str) -> R<()> {
    if !(12..=128).contains(&s.len()) {
        Err(Error(
            StatusCode::BAD_REQUEST,
            "Use 12 to 128 characters for the password.",
        ))
    } else {
        Ok(())
    }
}
fn actor(s: &Store, h: &HeaderMap, now: u64) -> R<VerifiedAccount> {
    let raw = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(denied)?;
    token(raw)?;
    let session = s
        .sessions
        .get(&hex(&digest(raw)))
        .filter(|x| now < x.expiry)
        .ok_or_else(denied)?;
    if !s.accounts.values().any(|a| a.id == session.account && !a.disabled) {return Err(denied());}
    VerifiedAccount::from_verified_session(session.account).map_err(Into::into)
}
fn entry(s: &Store, library: &BibleLibrary, e: church_content::Entry,include_schedule:bool) -> R<Value> {
    let link = s
        .references
        .get(&(e.church, e.id))
        .map(|v| library.read(v))
        .transpose()?;
    let mut result=json!({"church":show(e.church.0),"id":show(e.id.0),"kind":e.kind,"title":e.title,"body":e.body,"revision":e.revision,"status":e.status,"verse":link});
    if include_schedule{result["scheduled_at"]=json!(e.scheduled_at);}
    Ok(result)
}
#[derive(Deserialize)]
enum Visibility { Church, Group }
fn scope(visibility:Visibility,group:Option<String>)->R<Scope>{
    match (visibility,group) {
        (Visibility::Church,None)=>Ok(Scope::Church),
        (Visibility::Group,Some(g))=>Ok(Scope::Group(GroupId(id(&g)?))),
        _=>Err(bad()),
    }
}
fn prayer_json(p:community::Prayer,a:&VerifiedAccount)->Value{
    let (visibility,group)=match p.scope{Scope::Church=>("Church",None),Scope::Group(g)=>("Group",Some(show(g.0)))};
    json!({"id":show(p.id.0),"visibility":visibility,"group":group,"title":p.title,"body":p.body,"country":p.country,"status":p.status,"archived":p.archived,"revision":p.revision,"is_author":p.is_author(a)})
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Register {
        username: String,
        password: String,
    },
    Login {
        username: String,
        password: String,
    },
    Logout,
    LogoutAll {},
    Groups { church:String },
    GroupCreate { church:String, name:String },
    GroupRoster { church:String, group:String },
    GroupMember { church:String, group:String, recipient:String, add:bool },
    SharedPrayers { church:String, after:Option<String>, include_archived:Option<bool> },
    SharedPrayer { church:String, id:String },
    CreateSharedPrayer { church:String, visibility:Visibility, group:Option<String>, consent:bool, title:String, body:String, country:Option<String> },
    EditSharedPrayer { church:String, id:String, revision:u64, title:String, body:String, country:Option<String>, status:PrayerStatus },
    ArchiveSharedPrayer { church:String, id:String, revision:u64, archived:bool },
    MyChurches { after: Option<String> },
    Drafts { church: String, after: Option<String>, include_schedule:Option<bool> },
    Church {
        church: String,
    },
    Issue {
        church: String,
        recipient: String,
        role: Role,
        ttl: u64,
    },
    PreviewInvite {
        church: String,
        token: String,
    },
    Redeem {
        church: String,
        token: String,
        accepted: bool,
    },
    RevokeMember {
        church: String,
        recipient: String,
    },
    RevokeInvite {
        church: String,
        token: String,
    },
    DeclineInvite {
        church: String,
        token: String,
    },
    Draft {
        church: String,
        kind: Kind,
        title: String,
        body: String,
        edition: Option<String>,
        verse: Option<String>,
        scheduled_at: Option<i64>,
    },
    PreviewDraft {
        church: String,
        id: String,
        include_schedule:Option<bool>,
    },
    Edit {
        church: String,
        id: String,
        revision: u64,
        title: String,
        body: String,
        schedule: Option<ScheduleEdit>,
    },
    Publish {
        church: String,
        id: String,
        revision: u64,
        published: bool,
    },
    Feed {
        church: String,
    },
    ScheduledFeed { church:String, category:Option<FeedCategory>, offset:Option<usize>, limit:Option<usize>, as_of_utc:Option<i64> },
    Read {
        church: String,
        id: String,
        include_schedule:Option<bool>,
    },
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct CommunityScope { church: ChurchId, manager: bool }
impl Request {
    // Exhaustive: each route declares whether it may load one private community partition.
    fn community_scope(&self)->R<Option<CommunityScope>>{
        let (church,manager)=match self {
            Self::Groups{church}|Self::SharedPrayers{church,..}|Self::SharedPrayer{church,..}
            |Self::CreateSharedPrayer{church,..}|Self::EditSharedPrayer{church,..}|Self::ArchiveSharedPrayer{church,..}=>(church,false),
            Self::GroupCreate{church,..}|Self::GroupRoster{church,..}|Self::GroupMember{church,..}
            |Self::RevokeMember{church,..}=>(church,true),
            Self::Register{..}|Self::Login{..}|Self::Logout|Self::LogoutAll{}|Self::MyChurches{..}
            |Self::Drafts{..}|Self::Church{..}|Self::Issue{..}|Self::PreviewInvite{..}|Self::Redeem{..}
            |Self::RevokeInvite{..}|Self::DeclineInvite{..}|Self::Draft{..}|Self::PreviewDraft{..}
            |Self::Edit{..}|Self::Publish{..}|Self::ScheduledFeed{..}|Self::Feed{..}|Self::Read{..}=>return Ok(None),
        };
        Ok(Some(CommunityScope{church:ChurchId(id(church)?),manager}))
    }
}
fn summary_json(e:church_content::Summary,include_schedule:bool)->Value{
    let mut item=json!({"id":show(e.id.0),"kind":e.kind,"title":e.title,"revision":e.revision});
    if include_schedule{item["scheduled_at"]=json!(e.scheduled_at);}
    item
}
fn page_json(page:church_content::Page,include_schedule:bool)->Value {
    json!({"entries":page.entries.into_iter().map(|e|summary_json(e,include_schedule)).collect::<Vec<_>>(),"next_after":page.next_after.map(|x|show(x.0))})
}
fn process(s: &mut Store, library: &BibleLibrary, h: &HeaderMap, r: Request, now: u64, dummy_hash: &str) -> R<Value> {
    match r {
        Request::Register {
            username: u,
            password: p,
        } => {
            let u = username(&u)?;
            pass(&p)?;
            if s.accounts.contains_key(&u) {
                return Err(Error(StatusCode::CONFLICT, "Choose a different username."));
            }
            let aid = AccountId(new_id());
            let salt = SaltString::generate(&mut OsRng);
            let hash = Scrypt
                .hash_password(p.as_bytes(), &salt)
                .map_err(|_| internal())?
                .to_string();
            s.accounts.insert(u, Account { id: aid, hash, disabled: false });
            Ok(json!({"registered":true,"account":show(aid.0)}))
        }
        Request::Login {
            username: u,
            password: p,
        } => {
            let u = username(&u)?;
            pass(&p)?;
            let a = s.accounts.get(&u);
            let hash = PasswordHash::new(a.map(|a|a.hash.as_str()).unwrap_or(dummy_hash)).map_err(|_| internal())?;
            let valid = Scrypt.verify_password(p.as_bytes(), &hash).is_ok();
            let aid = a.filter(|a| valid && !a.disabled).ok_or_else(denied)?.id;
            let raw = hex(&random());
            let expiry = now + 3600;
            s.sessions.retain(|_, x| x.expiry > now);
            if s.sessions.values().filter(|x| x.account==aid).count() >= 4 {
                return Err(Error(StatusCode::TOO_MANY_REQUESTS,"Four sessions are active. Sign out on another device or wait for a session to expire."));
            }
            s.sessions.insert(
                hex(&digest(&raw)),
                Session {
                    account: aid,
                    expiry,
                },
            );
            Ok(json!({"token":raw,"expires_at":expiry,"account":show(aid.0)}))
        }
        r => {
            let a = actor(s, h, now)?;
            match r {
                Request::Logout => {
                    let raw = h
                        .get(header::AUTHORIZATION)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .strip_prefix("Bearer ")
                        .unwrap();
                    s.sessions.remove(&hex(&digest(raw)));
                    Ok(json!({"signed_out":true}))
                }
                Request::LogoutAll {} => {
                    s.sessions.retain(|_,x| x.account != a.account_id());
                    Ok(json!({"signed_out":true}))
                }
                Request::Groups { church } => {
                    let groups=s.community.groups(&s.directory,&a,ChurchId(id(&church)?))?;
                    Ok(json!({"entries":groups.into_iter().map(|g|json!({"id":show(g.id.0),"name":g.name,"is_member":g.is_member,"can_manage":g.can_manage})).collect::<Vec<_>>()}))
                }
                Request::GroupCreate { church, name } => {
                    let c=ChurchId(id(&church)?);let g=GroupId(new_id());
                    s.community.create_group(&s.directory,&a,c,g,&name)?;
                    Ok(json!({"id":show(g.0)}))
                }
                Request::GroupRoster { church, group } => {
                    let ids=s.community.roster(&s.directory,&a,ChurchId(id(&church)?),GroupId(id(&group)?))?;
                    let allowed:std::collections::BTreeSet<_>=ids.into_iter().collect();
                    Ok(json!({"entries":s.accounts.iter().filter(|(_,v)|allowed.contains(&v.id)).map(|(username,_)|username).collect::<Vec<_>>()}))
                }
                Request::GroupMember { church, group, recipient, add } => {
                    let target=s.accounts.get(&username(&recipient)?).ok_or_else(denied)?.id;
                    s.community.set_group_member(&s.directory,&a,ChurchId(id(&church)?),GroupId(id(&group)?),target,add)?;
                    Ok(json!({"updated":true}))
                }
                Request::SharedPrayers { church, after, include_archived } => {
                    let after=after.as_deref().map(id).transpose()?.map(PrayerId);
                    let (entries,next)=s.community.prayers(&s.directory,&a,ChurchId(id(&church)?),after,include_archived.unwrap_or(false))?;
                    Ok(json!({"entries":entries.into_iter().map(|p|prayer_json(p,&a)).collect::<Vec<_>>(),"next_after":next.map(|id|show(id.0))}))
                }
                Request::SharedPrayer { church, id:d } => {
                    let p=s.community.prayer(&s.directory,&a,ChurchId(id(&church)?),PrayerId(id(&d)?))?;
                    Ok(prayer_json(p,&a))
                }
                Request::CreateSharedPrayer { church, visibility, group, consent, title, body, country } => {
                    let c=ChurchId(id(&church)?);let p=PrayerId(new_id());let scope=scope(visibility,group)?;
                    let revision=s.community.create_prayer(&s.directory,&a,c,p,scope,consent,&title,&body,country.as_deref())?;
                    Ok(json!({"id":show(p.0),"revision":revision}))
                }
                Request::EditSharedPrayer { church, id:d, revision, title, body, country, status } => {
                    let revision=s.community.edit_prayer(&s.directory,&a,ChurchId(id(&church)?),PrayerId(id(&d)?),revision,&title,&body,country.as_deref(),status)?;
                    Ok(json!({"revision":revision}))
                }
                Request::ArchiveSharedPrayer { church, id:d, revision, archived } => {
                    let revision=s.community.archive_prayer(&s.directory,&a,ChurchId(id(&church)?),PrayerId(id(&d)?),revision,archived)?;
                    Ok(json!({"revision":revision}))
                }
                Request::MyChurches { after } => {
                    let after = after.as_deref().map(id).transpose()?.map(ChurchId);
                    let (entries, next) = s.directory.memberships(&a, after, 100)?;
                    Ok(json!({"entries":entries.into_iter().map(|v|json!({"id":show(v.id.0),"name":v.name,"role":v.role})).collect::<Vec<_>>(),"next_after":next.map(|v|show(v.0))}))
                }
                Request::Drafts { church, after,include_schedule } => {
                    let after=after.as_deref().map(id).transpose()?.map(ContentId);
                    let page=s.publications.list_drafts(&s.directory,&a,ChurchId(id(&church)?),after,100)?;
                    Ok(page_json(page,include_schedule.unwrap_or(false)))
                }
                Request::Church { church } => {
                    let c=ChurchId(id(&church)?);
                    // Church home is private and requires current membership even if
                    // a future domain adapter enables a separate public view.
                    s.directory.role(&a,c)?;
                    let v = s.directory.view(Some(&a), c)?;
                    Ok(json!({"id":show(v.id.0),"name":v.name,"role":v.role}))
                }
                Request::Issue {
                    church,
                    recipient,
                    role,
                    ttl,
                } => {
                    let c = ChurchId(id(&church)?);
                    let target = s
                        .accounts
                        .get(&username(&recipient)?)
                        .ok_or_else(denied)?
                        .id;
                    let raw = hex(&random());
                    let expiry = now.checked_add(ttl).ok_or_else(bad)?;
                    s.directory.issue_invite(
                        &a,
                        c,
                        target,
                        role,
                        InviteDigest::from_trusted_digest(digest(&raw))?,
                        now,
                        expiry,
                    )?;
                    Ok(json!({"token":raw,"expires_at":expiry,"church":church,"role":role}))
                }
                Request::PreviewInvite { church, token: raw } => {
                    token(&raw)?;
                    let p = s.directory.preview_invite(
                        &a,
                        ChurchId(id(&church)?),
                        InviteDigest::from_trusted_digest(digest(&raw))?,
                        now,
                    )?;
                    Ok(json!({"church":show(p.church.0),"role":p.role,"expires_at":p.expires_at}))
                }
                Request::Redeem {
                    church,
                    token: raw,
                    accepted,
                } => {
                    token(&raw)?;
                    let role = s.directory.redeem_invite(
                        &a,
                        ChurchId(id(&church)?),
                        InviteDigest::from_trusted_digest(digest(&raw))?,
                        now,
                        accepted,
                    )?;
                    Ok(json!({"role":role,"church":church}))
                }
                Request::RevokeMember { church, recipient } => {
                    let target = s
                        .accounts
                        .get(&username(&recipient)?)
                        .ok_or_else(denied)?
                        .id;
                    let c=ChurchId(id(&church)?);
                    s.directory.revoke_member(&a,c,target)?;
                    s.community.revoke_church_member(c,target);
                    Ok(json!({"revoked":true}))
                }
                Request::RevokeInvite { church, token: raw } => {
                    token(&raw)?;
                    s.directory.revoke_invite(
                        &a,
                        ChurchId(id(&church)?),
                        InviteDigest::from_trusted_digest(digest(&raw))?,
                    )?;
                    Ok(json!({"revoked":true}))
                }
                Request::DeclineInvite { church, token: raw } => {
                    token(&raw)?;
                    s.directory.decline_invite(
                        &a,
                        ChurchId(id(&church)?),
                        InviteDigest::from_trusted_digest(digest(&raw))?,
                        now,
                    )?;
                    Ok(json!({"declined":true}))
                }
                Request::Draft {
                    church,
                    kind,
                    title,
                    body,
                    edition,
                    verse,
                    scheduled_at,
                } => {
                    let c = ChurchId(id(&church)?);
                    let d = ContentId(new_id());
                    let rev =
                        s.publications
                            .create_scheduled_draft(&s.directory, &a, c, d, kind, &title, &body,scheduled_at)?;
                    if let Some(v) = verse.filter(|x| !x.trim().is_empty()) {
                        let ed = edition.as_deref().ok_or_else(bad)?;
                        let link = library.resolve(ed, &v)?;
                        s.references.insert((c, d), link);
                    }
                    Ok(json!({"id":show(d.0),"revision":rev}))
                }
                Request::PreviewDraft { church, id: d,include_schedule } => entry(
                    s,
                    library,
                    s.publications.preview(
                        &s.directory,
                        &a,
                        ChurchId(id(&church)?),
                        ContentId(id(&d)?),
                    )?,
                    include_schedule.unwrap_or(false),
                ),
                Request::Edit {
                    church,
                    id: d,
                    revision,
                    title,
                    body,
                    schedule,
                } => Ok(
                    json!({"revision":s.publications.edit_scheduled_draft(&s.directory,&a,ChurchId(id(&church)?),ContentId(id(&d)?),revision,&title,&body,schedule.unwrap_or(ScheduleEdit::Preserve))?}),
                ),
                Request::Publish {
                    church,
                    id: d,
                    revision,
                    published,
                } => Ok(
                    json!({"revision":s.publications.set_published(&s.directory,&a,ChurchId(id(&church)?),ContentId(id(&d)?),revision,published)?}),
                ),
                Request::ScheduledFeed { church,category,offset,limit,as_of_utc }=>{
                    let now=i64::try_from(now).map_err(|_|internal())?;
                    let c=ChurchId(id(&church)?);let offset=offset.unwrap_or(0);let limit=limit.unwrap_or(50);
                    let reference=as_of_utc.unwrap_or(now);
                    if reference>now||reference<now.saturating_sub(3600)||category.is_none()&&(offset!=0||as_of_utc.is_some()){
                        return Err(Error(StatusCode::BAD_REQUEST,"Refresh the sermon feed before loading more."));
                    }
                    let section=|filter:FeedCategory,offset:usize|->R<Value>{
                        let page=s.publications.scheduled_feed(&s.directory,&a,c,filter,reference,offset,limit)?;
                        Ok(json!({"entries":page.entries.into_iter().map(|e|summary_json(e,true)).collect::<Vec<_>>(),"next_offset":page.next_offset}))
                    };
                    match category{
                        Some(filter)=>{let page=section(filter,offset)?;Ok(json!({"entries":page["entries"],"next_offset":page["next_offset"],"as_of_utc":reference}))}
                        None=>Ok(json!({"sections":{"Upcoming":section(FeedCategory::Upcoming,0)?,"Past":section(FeedCategory::Past,0)?,"Unscheduled":section(FeedCategory::Unscheduled,0)?,"Other":section(FeedCategory::Other,0)?},"as_of_utc":reference}))
                    }
                }
                Request::Feed { church } => {
                    let page = s.publications.list_published(
                        &s.directory,
                        &a,
                        ChurchId(id(&church)?),
                        None,
                        100,
                    )?;
                    Ok(page_json(page,false))
                }
                Request::Read { church, id: d,include_schedule } => entry(
                    s,
                    library,
                    s.publications.read_published(
                        &s.directory,
                        &a,
                        ChurchId(id(&church)?),
                        ContentId(id(&d)?),
                    )?,
                    include_schedule.unwrap_or(false),
                ),
                _ => Err(bad()),
            }
        }
    }
}
fn check(h: &HeaderMap, app: &App, write: bool) -> R<()> {
    let host = app.origin.split_once("://").unwrap().1;
    if h.get(header::HOST).and_then(|v| v.to_str().ok()) != Some(host) {
        return Err(denied());
    }
    if write && h.get(header::ORIGIN).and_then(|v| v.to_str().ok()) != Some(app.origin.as_str()) {
        return Err(denied());
    }
    Ok(())
}
async fn api(State(app): State<App>, h: HeaderMap, Json(r): Json<Request>) -> R<Json<Value>> {
    check(&h, &app, true)?;
    // Reject overload before queueing. Once spawned, the permit lives until DB work completes, even if the client disconnects.
    let permit = app.gate.acquire()?;
    let mut auth_permit=None;
    if let Request::Register{username:u,password:p} | Request::Login{username:u,password:p} = &r {
        auth_permit=Some(app.auth_gate.acquire_with_limit(2)?);
        let name=username(u)?;
        pass(p)?;
        app.auth.lock().map_err(|_| internal())?.admit(name,matches!(&r,Request::Register{..}),std::time::Instant::now())?;
    }
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let _auth_permit=auth_permit;
        let mut c = app.db.lock().map_err(|_| internal())?;
        let scope=r.community_scope()?;
        let now=clock();
        storage::transact_scoped(&mut c,scope,&h,now,|s|process(s,&app.library,&h,r,now,&app.dummy_hash)).map(Json)
    })
    .await
    .map_err(|_| internal())?
}
async fn home(State(app): State<App>, h: HeaderMap) -> R<Response> {
    check(&h, &app, false)?;
    Ok((
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        include_str!("index.html"),
    )
        .into_response())
}
async fn script(State(app): State<App>, h: HeaderMap) -> R<Response> {
    check(&h, &app, false)?;
    Ok((
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        include_str!("church.js"),
    )
        .into_response())
}
async fn css(State(app): State<App>, h: HeaderMap) -> R<Response> {
    check(&h, &app, false)?;
    Ok((
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("church.css"),
    )
        .into_response())
}
async fn security(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let mut response = next.run(req).await;
    let h = response.headers_mut();
    for (k,v) in [("cache-control","no-store"),("x-content-type-options","nosniff"),("referrer-policy","no-referrer"),("content-security-policy","default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")] {h.insert(k,v.parse().unwrap());}
    response
}
#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("{}", e.1);
        std::process::exit(1)
    }
}
async fn run() -> R<()> {
    let args: Vec<String> = std::env::args().collect();
    // No implicit default database: a disposable profile must be named.
    if args.len() < 4 {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "Usage: church-server serve DB PORT | serve-tls-loopback DB PORT CERT_PEM KEY_PEM | bootstrap DB USER CHURCH | account-disable DB USER | account-enable DB USER | backup DB DEST --passphrase-stdin | restore BACKUP FRESH_DB --passphrase-stdin | backup-legacy DB DEST --passphrase-stdin | restore-legacy BACKUP FRESH_DB --passphrase-stdin | migrate-copy V1_SOURCE FRESH_V2_DEST | migrate-community-copy V2_SOURCE FRESH_V3_DEST | backup-v3 DB DEST --passphrase-stdin | restore-v3 BACKUP FRESH_DB --passphrase-stdin",
        ));
    }
    if matches!(args[1].as_str(),"backup"|"restore"|"backup-legacy"|"restore-legacy"|"backup-v3"|"restore-v3") { return backup::run(&args); }
    if args[1]=="migrate-copy" { return backup::run_migrate_copy(&args); }
    if args[1]=="migrate-community-copy" { return backup::run_migrate_community_copy(&args); }
    let path = Path::new(&args[2]);
    if matches!(args[1].as_str(),"account-disable"|"account-enable") {
        if args.len()!=4 || !path.is_file() { return Err(bad()); }
        let user = username(&args[3])?;
        let disabled=args[1]=="account-disable";
        // Existing validated v3 database only; no implicit creation or migration by operator commands.
        let mut c=operator_open(path)?;
        transact(&mut c, |s| {
            let account=s.accounts.get_mut(&user).ok_or_else(denied)?;
            account.disabled=disabled;
            let aid=account.id;
            // Both operations invalidate any existing session; enabling never resurrects a token.
            s.sessions.retain(|_,x| x.account!=aid);
            Ok(())
        })?;
        println!("Account state saved by local operator.");
        return Ok(());
    }
    // Invalid TLS configuration must fail before opening or creating any database.
    let tls_config = if args[1] == "serve-tls-loopback" {
        if args.len() != 6 || args[3].parse::<u16>().map_or(true, |p| p < 1024) { return Err(bad()); }
        Some(tls_loopback::config(Path::new(&args[4]), Path::new(&args[5]))?)
    } else { None };
    let mut c = db_open(path)?;
    if args[1] == "bootstrap" && args.len() == 5 {
        let user = username(&args[3])?;
        let name = &args[4];
        let out = transact(&mut c, |s| {
            let account = s.accounts.get(&user).filter(|a| !a.disabled).ok_or_else(denied)?.id;
            let a = VerifiedAccount::from_verified_session(account)?;
            let church = ChurchId(new_id());
            s.directory.create_church(
                &a,
                VerifiedChurchOwner::from_verified_authority(&a, church)?,
                name,
            )?;
            Ok(show(church.0))
        })?;
        println!("Church created by local operator: {out}");
        return Ok(());
    }
    if tls_config.is_none() && (args[1] != "serve" || args.len() != 4) {
        return Err(bad());
    }
    let port = args[3].parse::<u16>().map_err(|_| bad())?;
    if port < 1024 {
        return Err(bad());
    }
    let dummy_hash = Scrypt.hash_password(&random(), &SaltString::generate(&mut OsRng)).map_err(|_|internal())?.to_string();
    let scheme = if tls_config.is_some() { "https" } else { "http" };
    let origin = format!("{scheme}://127.0.0.1:{port}");
    let app = App {
        db: Arc::new(Mutex::new(c)),
        origin: origin.clone(),
        library: Arc::new(BibleLibrary::load()?),
        auth: Arc::new(Mutex::new(auth_guard::Throttle::default())),
        gate: Arc::new(auth_guard::Gate::default()),
        auth_gate: Arc::new(auth_guard::Gate::default()),
        dummy_hash: Arc::new(dummy_hash),
    };
    let router = Router::new()
        .route("/", get(home))
        .route("/church.js", get(script))
        .route("/church.css", get(css))
        .route("/api", post(api))
        .layer(DefaultBodyLimit::max(140 * 1024))
        .with_state(app);
    // The TLS guard runs before request extraction, including JSON parsing.
    let router = if tls_config.is_some() {
        router.layer(axum::middleware::from_fn_with_state(origin, tls_loopback::guard))
    } else { router }.layer(axum::middleware::from_fn(security));
    if let Some(config) = tls_config {
        return tls_loopback::serve(port, config, router).await;
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|_| internal())?;
    println!("Local church review: http://127.0.0.1:{port}");
    axum::serve(listener, router).await.map_err(|_| internal())
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    #[test] fn old_accounts_enabled_and_logout_all_rejects_target() {
        let old:Account=serde_json::from_value(json!({"id":AccountId(1),"hash":"synthetic"})).unwrap();
        assert!(!old.disabled);
        assert!(matches!(serde_json::from_str::<Request>(r#"{"action":"logout_all"}"#),Ok(Request::LogoutAll{})));
        assert!(serde_json::from_str::<Request>(r#"{"action":"logout_all","target":"other"}"#).is_err());
        assert!(serde_json::from_str::<Request>(r#"{"action":"account_disable","username":"other"}"#).is_err());
    }
    #[test] fn actor_rejects_disabled_or_missing_account_even_with_unexpired_session() {
        let mut s=Store::default();
        let raw="a".repeat(64);
        s.sessions.insert(hex(&digest(&raw)),Session{account:AccountId(1),expiry:120});
        let mut h=HeaderMap::new();
        h.insert(header::AUTHORIZATION,format!("Bearer {raw}").parse().unwrap());
        assert!(actor(&s,&h,100).is_err());
        s.accounts.insert("fixture".into(),Account{id:AccountId(1),hash:"synthetic".into(),disabled:true});
        assert!(actor(&s,&h,100).is_err());
        s.accounts.get_mut("fixture").unwrap().disabled=false;
        assert_eq!(actor(&s,&h,100).unwrap().account_id(),AccountId(1));
        assert!(actor(&s,&h,120).is_err());
    }
}
