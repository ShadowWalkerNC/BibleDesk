use super::{hex,val,Church,Result};
use eframe::egui;
use serde_json::{json,Value};

pub(super) type Action=(&'static str,Value);
fn action(label:&'static str,name:&str,church:&str,mut fields:Value)->Action{
    fields["action"]=json!(name);fields["church"]=json!(church);(label,fields)
}
fn groups(church:&str,after_change:bool)->Action{action(if after_change{"community_groups_changed"}else{"community_groups"},"groups",church,json!({}))}
fn prayers(church:&str,archived:bool,after:Option<&str>)->Action{
    let mut b=json!({"include_archived":archived});
    if let Some(after)=after{b["after"]=json!(after);}
    action(if after.is_some(){"community_prayers_more"}else{"community_prayers"},"shared_prayers",church,b)
}
fn manage(role:&str)->bool{matches!(role,"Owner"|"Admin")}
fn member(g:&Value)->bool{g["is_member"].as_bool()==Some(true)}
fn can_manage(g:&Value)->bool{g["can_manage"].as_bool()==Some(true)}
fn valid_group(g:&Value)->bool{hex(val(g,"id"),32)&&!val(g,"name").is_empty()&&g["is_member"].is_boolean()&&g["can_manage"].is_boolean()}
fn valid_prayer(v:&Value,groups:&[Value])->bool{
    hex(val(v,"id"),32)&&v["revision"].as_u64().is_some_and(|n|n>0)
        && !val(v,"title").is_empty()&&v["body"].is_string()
        && matches!(val(v,"status"),"Active"|"Answered")&&v["archived"].is_boolean()&&v["is_author"].is_boolean()
        && (v["country"].is_null()||val(v,"country").len()==2&&val(v,"country").bytes().all(|b|b.is_ascii_alphabetic()))
        && match val(v,"visibility"){
            "Church"=>v["group"].is_null(),
            "Group"=>hex(val(v,"group"),32)&&groups.iter().any(|g|member(g)&&val(g,"id")==val(v,"group")),
            _=>false,
        }
}
#[derive(Default)]
struct PrayerForm{
    open:bool,dirty:bool,editing:Option<(String,u64)>,
    title:String,body:String,country:String,visibility:String,group:String,status:String,consent:bool,
}
impl PrayerForm{
    fn new()->Self{Self{open:true,visibility:"Church".into(),status:"Active".into(),..Self::default()}}
    fn from_request(v:&Value)->Option<Self>{
        if v["is_author"].as_bool()!=Some(true){return None;}
        Some(Self{open:true,editing:Some((val(v,"id").into(),v["revision"].as_u64()?)),title:val(v,"title").into(),body:val(v,"body").into(),country:val(v,"country").into(),visibility:val(v,"visibility").into(),group:val(v,"group").into(),status:val(v,"status").into(),..Self::default()})
    }
    fn valid(&self,groups:&[Value])->bool{
        !self.title.trim().is_empty()&&!self.body.trim().is_empty()&&self.body.len()<=4096
            && (self.country.trim().is_empty()||(self.country.trim().len()==2&&self.country.trim().bytes().all(|b|b.is_ascii_alphabetic())))
            && if self.editing.is_some(){self.dirty&&matches!(self.status.as_str(),"Active"|"Answered")}
            else{self.consent&&(self.visibility=="Church"||self.visibility=="Group"&&groups.iter().any(|g|member(g)&&val(g,"id")==self.group))}
    }
    fn request(&self,church:&str,groups:&[Value])->Option<Action>{
        if !self.valid(groups){return None;}
        let country=if self.country.trim().is_empty(){Value::Null}else{json!(self.country.trim().to_ascii_uppercase())};
        let b=json!({"title":self.title,"body":self.body,"country":country});
        if let Some((id,revision))=&self.editing{
            let mut b=b;b["id"]=json!(id);b["revision"]=json!(revision);b["status"]=json!(self.status);
            Some(action("community_prayer_edit","edit_shared_prayer",church,b))
        }else{
            let mut b=b;b["visibility"]=json!(self.visibility);
            b["group"]=if self.visibility=="Group"{json!(self.group)}else{Value::Null};b["consent"]=json!(true);
            Some(action("community_prayer_create","create_shared_prayer",church,b))
        }
    }
}
#[derive(Default)]
pub(super) struct Community{
    open:bool,groups:Vec<Value>,groups_loaded:bool,selected_group:String,roster:Vec<String>,roster_loaded:bool,
    group_name:String,recipient:String,
    prayers:Vec<Value>,prayers_loaded:bool,next:Option<String>,archived:bool,detail:Option<Value>,form:PrayerForm,
    // Set only by a validated mutation response; retained through the existing read-only
    // refresh chain. Static operation text never exposes a prayer title or person.
    confirmed_notice:Option<&'static str>,
}
impl Community{
    pub(super) fn clear(&mut self){*self=Self::default();}
    pub(super) fn dirty(&self)->bool{self.form.dirty}
    pub(super) fn is_action(a:&str)->bool{a.starts_with("community_")}
    fn clear_prayers(&mut self){self.prayers.clear();self.prayers_loaded=false;self.next=None;self.detail=None;self.form=PrayerForm::default();}
    fn roster_request(&self,church:&str,after_change:bool)->Action{
        action(if after_change{"community_roster_changed"}else{"community_roster"},"group_roster",church,json!({"group":self.selected_group}))
    }
    fn group_selected(&self)->Option<&Value>{self.groups.iter().find(|g|val(g,"id")==self.selected_group)}
    fn audience(&self,p:&Value)->String{
        if val(p,"visibility")=="Church"{"Church".into()}else{
            self.groups.iter().find(|g|val(g,"id")==val(p,"group")).map(|g|format!("Group: {}",val(g,"name"))).unwrap_or_else(||"Group".into())
        }
    }
    fn mutation_notice(a:&str)->Option<&'static str>{
        match a{
            "community_group_create"=>Some("Group created."),
            "community_group_add"=>Some("Member added to group."),
            "community_group_remove"=>Some("Member removed from group."),
            "community_prayer_create"=>Some("Shared prayer posted."),
            "community_prayer_edit"=>Some("Shared prayer changes saved."),
            "community_prayer_archive"=>Some("Shared prayer archived."),
            "community_prayer_restore"=>Some("Shared prayer restored."),
            _=>None,
        }
    }
    pub(super) fn failure(&mut self,a:&str,e:String)->String{
        if matches!(a,"community_prayers"|"community_prayers_more"){self.clear_prayers();}
        if matches!(a,"community_groups"|"community_groups_changed"){self.groups.clear();self.groups_loaded=false;self.roster.clear();self.roster_loaded=false;self.clear_prayers();}
        if matches!(a,"community_roster"|"community_roster_changed"){self.roster.clear();self.roster_loaded=false;}
        if a=="community_prayer_read"{self.detail=None;}
        if let Some(notice)=self.confirmed_notice.take(){
            format!("{notice} Follow-up refresh failed. Refresh groups and shared prayers before another change. {e}")
        }else if Self::mutation_notice(a).is_some(){
            format!("Change not confirmed. Refresh and check before trying again. {e}")
        }else{e}
    }
    pub(super) fn handle(&mut self,a:&str,v:Value,church:&str,role:&str)->Result<(Option<Action>,&'static str)>{
        let bad=||"Invalid local community response. Refresh this section.".to_string();
        match a{
            "community_groups"|"community_groups_changed"=>{
                self.groups=v["entries"].as_array().filter(|rows|rows.len()<=100&&rows.iter().all(valid_group)).cloned().ok_or_else(bad)?;
                self.groups_loaded=true;self.roster.clear();self.roster_loaded=false;self.clear_prayers();
                if !manage(role)||!self.group_selected().is_some_and(can_manage){self.selected_group.clear();}
                let next=if a=="community_groups_changed"&&!self.selected_group.is_empty(){self.roster_request(church,true)}else{prayers(church,self.archived,None)};
                Ok((Some(next),"Groups refreshed."))
            },
            "community_group_create"=>{
                let id=val(&v,"id");if !hex(id,32){return Err(bad());}
                self.group_name.clear();self.selected_group=id.into();self.clear_prayers();
                self.confirmed_notice=Self::mutation_notice(a);
                Ok((Some(groups(church,true)),"Group created."))
            },
            "community_roster"|"community_roster_changed"=>{
                if !manage(role)||!self.group_selected().is_some_and(can_manage){self.roster.clear();self.roster_loaded=false;return Err(bad());}
                let rows=v["entries"].as_array().filter(|rows|rows.len()<=500&&rows.iter().all(|n|n.as_str().is_some_and(|x|!x.is_empty()&&x.len()<=60))).ok_or_else(bad)?;
                self.roster=rows.iter().map(|n|n.as_str().unwrap().into()).collect();self.roster_loaded=true;
                Ok((if a=="community_roster_changed"{Some(prayers(church,self.archived,None))}else{None},"Group roster refreshed."))
            },
            "community_group_add"|"community_group_remove"=>{
                if v["updated"].as_bool()!=Some(true){return Err(bad());}
                self.recipient.clear();self.roster.clear();self.roster_loaded=false;self.clear_prayers();
                self.confirmed_notice=Self::mutation_notice(a);
                Ok((Some(groups(church,true)),"Group roster changed."))
            },
            "community_prayers"|"community_prayers_more"=>{
                let rows=v["entries"].as_array().filter(|rows|rows.len()<=100&&rows.iter().all(|p|valid_prayer(p,&self.groups))).ok_or_else(bad)?;
                let next=match &v["next_after"]{Value::Null=>None,Value::String(n)if hex(n,32)=>Some(n.clone()),_=>return Err(bad())};
                if a=="community_prayers_more"&&next.is_some()&&next==self.next{return Err(bad());}
                if a=="community_prayers"{self.prayers.clear();}
                for p in rows{if !self.prayers.iter().any(|old|val(old,"id")==val(p,"id")){self.prayers.push(p.clone());}}
                self.next=next;self.prayers_loaded=true;
                if self.detail.as_ref().is_some_and(|d|!self.prayers.iter().any(|p|val(p,"id")==val(d,"id")&&p["revision"]==d["revision"])){self.detail=None;}
                Ok((None,self.confirmed_notice.take().unwrap_or("Shared prayer list refreshed.")))
            },
            "community_prayer_read"=>{
                if !valid_prayer(&v,&self.groups){return Err(bad());}
                self.detail=Some(v);Ok((None,"Shared prayer opened."))
            },
            "community_prayer_create"|"community_prayer_edit"|"community_prayer_archive"|"community_prayer_restore"=>{
                if !v["revision"].as_u64().is_some_and(|n|n>0){return Err(bad());}
                if a=="community_prayer_create"&&!hex(val(&v,"id"),32){return Err(bad());}
                // The existing API returns revision only for archive/restore. The
                // submitted action distinguishes intent; no invented response flag.
                self.confirmed_notice=Self::mutation_notice(a);
                self.form=PrayerForm::default();self.detail=None;self.prayers.clear();self.prayers_loaded=false;self.next=None;
                Ok((Some(prayers(church,self.archived,None)),"Shared prayer change saved."))
            },
            _=>Err(bad()),
        }
    }
    pub(super) fn panel(&mut self,ui:&mut egui::Ui,church:&str,role:&str,publication_dirty:bool)->Option<Action>{
        ui.add_space(12.);
        let mut next=None;
        // Keep the section collapsed until explicitly opened. Disable while the separate
        // publication editor has unsaved work; don't alter its rendering or state.
        ui.add_enabled_ui(!publication_dirty,|ui|{
            if ui.add_enabled(!self.dirty(),egui::Button::new(if self.open{"Hide groups and shared prayer"}else{"Groups and shared prayer"})).clicked(){
                self.open=!self.open;
                if self.open&&!self.groups_loaded{next=Some(groups(church,false));}
            }
            if !self.open{return;}
            ui.group(|ui|{
                ui.heading("Church groups");
                ui.weak("Only current group participants see that group's shared prayers. Managers can manage rosters without being participants.");
                if ui.add_enabled(!self.dirty(),egui::Button::new("Refresh groups and prayers")).clicked(){next=Some(groups(church,false));}
                if self.groups_loaded&&self.groups.is_empty(){ui.label("No accessible groups.");}
                for g in self.groups.clone(){
                    let name=val(&g,"name");
                    ui.horizontal_wrapped(|ui|{
                        ui.label(format!("{} · {}",name,if member(&g){"Participant"}else{"Management only"}));
                        if manage(role)&&can_manage(&g)&&ui.add_enabled(!self.dirty(),egui::Button::new("Manage roster")).clicked(){
                            self.selected_group=val(&g,"id").into();self.roster.clear();self.roster_loaded=false;next=Some(self.roster_request(church,false));
                        }
                    });
                }
                if manage(role){
                    ui.separator();ui.strong("Create a group");
                    Church::field(ui,&mut self.group_name,"Group name",120,false);
                    if ui.add_enabled(!self.dirty()&&!self.group_name.trim().is_empty(),egui::Button::new("Create group")).clicked(){
                        next=Some(action("community_group_create","group_create",church,json!({"name":self.group_name})));
                    }
                    if let Some(g)=self.group_selected().cloned().filter(can_manage){
                        ui.separator();ui.strong(format!("Roster · {}",val(&g,"name")));
                        if self.roster_loaded{
                            if self.roster.is_empty(){ui.label("No current participants.");}
                            for user in &self.roster{ui.label(user);}
                            ui.label("Existing active church username");
                            Church::field(ui,&mut self.recipient,"Group member username",60,false);
                            ui.horizontal_wrapped(|ui|{
                                let valid=!self.dirty()&&self.recipient.trim().len()>=3;
                                for (label,add) in [("Add to group",true),("Remove from group",false)]{
                                    if ui.add_enabled(valid,egui::Button::new(label)).clicked(){
                                        next=Some(action(if add{"community_group_add"}else{"community_group_remove"},"group_member",church,json!({"group":self.selected_group,"recipient":self.recipient,"add":add})));
                                    }
                                }
                            });
                        }else{ui.label("Open the roster to verify current participants.");}
                    }
                }
            });
            ui.add_space(8.);
            ui.group(|ui|{
                ui.heading("Shared prayer");
                ui.weak("Separate from your private Prayer Atlas. Only chosen church/group members can read new shared requests. No global sharing.");
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(!self.dirty(),egui::Checkbox::new(&mut self.archived,"Include my archived requests")).changed(){self.clear_prayers();next=Some(prayers(church,self.archived,None));}
                    if ui.add_enabled(!self.dirty(),egui::Button::new("Refresh shared prayers")).clicked(){self.clear_prayers();next=Some(prayers(church,self.archived,None));}
                    if ui.add_enabled(!self.dirty(),egui::Button::new("New shared request")).clicked(){self.detail=None;self.form=PrayerForm::new();}
                });
                if self.prayers_loaded&&self.prayers.is_empty(){ui.label("No visible shared requests.");}
                for p in self.prayers.clone(){
                    if ui.add_enabled(!self.dirty(),egui::Button::new(format!("{} · {} · {}{}",val(&p,"title"),val(&p,"status"),self.audience(&p),if p["archived"]==true{" · Archived"}else{""}))).clicked(){
                        self.form=PrayerForm::default();next=Some(action("community_prayer_read","shared_prayer",church,json!({"id":val(&p,"id")})));
                    }
                }
                if let Some(after)=self.next.clone(){if ui.add_enabled(!self.dirty(),egui::Button::new("Load more shared requests")).clicked(){next=Some(prayers(church,self.archived,Some(&after)));}}
                if let Some(p)=self.detail.clone(){
                    crate::surface_card(ui).show(ui, |ui|{
                    super::presentation::metadata(ui,&format!("{} | {}",self.audience(&p),val(&p,"status")));super::presentation::title(ui,val(&p,"title"));super::presentation::body(ui,val(&p,"body"));
                    super::body_links::panel(ui,val(&p,"body"),true);
                    if !val(&p,"country").is_empty(){ui.label(format!("Country code: {}",val(&p,"country")));}
                    ui.horizontal_wrapped(|ui|{
                        if p["is_author"]==true{
                            if ui.add_enabled(!self.dirty(),egui::Button::new("Edit my request")).clicked(){if let Some(form)=PrayerForm::from_request(&p){self.form=form;}}
                            let archived=p["archived"]==true;
                            if ui.add_enabled(!self.dirty(),egui::Button::new(if archived{"Restore my request"}else{"Archive my request"})).clicked(){
                                next=Some(action(if archived{"community_prayer_restore"}else{"community_prayer_archive"},"archive_shared_prayer",church,json!({"id":val(&p,"id"),"revision":p["revision"],"archived":!archived})));
                            }
                        }
                        if ui.add_enabled(!self.dirty(),egui::Button::new("Close request")).clicked(){self.detail=None;self.form=PrayerForm::default();}
                    });
                    });
                }
                if self.form.open{
                    ui.separator();ui.strong(if self.form.editing.is_some(){"Edit my shared request"}else{"New explicit shared request"});
                    if self.form.editing.is_some(){
                        ui.label("Original audience is fixed.");
                        ui.horizontal_wrapped(|ui|{for status in ["Active","Answered"]{if ui.selectable_value(&mut self.form.status,status.into(),status).changed(){self.form.dirty=true;}}});
                    }else{
                        ui.horizontal_wrapped(|ui|{for v in ["Church","Group"]{if ui.selectable_value(&mut self.form.visibility,v.into(),v).changed(){self.form.dirty=true;self.form.consent=false;self.form.group.clear();}}});
                        if self.form.visibility=="Group"{
                            let choices:Vec<_>=self.groups.iter().filter(|g|member(g)).cloned().collect();
                            let chosen=choices.iter().find(|g|val(g,"id")==self.form.group).map(|g|val(g,"name")).unwrap_or("Choose participating group");
                            egui::ComboBox::from_id_salt("shared-prayer-group").selected_text(chosen).show_ui(ui,|ui|{
                                for g in &choices{if ui.selectable_value(&mut self.form.group,val(g,"id").into(),val(g,"name")).changed(){self.form.dirty=true;self.form.consent=false;}}
                            });
                            if choices.is_empty(){ui.label("You are not a participant in any group.");}
                        }
                    }
                    ui.label("Title");self.form.dirty|=Church::field(ui,&mut self.form.title,"Shared prayer title",120,false);
                    ui.label("Request");self.form.dirty|=ui.add(egui::TextEdit::multiline(&mut self.form.body).id(Church::field_id("shared-prayer-body")).desired_rows(4).desired_width(ui.available_width()).char_limit(4096)).changed();
                    ui.label("Optional country code (2 letters; no address or coordinates)");self.form.dirty|=Church::field(ui,&mut self.form.country,"Country code",2,false);
                    if self.form.editing.is_none(){
                        self.form.dirty|=ui.checkbox(&mut self.form.consent,"I consent to share this new request with the selected audience.").changed();
                    }
                    ui.horizontal_wrapped(|ui|{
                        let label=if self.form.editing.is_some(){"Save changes"}else{"Share request"};
                        if ui.add_enabled(self.form.valid(&self.groups),egui::Button::new(label)).clicked(){next=self.form.request(church,&self.groups);}
                        if ui.button("Discard request changes").clicked(){self.form=PrayerForm::default();}
                    });
                }
            });
        });
        next
    }
}

#[test]
fn church_v32_community_consent_and_scope(){
    let id="11111111111111111111111111111111";
    let mut c=Community::default();c.groups=vec![json!({"id":id,"name":"Group","is_member":false,"can_manage":true})];
    c.form=PrayerForm::new();c.form.title="Synthetic prayer".into();c.form.body="Fictional text".into();
    assert!(c.form.request("church",&c.groups).is_none());
    c.form.consent=true;c.form.visibility="Group".into();c.form.group=id.into();
    assert!(c.form.request("church",&c.groups).is_none());
    c.groups[0]["is_member"]=json!(true);
    let req=c.form.request("church",&c.groups).unwrap().1;
    assert_eq!(req["visibility"],"Group");assert_eq!(req["group"],id);assert_eq!(req["consent"],true);assert!(req["country"].is_null());
    assert!(PrayerForm::from_request(&json!({"is_author":false})).is_none());
    c.form.dirty=true;assert!(c.dirty());c.clear();assert!(!c.dirty()&&c.groups.is_empty()&&c.prayers.is_empty());
}
#[test]
fn church_v32_exact_v31_community_adapter(){
    use super::request;
    use std::{process::{Child,Command,Stdio},net::{Ipv4Addr,TcpListener,TcpStream},path::PathBuf,time::Duration};
    struct Stop(Child);
    impl Drop for Stop{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
    let exe=std::env::var_os("BIBLEDESK_V31_TEST_EXE").expect("exact v31 service test executable");
    let root=PathBuf::from(std::env::var_os("BIBLEDESK_V31_TEST_ROOT").expect("dedicated scratch path"));
    let db=root.join("native-community.sqlite");assert!(!db.exists(),"fresh synthetic DB");
    let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();let port=listener.local_addr().unwrap().port();drop(listener);
    let proc=Command::new(&exe).args(["serve",db.to_str().unwrap(),&port.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let service=Stop(proc);let mut ready=false;
    for _ in 0..100{if TcpStream::connect((Ipv4Addr::LOCALHOST,port)).is_ok(){ready=true;break;}std::thread::sleep(Duration::from_millis(100));}
    assert!(ready,"local synthetic service startup");
    let call=|token:&str,v:Value|request(port,token,&v);
    let account=|user:&str|{
        let password="synthetic-community-test-only";
        call("",json!({"action":"register","username":user,"password":password})).unwrap();
        let v=call("",json!({"action":"login","username":user,"password":password})).unwrap();
        val(&v,"token").to_owned()
    };
    let owner=account("native_community_owner");let author=account("native_community_author");let outsider=account("native_community_outsider");
    let made=Command::new(&exe).args(["bootstrap",db.to_str().unwrap(),"native_community_owner","Synthetic Community"]).stderr(Stdio::null()).output().unwrap();
    assert!(made.status.success(),"operator bootstrap");
    let stdout=String::from_utf8_lossy(&made.stdout);
    let church=stdout.split_whitespace().last().unwrap();
    for (user,token) in [("native_community_author",&author),("native_community_outsider",&outsider)]{
        let i=call(&owner,json!({"action":"issue","church":church,"recipient":user,"role":"Member","ttl":3600})).unwrap();
        call(token,json!({"action":"redeem","church":church,"token":val(&i,"token"),"accepted":true})).unwrap();
    }
    let g=call(&owner,json!({"action":"group_create","church":church,"name":"Synthetic group"})).unwrap();
    let group=val(&g,"id");
    assert!(call(&author,json!({"action":"group_create","church":church,"name":"Denied"})).is_err());
    call(&owner,json!({"action":"group_member","church":church,"group":group,"recipient":"native_community_author","add":true})).unwrap();
    assert!(call(&owner,json!({"action":"group_roster","church":church,"group":group})).unwrap()["entries"].as_array().unwrap().iter().any(|x|x=="native_community_author"));
    assert!(call(&author,json!({"action":"group_roster","church":church,"group":group})).is_err());
    assert!(call(&outsider,json!({"action":"groups","church":church})).unwrap()["entries"].as_array().unwrap().is_empty());
    let mut c=Community::default();
    let actor_groups=call(&author,json!({"action":"groups","church":church})).unwrap();
    let (next,_)=c.handle("community_groups",actor_groups,church,"Member").unwrap();
    assert_eq!(next.unwrap().1["action"],"shared_prayers");assert!(member(&c.groups[0])&&!can_manage(&c.groups[0]));
    let mut form=PrayerForm::new();form.visibility="Group".into();form.group=group.into();form.title="Synthetic shared request".into();form.body="Fictional test only".into();form.country="US".into();
    assert!(form.request(church,&c.groups).is_none());
    assert!(call(&author,json!({"action":"create_shared_prayer","church":church,"visibility":"Group","group":group,"consent":false,"title":"Denied","body":"Synthetic"})).is_err());
    form.consent=true;let created=call(&author,form.request(church,&c.groups).unwrap().1).unwrap();let id=val(&created,"id");
    let list=call(&author,json!({"action":"shared_prayers","church":church,"include_archived":false})).unwrap();
    c.handle("community_prayers",list,church,"Member").unwrap();assert_eq!(c.prayers.len(),1);assert_eq!(val(&c.prayers[0],"id"),id);
    let v=call(&author,json!({"action":"shared_prayer","church":church,"id":id})).unwrap();
    c.handle("community_prayer_read",v,church,"Member").unwrap();let detail=c.detail.clone().unwrap();assert_eq!(detail["country"],"US");
    assert!(call(&outsider,json!({"action":"shared_prayer","church":church,"id":id})).is_err());
    let owner_view=call(&owner,json!({"action":"shared_prayer","church":church,"id":id})).unwrap();assert!(PrayerForm::from_request(&owner_view).is_none());
    assert!(call(&owner,json!({"action":"edit_shared_prayer","church":church,"id":id,"revision":created["revision"],"title":"Denied","body":"Synthetic","status":"Active"})).is_err());
    let mut edit=PrayerForm::from_request(&detail).unwrap();edit.status="Answered".into();edit.dirty=true;
    let revised=call(&author,edit.request(church,&c.groups).unwrap().1).unwrap();
    assert_eq!(call(&author,json!({"action":"shared_prayer","church":church,"id":id})).unwrap()["status"],"Answered");
    let archived=call(&author,json!({"action":"archive_shared_prayer","church":church,"id":id,"revision":revised["revision"],"archived":true})).unwrap();
    assert!(call(&owner,json!({"action":"shared_prayer","church":church,"id":id})).is_err());
    assert!(call(&author,json!({"action":"shared_prayers","church":church,"include_archived":true})).unwrap()["entries"].as_array().unwrap().iter().any(|p|p["id"]==id&&p["archived"]==true));
    call(&author,json!({"action":"archive_shared_prayer","church":church,"id":id,"revision":archived["revision"],"archived":false})).unwrap();
    assert_eq!(call(&owner,json!({"action":"shared_prayer","church":church,"id":id})).unwrap()["id"],id);
    call(&owner,json!({"action":"group_member","church":church,"group":group,"recipient":"native_community_author","add":false})).unwrap();
    assert!(call(&author,json!({"action":"shared_prayer","church":church,"id":id})).is_err());
    assert!(call(&author,json!({"action":"groups","church":church})).unwrap()["entries"].as_array().unwrap().is_empty());
    assert!(call(&author,json!({"action":"shared_prayers","church":church,"include_archived":true})).unwrap()["entries"].as_array().unwrap().is_empty());
    let mut shared=PrayerForm::new();shared.title="Church audience".into();shared.body="Fictional church request".into();shared.consent=true;
    let church_request=call(&author,shared.request(church,&[]).unwrap().1).unwrap();
    assert_eq!(call(&outsider,json!({"action":"shared_prayer","church":church,"id":church_request["id"]})).unwrap()["visibility"],"Church");
    drop(service);
}


#[test]
fn church_v33_confirmed_prayer_feedback_and_refresh_failure(){
    let mut c=Community::default();
    let empty=json!({"entries":[],"next_after":null});
    // Exact v31 archive/restore success response has only revision.
    let (next,_)=c.handle("community_prayer_restore",json!({"revision":3}),"church","Member").unwrap();
    assert_eq!(next.unwrap().1["action"],"shared_prayers");
    let (next,notice)=c.handle("community_prayers",empty.clone(),"church","Member").unwrap();
    assert!(next.is_none());assert_eq!(notice,"Shared prayer restored.");
    let (_,notice)=c.handle("community_prayers",empty.clone(),"church","Member").unwrap();
    assert_eq!(notice,"Shared prayer list refreshed.");
    c.handle("community_prayer_archive",json!({"revision":4}),"church","Member").unwrap();
    let e=c.failure("community_prayers","Local response timed out.".into());
    assert!(e.starts_with("Shared prayer archived. Follow-up refresh failed."));
    assert!(c.confirmed_notice.is_none()&&!c.prayers_loaded);
    let bad=c.handle("community_prayer_restore",json!({}),"church","Member").unwrap_err();
    let e=c.failure("community_prayer_restore",bad);
    assert!(e.starts_with("Change not confirmed."));assert!(!e.contains("restored."));
    c.handle("community_prayer_edit",json!({"revision":5}),"church","Member").unwrap();
    c.clear();
    assert!(c.confirmed_notice.is_none());
}

#[test]
fn church_v33_confirmed_group_feedback_keeps_existing_refresh_chain(){
    let mut c=Community::default();let id="11111111111111111111111111111111";
    let (next,_)=c.handle("community_group_create",json!({"id":id}),"church","Owner").unwrap();
    assert_eq!(next.unwrap().1["action"],"groups");
    let (next,_)=c.handle("community_groups_changed",json!({"entries":[{"id":id,"name":"Fictional sensitive title","is_member":true,"can_manage":true}]}),"church","Owner").unwrap();
    assert_eq!(next.unwrap().1["action"],"group_roster");
    let (next,_)=c.handle("community_roster_changed",json!({"entries":["fictional_user"]}),"church","Owner").unwrap();
    assert_eq!(next.unwrap().1["action"],"shared_prayers");
    let (_,notice)=c.handle("community_prayers",json!({"entries":[],"next_after":null}),"church","Owner").unwrap();
    assert_eq!(notice,"Group created.");
    c.handle("community_group_remove",json!({"updated":true}),"church","Owner").unwrap();
    let failed=c.failure("community_groups_changed","Unavailable: check membership.".into());
    assert!(failed.starts_with("Member removed from group. Follow-up refresh failed."));
    assert!(!failed.contains("Fictional sensitive title")&&!failed.contains("fictional_user"));
}
