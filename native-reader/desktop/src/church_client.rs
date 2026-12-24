mod community;
use eframe::egui;
use serde_json::{json, Value};
use std::{io::{Read,Write},net::{Ipv4Addr,SocketAddrV4,TcpStream},sync::mpsc::{self,Receiver},time::{Duration,Instant,SystemTime,UNIX_EPOCH}};

// A narrowly scoped HTTP/1.1 adapter, not a general-purpose URL client.
// Exact IPv4 loopback, fixed path, no DNS/proxy/redirects or remote TLS claims.
const MAX: usize=1024*1024;
type Result<T> = std::result::Result<T,String>;
fn hex(s:&str,n:usize)->bool {s.len()==n&&s.bytes().all(|b|b.is_ascii_hexdigit())}
fn val<'a>(v:&'a Value,k:&str)->&'a str {v[k].as_str().unwrap_or("")}
fn now()->u64 {SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()}
fn request(port:u16,token:&str,body:&Value)->Result<Value>{
    if port==0 || (!token.is_empty()&&!hex(token,64)){return Err("Invalid local connection or session.".into());}
    let payload=serde_json::to_vec(body).map_err(|_|"Invalid request.")?;
    if payload.len()>65536{return Err("Request is too large.".into());}
    let auth=if token.is_empty(){String::new()}else{format!("Authorization: Bearer {token}\r\n")};
    let host=format!("127.0.0.1:{port}");
    let headers=format!("POST /api HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{auth}Connection: close\r\n\r\n",payload.len());
    let timeout=Duration::from_secs(12);
    let start=Instant::now();
    let mut s=TcpStream::connect_timeout(&SocketAddrV4::new(Ipv4Addr::LOCALHOST,port).into(),Duration::from_secs(2)).map_err(|_|"Church server unavailable. Start your local review service and try again.")?;
    s.set_write_timeout(Some(Duration::from_secs(2))).map_err(|_|"Connection setup failed.")?;
    s.write_all(headers.as_bytes()).and_then(|_|s.write_all(&payload)).map_err(|_|"Could not send local request.")?;
    let mut bytes=Vec::new();
    let mut buf=[0u8;8192];
    loop {
        let left=timeout.checked_sub(start.elapsed()).ok_or("Local request timed out. Refresh before retrying changes.")?;
        s.set_read_timeout(Some(left.max(Duration::from_millis(1)))).map_err(|_|"Connection setup failed.")?;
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
    let mut len=None; let mut json_type=false;
    for l in ls{
        let (key,v)=l.split_once(':').ok_or("Malformed local response header.")?;
        if key.eq_ignore_ascii_case("transfer-encoding"){return Err("Unsupported transfer framing.".into());}
        if key.eq_ignore_ascii_case("content-length"){
            if len.is_some(){return Err("Ambiguous local response length.".into());}
            len=Some(v.trim().parse::<usize>().map_err(|_|"Invalid response length.")?);
        }
        if key.eq_ignore_ascii_case("content-type"){json_type=v.trim().starts_with("application/json");}
    }
    let body=&bytes[split+4..];
    if len!=Some(body.len()) || !json_type{return Err("Unexpected local server response.".into());}
    if code!=200{return Err(match code {
        400=>"Check the fields or exact Bible reference.",
        404=>"Unavailable: check the session, church membership, invitation or item.",
        409=>"Conflict: refresh the current revision or choose another username.",
        422=>"Invalid request.",
        500=>"Church service storage error.",
        _=>"Unexpected local server status.",
    }.into());}
    serde_json::from_slice(body).map_err(|_|"Invalid local JSON response.".into())
}

// Both discovery endpoints are session/tenant-authorized by v29. The client
// stores only in-memory pages and validates IDs/roles before presenting actions.
#[derive(Default)]
struct DiscoveryPage { entries:Vec<Value>, next:Option<String>, loaded:bool }
impl DiscoveryPage {
    fn clear(&mut self){*self=Self::default();}
    fn apply(&mut self,v:&Value,append:bool,memberships:bool)->bool{
        let Some(entries)=v["entries"].as_array().filter(|rows|rows.len()<=100) else{self.clear();return false;};
        if entries.iter().any(|e|!hex(val(e,"id"),32)||if memberships{
            val(e,"name").is_empty()||!matches!(val(e,"role"),"Owner"|"Admin"|"Publisher"|"Member")
        }else{
            val(e,"title").is_empty()||!matches!(val(e,"kind"),"Sermon"|"Devotional"|"Announcement")||e["revision"].as_u64().is_none_or(|n|n==0)
        }){self.clear();return false;}
        let next=match &v["next_after"]{Value::Null=>None,Value::String(s) if hex(s,32)=>Some(s.clone()),_=>{self.clear();return false;}};
        if append && next.is_some() && next==self.next {self.clear();return false;}
        if !append{self.entries.clear();}
        for e in entries{
            if !self.entries.iter().any(|old|val(old,"id")==val(e,"id")){self.entries.push(e.clone());}
        }
        self.next=next;self.loaded=true;true
    }
    fn sole(&self)->Option<String>{
        (self.loaded&&self.next.is_none()&&self.entries.len()==1).then(||val(&self.entries[0],"id").to_owned())
    }
}
#[derive(Default)]
pub struct Church{
    pub visible:bool,
    port:String, connected:Option<u16>, user:String,password:String,
    token:String,expiry:u64,church:String,name:String,role:String,scope_input:String,
    invite:String,invite_role:String,invite_preview:Option<Value>,recipient:String,issued:String,
    memberships:DiscoveryPage,drafts:DiscoveryPage,
    community:community::Community,
    feed:Vec<Value>, article:Option<Value>, truncated:bool,
    draft_id:String,revision:Option<u64>,kind:String,title:String,body:String,verse:String,edition:String,draft_dirty:bool,published:bool,
    notice:String, error:bool,
    pending:Option<(String,Receiver<Result<Value>>)>,
    jump:Option<(String,String)>,
    // Viewport-relative row position retained across one save/publish response chain.
    action_anchor:Option<f32>,
    reveal_editor:bool,
}
impl Church{
    pub fn open(&mut self){self.visible=true;if self.port.is_empty(){self.port="45819".into();}}
    pub fn dirty(&self)->bool{self.pending.is_some() || self.draft_dirty || self.community.dirty()}
    pub fn take_jump(&mut self)->Option<(String,String)>{self.jump.take()}
    fn clear_draft(&mut self){
        self.draft_id.clear();self.revision=None;self.kind="Announcement".into();self.title.clear();self.body.clear();self.verse.clear();self.edition="ASV".into();self.draft_dirty=false;self.published=false;self.action_anchor=None;self.reveal_editor=false;
    }
    fn clear_scope(&mut self){
        self.church.clear();self.name.clear();self.role.clear();self.feed.clear();self.article=None;self.drafts.clear();self.community.clear();self.invite_preview=None;self.invite.clear();self.issued.clear();self.recipient.clear();self.truncated=false;self.clear_draft();
    }
    fn clear_auth(&mut self){self.token.clear();self.expiry=0;self.password.clear();self.clear_scope();self.scope_input.clear();self.memberships.clear();}
    fn say(&mut self,text:impl Into<String>,err:bool){self.notice=text.into();self.error=err;}
    fn send(&mut self,ctx:&egui::Context,action:&str,body:Value){
        if self.pending.is_some(){return;} let Some(port)=self.connected else{return;};
        let (tx,rx)=mpsc::channel();let token=self.token.clone();let wake=ctx.clone();
        std::thread::spawn(move||{let _=tx.send(request(port,&token,&body));wake.request_repaint();});
        self.pending=Some((action.to_owned(),rx));self.notice.clear();
    }
    fn may_publish(&self)->bool{matches!(self.role.as_str(),"Owner"|"Publisher")}
    fn discover(&mut self,ctx:&egui::Context,action:&str){
        if action!="more_churches"{self.memberships.clear();}
        let mut body=json!({"action":"my_churches"});
        if action=="more_churches"{if let Some(after)=&self.memberships.next{body["after"]=json!(after);}else{return;}}
        self.send(ctx,action,body);
    }
    fn choose(&mut self,ctx:&egui::Context,id:String){
        if !hex(&id,32){self.say("Invalid church selection. Refresh your memberships.",true);return;}
        self.scope_input=id;
        self.send(ctx,"church",json!({"action":"church","church":self.scope_input}));
    }
    fn load_drafts(&mut self,ctx:&egui::Context,action:&str){
        if !self.may_publish(){self.drafts.clear();return;}
        let mut body=json!({"action":"drafts","church":self.church});
        if action=="more_drafts"{if let Some(after)=&self.drafts.next{body["after"]=json!(after);}else{return;}}
        self.send(ctx,action,body);
    }
    fn poll(&mut self,ctx:&egui::Context){
        if self.expiry!=0 && now()>=self.expiry && self.pending.is_none(){self.clear_auth();self.say("Session expired. Sign in again.",true);}
        let Some((action,rx))=self.pending.take() else{return;};
        let r=match rx.try_recv(){Ok(r)=>r,Err(mpsc::TryRecvError::Empty)=>{self.pending=Some((action,rx));ctx.request_repaint_after(Duration::from_millis(100));return;},Err(_)=>Err("Local request interrupted.".into())};
        let v=match r{Ok(v)=>v,Err(e)=>{
            let unavailable=e.starts_with("Unavailable:");
            if community::Community::is_action(&action){
                // Capture confirmed mutation evidence before access-loss clears scope.
                let notice=self.community.failure(&action,e);
                if unavailable{self.clear_scope();self.memberships.clear();self.say(format!("{notice} Refresh memberships and sign in again if needed."),true);}
                else{self.say(notice,true);}
                return;
            }
            if matches!(action.as_str(),"discover_churches"|"choose_churches"|"more_churches"){
                self.memberships.clear();
                if unavailable{self.clear_auth();self.say("Your local session is unavailable. Sign in again.",true);return;}
            }
            if matches!(action.as_str(),"church"|"feed"|"feed_after_publish"|"read"|"preview_draft"|"preview_after_save"|"edit"|"publish"|"draft"|"issue"|"revoke_member"|"revoke_invite"|"drafts"|"more_drafts"|"drafts_after_publish"|"drafts_after_save") && unavailable{
                self.clear_scope();self.memberships.clear();
            }
            if action=="logout"{self.clear_auth();self.say("Signed out locally; server could not confirm revocation.",true);return;}
            if action=="feed_after_publish" && !self.church.is_empty(){
                self.say(format!("Publication change saved, but feed refresh failed. Refresh membership and feed. {e}"),true);
            }else if action=="drafts_after_publish" && !self.church.is_empty(){
                self.drafts.clear();self.say(format!("Publication and feed updated, but the draft list could not refresh. Refresh drafts. {e}"),true);
            }else if matches!(action.as_str(),"drafts_after_save"|"preview_after_save") && !self.church.is_empty(){
                self.drafts.clear();self.say(format!("Draft saved, but its follow-up read failed. Refresh the draft or list. {e}"),true);
            }else if matches!(action.as_str(),"drafts"|"more_drafts"){self.drafts.clear();self.say(e,true);}
            else{self.say(e,true);}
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
            "logout"=>{self.clear_auth();self.say("Signed out.",false);},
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
                self.send(ctx,"feed",json!({"action":"feed","church":self.church}));
            },
            "feed"|"feed_after_publish"=>{
                self.apply_feed(&v);
                if self.may_publish(){
                    self.load_drafts(ctx,if action=="feed_after_publish"{"drafts_after_publish"}else{"drafts"});
                }else{
                    self.drafts.clear();
                    self.say("Published feed refreshed.",false);
                }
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
            "read"=>{self.article=Some(v);self.say("Published entry opened.",false);},
            "preview_invite"=>{self.invite_preview=Some(v);self.say("Review the church ID, role and expiry before deciding.",false);},
            "redeem"=>{self.invite.clear();self.invite_preview=None;self.memberships.clear();self.send(ctx,"church",json!({"action":"church","church":self.scope_input}));},
            "decline_invite"=>{self.invite.clear();self.invite_preview=None;self.say("Invitation declined.",false);},
            "issue"=>{self.issued=val(&v,"token").into();self.say("Invitation issued. Share the token privately with the intended local account.",false);},
            "revoke_member"|"revoke_invite"=>{self.issued.clear();self.say("Revoked.",false);},
            "draft"=>{
                self.draft_id=val(&v,"id").into();self.revision=v["revision"].as_u64();self.draft_dirty=false;
                self.say("Draft saved. Preview it before publication.",false);
                self.send(ctx,"preview_after_save",json!({"action":"preview_draft","church":self.church,"id":self.draft_id}));
            },
            "preview_draft"|"preview_after_save"=>{
                self.draft_id=val(&v,"id").into();self.revision=v["revision"].as_u64();self.title=val(&v,"title").into();self.body=val(&v,"body").into();self.kind=val(&v,"kind").into();
                self.verse=val(&v["verse"],"address").into();self.edition=val(&v["verse"],"edition").into();self.published=val(&v,"status")=="Published";self.draft_dirty=false;
                if action=="preview_after_save"{self.load_drafts(ctx,"drafts_after_save");}
                else{self.reveal_editor=true;self.say("Current server revision loaded.",false);}
            },
            "edit"=>{
                self.revision=v["revision"].as_u64();self.draft_dirty=false;
                self.send(ctx,"preview_after_save",json!({"action":"preview_draft","church":self.church,"id":self.draft_id}));
            },
            "publish"=>{
                match self.confirm_publication(&v) {
                    Some(body)=>self.send(ctx,"feed_after_publish",body),
                    None=>self.say("Publication response was incomplete. Refresh the draft revision before trying again.",true),
                }
            },
            _=>{}
        }
    }
    // Only the confirmed publish reply changes local publication status. Exactly one
    // authenticated feed read follows; it never repeats a write or retries a failed read.
    fn confirm_publication(&mut self,v:&Value)->Option<Value>{
        let revision=v["revision"].as_u64().filter(|n|*n>0)?;
        self.revision=Some(revision);self.published=!self.published;self.draft_dirty=false;
        Some(json!({"action":"feed","church":self.church}))
    }
    fn apply_feed(&mut self,v:&Value){
        self.feed=v["entries"].as_array().cloned().unwrap_or_default();
        self.truncated=!v["next_after"].is_null();
        if self.article.as_ref().is_some_and(|a|!self.feed.iter().any(|item|val(item,"id")==val(a,"id") && item["revision"]==a["revision"])){self.article=None;}
    }
    fn field_id(hint:&str)->egui::Id{egui::Id::unique(("church-edit",hint))}
    fn field(ui:&mut egui::Ui,value:&mut String,hint:&str,max:usize,secret:bool)->bool{
        ui.add(egui::TextEdit::singleline(value).id(Self::field_id(hint)).hint_text(hint).char_limit(max).password(secret).desired_width(ui.available_width().min(420.))).changed()
    }
    fn status(&self,ui:&mut egui::Ui){
        // Stable, visible status above the scroll area. No insertion on dirty transition:
        // the form keeps its IDs and position while an async request runs.
        let width=ui.available_width();
        let height=if width<480.{76.}else{48.};
        ui.allocate_ui_with_layout(egui::vec2(width,height),egui::Layout::top_down(egui::Align::Min),|ui|{
            ui.set_min_height(height);
            ui.set_max_width(width);
            if self.pending.is_some(){
                ui.horizontal(|ui|{ui.spinner();ui.label("Working with the local church service…");});
            }else{
                let message=if self.notice.is_empty(){"Local church review"}else{&self.notice};
                if self.error{ui.colored_label(ui.visuals().error_fg_color,message);}else{ui.label(message);}
                if self.draft_dirty{ui.weak("Unsaved draft. Save or discard before leaving this page.");}
                else if self.community.dirty(){ui.weak("Unsaved shared request. Share, save or discard before leaving this page.");}
            }
        });
    }
    fn action_anchor_target(row_top:f32,viewport_top:f32,anchor:f32)->Option<f32>{
        ((row_top-viewport_top-anchor).abs()>2.).then_some(row_top-anchor)
    }
    fn section(ui:&mut egui::Ui,label:&str){ui.add_space(12.);ui.heading(label);ui.separator();}
    pub fn panel(&mut self,ui:&mut egui::Ui){
        self.poll(ui.ctx());
        self.status(ui);
        egui::ScrollArea::vertical().id_salt("church-home").auto_shrink([false,false]).show(ui,|ui|{
            // Render the same tree during requests. Disabled widgets prevent duplicate
            // submits and preserve scroll extent, unlike replacing the page with a spinner.
            if self.pending.is_some(){ui.disable();}
            ui.heading(egui::RichText::new("Church").size(28.));
            ui.label("Your congregation’s shared reading, devotionals and announcements.");
            ui.weak("Local review only · Your private BibleDesk journal stays on this device.");
            let ctx=ui.ctx().clone();
            if self.connected.is_none(){
                Self::section(ui,"Connect to a local church service");
                ui.label("Start the separate Church review service first. Only 127.0.0.1 is supported.");
                ui.label("Local port");Self::field(ui,&mut self.port,"45819",5,false);
                if ui.button("Use local service").clicked(){
                    if let Some(port)=self.port.parse::<u16>().ok().filter(|p|*p>0){self.connected=Some(port);self.say("Local endpoint selected. Sign in or register to verify it.",false);}else{self.say("Enter a valid port from 1 to 65535.",true);}
                }
                return;
            }
            if self.token.is_empty(){
                Self::section(ui,"Local account");
                ui.label("This is a local review account, not a verified online identity.");
                ui.label("Username");Self::field(ui,&mut self.user,"Username",60,false);
                ui.label("Password");Self::field(ui,&mut self.password,"12–128 characters",128,true);
                ui.horizontal_wrapped(|ui|{
                    let valid=self.user.len()>=3 && self.password.len()>=12;
                    for (label,action) in [("Sign in","login"),("Register local account","register")]{
                        if ui.add_enabled(valid,egui::Button::new(label)).clicked(){
                            let password=std::mem::take(&mut self.password);
                            self.send(&ctx,action,json!({"action":action,"username":self.user,"password":password}));
                        }
                    }
                    if ui.button("Disconnect").clicked(){self.connected=None;self.clear_auth();}
                });return;
            }
            ui.horizontal_wrapped(|ui|{
                ui.label(format!("Signed in as {}",self.user));
                if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Sign out")).clicked(){self.send(&ctx,"logout",json!({"action":"logout"}));}
                if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Disconnect locally")).clicked(){self.connected=None;self.clear_auth();self.say("Disconnected locally; server session expires separately.",false);}
            });
            if self.connected.is_none(){return;}
            if self.church.is_empty(){
                Self::section(ui,"Your churches");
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
            ui.label(format!("Membership · {}",self.role));
            ui.horizontal_wrapped(|ui|{
                if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Refresh membership and feed")).clicked(){self.scope_input=self.church.clone();self.send(&ctx,"church",json!({"action":"church","church":self.church}));}
                if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Change church or join another")).clicked(){self.clear_scope();self.scope_input.clear();self.discover(&ctx,"choose_churches");}
            });
            if self.church.is_empty(){return;}
            Self::section(ui,"Published updates");
            if self.feed.is_empty(){ui.label("No published updates yet.");}
            if self.truncated{ui.label("First 100 updates. Further pages are not supported by this review service.");}
            for item in self.feed.clone(){
                if ui.button(format!("{} · {}",val(&item,"kind"),val(&item,"title"))).clicked(){self.send(&ctx,"read",json!({"action":"read","church":self.church,"id":val(&item,"id")}));}
            }
            if let Some(a)=self.article.clone(){
                ui.group(|ui|{
                    ui.strong(val(&a,"kind"));ui.heading(val(&a,"title"));ui.label(val(&a,"body"));
                    let verse=&a["verse"];if !verse.is_null(){
                        ui.separator();ui.strong(format!("{} · {}",val(verse,"edition"),val(verse,"address")));ui.label(val(verse,"text"));
                        if ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Open exact passage in reader")).clicked(){self.jump=Some((val(verse,"edition").into(),val(verse,"address").into()));}
                    }
                    if self.may_publish() && ui.add_enabled(!self.draft_dirty && !self.community.dirty(),egui::Button::new("Open in publisher workspace")).clicked(){
                        self.send(&ctx,"preview_draft",json!({"action":"preview_draft","church":self.church,"id":val(&a,"id")}));
                    }
                    if ui.button("Close article").clicked(){self.article=None;}
                });
            }
            if let Some((a,b))=self.community.panel(ui,&self.church,&self.role,self.draft_dirty){self.send(&ctx,a,b);}
            if matches!(self.role.as_str(),"Owner"|"Admin"){
                Self::section(ui,"Manage invitations");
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
                Self::section(ui,"Publisher workspace");
                ui.label("Drafts are private until you explicitly publish a saved revision.");
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(!self.draft_dirty,egui::Button::new("New draft")).clicked(){self.clear_draft();}
                    if ui.add_enabled(!self.draft_dirty,egui::Button::new("Refresh drafts")).clicked(){self.load_drafts(&ctx,"drafts");}
                });
                if self.drafts.loaded && self.drafts.entries.is_empty(){ui.label("No unpublished drafts.");}
                if !self.drafts.loaded && self.pending.is_none(){ui.label("Refresh to load authorized drafts.");}
                for item in self.drafts.entries.clone(){
                    if ui.add_enabled(!self.draft_dirty,egui::Button::new(format!("{} · {} · rev {}",val(&item,"kind"),val(&item,"title"),item["revision"]))).clicked(){
                        self.send(&ctx,"preview_draft",json!({"action":"preview_draft","church":self.church,"id":val(&item,"id")}));
                    }
                }
                if self.drafts.next.is_some() && ui.add_enabled(!self.draft_dirty,egui::Button::new("Load more drafts")).clicked(){self.load_drafts(&ctx,"more_drafts");}
                let editor=ui.heading(if self.revision.is_some(){"Current publication editor"}else{"New draft editor"});
                if self.reveal_editor{editor.scroll_to_me(Some(egui::Align::Min));self.reveal_editor=false;}
                if self.kind.is_empty(){self.clear_draft();}
                if self.revision.is_none(){
                    egui::ComboBox::from_id_salt("content-kind").selected_text(&self.kind).show_ui(ui,|ui|{for k in ["Announcement","Devotional","Sermon"]{if ui.selectable_value(&mut self.kind,k.into(),k).changed(){self.draft_dirty=true;}}});
                    ui.label("Optional exact Scripture reference (ASV or WEB)");
                    ui.horizontal_wrapped(|ui|{for e in ["ASV","WEB"]{if ui.selectable_value(&mut self.edition,e.into(),e).changed(){self.draft_dirty=true;}}});
                    self.draft_dirty|=Self::field(ui,&mut self.verse,"John 3:16",100,false);
                }else{
                    ui.label(format!("{} · Revision {} · {}",self.kind,self.revision.unwrap_or(0),if self.published{"Published"}else{"Draft"}));
                    if !self.verse.is_empty(){ui.label(format!("Scripture: {} {}",self.edition,self.verse));}
                }
                ui.label("Title");self.draft_dirty|=Self::field(ui,&mut self.title,"Title",150,false);
                ui.label("Content");
                self.draft_dirty|=ui.add(egui::TextEdit::multiline(&mut self.body).id(Self::field_id("draft-body")).desired_rows(6).desired_width(ui.available_width()).char_limit(12000)).changed();
                let valid=!self.title.trim().is_empty()&&!self.body.trim().is_empty();
                let was_pending=self.pending.is_some();
                let row=ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(valid&&self.draft_dirty,egui::Button::new("Save draft")).clicked(){
                        if let Some(revision)=self.revision{self.send(&ctx,"edit",json!({"action":"edit","church":self.church,"id":self.draft_id,"revision":revision,"title":self.title,"body":self.body}));}
                        else{let mut b=json!({"action":"draft","church":self.church,"kind":self.kind,"title":self.title,"body":self.body});if !self.verse.trim().is_empty(){b["verse"]=json!(self.verse);b["edition"]=json!(self.edition);}self.send(&ctx,"draft",b);}
                    }
                    if let Some(revision)=self.revision{
                        if ui.add_enabled(!self.draft_dirty,egui::Button::new(if self.published{"Unpublish revision"}else{"Publish revision"})).clicked(){self.send(&ctx,"publish",json!({"action":"publish","church":self.church,"id":self.draft_id,"revision":revision,"published":!self.published}));}
                        if ui.add_enabled(!self.draft_dirty,egui::Button::new("Refresh draft revision")).clicked(){self.send(&ctx,"preview_draft",json!({"action":"preview_draft","church":self.church,"id":self.draft_id}));}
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
        });
    }
}

#[test]
fn church_protocol_parser_guards(){
    let response=b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
    assert_eq!(parse_response(response).unwrap()["ok"],true);
    assert!(parse_response(b"HTTP/1.1 302 Found\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}").is_err());
    assert!(parse_response(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 3\r\n\r\n{}").is_err());
    assert!(request(45819,"not-valid",&json!({})).is_err());
}
#[test]
fn church_scope_guard(){
    let mut c=Church::default();c.open();c.token="secret".into();c.church="tenant".into();c.title="draft".into();c.draft_dirty=true;c.feed.push(json!("private"));
    assert!(c.dirty());c.clear_auth();assert!(c.token.is_empty()&&c.church.is_empty()&&c.title.is_empty()&&c.feed.is_empty()&&!c.dirty());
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
    assert_eq!(follow,json!({"action":"feed","church":"same-church"}));assert!(c.published);assert_eq!(c.revision,Some(2));
    assert_eq!(c.title,"Kept draft");assert_eq!(c.body,"Kept text");
    c.article=Some(json!({"id":"entry","body":"Published","revision":2}));
    c.apply_feed(&json!({"entries":[{"id":"entry","title":"Kept draft","revision":2}],"next_after":null}));assert!(c.article.is_some());assert_eq!(c.feed.len(),1);
    let follow=c.confirm_publication(&json!({"revision":3})).unwrap();
    assert_eq!(follow["action"],"feed");assert!(!c.published);
    c.apply_feed(&json!({"entries":[],"next_after":null}));assert!(c.feed.is_empty()&&c.article.is_none());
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

