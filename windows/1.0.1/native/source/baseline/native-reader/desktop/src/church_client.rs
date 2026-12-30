mod body_links;
mod transport;
mod hosted;
use transport::Endpoint;
mod presentation;
mod community;
mod schedule;
use eframe::egui;
use serde_json::{json, Value};
use std::{io::{Read,Write},sync::mpsc::{self,Receiver},time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
#[cfg(test)] use std::net::{Ipv4Addr,TcpStream};

// A narrowly scoped HTTP/1.1 adapter, not a general-purpose URL client.
// Exact IPv4 loopback or explicit private HTTPS, fixed path; no DNS/proxy/redirects/fallback.
const MAX: usize=1024*1024;
type Result<T> = std::result::Result<T,String>;
fn hex(s:&str,n:usize)->bool {s.len()==n&&s.bytes().all(|b|b.is_ascii_hexdigit())}
fn val<'a>(v:&'a Value,k:&str)->&'a str {v[k].as_str().unwrap_or("")}
fn now()->u64 {SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()}
#[cfg(test)]
fn request(port:u16,token:&str,body:&Value)->Result<Value>{request_endpoint(&Endpoint::LocalHttp(port),token,body)}
fn request_frame(endpoint:&Endpoint,token:&str,body:&Value)->Result<(String,Vec<u8>)>{
    if endpoint.hosted_mode(){return Err("Church actions are unavailable for hosted accounts.".into());}
    if matches!(endpoint,Endpoint::LocalHttp(0)) || (!token.is_empty()&&!hex(token,64)){return Err("Invalid local connection or session.".into());}
    let payload=serde_json::to_vec(body).map_err(|_|"Invalid request.")?;
    if payload.len()>65536{return Err("Request is too large.".into());}
    let auth=if token.is_empty(){String::new()}else{format!("Authorization: Bearer {token}\r\n")};
    let host=endpoint.authority();let origin=endpoint.origin();
    let headers=format!("POST /api HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{auth}Connection: close\r\n\r\n",payload.len());
    Ok((headers,payload))
}
fn request_endpoint(endpoint:&Endpoint,token:&str,body:&Value)->Result<Value>{
    let (headers,payload)=request_frame(endpoint,token,body)?;
    let deadline=Instant::now()+Duration::from_secs(12);
    // Connect performs a complete verified TLS handshake first in secure mode.
    // There is no plaintext fallback or application write before it succeeds.
    let mut s=transport::connect(endpoint,deadline)?;
    s.write_all(headers.as_bytes()).and_then(|_|s.write_all(&payload)).and_then(|_|s.flush()).map_err(|_|"Could not send local request.")?;
    let mut bytes=Vec::new();
    let mut buf=[0u8;8192];
    loop {
        let n=s.read(&mut buf).map_err(|_|"Local response timed out or failed. Refresh before retrying changes.")?;
        if n==0{break;}
        if bytes.len()+n>MAX{return Err("Local response exceeded the safety limit.".into());}
        bytes.extend_from_slice(&buf[..n]);
    }
    parse_response(&bytes)
}
fn parse_response(bytes:&[u8])->Result<Value>{
    let split=bytes.windows(4).position(|x|x==b"\r\n\r\n").ok_or("Invalid local HTTP response.")?;
    if split>16384{return Err("Invalid local response headers.".into());}
    let hdr=std::str::from_utf8(&bytes[..split]).map_err(|_|"Invalid local response headers.")?;
    let mut ls=hdr.split("\r\n");
    let mut status=ls.next().unwrap_or("").split_whitespace();
    if status.next()!=Some("HTTP/1.1"){return Err("Unexpected local protocol.".into());}
    let code=status.next().and_then(|x|x.parse::<u16>().ok()).ok_or("Missing HTTP status.")?;
    let mut len=None; let mut json_type=None;
    for l in ls{
        let (key,v)=l.split_once(':').ok_or("Malformed local response header.")?;
        if key.eq_ignore_ascii_case("transfer-encoding"){return Err("Unsupported transfer framing.".into());}
        if key.eq_ignore_ascii_case("content-length"){
            if len.is_some(){return Err("Ambiguous local response length.".into());}
            let digits=v.trim();if digits.is_empty()||!digits.bytes().all(|c|c.is_ascii_digit()){return Err("Invalid response length.".into());}
            len=Some(digits.parse::<usize>().map_err(|_|"Invalid response length.")?);
        }
        if key.eq_ignore_ascii_case("content-type"){if json_type.is_some(){return Err("Ambiguous local response content type.".into());}json_type=Some(v.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("application/json"));}
    }
    let body=&bytes[split+4..];
    if len!=Some(body.len()) || json_type!=Some(true){return Err("Unexpected local server response.".into());}
    if code!=200{return Err(match code {
        400=>"Check the fields or exact Bible reference.",
        404=>"Unavailable: check the session, church membership, invitation or item.",
        409=>"Conflict: refresh the current revision or choose another username.",
        422=>"Invalid request.",
        429=>"Sign-in limit reached. Wait a minute and try again. If all sessions are in use, sign out on another device or wait for expiry.",
        500=>"Church service storage error.",
        503=>"Church service is busy. Try again shortly.",
        _=>"Unexpected local server status.",
    }.into());}
    serde_json::from_slice(body).map_err(|_|"Invalid local JSON response.".into())
}

// Both discovery endpoints are session/tenant-authorized by v29. The client
// stores only in-memory pages and validates IDs/roles before presenting actions.
const DISCOVERY_MAX_ROWS:usize=1000;
const DISCOVERY_MAX_CURSORS:usize=64;
#[derive(Default)]
struct DiscoveryPage { entries:Vec<Value>, next:Option<String>, loaded:bool, cursor_history:std::collections::BTreeSet<String> }
impl DiscoveryPage {
    fn clear(&mut self){*self=Self::default();}
    fn apply(&mut self,v:&Value,append:bool,memberships:bool)->bool{
        let Some(entries)=v["entries"].as_array().filter(|rows|rows.len()<=100) else{self.clear();return false;};
        // Paging is valid only from a loaded page with an advertised next cursor.
        // Clear the whole view on malformed/changed data instead of showing stale roles or drafts.
        if append&&(!self.loaded||self.next.is_none()||self.entries.len().saturating_add(entries.len())>DISCOVERY_MAX_ROWS){
            self.clear();return false;
        }
        let mut seen=std::collections::BTreeSet::new();
        if append{for old in &self.entries{seen.insert(val(old,"id").to_ascii_lowercase());}}
        if entries.iter().any(|e|!hex(val(e,"id"),32)||!seen.insert(val(e,"id").to_ascii_lowercase())||if memberships{
            val(e,"name").is_empty()||!matches!(val(e,"role"),"Owner"|"Admin"|"Publisher"|"Member")
        }else{
            val(e,"title").is_empty()||!matches!(val(e,"kind"),"Sermon"|"Devotional"|"Announcement")||e["revision"].as_u64().is_none_or(|n|n==0)||e.get("scheduled_at").is_some()&&schedule::entry_date(e).is_err()
        }){self.clear();return false;}
        let next=match &v["next_after"]{Value::Null=>None,Value::String(s) if hex(s,32)=>Some(s.clone()),_=>{self.clear();return false;}};
        if let Some(cursor)=&next{
            // Reject no-progress pages and any advertised cursor previously seen in this
            // materialized list. Do not assume server IDs have a specific ordering.
            if entries.is_empty()||append&&(self.cursor_history.contains(&cursor.to_ascii_lowercase())||self.cursor_history.len()>=DISCOVERY_MAX_CURSORS){
                self.clear();return false;
            }
        }
        if !append{self.clear();}
        self.entries.extend(entries.iter().cloned());
        if let Some(cursor)=&next{self.cursor_history.insert(cursor.to_ascii_lowercase());}
        self.next=next;self.loaded=true;true
    }
    fn sole(&self)->Option<String>{
        (self.loaded&&self.next.is_none()&&self.entries.len()==1).then(||val(&self.entries[0],"id").to_owned())
    }
}
// Deliberately separate from authenticated Church state. No token, role, network,
// private prayer or publishing path is involved in this fictional preview.
#[cfg(test)]
#[derive(Default)]
struct DemoChurch{filter:Option<&'static str>,selected:Option<usize>}
#[cfg(test)]
const DEMO_UPDATES:[(&str,&str,&str,&str);4]=[
    ("Sermon","Reading together","John 1:1","Fictional upcoming sermon card for layout and navigation review."),
    ("Sermon","A community of care","Romans 12:10","Fictional earlier sermon card; no actual sermon or pastor is represented."),
    ("Announcement","Sample community gathering","","Fictional congregation announcement for preview only."),
    ("Devotional","Quiet reading practice","Psalm 23:1","Fictional devotional card. This is not a published church resource."),
];
#[cfg(test)]
impl DemoChurch{
    fn panel(&mut self,ui:&mut egui::Ui)->bool{
        ui.heading(egui::RichText::new("Fictional Church preview").size(28.));
        ui.strong("DEMO ONLY | no account or connection");
        ui.label("Sample congregation: Cedar Lane (fictional). Explore the home and published-update layout. No real person, prayer, organization or account is represented.");
        ui.label("Actual sign-in, membership roles, private prayer and publishing require the separate matching local Church service. This preview never grants access or sends anything.");
        if ui.button("Exit fictional Church preview").clicked(){return true;}
        ui.separator();
        if let Some(i)=self.selected {
            let (kind,title,reference,body)=DEMO_UPDATES[i];presentation::metadata(ui,kind);presentation::title(ui,title);presentation::body(ui,body);
            if !reference.is_empty(){ui.label(format!("Illustrative passage: {reference}"));}
            if ui.button("Back to sample feed").clicked(){self.selected=None;}
        }else{
            ui.heading("Sample published updates");
            ui.horizontal_wrapped(|ui|{ui.selectable_value(&mut self.filter,None,"All updates");for k in ["Sermon","Announcement","Devotional"]{ui.selectable_value(&mut self.filter,Some(k),k);}});
            for (i,(kind,title,reference,_)) in DEMO_UPDATES.iter().enumerate(){
                if self.filter.is_some_and(|f|f!=*kind){continue;}
                let label = if reference.is_empty() {
                    format!("Fictional {kind}\n{title}")
                } else {
                    format!("Fictional {kind} | {reference}\n{title}")
                };
                let card = egui::Button::new(label).min_size(egui::vec2(ui.available_width(), 64.));
                if ui.add(card).clicked() { self.selected = Some(i); }
            }
        }
        false
    }
}
#[derive(Default)]
pub struct Church{
    pub visible:bool,
    #[cfg(test)]
    demo:Option<DemoChurch>,
    hosted_url:String, port:String, ca_path:String, private_ip:String, connected:Option<Endpoint>, user:String,password:String,
    token:String,expiry:u64,church:String,name:String,role:String,scope_input:String,
    invite:String,invite_role:String,invite_preview:Option<Value>,recipient:String,issued:String,
    memberships:DiscoveryPage,drafts:DiscoveryPage,
    community:community::Community,
    feed:schedule::Feed, article:Option<Value>, reveal_article:bool,
    draft_id:String,revision:Option<u64>,kind:String,title:String,body:String,verse:String,edition:String,draft_dirty:bool,published:bool,event_text:String,event_original:Option<i64>,draft_verified:bool,
    notice:String, error:bool,
    confirm_signout_all:bool,
    denial_notice:String,
    pending:Option<(String,Receiver<Result<Value>>)>,
    jump:Option<(String,String)>,
    // Viewport-relative row position retained across one save/publish response chain.
    action_anchor:Option<f32>,
    reveal_editor:bool,
}
impl Church{
    pub fn open(&mut self){
        #[cfg(test)] {if !self.visible{self.demo=None;}}
        self.visible=true;if self.port.is_empty(){self.port="45819".into();}
    }
    fn is_demo(&self)->bool{
        #[cfg(test)] {self.demo.is_some()}
        #[cfg(not(test))] {false}
    }
    #[cfg(test)]
    fn begin_demo(&mut self)->bool{
        if self.connected.is_some()||!self.token.is_empty()||!self.church.is_empty()||self.dirty(){return false;}
        self.demo=Some(DemoChurch::default());true
    }
    pub fn dirty(&self)->bool{self.pending.is_some() || self.draft_dirty || self.community.dirty()}
    pub fn take_jump(&mut self)->Option<(String,String)>{self.jump.take()}
    fn clear_draft(&mut self){
        self.draft_id.clear();self.revision=None;self.kind="Announcement".into();self.title.clear();self.body.clear();self.verse.clear();self.edition="ASV".into();self.draft_dirty=false;self.published=false;self.event_text.clear();self.event_original=None;self.draft_verified=false;self.action_anchor=None;self.reveal_editor=false;
    }
    fn clear_scope(&mut self){
        self.jump=None;self.church.clear();self.name.clear();self.role.clear();self.feed.clear();self.article=None;self.reveal_article=false;self.drafts.clear();self.community.clear();self.invite_preview=None;self.invite.clear();self.issued.clear();self.recipient.clear();self.clear_draft();
    }
    fn clear_auth(&mut self){self.confirm_signout_all=false;self.denial_notice.clear();self.token.clear();self.expiry=0;self.password.clear();self.clear_scope();self.scope_input.clear();self.memberships.clear();}
    fn say(&mut self,text:impl Into<String>,err:bool){self.notice=text.into();self.error=err;}
    fn send(&mut self,ctx:&egui::Context,action:&str,body:Value){
        if self.is_hosted()||self.is_demo()||self.pending.is_some(){return;} let Some(endpoint)=self.connected.clone() else{return;};
        let (tx,rx)=mpsc::channel();let token=self.token.clone();let wake=ctx.clone();
        std::thread::spawn(move||{let _=tx.send(request_endpoint(&endpoint,&token,&body));wake.request_repaint();});
        self.pending=Some((action.to_owned(),rx));self.notice.clear();
    }
    // Even a locally selected endpoint is a session boundary. No replacement
    // while connected, authenticated, pending, previewing or holding a dirty draft.
    fn select_endpoint(&mut self,endpoint:Result<Endpoint>)->bool{
        if self.connected.is_some()||!self.token.is_empty()||!self.church.is_empty()||self.dirty()||self.is_demo(){
            self.say("Disconnect safely before selecting another endpoint.",true);return false;
        }
        match endpoint{
            Ok(endpoint)=>{let hosted=endpoint.hosted_mode();let secure=endpoint.secure_mode();let private=endpoint.private_mode();self.clear_auth();self.user.clear();self.ca_path.clear();self.private_ip.clear();self.hosted_url.clear();self.connected=Some(endpoint);self.say(if hosted{"Hosted HTTPS selected. Verify the address before signing in."}else if private{"Private HTTPS endpoint selected. Sign in only if your church operator approved this address and CA. Certificate verification precedes every request."}else if secure{"Secure local endpoint selected. Certificate verification precedes every request."}else{"Local endpoint selected. Sign in or register to verify it."},false);true}
            Err(error)=>{self.say(error,true);false}
        }
    }
    fn disconnect_endpoint(&mut self)->bool{
        if self.dirty(){self.say("Finish the current request or save/discard the draft before disconnecting.",true);return false;}
        self.connected=None;self.clear_auth();self.user.clear();self.ca_path.clear();self.private_ip.clear();true
    }
    fn may_publish(&self)->bool{matches!(self.role.as_str(),"Owner"|"Publisher")}
    fn discover(&mut self,ctx:&egui::Context,action:&str){
        if action!="more_churches"{self.memberships.clear();}
        let mut body=json!({"action":"my_churches"});
        if action=="more_churches"{if let Some(after)=&self.memberships.next{body["after"]=json!(after);}else{return;}}
        self.send(ctx,action,body);
    }
    fn verify_after_denial(&mut self,ctx:&egui::Context,notice:String){
        self.confirm_signout_all=false;self.clear_scope();self.memberships.clear();
        self.denial_notice=notice;
        self.send(ctx,"verify_session_after_denial",json!({"action":"my_churches"}));
    }
    fn choose(&mut self,ctx:&egui::Context,id:String){
        if !hex(&id,32){self.say("Invalid church selection. Refresh your memberships.",true);return;}
        self.scope_input=id;
        self.send(ctx,"church",json!({"action":"church","church":self.scope_input}));
    }
    fn load_drafts(&mut self,ctx:&egui::Context,action:&str){
        if !self.may_publish(){self.drafts.clear();return;}
        let mut body=json!({"action":"drafts","church":self.church,"include_schedule":true});
        if action=="more_drafts"{if let Some(after)=&self.drafts.next{body["after"]=json!(after);}else{return;}}
        self.send(ctx,action,body);
    }
    fn poll(&mut self,ctx:&egui::Context){
        if self.expiry!=0 {
            let current=now();
            if current>=self.expiry {
                // The worker may already have committed a mutation; dropping the
                // receiver discards stale response data, not the request itself.
                let unconfirmed=self.pending.take().is_some();
                self.clear_auth();
                if self.is_hosted(){self.user.clear();self.say("Hosted session expired. Sign in again.",true);return;}
                self.say(if unconfirmed{"Session expired while a Church request was pending. Server result unconfirmed. Sign in again and refresh before retrying."}else{"Session expired. Sign in again."},true);
                return;
            }
            // Wake an otherwise idle reader before session expiry; a bounded delay
            // also notices clock changes without forcing continuous rendering.
            let elapsed=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            let until=Duration::from_secs(self.expiry).saturating_sub(elapsed);
            ctx.request_repaint_after(until.min(Duration::from_secs(60)));
        }
        let Some((action,rx))=self.pending.take() else{return;};
        let r=match rx.try_recv(){Ok(r)=>r,Err(mpsc::TryRecvError::Empty)=>{self.pending=Some((action,rx));ctx.request_repaint_after(Duration::from_millis(100));return;},Err(_)=>Err("Request interrupted.".into())};
        if self.is_hosted(){self.accept_hosted(&action,r,ctx);return;}
        let v=match r{Ok(v)=>v,Err(e)=>{
            let unavailable=e.starts_with("Unavailable:");
            if action=="verify_session_after_denial"{
                let notice=std::mem::take(&mut self.denial_notice);
                if unavailable{self.clear_auth();self.say("Your Church session ended. Sign in again.",true);}
                else{self.say(format!("{notice} Could not verify the session. Refresh memberships before retrying."),true);}
                return;
            }
            if action=="logout_all"{
                self.confirm_signout_all=false;
                if unavailable{
                    // The bearer is no longer accepted. Never claim global revocation.
                    self.clear_auth();self.say("Your local session is unavailable. All-device sign-out could not be confirmed. Sign in again to check.",true);
                }else{self.say(format!("All-device sign-out was not confirmed. Try again or sign out locally. {e}"),true);}
                return;
            }
            if community::Community::is_action(&action){
                // Capture confirmed mutation evidence before access-loss clears scope.
                let notice=self.community.failure(&action,e);
                if unavailable{self.verify_after_denial(ctx,notice);}
                else{self.say(notice,true);}
                return;
            }
            if matches!(action.as_str(),"discover_churches"|"choose_churches"|"more_churches"){
                self.memberships.clear();
                if unavailable{self.clear_auth();self.say("Your local session is unavailable. Sign in again.",true);return;}
            }
            if action=="logout"{self.clear_auth();self.say("Signed out locally; server could not confirm revocation.",true);return;}
            if action=="feed_after_publish" && !self.church.is_empty(){
                self.say(format!("Publication change saved, but feed refresh failed. Refresh membership and feed. {e}"),true);
            }else if action=="drafts_after_publish" && !self.church.is_empty(){
                self.drafts.clear();self.say(format!("Publication and feed updated, but the draft list could not refresh. Refresh drafts. {e}"),true);
            }else if matches!(action.as_str(),"drafts_after_save"|"preview_after_save") && !self.church.is_empty(){
                self.drafts.clear();self.say(format!("Draft saved, but its follow-up read failed. Refresh the draft or list. {e}"),true);
            }else if matches!(action.as_str(),"drafts"|"more_drafts"){self.drafts.clear();self.say(e,true);}
            else if action.starts_with("feed_more:"){self.say("Could not load more sermon updates. Refresh membership and feed before retrying.",true);}
            else{self.say(e,true);}
            if unavailable&&!self.token.is_empty(){let notice=self.notice.clone();self.verify_after_denial(ctx,notice);}
            return;
        }};
        if community::Community::is_action(&action){
            match self.community.handle(&action,v,&self.church,&self.role){
                Ok((Some((a,b)),_))=>self.send(ctx,a,b),
                Ok((None,notice))=>self.say(notice,false),
                Err(e)=>{let notice=self.community.failure(&action,e);self.say(notice,true);}
            }
            return;
        }
        match action.as_str(){
            "register"=>self.say("Local account registered. Sign in to continue.",false),
            "login"=>{
                let t=val(&v,"token");let expires=v["expires_at"].as_u64().unwrap_or(0);
                if !hex(t,64)||expires<=now(){self.clear_auth();self.say("Invalid session response.",true);return;}
                self.token=t.into();self.expiry=expires;self.discover(ctx,"discover_churches");
            },
            "verify_session_after_denial"=>{
                let notice=std::mem::take(&mut self.denial_notice);
                if self.memberships.apply(&v,false,true){self.say(format!("{notice} Session verified; choose an authorized church."),true);}
                else{self.say(format!("{notice} Session verification was incomplete. Refresh memberships."),true);}
            },
            "logout"=>{self.clear_auth();self.say("Signed out.",false);},
            "logout_all"=>{
                self.confirm_signout_all=false;
                if v["signed_out"]==true {self.clear_auth();self.say("Signed out on all devices.",false);}
                else{self.say("All-device sign-out was not confirmed. Try again or sign out locally.",true);}
            },
            "discover_churches"|"choose_churches"|"more_churches"=>{
                if !self.memberships.apply(&v,action=="more_churches",true){self.say("Membership list was invalid. Refresh your memberships.",true);return;}
                if action=="discover_churches"{
                    if let Some(id)=self.memberships.sole(){self.choose(ctx,id);return;}
                }
                self.say(if self.memberships.entries.is_empty(){"No current memberships. Preview an invitation to join a church."}else{"Choose one of your churches."},false);
            },
            "church"=>{
                let role=val(&v,"role");let id=val(&v,"id");
                if !hex(id,32)||id!=self.scope_input||!["Owner","Admin","Publisher","Member"].contains(&role){self.clear_scope();self.say("Invalid church membership response.",true);return;}
                if self.church!=id || self.role!=role {self.clear_scope();}
                self.community.clear();self.church=id.into();self.name=val(&v,"name").into();self.role=role.into();self.say("Church membership verified.",false);
                self.send(ctx,"feed",schedule::Feed::initial_request(&self.church));
            },
            "feed"|"feed_after_publish"=>{
                if !self.apply_feed(&v){return;}
                if self.may_publish(){
                    self.load_drafts(ctx,if action=="feed_after_publish"{"drafts_after_publish"}else{"drafts"});
                }else{
                    self.drafts.clear();
                    self.say("Published feed refreshed.",false);
                }
            },
            action if action.starts_with("feed_more:")=>{
                let Some(category)=schedule::Category::from_key(action.trim_start_matches("feed_more:")) else{return;};
                if let Err(e)=self.feed.append(category,&v){self.say(e,true);}else{self.say("More published updates loaded.",false);}
            },
            "drafts"|"more_drafts"|"drafts_after_publish"|"drafts_after_save"=>{
                if !self.may_publish(){self.drafts.clear();self.say("Publisher access is unavailable.",true);return;}
                if !self.drafts.apply(&v,action=="more_drafts",false){self.say("Draft list was invalid. Refresh drafts.",true);return;}
                self.say(match action.as_str(){
                    "drafts_after_publish"=>if self.published{"Revision published. Feed and drafts refreshed."}else{"Revision unpublished. Feed and drafts refreshed."},
                    "drafts_after_save"=>"Draft saved. Current revision and draft list refreshed.",
                    _=>"Current draft list refreshed.",
                },false);
            },
            "read"=>{
                if val(&v,"church")!=self.church||!hex(val(&v,"id"),32)||val(&v,"status")!="Published"||!matches!(val(&v,"kind"),"Sermon"|"Devotional"|"Announcement")||schedule::entry_date(&v).is_err(){
                    self.article=None;self.reveal_article=false;self.say("Invalid or outdated published entry. Refresh the feed.",true);return;
                }
                self.article=Some(v);self.reveal_article=true;self.say("Published entry opened.",false);
            },
            "preview_invite"=>{self.invite_preview=Some(v);self.say("Review the church ID, role and expiry before deciding.",false);},
            "redeem"=>{self.invite.clear();self.invite_preview=None;self.memberships.clear();self.send(ctx,"church",json!({"action":"church","church":self.scope_input}));},
            "decline_invite"=>{self.invite.clear();self.invite_preview=None;self.say("Invitation declined.",false);},
            "issue"=>{self.issued=val(&v,"token").into();self.say("Invitation issued. Share the token privately with the intended local account.",false);},
            "revoke_member"|"revoke_invite"=>{self.issued.clear();self.say("Revoked.",false);},
            "draft"=>{
                self.draft_id=val(&v,"id").into();self.revision=v["revision"].as_u64();self.draft_dirty=false;self.draft_verified=false;
                self.say("Draft saved. Preview it before publication.",false);
                self.send(ctx,"preview_after_save",json!({"action":"preview_draft","church":self.church,"id":self.draft_id,"include_schedule":true}));
            },
            "preview_draft"|"preview_after_save"=>{
                self.draft_verified=false;let date=match schedule::entry_date(&v){Ok(date)=>date,Err(e)=>{self.say(e,true);return;}};
                if val(&v,"church")!=self.church||!hex(val(&v,"id"),32)||!matches!(val(&v,"status"),"Draft"|"Published")||!matches!(val(&v,"kind"),"Sermon"|"Devotional"|"Announcement")||v["revision"].as_u64().is_none_or(|n|n==0){self.say("Invalid publication revision. Refresh drafts.",true);return;}
                self.event_original=date;self.event_text=date.and_then(schedule::format_date).unwrap_or_default();
                self.draft_id=val(&v,"id").into();self.revision=v["revision"].as_u64();self.title=val(&v,"title").into();self.body=val(&v,"body").into();self.kind=val(&v,"kind").into();
                self.verse=val(&v["verse"],"address").into();self.edition=val(&v["verse"],"edition").into();self.published=val(&v,"status")=="Published";self.draft_dirty=false;self.draft_verified=true;
                if action=="preview_after_save"{self.load_drafts(ctx,"drafts_after_save");}
                else{self.reveal_editor=true;self.say("Current server revision loaded.",false);}
            },
            "edit"=>{
                self.revision=v["revision"].as_u64();self.draft_dirty=false;self.draft_verified=false;
                self.send(ctx,"preview_after_save",json!({"action":"preview_draft","church":self.church,"id":self.draft_id,"include_schedule":true}));
            },
            "publish"=>{
                match self.confirm_publication(&v) {
                    Some(body)=>self.send(ctx,"feed_after_publish",body),
                    None=>{self.draft_verified=false;self.say("Publication response was incomplete. Refresh the draft revision before trying again.",true);},
                }
            },
            _=>{}
        }
    }
    // Only the confirmed publish reply changes local publication status. Exactly one
    // authenticated feed read follows; it never repeats a write or retries a failed read.
    fn confirm_publication(&mut self,v:&Value)->Option<Value>{
        let old=self.revision?;let revision=v["revision"].as_u64().filter(|n|old.checked_add(1)==Some(*n))?;
        self.revision=Some(revision);self.published=!self.published;self.draft_dirty=false;
        Some(schedule::Feed::initial_request(&self.church))
    }
    fn apply_feed(&mut self,v:&Value)->bool{
        if let Err(e)=self.feed.apply(v){self.feed.clear();self.article=None;self.reveal_article=false;self.say(e,true);return false;}
        if self.article.as_ref().is_some_and(|a|!self.feed.contains_revision(a)){self.article=None;self.reveal_article=false;}
        true
    }
    fn field_id(hint:&str)->egui::Id{egui::Id::unique(("church-edit",hint))}
    fn field(ui:&mut egui::Ui,value:&mut String,hint:&str,max:usize,secret:bool)->bool{
        ui.add(egui::TextEdit::singleline(value).id(Self::field_id(hint)).hint_text(hint).char_limit(max).password(secret).desired_width(ui.available_width().min(420.))).changed()
    }
    fn status(&self,ui:&mut egui::Ui){
        // Stable, visible status above the scroll area. No insertion on dirty transition:
        // the form keeps its IDs and position while an async request runs.
        let width=ui.available_width();
        let height=if width<480.{66.}else{44.};
        ui.allocate_ui_with_layout(egui::vec2(width,height),egui::Layout::top_down(egui::Align::Min),|ui|{
            ui.set_min_height(height);
            ui.set_max_width(width);
            if self.pending.is_some(){
                ui.horizontal(|ui|{ui.spinner();ui.label(if self.is_hosted(){"Verifying hosted account…"}else{"Working with the local church service…"});});
            }else{
                let message=if self.notice.is_empty(){if self.connected.is_none(){"Not connected"}else if self.token.is_empty(){"Service selected • sign in to continue"}else{"Signed in"}}else{&self.notice};
                if self.error{ui.colored_label(ui.visuals().error_fg_color,message);}else{ui.label(message);}
                if self.draft_dirty{ui.weak("Unsaved draft. Save or discard before leaving this page.");}
                else if self.community.dirty(){ui.weak("Unsaved shared request. Share, save or discard before leaving this page.");}
            }
        });
    }
    fn action_anchor_target(row_top:f32,viewport_top:f32,anchor:f32)->Option<f32>{
        ((row_top-viewport_top-anchor).abs()>2.).then_some(row_top-anchor)
    }
    fn section(ui:&mut egui::Ui,label:&str){ui.add_space(10.);ui.heading(label);ui.separator();}
    fn section_jump(ui:&mut egui::Ui,label:&str,jump:Option<&str>,key:&str){
        ui.add_space(10.);
        let heading=ui.heading(label);
        if jump==Some(key){heading.scroll_to_me(Some(egui::Align::Min));}
        ui.separator();
    }
    pub fn panel(&mut self,ui:&mut egui::Ui){
        #[cfg(test)]
        if let Some(demo)=self.demo.as_mut(){
            let exit=egui::ScrollArea::vertical().id_salt("fictional-church-preview").auto_shrink([false,false]).show(ui,|ui|{let exit=demo.panel(ui);super::controller::scroll_page(ui);exit}).inner;
            if exit{self.demo=None;}return;
        }
        if !self.is_hosted(){self.poll(ui.ctx());}
        self.status(ui);
        egui::ScrollArea::vertical().id_salt("church-home").auto_shrink([false,false]).show(ui,|ui|{
            (|ui:&mut egui::Ui|{
            // Render the same tree during requests. Disabled widgets prevent duplicate
            // submits and preserve scroll extent, unlike replacing the page with a spinner.
            if self.pending.is_some(){ui.disable();}
            if self.is_hosted(){self.hosted_panel(ui);return;}
            ui.heading(egui::RichText::new("Church").size(28.));
            ui.label("Read church updates, join groups and share prayers with your congregation.");
            ui.weak("Optional workspace. Your private BibleDesk journal stays on this device.");
            let ctx=ui.ctx().clone();
            if self.connected.is_none(){
                crate::surface_card(ui).show(ui, |ui| {
                    ui.heading("Join your congregation");
                    ui.label("1. Get the approved server address and certificate from your church administrator.");
                    ui.label("2. Select the service, sign in, then preview and accept your invitation.");
                    ui.collapsing("Connect to my church", |ui| {
                ui.label("Select only a service your administrator confirmed. No automatic connection.");
                ui.label("Local review uses 127.0.0.1 only. Private HTTPS is explicit opt-in.");
                ui.label("Service port");Self::field(ui,&mut self.port,"45819",16,false);
                ui.small("Existing local HTTP review (loopback only)."); if ui.button("Use local service").clicked(){let endpoint=Endpoint::local(&self.port);self.select_endpoint(endpoint);}
                ui.separator();ui.strong("Secure local review (HTTPS)");
                ui.label("Choose the trusted CA certificate provided by your service operator. This trust is session-only. Do not select an unknown certificate. No system trust changes.");
                ui.label("Trusted local CA certificate PEM path");Self::field(ui,&mut self.ca_path,"C:\\path\\local-ca.pem",512,false);
                if ui.add_enabled(!self.ca_path.trim().is_empty(),egui::Button::new("Use secure local service")).clicked(){
                    let endpoint=Endpoint::secure(&self.port,&self.ca_path);self.select_endpoint(endpoint);
                }
                ui.separator();ui.strong("Private church service (HTTPS only)");
                ui.label("Use only a private network and exact address/CA approved by your church operator. A private IP does not prove network trust. This is not public hosting. No automatic connection or HTTP fallback.");
                ui.label("Approved private IPv4 address");Self::field(ui,&mut self.private_ip,"100.64.1.7",64,false);
                ui.small("Uses the service port and trusted CA PEM above. Confirm the server and network access policy before signing in.");
                if ui.add_enabled(!self.private_ip.is_empty()&&!self.ca_path.trim().is_empty(),egui::Button::new("Select private HTTPS endpoint")).clicked(){
                    let endpoint=Endpoint::private(&self.private_ip,&self.port,&self.ca_path);self.select_endpoint(endpoint);
                }
                    });
                });
                if self.connected.is_some(){return;}
                ui.add_space(8.);
                ui.heading("No church connected");
                ui.label("Join a real church with its invitation or connect to its approved service. Shared resources will appear after membership is verified. Personal reading stays available offline.");
                ui.separator();
                ui.label("A personal hosted BibleDesk account does not grant church membership.");
                self.hosted_choice(ui);
                return;
            }
            if self.token.is_empty(){
                let private=self.connected.as_ref().is_some_and(Endpoint::private_mode);Self::section(ui,if private{"Private server account"}else{"Local account"});
                if let Some(endpoint)=&self.connected{ui.label(endpoint.origin());ui.weak(if endpoint.secure_mode(){"Verifies the selected CA and exact IP before sending credentials. No HTTP fallback."}else{"Local HTTP review only."});}
                ui.strong("Step 2 of 3 • Sign in");
                ui.label(if private{"Use your existing account on the selected approved church server."}else{"Use a local review account. This is not a verified online identity."});
                ui.label("Username");Self::field(ui,&mut self.user,"Username",60,false);
                ui.label("Password");Self::field(ui,&mut self.password,"12–128 characters",128,true);
                ui.horizontal_wrapped(|ui|{
                    let valid=self.user.len()>=3 && self.password.len()>=12;
                    for (label,action) in [("Sign in","login"),(if private{"Register on selected server"}else{"Register local account"},"register")]{
                        if ui.add_enabled(valid,egui::Button::new(label)).clicked(){
                            let password=std::mem::take(&mut self.password);
                            self.send(&ctx,action,json!({"action":action,"username":self.user,"password":password}));
                        }
                    }
                    if ui.button("Disconnect").clicked(){self.disconnect_endpoint();}
                });return;
            }
            if let Some(endpoint)=&self.connected{ui.weak(endpoint.origin());}
            ui.horizontal_wrapped(|ui|{
                ui.label(format!("Signed in as {}",self.user));
                if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Sign out")).clicked(){self.send(&ctx,"logout",json!({"action":"logout"}));}
                if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Sign out all devices")).clicked(){self.confirm_signout_all=true;}
                if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Disconnect locally")).clicked()&&self.disconnect_endpoint(){self.say("Disconnected locally; server session expires separately.",false);}
            });
            if self.connected.is_none(){return;}
            if self.confirm_signout_all {
                if self.draft_dirty || self.community.dirty(){self.confirm_signout_all=false;}
                else{
                    ui.group(|ui|{
                        ui.label("End every active Church session for this account, including this device?");
                        ui.horizontal_wrapped(|ui|{
                            if ui.button("Confirm sign out all devices").clicked(){
                                self.confirm_signout_all=false;
                                self.send(&ctx,"logout_all",json!({"action":"logout_all"}));
                            }
                            if ui.button("Cancel").clicked(){self.confirm_signout_all=false;}
                        });
                    });
                }
            }
            if self.church.is_empty(){
                Self::section(ui,"Step 3 of 3 • Your churches");
                ui.label("Open an existing membership or join with an invitation below.");
                if ui.button("Refresh memberships").clicked(){self.discover(&ctx,"choose_churches");}
                if self.memberships.loaded && self.memberships.entries.is_empty(){ui.label("You have no current church memberships. Ask your church administrator for an invitation.");}
                if !self.memberships.loaded && self.pending.is_none(){ui.label("Refresh to find your authorized churches.");}
                for item in self.memberships.entries.clone(){
                    if ui.button(format!("{} · {}",val(&item,"name"),val(&item,"role"))).clicked(){self.choose(&ctx,val(&item,"id").into());}
                }
                if self.memberships.next.is_some() && ui.button("Load more churches").clicked(){self.discover(&ctx,"more_churches");}
                Self::section(ui,"Join by invitation");
                ui.label("Use the church ID and private token provided by your administrator. Preview before accepting.");
                ui.label("Invitation church ID");
                if Self::field(ui,&mut self.scope_input,"Church ID",32,false){self.invite_preview=None;}
                ui.label("Private invitation token");
                if Self::field(ui,&mut self.invite,"Invitation token",64,true){self.invite_preview=None;}
                if ui.add_enabled(hex(&self.scope_input,32)&&hex(&self.invite,64),egui::Button::new("Preview invitation")).clicked(){self.send(&ctx,"preview_invite",json!({"action":"preview_invite","church":self.scope_input,"token":self.invite}));}
                if let Some(p)=self.invite_preview.clone(){
                    ui.label(format!("Church: {}  ·  Role: {}",val(&p,"church"),val(&p,"role")));
                    ui.label(format!("Expires (UTC Unix seconds): {}",p["expires_at"]));
                    ui.horizontal_wrapped(|ui|{
                        if ui.button("Accept invitation").clicked(){self.send(&ctx,"redeem",json!({"action":"redeem","church":self.scope_input,"token":self.invite,"accepted":true}));}
                        if ui.button("Decline invitation").clicked(){self.send(&ctx,"decline_invite",json!({"action":"decline_invite","church":self.scope_input,"token":self.invite}));}
                    });
                }
                return;
            }
            Self::section(ui,&self.name);
            ui.horizontal_wrapped(|ui|{
                ui.strong(format!("Membership: {}",self.role));
                ui.weak("Current church only");
            });
            let mut jump=None;
            ui.horizontal_wrapped(|ui|{
                ui.label("Go to:");
                if ui.button("Updates").clicked(){jump=Some("updates");}
                if ui.button("Groups & prayers").clicked(){jump=Some("community");}
                if matches!(self.role.as_str(),"Owner"|"Admin")&&ui.button("Invitations").clicked(){jump=Some("invitations");}
                if self.may_publish()&&ui.button("Publishing").clicked(){jump=Some("publishing");}
            });
            ui.horizontal_wrapped(|ui|{
                if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Refresh membership and feed")).clicked(){self.scope_input=self.church.clone();self.send(&ctx,"church",json!({"action":"church","church":self.church}));}
                if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Change church or join another")).clicked(){self.clear_scope();self.scope_input.clear();self.discover(&ctx,"choose_churches");}
            });
            if self.church.is_empty(){return;}
            Self::section_jump(ui,"Published updates",jump,"updates");
            if self.feed.is_empty(){ui.label(if self.feed.loaded(){"No published updates yet."}else{"Refresh membership and feed using the matching Church v33 or newer service."});}
            if let Some(as_of)=self.feed.as_of_text(){ui.weak(format!("Event times in UTC | as of {as_of}"));}
            for category in schedule::Category::ALL{
                let rows=self.feed.entries(category).to_vec();
                if rows.is_empty(){continue;}
                ui.add_space(6.);ui.strong(category.title());
                for item in rows{
                    let title=if category==schedule::Category::Other{format!("{} | {}",val(&item,"kind"),val(&item,"title"))}else{val(&item,"title").to_owned()};
                    if ui.button(title).clicked(){self.send(&ctx,"read",json!({"action":"read","church":self.church,"id":val(&item,"id"),"include_schedule":true}));}
                    if let Some(date)=schedule::label(&item){ui.weak(date);}
                }
                if self.feed.has_more(category)&&ui.button(format!("More {}",category.title().to_lowercase())).clicked(){
                    if let Some(body)=self.feed.more_request(&self.church,category){self.send(&ctx,&format!("feed_more:{}",category.key()),body);}
                }
            }
            if let Some(a)=self.article.clone(){
                crate::surface_card(ui).show(ui, |ui|{
                    presentation::metadata(ui,val(&a,"kind"));let detail=presentation::title(ui,val(&a,"title"));if self.reveal_article{detail.scroll_to_me(Some(egui::Align::Min));self.reveal_article=false;}if let Some(date)=schedule::label(&a){presentation::metadata(ui,&date);}ui.add_space(8.);presentation::body(ui,val(&a,"body"));
                    body_links::panel(ui,val(&a,"body"),false);
                    let verse=&a["verse"];if !verse.is_null(){
                        ui.add_space(8.);presentation::scripture(ui,val(verse,"edition"),val(verse,"address"),val(verse,"text"));
                        if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Open exact passage in reader")).clicked(){self.jump=Some((val(verse,"edition").into(),val(verse,"address").into()));}
                    }
                    if self.may_publish() && ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Open in publisher workspace")).clicked(){
                        self.send(&ctx,"preview_draft",json!({"action":"preview_draft","church":self.church,"id":val(&a,"id"),"include_schedule":true}));
                    }
                    if ui.button("Close article").clicked(){self.article=None;self.reveal_article=false;}
                });
            }
            Self::section_jump(ui,"Groups and shared prayers",jump,"community");
            ui.weak("Join current groups or share a prayer with its intended audience.");
            if let Some((a,b))=self.community.panel(ui,&self.church,&self.role,self.draft_dirty){self.send(&ctx,a,b);}
            if matches!(self.role.as_str(),"Owner"|"Admin"){
                Self::section_jump(ui,"Manage invitations",jump,"invitations");
                ui.label("Recipient’s existing local username");Self::field(ui,&mut self.recipient,"Local username",60,false);
                if self.invite_role.is_empty()||self.role=="Admin"{self.invite_role="Member".into();}
                egui::ComboBox::from_id_salt("invite-role").selected_text(&self.invite_role).show_ui(ui,|ui|{
                    for r in ["Member","Publisher","Admin"]{if self.role=="Owner"||r=="Member"{ui.selectable_value(&mut self.invite_role,r.into(),r);}}
                });
                if ui.add_enabled(self.recipient.len()>=3,egui::Button::new("Issue invitation (24 hours)")).clicked(){self.send(&ctx,"issue",json!({"action":"issue","church":self.church,"recipient":self.recipient,"role":self.invite_role,"ttl":86400}));}
                if !self.issued.is_empty(){ui.label("Invitation church ID (share with the intended recipient)");ui.label(&self.church);ui.label("Private token (copy only for the selected recipient)");ui.label(&self.issued);if ui.button("Hide token").clicked(){self.issued.clear();}}
            }
            if self.may_publish(){
                let publication_enabled=!self.community.dirty();
                ui.add_enabled_ui(publication_enabled,|ui|{
                Self::section_jump(ui,"Publisher workspace",jump,"publishing");
                ui.label("Drafts are private until you explicitly publish a saved revision. Sermon dates are event times, not automatic publish times.");
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(!self.draft_dirty,egui::Button::new("New draft")).clicked(){self.clear_draft();}
                    if ui.add_enabled(!self.draft_dirty,egui::Button::new("Refresh drafts")).clicked(){self.load_drafts(&ctx,"drafts");}
                });
                if self.drafts.loaded && self.drafts.entries.is_empty(){ui.label("No unpublished drafts.");}
                if !self.drafts.loaded && self.pending.is_none(){ui.label("Refresh to load authorized drafts.");}
                for item in self.drafts.entries.clone(){
                    if ui.add_enabled(!self.draft_dirty,egui::Button::new(format!("{} · {} · rev {}",val(&item,"kind"),val(&item,"title"),item["revision"]))).clicked(){
                        self.send(&ctx,"preview_draft",json!({"action":"preview_draft","church":self.church,"id":val(&item,"id"),"include_schedule":true}));
                    }
                    if let Some(date)=schedule::label(&item){ui.weak(date);}
                }
                if self.drafts.next.is_some() && ui.add_enabled(!self.draft_dirty,egui::Button::new("Load more drafts")).clicked(){self.load_drafts(&ctx,"more_drafts");}
                let editor=ui.heading(if self.revision.is_some(){"Current publication editor"}else{"New draft editor"});
                if self.reveal_editor{editor.scroll_to_me(Some(egui::Align::Min));self.reveal_editor=false;}
                if self.kind.is_empty(){self.clear_draft();}
                if self.revision.is_none(){
                    egui::ComboBox::from_id_salt("content-kind").selected_text(&self.kind).show_ui(ui,|ui|{for k in ["Announcement","Devotional","Sermon"]{if ui.selectable_value(&mut self.kind,k.into(),k).changed(){self.draft_dirty=true;if self.kind!="Sermon"{self.event_text.clear();}}}});
                    ui.label("Optional exact Scripture reference (ASV or WEB)");
                    ui.horizontal_wrapped(|ui|{for e in ["ASV","WEB"]{if ui.selectable_value(&mut self.edition,e.into(),e).changed(){self.draft_dirty=true;}}});
                    self.draft_dirty|=Self::field(ui,&mut self.verse,"John 3:16",100,false);
                }else{
                    ui.label(format!("{} · Revision {} · {}",self.kind,self.revision.unwrap_or(0),if self.published{"Published"}else{"Draft"}));
                    if !self.verse.is_empty(){ui.label(format!("Scripture: {} {}",self.edition,self.verse));}
                }
                if self.published{ui.weak("Unpublish this revision before editing its content or event date.");}
                ui.add_enabled_ui(!self.published,|ui|{
                    ui.label("Title");self.draft_dirty|=Self::field(ui,&mut self.title,"Title",150,false);
                    if self.kind=="Sermon"{
                        ui.label("Sermon date and time (UTC, optional)");
                        self.draft_dirty|=Self::field(ui,&mut self.event_text,"2027-01-15 14:00 UTC",24,false);
                        ui.weak("Enter YYYY-MM-DD HH:MM UTC (optional :SS). Leave blank for an undated sermon. This never publishes automatically.");
                    }
                    ui.label("Content");
                    if self.revision.is_none() && self.body.is_empty() {
                        if let Some(outline)=presentation::section_outline(&self.kind){
                            ui.weak("Optional outline: add your own words. Section headings start with ##.");
                            if ui.button(format!("Insert {} outline",self.kind.to_lowercase())).clicked(){self.body=outline.into();self.draft_dirty=true;}
                        }
                    }
                    self.draft_dirty|=ui.add(egui::TextEdit::multiline(&mut self.body).id(Self::field_id("draft-body")).desired_rows(6).desired_width(ui.available_width()).char_limit(12000)).changed();
                });
                let event=if self.kind=="Sermon"{schedule::parse_date(&self.event_text)}else{Ok(None)};
                if let Err(e)=event{ui.colored_label(ui.visuals().error_fg_color,e);}
                let valid=!self.published&&(self.revision.is_none()||self.draft_verified)&&!self.title.trim().is_empty()&&!self.body.trim().is_empty()&&event.is_ok()&&(self.revision.is_some()||!presentation::template_only(&self.kind,&self.body));
                if self.revision.is_none() && !self.body.trim().is_empty() && presentation::template_only(&self.kind,&self.body){ui.weak("Add your own words before saving the outline.");}
                let was_pending=self.pending.is_some();
                let row=ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(valid&&self.draft_dirty,egui::Button::new("Save draft")).clicked(){
                        if let Some(revision)=self.revision{
                            let mut b=json!({"action":"edit","church":self.church,"id":self.draft_id,"revision":revision,"title":self.title,"body":self.body});
                            match schedule::edit_change(&self.kind,&self.event_text,self.event_original){Ok(Some(change))=>{b["schedule"]=change;self.send(&ctx,"edit",b);},Ok(None)=>self.send(&ctx,"edit",b),Err(e)=>self.say(e,true)}
                        }else{let mut b=json!({"action":"draft","church":self.church,"kind":self.kind,"title":self.title,"body":self.body});if !self.verse.trim().is_empty(){b["verse"]=json!(self.verse);b["edition"]=json!(self.edition);}if self.kind=="Sermon"{b["scheduled_at"]=json!(event.ok().flatten());}self.send(&ctx,"draft",b);}
                    }
                    if let Some(revision)=self.revision{
                        if !self.draft_verified{ui.weak("Refresh the server revision before editing or publishing.");}
                        if ui.add_enabled(!self.draft_dirty&&self.draft_verified,egui::Button::new(if self.published{"Unpublish revision"}else{"Publish revision"})).clicked(){self.send(&ctx,"publish",json!({"action":"publish","church":self.church,"id":self.draft_id,"revision":revision,"published":!self.published}));}
                        if ui.add_enabled(!self.draft_dirty,egui::Button::new("Refresh draft revision")).clicked(){self.send(&ctx,"preview_draft",json!({"action":"preview_draft","church":self.church,"id":self.draft_id,"include_schedule":true}));}
                    }
                    if ui.button(if self.draft_dirty{"Discard unsaved changes"}else{"Close draft"}).clicked(){self.clear_draft();}
                }).response.rect;
                let viewport_top=ui.clip_rect().top();
                if !was_pending && self.pending.as_ref().is_some_and(|(action,_)|matches!(action.as_str(),"draft"|"edit"|"publish")){
                    self.action_anchor=Some(row.top()-viewport_top);
                }
                if self.pending.is_none(){
                    if let Some(anchor)=self.action_anchor.take(){
                        if let Some(top)=Self::action_anchor_target(row.top(),viewport_top,anchor){
                            ui.scroll_to_rect_animation(egui::Rect::from_min_size(egui::pos2(row.left(),top),egui::vec2(1.,1.)),Some(egui::Align::Min),egui::style::ScrollAnimation::none());
                        }
                    }
                }
                });
            }
            })(ui);
            super::controller::scroll_page(ui);
        });
    }
}

#[test]
fn fictional_church_preview_never_creates_or_uses_auth(){
    let mut church=Church::default();church.open();assert!(church.begin_demo());assert!(church.token.is_empty()&&church.connected.is_none()&&church.church.is_empty()&&church.role.is_empty());
    let ctx=egui::Context::default();let frame=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,720.))),..Default::default()},|ui|church.panel(ui));
    let labels=frame.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>().join(" ");assert!(labels.contains("Fictional Church preview")&&labels.contains("DEMO ONLY")&&labels.contains("no account"));frame.drop_without_applying_deltas();
    // Even a mistakenly supplied connection cannot cause a demo send.
    church.connected=Some(Endpoint::LocalHttp(1));church.send(&ctx,"login",json!({"action":"login"}));assert!(church.pending.is_none()&&church.token.is_empty());church.demo=None;assert!(!church.begin_demo());
    church.connected=None;church.token="fictional-test-sentinel".into();assert!(!church.begin_demo());
}

#[test]
fn church_protocol_parser_guards(){
    let response=b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
    assert_eq!(parse_response(response).unwrap()["ok"],true);
    assert!(parse_response(b"HTTP/1.1 302 Found\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}").is_err());
    assert!(parse_response(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 3\r\n\r\n{}").is_err());
    assert!(request(45819,"not-valid",&json!({})).is_err());
}
#[cfg(test)]
fn schedule_test_feed(with_entry:bool)->Value{
    let empty=json!({"entries":[],"next_offset":null});
    let upcoming=if with_entry{json!({"entries":[{"id":"11111111111111111111111111111111","kind":"Sermon","title":"Synthetic","revision":2,"scheduled_at":1798763400i64}],"next_offset":null})}else{empty.clone()};
    json!({"as_of_utc":1798763400i64,"sections":{"Upcoming":upcoming,"Past":empty,"Unscheduled":empty,"Other":empty}})
}
#[test]
fn church_scope_guard(){
    let mut c=Church::default();c.open();c.token="secret".into();c.church="tenant".into();c.title="draft".into();c.draft_dirty=true;c.event_text="2027-01-01 00:30 UTC".into();c.event_original=Some(1798763400);c.draft_verified=true;assert!(c.feed.apply(&schedule_test_feed(true)).is_ok());
    assert!(c.dirty());c.clear_auth();assert!(c.token.is_empty()&&c.church.is_empty()&&c.title.is_empty()&&c.event_text.is_empty()&&c.event_original.is_none()&&!c.draft_verified&&c.feed.is_empty()&&!c.dirty());
}
#[test]
fn church_exact_service_adapter(){
    use std::{process::{Child,Command,Stdio},net::TcpListener,path::PathBuf};
    struct Stop(Child);
    impl Drop for Stop{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
    let Some(exe)=std::env::var_os("BIBLEDESK_CHURCH_TEST_EXE") else{return;};
    let root=PathBuf::from(std::env::var_os("BIBLEDESK_CHURCH_TEST_ROOT").expect("dedicated scratch path"));
    let db=root.join("native-adapter.sqlite");
    assert!(!db.exists(),"fresh synthetic database required");
    let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();
    let port=listener.local_addr().unwrap().port();drop(listener);
    let proc=Command::new(&exe).args(["serve",db.to_str().unwrap(),&port.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let service=Stop(proc);
    let mut ready=false;
    for _ in 0..100 {if TcpStream::connect((Ipv4Addr::LOCALHOST,port)).is_ok(){ready=true;break;}std::thread::sleep(Duration::from_millis(100));}
    assert!(ready,"local synthetic service startup");
    let password="synthetic-review-only-2026";
    let call=|token:&str,v:Value|request(port,token,&v);
    let reg=call("",json!({"action":"register","username":"native_owner_test","password":password})).unwrap();
    assert_eq!(reg["registered"],true);
    let owner=call("",json!({"action":"login","username":"native_owner_test","password":password})).unwrap();
    let owner=val(&owner,"token");assert!(hex(owner,64));
    let made=Command::new(&exe).args(["bootstrap",db.to_str().unwrap(),"native_owner_test","Synthetic Native Church"]).stderr(Stdio::null()).output().unwrap();
    assert!(made.status.success(),"local operator bootstrap");
    let out=String::from_utf8_lossy(&made.stdout);
    let church=out.split_whitespace().last().unwrap();assert!(hex(church,32));
    assert_eq!(call(owner,json!({"action":"church","church":church})).unwrap()["role"],"Owner");
    let draft=call(owner,json!({"action":"draft","church":church,"kind":"Devotional","title":"Synthetic study","body":"Synthetic text","edition":"ASV","verse":"John 3:16"})).unwrap();
    let id=val(&draft,"id");let revision=draft["revision"].as_u64().unwrap();
    let p=call(owner,json!({"action":"preview_draft","church":church,"id":id})).unwrap();
    assert_eq!(p["verse"]["address"],"John 3:16");
    assert_eq!(p["status"],"Draft");
    assert!(call(owner,json!({"action":"feed","church":church})).unwrap()["entries"].as_array().unwrap().is_empty());
    call(owner,json!({"action":"publish","church":church,"id":id,"revision":revision,"published":true})).unwrap();
    assert_eq!(call(owner,json!({"action":"read","church":church,"id":id})).unwrap()["status"],"Published");
    call("",json!({"action":"register","username":"native_member_test","password":password})).unwrap();
    let member=call("",json!({"action":"login","username":"native_member_test","password":password})).unwrap();
    let member=val(&member,"token");
    assert!(call(member,json!({"action":"feed","church":church})).is_err());
    let invite=call(owner,json!({"action":"issue","church":church,"recipient":"native_member_test","role":"Member","ttl":3600})).unwrap();
    let inv=val(&invite,"token");
    assert_eq!(call(member,json!({"action":"preview_invite","church":church,"token":inv})).unwrap()["role"],"Member");
    call(member,json!({"action":"redeem","church":church,"token":inv,"accepted":true})).unwrap();
    assert_eq!(call(member,json!({"action":"feed","church":church})).unwrap()["entries"][0]["id"],id);
    assert!(call(member,json!({"action":"draft","church":church,"kind":"Announcement","title":"Denied","body":"Synthetic"})).is_err());
    call(owner,json!({"action":"revoke_member","church":church,"recipient":"native_member_test"})).unwrap();
    assert!(call(member,json!({"action":"feed","church":church})).is_err());
    assert_eq!(call(owner,json!({"action":"logout"})).unwrap()["signed_out"],true);
    assert!(call(owner,json!({"action":"feed","church":church})).is_err());
    drop(service);
}


#[test]
fn church_v29_publish_confirms_once_and_refreshes_authorized_scope(){
    let mut c=Church::default();c.church="same-church".into();c.draft_id="entry".into();c.title="Kept draft".into();c.body="Kept text".into();c.revision=Some(1);c.draft_dirty=false;
    // Malformed completion does not toggle status or mutate revision.
    assert!(c.confirm_publication(&json!({})).is_none());assert!(!c.published);assert_eq!(c.revision,Some(1));
    let follow=c.confirm_publication(&json!({"revision":2})).unwrap();
    assert_eq!(follow,schedule::Feed::initial_request("same-church"));assert!(c.published);assert_eq!(c.revision,Some(2));
    assert_eq!(c.title,"Kept draft");assert_eq!(c.body,"Kept text");
    c.article=Some(json!({"id":"11111111111111111111111111111111","body":"Published","revision":2}));
    assert!(c.apply_feed(&schedule_test_feed(true)));assert!(c.article.is_some());assert_eq!(c.feed.entries(schedule::Category::Upcoming).len(),1);
    let follow=c.confirm_publication(&json!({"revision":3})).unwrap();
    assert_eq!(follow["action"],"scheduled_feed");assert!(!c.published);
    assert!(c.apply_feed(&schedule_test_feed(false)));assert!(c.feed.is_empty()&&c.article.is_none());
}
#[test]
fn church_v29_stable_field_ids_and_anchor_math(){
    let first=Church::field_id("Title");
    let mut c=Church::default();c.draft_dirty=true;
    assert_eq!(first,Church::field_id("Title"));assert_ne!(first,Church::field_id("draft-body"));
    assert_eq!(Church::action_anchor_target(400.,200.,200.),None);
    assert_eq!(Church::action_anchor_target(440.,200.,200.),Some(240.));
    assert_eq!(Church::action_anchor_target(340.,200.,200.),Some(140.));
    c.action_anchor=Some(90.);c.clear_scope();assert!(c.action_anchor.is_none());
}
#[test]
fn church_discovery_rejects_duplicate_ids_cursor_cycles_and_unbounded_pages(){
    let row=|id:u64,role:&str|json!({"id":format!("{id:032x}"),"name":"Fictional church","role":role});
    let cursor=|id:u64|json!(format!("{id:032x}"));
    let mut page=DiscoveryPage::default();
    // A contradictory same-ID role must not silently preserve the first row.
    assert!(!page.apply(&json!({"entries":[row(1,"Owner"),row(1,"Member")],"next_after":null}),false,true));
    assert!(page.entries.is_empty()&&!page.loaded&&page.next.is_none());
    assert!(page.apply(&json!({"entries":[row(1,"Member")],"next_after":cursor(1)}),false,true));
    assert!(!page.apply(&json!({"entries":[row(1,"Owner")],"next_after":null}),true,true));
    assert!(page.entries.is_empty()&&!page.loaded&&page.next.is_none());
    assert!(page.apply(&json!({"entries":[row(1,"Member")],"next_after":cursor(1)}),false,true));
    assert!(page.apply(&json!({"entries":[row(2,"Publisher")],"next_after":cursor(2)}),true,true));
    assert!(!page.apply(&json!({"entries":[row(3,"Member")],"next_after":cursor(1)}),true,true));
    assert!(page.entries.is_empty()&&!page.loaded&&page.next.is_none());
    assert!(!page.apply(&json!({"entries":[row(9,"Member")],"next_after":null}),true,true));
    assert!(!page.apply(&json!({"entries":[],"next_after":cursor(3)}),false,true));
    assert!(page.apply(&json!({"entries":[row(1,"Member")],"next_after":cursor(1)}),false,true));
    assert!(page.apply(&json!({"entries":[],"next_after":null}),true,true));
    assert_eq!(page.sole().as_deref(),Some("00000000000000000000000000000001"));
    // Limit accumulated state, even when every page individually validates.
    for j in 0..10u64{
        let entries:Vec<_>=(0..100).map(|k|row(j*100+k,"Member")).collect();
        assert!(page.apply(&json!({"entries":entries,"next_after":cursor(10000+j)}),j>0,true));
    }
    assert_eq!(page.entries.len(),1000);
    assert!(!page.apply(&json!({"entries":[row(1000,"Member")],"next_after":null}),true,true));
    assert!(page.entries.is_empty()&&!page.loaded&&page.next.is_none());
    // A changing cursor with unique tiny pages cannot grow the cursor history without bound.
    for j in 0..64u64{
        assert!(page.apply(&json!({"entries":[row(j,"Member")],"next_after":cursor(10000+j)}),j>0,true));
    }
    assert!(!page.apply(&json!({"entries":[row(64,"Member")],"next_after":cursor(10064)}),true,true));
    assert!(page.entries.is_empty()&&page.cursor_history.is_empty()&&!page.loaded);
    let lower=json!({"id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","name":"A","role":"Member"});
    let upper=json!({"id":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA","name":"A","role":"Owner"});
    assert!(!page.apply(&json!({"entries":[lower,upper],"next_after":null}),false,true));
    // Same defensive rule applies to drafts, not merely membership rows.
    let a=json!({"id":format!("{:032x}",1),"title":"A","kind":"Sermon","revision":1});
    let b=json!({"id":format!("{:032x}",1),"title":"B","kind":"Sermon","revision":2});
    assert!(!page.apply(&json!({"entries":[a,b],"next_after":null}),false,false));
}

#[test]
fn church_v30_discovery_page_validation_and_scope(){
    let id1="11111111111111111111111111111111";
    let id2="22222222222222222222222222222222";
    let mut c=Church::default();
    assert!(c.memberships.apply(&json!({"entries":[],"next_after":null}),false,true));assert!(c.memberships.sole().is_none());
    assert!(c.memberships.apply(&json!({"entries":[{"id":id1,"name":"One","role":"Member"}],"next_after":null}),false,true));assert_eq!(c.memberships.sole().as_deref(),Some(id1));
    assert!(c.memberships.apply(&json!({"entries":[{"id":id1,"name":"One","role":"Member"}],"next_after":id1}),false,true));assert!(c.memberships.sole().is_none());
    assert!(c.memberships.apply(&json!({"entries":[{"id":id2,"name":"Two","role":"Publisher"}],"next_after":null}),true,true));assert_eq!(c.memberships.entries.len(),2);assert!(c.memberships.sole().is_none());
    c.role="Member".into();assert!(!c.may_publish());c.role="Publisher".into();assert!(c.may_publish());
    assert!(c.drafts.apply(&json!({"entries":[{"id":id1,"kind":"Sermon","title":"Draft","revision":1}],"next_after":null}),false,false));
    c.clear_scope();assert!(c.drafts.entries.is_empty()&&c.memberships.entries.len()==2);
    c.clear_auth();assert!(c.memberships.entries.is_empty());
    assert!(!c.memberships.apply(&json!({"entries":[{"id":id1,"name":"One","role":"Unknown"}],"next_after":null}),false,true));
    assert!(!c.drafts.apply(&json!({"entries":[{"id":"bad","kind":"Sermon","title":"Draft","revision":1}],"next_after":null}),false,false));
}
#[test]
fn church_v30_exact_v29_discovery_adapter(){
    use std::{process::{Child,Command,Stdio},net::TcpListener,path::PathBuf};
    struct Stop(Child);
    impl Drop for Stop{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
    let exe=std::env::var_os("BIBLEDESK_V29_TEST_EXE").expect("exact v29 service test executable");
    let root=PathBuf::from(std::env::var_os("BIBLEDESK_V29_TEST_ROOT").expect("dedicated scratch path"));
    let db=root.join("native-discovery.sqlite");assert!(!db.exists(),"fresh synthetic database required");
    let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();
    let port=listener.local_addr().unwrap().port();drop(listener);
    let proc=Command::new(&exe).args(["serve",db.to_str().unwrap(),&port.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let service=Stop(proc);
    let mut ready=false;
    for _ in 0..100 {if TcpStream::connect((Ipv4Addr::LOCALHOST,port)).is_ok(){ready=true;break;}std::thread::sleep(Duration::from_millis(100));}
    assert!(ready,"local synthetic service startup");
    let call=|token:&str,v:Value|request(port,token,&v);
    let account=|user:&str|{
        let password="synthetic-discovery-test-only";
        call("",json!({"action":"register","username":user,"password":password})).unwrap();
        let session=call("",json!({"action":"login","username":user,"password":password})).unwrap();
        val(&session,"token").to_owned()
    };
    let owner=account("native_discovery_owner");
    let publisher=account("native_discovery_publisher");
    let member=account("native_discovery_member");
    let mut page=DiscoveryPage::default();
    assert!(page.apply(&call(&owner,json!({"action":"my_churches"})).unwrap(),false,true));assert!(page.entries.is_empty());
    let bootstrap=|name:&str|{
        let made=Command::new(&exe).args(["bootstrap",db.to_str().unwrap(),"native_discovery_owner",name]).stderr(Stdio::null()).output().unwrap();
        assert!(made.status.success(),"operator bootstrap");
        String::from_utf8_lossy(&made.stdout).split_whitespace().last().unwrap().to_owned()
    };
    let c1=bootstrap("Synthetic One");
    assert!(page.apply(&call(&owner,json!({"action":"my_churches"})).unwrap(),false,true));assert_eq!(page.sole().as_deref(),Some(c1.as_str()));
    let c2=bootstrap("Synthetic Two");
    assert!(page.apply(&call(&owner,json!({"action":"my_churches"})).unwrap(),false,true));assert_eq!(page.entries.len(),2);assert!(page.sole().is_none());
    let join=|who:&str,token:&str,role:&str|{
        let i=call(&owner,json!({"action":"issue","church":c1,"recipient":who,"role":role,"ttl":3600})).unwrap();
        call(token,json!({"action":"redeem","church":c1,"token":val(&i,"token"),"accepted":true})).unwrap();
    };
    join("native_discovery_publisher",&publisher,"Publisher");join("native_discovery_member",&member,"Member");
    assert!(page.apply(&call(&publisher,json!({"action":"my_churches"})).unwrap(),false,true));assert_eq!(page.sole().as_deref(),Some(c1.as_str()));
    let draft=|church:&str,title:&str|call(&owner,json!({"action":"draft","church":church,"kind":"Announcement","title":title,"body":"Synthetic content"})).unwrap();
    let d1=draft(&c1,"Private draft one");let _d2=draft(&c2,"Private draft two");
    let id=val(&d1,"id");
    let own=call(&publisher,json!({"action":"drafts","church":c1})).unwrap();
    assert!(page.apply(&own,false,false));assert_eq!(page.entries.len(),1);assert_eq!(val(&page.entries[0],"id"),id);
    assert!(call(&publisher,json!({"action":"drafts","church":c2})).is_err());
    assert!(call(&member,json!({"action":"drafts","church":c1})).is_err());
    let revid=d1["revision"].as_u64().unwrap();
    let published=call(&publisher,json!({"action":"publish","church":c1,"id":id,"revision":revid,"published":true})).unwrap();
    assert!(page.apply(&call(&publisher,json!({"action":"drafts","church":c1})).unwrap(),false,false));assert!(page.entries.is_empty());
    call(&publisher,json!({"action":"publish","church":c1,"id":id,"revision":published["revision"],"published":false})).unwrap();
    assert!(page.apply(&call(&publisher,json!({"action":"drafts","church":c1})).unwrap(),false,false));assert_eq!(val(&page.entries[0],"id"),id);
    call(&owner,json!({"action":"revoke_member","church":c1,"recipient":"native_discovery_publisher"})).unwrap();
    assert!(page.apply(&call(&publisher,json!({"action":"my_churches"})).unwrap(),false,true));assert!(page.entries.is_empty());
    assert!(call(&publisher,json!({"action":"drafts","church":c1})).is_err());
    drop(service);
}


#[test]
fn church_v34_exact_v33_schedule_adapter(){
    use std::{process::{Child,Command,Stdio},net::TcpListener,path::PathBuf};
    struct Stop(Child);
    impl Drop for Stop {fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
    let exe=std::env::var_os("BIBLEDESK_V33_TEST_EXE").expect("exact v33 Church service executable");
    let root=PathBuf::from(std::env::var_os("BIBLEDESK_CHURCH_TEST_ROOT").expect("dedicated disposable fixture directory"));
    let db=root.join("native-schedule-v34.sqlite");assert!(!db.exists());
    let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();let port=listener.local_addr().unwrap().port();drop(listener);
    let service=Stop(Command::new(&exe).args(["serve",db.to_str().unwrap(),&port.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    let mut ready=false;for _ in 0..100{if TcpStream::connect((Ipv4Addr::LOCALHOST,port)).is_ok(){ready=true;break;}std::thread::sleep(Duration::from_millis(100));}assert!(ready);
    let call=|token:&str,v:Value|request(port,token,&v);
    for u in ["native_schedule_owner","native_schedule_member"]{assert_eq!(call("",json!({"action":"register","username":u,"password":"synthetic-schedule-review-2026"})).unwrap()["registered"],true);}
    let login=|u:&str|call("",json!({"action":"login","username":u,"password":"synthetic-schedule-review-2026"})).unwrap()["token"].as_str().unwrap().to_owned();
    let owner=login("native_schedule_owner");let member=login("native_schedule_member");
    let made=Command::new(&exe).args(["bootstrap",db.to_str().unwrap(),"native_schedule_owner","Native schedule fixture"]).stderr(Stdio::null()).output().unwrap();assert!(made.status.success());
    let output=String::from_utf8(made.stdout).unwrap();let church=output.split_whitespace().last().unwrap();assert!(hex(church,32));
    let inv=call(&owner,json!({"action":"issue","church":church,"recipient":"native_schedule_member","role":"Member","ttl":3600})).unwrap();
    call(&member,json!({"action":"redeem","church":church,"token":inv["token"],"accepted":true})).unwrap();
    let at=now() as i64+7200;let exact=schedule::format_date(at).unwrap();assert_eq!(schedule::parse_date(&exact),Ok(Some(at)));
    let draft=call(&owner,json!({"action":"draft","church":church,"kind":"Sermon","title":"Future synthetic sermon","body":"Fictional text","scheduled_at":at})).unwrap();
    let id=val(&draft,"id");let mut grouped=schedule::Feed::default();
    assert!(grouped.apply(&call(&member,schedule::Feed::initial_request(church)).unwrap()).is_ok());assert!(grouped.is_empty());
    let original=call(&owner,json!({"action":"preview_draft","church":church,"id":id,"include_schedule":true})).unwrap();
    assert_eq!(schedule::entry_date(&original),Ok(Some(at)));
    assert_eq!(call(&owner,json!({"action":"publish","church":church,"id":id,"revision":1,"published":true})).unwrap()["revision"],2);
    let past=call(&owner,json!({"action":"draft","church":church,"kind":"Sermon","title":"Past synthetic sermon","body":"Fictional text","scheduled_at":now() as i64-3600})).unwrap();
    call(&owner,json!({"action":"publish","church":church,"id":past["id"],"revision":1,"published":true})).unwrap();
    assert!(grouped.apply(&call(&member,schedule::Feed::initial_request(church)).unwrap()).is_ok());
    assert_eq!(val(&grouped.entries(schedule::Category::Upcoming)[0],"id"),id);assert_eq!(val(&grouped.entries(schedule::Category::Past)[0],"id"),val(&past,"id"));
    let article=call(&member,json!({"action":"read","church":church,"id":id,"include_schedule":true})).unwrap();assert_eq!(schedule::label(&article).as_deref(),Some(exact.as_str()));
    assert!(call(&member,json!({"action":"edit","church":church,"id":id,"revision":2,"title":"Not authorized","body":"Synthetic","schedule":{"mode":"clear"}})).is_err());
    let revision=call(&owner,json!({"action":"publish","church":church,"id":id,"revision":2,"published":false})).unwrap()["revision"].as_u64().unwrap();
    let mut edit=json!({"action":"edit","church":church,"id":id,"revision":revision,"title":"Edited synthetic","body":"Text"});
    if let Some(change)=schedule::edit_change("Sermon",&exact,Some(at)).unwrap(){edit["schedule"]=change;}assert!(edit.get("schedule").is_none());
    let revision=call(&owner,edit).unwrap()["revision"].as_u64().unwrap();
    assert_eq!(schedule::entry_date(&call(&owner,json!({"action":"preview_draft","church":church,"id":id,"include_schedule":true})).unwrap()),Ok(Some(at)));
    let change=schedule::edit_change("Sermon","",Some(at)).unwrap().unwrap();
    let revision=call(&owner,json!({"action":"edit","church":church,"id":id,"revision":revision,"title":"Undated synthetic","body":"Text","schedule":change})).unwrap()["revision"].as_u64().unwrap();
    call(&owner,json!({"action":"publish","church":church,"id":id,"revision":revision,"published":true})).unwrap();
    assert!(grouped.apply(&call(&member,schedule::Feed::initial_request(church)).unwrap()).is_ok());
    assert_eq!(val(&grouped.entries(schedule::Category::Unscheduled)[0],"id"),id);assert!(grouped.entries(schedule::Category::Upcoming).is_empty());
    drop(service);std::fs::remove_file(db).unwrap();
}


#[test]
fn church_v34_ui_punctuation_is_clean(){
    let source=include_str!("church_client.rs").split("\n#[test]\nfn church_v34_ui_punctuation_is_clean").next().unwrap();
    for bad in ["\u{00c2}\u{00b7}","\u{00e2}\u{20ac}","\u{fffd}"]{
        assert!(!source.contains(bad),"invalid UI encoding");
    }
    assert!(source.contains("Event times in UTC | as of"));
    assert!(source.contains("Sermon date and time (UTC, optional)"));
}

#[test]
fn church_signout_all_confirmation_boundary(){
    fn seeded()->Church{
        let mut c=Church::default();
        c.connected=Some(Endpoint::LocalHttp(45819));c.token="secret".into();c.church="tenant".into();c.user="fictional".into();
        c.title="draft".into();c.issued="synthetic invite".into();c.jump=Some(("ASV".into(),"John 3:16".into()));
        c.confirm_signout_all=true;c.article=Some(json!({"title":"Private content"}));
        c
    }
    fn deliver(c:&mut Church,r:Result<Value>){
        let (tx,rx)=mpsc::channel();tx.send(r).unwrap();
        c.pending=Some(("logout_all".into(),rx));c.poll(&egui::Context::default());
    }
    let mut c=seeded();deliver(&mut c,Ok(json!({"signed_out":true})));
    assert!(c.token.is_empty()&&c.church.is_empty()&&c.article.is_none()&&c.issued.is_empty()&&c.jump.is_none()&&!c.confirm_signout_all&&!c.error);
    let mut c=seeded();deliver(&mut c,Ok(json!({"signed_out":false})));
    assert_eq!(c.token,"secret");assert!(c.error&&!c.confirm_signout_all&&c.notice.contains("not confirmed"));
    let mut c=seeded();deliver(&mut c,Err("Church service is busy. Try again shortly.".into()));
    assert_eq!(c.token,"secret");assert!(c.error&&c.notice.contains("not confirmed"));
    let mut c=seeded();deliver(&mut c,Err("Unavailable: check the session, church membership, invitation or item.".into()));
    assert!(c.token.is_empty()&&c.church.is_empty()&&c.article.is_none()&&c.error&&c.notice.contains("could not be confirmed"));
}
#[test]
fn church_auth_retry_response_hints(){
    let message=|code:u16|parse_response(format!("HTTP/1.1 {code} Error\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}","{}").as_bytes()).unwrap_err();
    assert!(message(429).contains("sign out on another device"));
    assert!(message(503).contains("busy"));
}

#[test]
fn church_expiry_drops_pending_replies_and_schedules_idle_clear(){
    use std::sync::{Arc,Mutex};
    let id="11111111111111111111111111111111";
    let publication="22222222222222222222222222222222";
    let article=json!({"church":id,"id":publication,"kind":"Sermon","status":"Published","scheduled_at":null});
    let candidate=|expiry:u64|{
        let mut c=Church::default();c.token="fictional bearer".into();c.expiry=expiry;
        c.user="Fictional reader".into();c.church=id.into();c.role="Member".into();c
    };
    let ctx=egui::Context::default();
    // A valid response arriving after expiry must not revive private article or role.
    let mut expired=candidate(now().saturating_sub(1));
    let(tx,rx)=mpsc::channel();tx.send(Ok(article.clone())).unwrap();expired.pending=Some(("read".into(),rx));
    expired.poll(&ctx);
    assert!(expired.token.is_empty()&&expired.church.is_empty()&&expired.role.is_empty()&&expired.article.is_none()&&expired.pending.is_none());
    assert!(expired.notice.contains("expired")&&expired.notice.contains("unconfirmed"));
    assert!(!expired.notice.contains("canceled")&&!expired.notice.contains("failed"));
    // Dropping a receiver is not a claim that an already-sent mutation was canceled.
    let mut pending=candidate(now().saturating_sub(1));let(tx,rx)=mpsc::channel();pending.pending=Some(("edit".into(),rx));
    pending.poll(&ctx);assert!(pending.token.is_empty()&&pending.pending.is_none()&&pending.notice.contains("unconfirmed"));
    assert!(tx.send(Ok(json!({"revision":2}))).is_err());
    // A still-valid authenticated response continues to work.
    let mut valid=candidate(now()+30);let(tx,rx)=mpsc::channel();tx.send(Ok(article)).unwrap();valid.pending=Some(("read".into(),rx));
    valid.poll(&ctx);assert!(!valid.token.is_empty()&&valid.article.is_some()&&valid.role=="Member");
    // The repaint observer sees every requested delay: idle w/expiry is not dependent on mouse motion.
    let idle_ctx=egui::Context::default();let observed=Arc::new(Mutex::new(Vec::new()));let sink=observed.clone();
    idle_ctx.set_repaint_observer(move|info|sink.lock().unwrap().push(info.delay));
    let mut idle=candidate(now()+5);idle.poll(&idle_ctx);
    assert!(observed.lock().unwrap().iter().any(|d|*d>Duration::ZERO&&*d<=Duration::from_secs(5)));
    observed.lock().unwrap().clear();
    let mut long=candidate(now()+7200);long.poll(&idle_ctx);
    assert!(observed.lock().unwrap().iter().any(|d|*d>Duration::ZERO&&*d<=Duration::from_secs(60)));
    observed.lock().unwrap().clear();
    let mut guest=Church::default();guest.poll(&idle_ctx);
    assert!(observed.lock().unwrap().is_empty());
}

#[test]
fn church_denial_session_revalidation(){
    fn candidate()->Church{
        let mut c=Church::default();c.token="secret".into();c.user="fictional".into();
        c.denial_notice="Unavailable.".into();c
    }
    fn deliver(c:&mut Church,r:Result<Value>){
        let(tx,rx)=mpsc::channel();tx.send(r).unwrap();c.pending=Some(("verify_session_after_denial".into(),rx));
        c.poll(&egui::Context::default());
    }
    let mut c=candidate();deliver(&mut c,Err("Unavailable: check the session, church membership, invitation or item.".into()));
    assert!(c.token.is_empty()&&c.notice.contains("session ended")&&c.article.is_none());
    let mut c=candidate();deliver(&mut c,Ok(json!({"entries":[],"next_after":null})));
    assert_eq!(c.token,"secret");assert!(c.memberships.loaded&&c.notice.contains("Session verified"));
    let mut c=candidate();deliver(&mut c,Err("Church service is busy.".into()));
    assert_eq!(c.token,"secret");assert!(!c.memberships.loaded&&c.notice.contains("Could not verify"));
}


#[test]
fn endpoint_switch_requires_clean_disconnect_and_clears_session(){
    let mut church=Church::default();church.open();
    assert!(church.select_endpoint(Endpoint::local("45819")));
    church.user="fictional account".into();church.password="fictional password".into();church.token="fictional bearer".into();church.church="fictional scope".into();
    assert!(!church.select_endpoint(Endpoint::local("45820")));assert_eq!(church.connected.as_ref().unwrap().origin(),"http://127.0.0.1:45819");
    church.draft_dirty=true;assert!(!church.disconnect_endpoint());church.draft_dirty=false;
    let (_tx,rx)=mpsc::channel();church.pending=Some(("old".into(),rx));
    assert!(!church.disconnect_endpoint());assert!(!church.select_endpoint(Endpoint::local("45820")));
    church.pending=None;assert!(church.disconnect_endpoint());
    assert!(church.token.is_empty()&&church.password.is_empty()&&church.user.is_empty()&&church.church.is_empty()&&church.connected.is_none());
    assert!(!church.select_endpoint(Endpoint::local("https://127.0.0.1:45819")));
    assert!(church.connected.is_none());
    assert!(church.select_endpoint(Endpoint::local("45820")));assert!(church.token.is_empty()&&church.password.is_empty());
    let ctx=egui::Context::default();church.demo=Some(DemoChurch::default());church.send(&ctx,"login",json!({}));assert!(church.pending.is_none());
}
#[test]
fn response_framing_rejects_duplicate_media_type_and_redirect(){
    let body=b"{}";let make=|status:&str,headers:&str|format!("HTTP/1.1 {status}\r\n{headers}\r\n\r\n{}",std::str::from_utf8(body).unwrap()).into_bytes();
    assert!(parse_response(&make("200 OK","Content-Length: 2\r\nContent-Type: application/json; charset=utf-8")).is_ok());
    for headers in ["Content-Length: 2\r\nContent-Type: application/jsonx","Content-Length: 2\r\nContent-Type: application/json\r\nContent-Type: application/json","Content-Length: +2\r\nContent-Type: application/json","Content-Length: 2\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked"]{assert!(parse_response(&make("200 OK",headers)).is_err());}
    assert!(parse_response(&make("302 Found","Content-Length: 2\r\nContent-Type: application/json\r\nLocation: http://127.0.0.1:9999")).is_err());
}


#[cfg(windows)]
#[test]
fn secure_endpoint_switch_drops_old_session_before_new_trust(){
    let root=std::path::PathBuf::from(std::env::var_os("BIBLEDESK_TLS_CLIENT_FIXTURE_ROOT").expect("Generate the exact disposable TLS fixtures first."));
    let trusted=root.join("trusted.ca.pem");let untrusted=root.join("untrusted.ca.pem");
    let mut c=Church::default();assert!(c.select_endpoint(Endpoint::local("45819")));
    c.user="fictional user".into();c.token="fictional previous bearer".into();c.password="fictional previous password".into();
    c.church="fictional scope".into();
    let(tx,rx)=mpsc::channel();c.pending=Some(("old request".into(),rx));
    assert!(!c.select_endpoint(Endpoint::secure("45819",trusted.to_str().unwrap())));
    assert!(!c.disconnect_endpoint());assert_eq!(c.connected.as_ref().unwrap().origin(),"http://127.0.0.1:45819");
    // Completed/canceled receiver must not survive the endpoint boundary.
    c.pending=None;assert!(tx.send(Ok(json!({"token":"fictional stale bearer"}))).is_err());
    assert!(c.disconnect_endpoint());assert!(c.token.is_empty()&&c.password.is_empty()&&c.church.is_empty()&&c.user.is_empty());
    assert!(c.select_endpoint(Endpoint::secure("45819",trusted.to_str().unwrap())));
    assert_eq!(c.connected.as_ref().unwrap().origin(),"https://127.0.0.1:45819");assert!(c.ca_path.is_empty()&&c.token.is_empty());
    assert!(!c.select_endpoint(Endpoint::secure("45819",untrusted.to_str().unwrap())));
    assert!(c.disconnect_endpoint());assert!(c.connected.is_none()&&c.token.is_empty());
}

#[cfg(windows)]
#[test]
fn private_endpoint_switch_requires_disconnect_and_clears_old_auth(){
    let root=std::path::PathBuf::from(std::env::var_os("BIBLEDESK_PRIVATE_TLS_FIXTURE_ROOT").expect("Generate fresh synthetic private TLS fixtures first."));
    let trusted=root.join("trusted.ca.pem");let wrong=root.join("untrusted.ca.pem");
    let mut c=Church::default();assert!(c.select_endpoint(Endpoint::local("45819")));
    c.user="fictional old account".into();c.password="fictional old password".into();c.token="fictional old bearer".into();c.church="old scope".into();c.private_ip="100.64.1.7".into();c.ca_path=trusted.to_str().unwrap().into();
    assert!(!c.select_endpoint(Endpoint::private("100.64.1.7","8443",trusted.to_str().unwrap())));
    c.draft_dirty=true;assert!(!c.disconnect_endpoint());c.draft_dirty=false;
    let(tx,rx)=mpsc::channel();c.pending=Some(("old request".into(),rx));assert!(!c.disconnect_endpoint());
    assert!(!c.select_endpoint(Endpoint::private("100.64.1.7","8443",trusted.to_str().unwrap())));
    assert_eq!(c.connected.as_ref().unwrap().origin(),"http://127.0.0.1:45819");
    c.pending=None;assert!(tx.send(Ok(json!({"token":"fictional stale bearer"}))).is_err());
    assert!(c.disconnect_endpoint());assert!(c.user.is_empty()&&c.password.is_empty()&&c.token.is_empty()&&c.church.is_empty()&&c.ca_path.is_empty()&&c.private_ip.is_empty());
    c.private_ip="100.64.1.7".into();c.ca_path=trusted.to_str().unwrap().into();
    assert!(c.select_endpoint(Endpoint::private("100.64.1.7","8443",trusted.to_str().unwrap())));
    assert_eq!(c.connected.as_ref().unwrap().origin(),"https://100.64.1.7:8443");assert!(c.ca_path.is_empty()&&c.private_ip.is_empty()&&c.token.is_empty()&&c.password.is_empty());
    assert!(!c.select_endpoint(Endpoint::private("100.64.1.8","9443",wrong.to_str().unwrap())));
    assert_eq!(c.connected.as_ref().unwrap().origin(),"https://100.64.1.7:8443");
    assert!(c.disconnect_endpoint());assert!(c.connected.is_none());
    assert!(c.select_endpoint(Endpoint::secure("8443",trusted.to_str().unwrap())));assert_eq!(c.connected.as_ref().unwrap().origin(),"https://127.0.0.1:8443");assert!(c.token.is_empty()&&c.password.is_empty());
}

#[cfg(windows)]
#[test]
fn secure_native_exact_loopback_service_adapter(){
    use std::{process::{Child,Command,Stdio},net::TcpListener,path::PathBuf};
    struct Stop(Child);impl Drop for Stop{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
    // Deliberately non-vacuous: only run with exact verified v43b service and
    // newly generated synthetic fixtures supplied at the approved test gate.
    let exe=std::env::var_os("BIBLEDESK_CHURCH_TLS_TEST_EXE").expect("Exact v43b TLS service executable required");
    let root=PathBuf::from(std::env::var_os("BIBLEDESK_TLS_CLIENT_FIXTURE_ROOT").expect("Disposable TLS fixture root required"));
    let db=root.join("native-secure-adapter.sqlite");assert!(!db.exists(),"fresh synthetic database required");
    let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();
    let port=listener.local_addr().unwrap().port();drop(listener);
    let cert=root.join("good.cert.pem");let key=root.join("good.key.pem");
    let service=Stop(Command::new(&exe).args(["serve-tls-loopback",db.to_str().unwrap(),&port.to_string(),cert.to_str().unwrap(),key.to_str().unwrap()]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    let mut ready=false;for _ in 0..100{if TcpStream::connect((Ipv4Addr::LOCALHOST,port)).is_ok(){ready=true;break;}std::thread::sleep(Duration::from_millis(100));}assert!(ready,"isolated local TLS service did not start");
    let trusted=root.join("trusted.ca.pem");let untrusted=root.join("untrusted.ca.pem");
    let bad=Endpoint::secure(&port.to_string(),untrusted.to_str().unwrap()).unwrap();
    let good=Endpoint::secure(&port.to_string(),trusted.to_str().unwrap()).unwrap();
    let registration=json!({"action":"register","username":"fictional_tls_member","password":"synthetic-review-only-2026"});
    let err=request_endpoint(&bad,"",&registration).unwrap_err();assert!(err.contains("No credentials were sent"));
    // Same registration must still succeed on actual verified TLS. A bad trust
    // choice must never have applied a mutation or fallen back to plaintext.
    assert_eq!(request_endpoint(&good,"",&registration).unwrap()["registered"],true);
    let login=request_endpoint(&good,"",&json!({"action":"login","username":"fictional_tls_member","password":"synthetic-review-only-2026"})).unwrap();
    let bearer=val(&login,"token");assert!(hex(bearer,64));
    let made=Command::new(&exe).args(["bootstrap",db.to_str().unwrap(),"fictional_tls_member","Fictional TLS Church"]).stderr(Stdio::null()).output().unwrap();
    assert!(made.status.success(),"synthetic local bootstrap");
    let output=String::from_utf8_lossy(&made.stdout);let church=output.split_whitespace().last().unwrap();assert!(hex(church,32));
    assert_eq!(request_endpoint(&good,bearer,&json!({"action":"church","church":church})).unwrap()["role"],"Owner");
    assert!(request_endpoint(&good,bearer,&json!({"action":"feed","church":church})).is_ok());
    assert_eq!(request_endpoint(&good,bearer,&json!({"action":"logout"})).unwrap()["signed_out"],true);
    assert!(request_endpoint(&good,bearer,&json!({"action":"church","church":church})).is_err());
    drop(service);
}

#[test]
fn church_unconnected_compact_start_has_clear_next_actions() {
    let mut church=Church::default();
    church.open();
    let ctx=egui::Context::default();
    let input=egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(853.,480.))),..Default::default()};
    let output=ctx.run_ui(input,|ui|church.panel(ui));
    let labels=output.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>().join(" ");
    assert!(labels.contains("Not connected")&&labels.contains("Join your congregation")&&labels.contains("Connect to my church"));
    assert!(church.connected.is_none()&&church.pending.is_none()&&church.token.is_empty());
    output.drop_without_applying_deltas();
}

#[test]
fn clean_church_launch_has_real_join_state_without_fictional_entry(){
    let mut church=Church::default();church.open();
    assert!(!church.is_demo());assert!(church.connected.is_none()&&church.token.is_empty()&&church.church.is_empty());
    let ctx=egui::Context::default();
    let out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1280.,696.))),..Default::default()},|ui|church.panel(ui));
    fn gather(s:&egui::Shape,out:&mut Vec<String>){match s{egui::Shape::Text(t)=>out.push(t.galley.text().to_owned()),egui::Shape::Vec(v)=>for s in v{gather(s,out)},_=>{}}}
    let mut labels=vec![];for shape in &out.shapes{gather(&shape.shape,&mut labels);}
    out.drop_without_applying_deltas();
    assert!(labels.iter().any(|s|s.contains("No church connected")));
    assert!(!labels.iter().any(|s|s.contains("Explore fictional")||s.contains("Sample congregation")||s.contains("Sample published updates")));
}
