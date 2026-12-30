//! Explicit read-only edition window. Local reader, annotations and
//! selected edition remain unchanged. One worker owns the read capability.
use bibledesk_api::private_editions_client::{EditionBoot,EditionClient,EditionView,Chapter,Comparison,Cell,Problem,WebOptionalView};
use bibledesk_native_reader::Passage;
use bibledesk_api::private_editions::cache::{install_web,open_web,open_local_six,InstallResult};
#[cfg(feature="clean-distribution")] use bibledesk_api::private_editions::cache::open_installed_reviewed;
use std::path::PathBuf;
use eframe::egui::{self,RichText};
use std::{sync::mpsc::{self,Receiver,SyncSender,TryRecvError},thread,time::{Duration,Instant}};
#[derive(Clone,PartialEq,Eq)] struct Coordinate {book:String,chapter:u16}
enum Request {OptionalWeb,DownloadWeb{journal:PathBuf},Chapter{generation:u64,id:String,at:Coordinate},Compare{generation:u64,ids:Vec<String>,at:Coordinate},LoadCatalog{generation:u64,id:String}}
enum Content {Chapter(Chapter),Compare(Comparison)}
enum Reply {Ready(Vec<EditionView>),Held,Read(u64,Result<Content,Problem>),OptionalWeb(Result<Option<WebOptionalView>,Problem>),Downloaded(Result<InstallResult,Problem>),Catalog(u64,Result<(String,bibledesk_native_reader::catalog::Catalog),Problem>)}
struct Worker {commands:SyncSender<Request>,replies:Receiver<Reply>}
fn build_catalog_from_reader(reader:&bibledesk_api::private_editions::PrivateEditionReader,id:&str)->Result<bibledesk_native_reader::catalog::Catalog,Problem>{
    use std::fmt::Write as _;
    #[derive(serde::Deserialize)]
    struct ManifestBooks{book_order:Vec<String>}
    let manifest:ManifestBooks=serde_json::from_slice(include_bytes!("../../../../private-us-editions-manifest.json")).map_err(|_|Problem::Unverified)?;
    let pack = reader.editions().find(|p| p.id == id).ok_or(Problem::Unverified)?;
    #[cfg(feature="clean-distribution")]
    if id == "WEB" {
        // The dated starter is a reserved publisher edition, never a TSV import.
        return super::bundled::edition(super::bundled::STARTER_WEB).map_err(|_| Problem::Unverified);
    }
    let catalog_id = if cfg!(feature="clean-distribution") {
        super::bundled::reviewed_key(id, &pack.sha256).ok_or(Problem::Unverified)?
    } else { id.to_owned() };
    let mut tsv=String::from("edition\tbook\tchapter\tverse\ttext\n");
    let mut rows = 0usize;
    for book in &manifest.book_order{
        let mut ch=1u16;
        while let Ok(chapter)=reader.chapter(id,book,ch){
            for v in chapter.verses{
                if let Some(text)=v.text{
                    rows += 1;
                    writeln!(tsv,"{catalog_id}\t{book}\t{ch}\t{}\t{text}",v.verse).map_err(|_|Problem::Unverified)?;
                }
            }
            ch=ch.checked_add(1).ok_or(Problem::Unverified)?;
        }
    }
    if rows != pack.nonblank { return Err(Problem::Unverified); }
    bibledesk_native_reader::catalog::Catalog::parse(&tsv).map_err(|_|Problem::Unverified)
}
#[cfg(feature="clean-distribution")]
pub(super) fn reopen_installed(key: &str) -> std::io::Result<bibledesk_native_reader::catalog::Catalog> {
    let unavailable = || std::io::Error::other("Exact installed edition unavailable. Original notes retained.");
    let (id, digest) = super::bundled::reviewed_parts(key).ok_or_else(unavailable)?;
    let folder = installed_source_folder(&std::env::current_exe()?).ok_or_else(unavailable)?;
    let reader = open_installed_reviewed(&folder, super::bundled::starter_bytes())?;
    if !reader.editions().any(|p| p.id == id && p.sha256 == digest) { return Err(unavailable()); }
    build_catalog_from_reader(&reader, id).map_err(|_| unavailable())
}
const INSTALLER_PACK_DIRECTORY:&str="approved-private-us-editions";
// Installation assets are separate from the user-selected BIBLELIBRARY journal.
// This path is only a discovery hint; exact private admission happens on Open.
fn installed_source_folder(exe:&std::path::Path)->Option<PathBuf>{
    if !exe.is_absolute(){return None;}
    Some(exe.parent()?.join(INSTALLER_PACK_DIRECTORY))
}
enum CacheReply {Install(Result<InstallResult,()>),Read(u64,Result<Chapter,()>)}
pub(crate) struct PrivateEditionsPanel {
    active:bool,open:bool,opener_id:Option<egui::Id>,worker:Option<Worker>,editions:Vec<EditionView>,local_folder:String,local_mode:bool,
    current:Option<Coordinate>,revealed:Option<Passage>,chosen:String,compare:Vec<String>,generation:u64,
    loading:bool,content:Option<Content>,pending_catalog:Option<(String,bibledesk_native_reader::catalog::Catalog)>,journal:PathBuf,cache_path:String,cache_worker:Option<Receiver<CacheReply>>,cache_notice:&'static str,optional_web:Option<WebOptionalView>,message:&'static str,deadline:Option<Instant>,
}
impl Default for PrivateEditionsPanel {
    fn default()->Self{Self{active:false,open:false,opener_id:None,worker:None,editions:Vec::new(),local_folder:String::new(),local_mode:false,current:None,revealed:None,chosen:"ASV".into(),compare:vec!["ASV".into(),"WEB".into()],generation:0,loading:false,content:None,pending_catalog:None,journal:PathBuf::new(),cache_path:String::new(),cache_worker:None,cache_notice:"",optional_web:None,message:"",deadline:None}}
}
impl PrivateEditionsPanel {
    pub(crate) fn from_pipe(journal:PathBuf)->Self{
        let (send,receive)=mpsc::sync_channel(1);
        let _=thread::Builder::new().name("bibledesk-edition-bootstrap".into()).spawn(move||{
            use std::io::IsTerminal;
            let input=std::io::stdin();
            let r=if input.is_terminal(){Err(())}else{EditionBoot::read_private_pipe(input.lock()).map_err(|_|())};
            let _=send.send(r);
        });
        Self::from_boot_receiver(journal,receive)
    }
    pub(crate) fn from_boot_receiver(journal:PathBuf,boot:Receiver<Result<EditionBoot,()>>)->Self{
        let (commands,requests)=mpsc::sync_channel(1);let (send,replies)=mpsc::sync_channel(1);
        let mut state=Self{active:true,open:false,journal,message:"Waiting for the reviewed edition service…",deadline:Some(Instant::now()+Duration::from_secs(8)),..Self::default()};
        if thread::Builder::new().name("bibledesk-private-editions".into()).spawn(move||{
            let client=boot.recv_timeout(Duration::from_secs(3)).ok().and_then(Result::ok).and_then(|b|EditionClient::connect(b).ok());
            let Some(client)=client else{let _=send.send(Reply::Held);return;};
            if send.send(Reply::Ready(client.editions())).is_err(){return;}
            while let Ok(req)=requests.recv(){
                let reply=match req{
                    Request::OptionalWeb=>Reply::OptionalWeb(client.optional_web()),
                    Request::DownloadWeb{journal}=>Reply::Downloaded(client.download_web(&journal)),
                    Request::Chapter{generation,id,at}=>Reply::Read(generation,client.chapter(&id,&at.book,at.chapter).map(Content::Chapter)),
                    Request::Compare{generation,ids,at}=>Reply::Read(generation,client.compare(&ids,&at.book,at.chapter).map(Content::Compare)),
                    Request::LoadCatalog{generation,..}=>Reply::Catalog(generation,Err(Problem::Unavailable))
                };
                if send.send(reply).is_err(){break;}
            }
        }).is_ok(){state.worker=Some(Worker{commands,replies});}else{state.message="Edition service unavailable.";}
        state
    }
    pub(crate) fn offline(journal:PathBuf)->Self{
        Self{active:true,open:false,journal,message:"Offline edition cache. No network or sign-in required.",..Self::default()}
    }
    fn open_installed_sources(&mut self){
        let Some(folder)=std::env::current_exe().ok().and_then(|exe|installed_source_folder(&exe))else{
            self.message="Installed edition location unavailable. No source admitted.";return;
        };
        if !folder.is_dir(){
            self.message="No approved optional edition pack is installed. Your personal reader is unchanged.";return;
        }
        self.local_folder=folder.to_string_lossy().into_owned();
        self.open_local_sources_mode(true);
    }
    fn open_local_sources(&mut self){self.open_local_sources_mode(false);}
    fn open_local_sources_mode(&mut self,installed:bool){
        if self.worker.is_some()||self.cache_worker.is_some()||self.loading{return;}
        let source=PathBuf::from(self.local_folder.trim().trim_matches('"'));
        let (commands,requests)=mpsc::sync_channel(1);let (send,replies)=mpsc::sync_channel(1);
        self.invalidate();
        self.editions.clear();
        self.optional_web=None;
        self.message=if installed&&cfg!(feature="clean-distribution"){"Checking installed optional sources against approved exact registry…"}else{"Checking all five exact local source files…"};
        self.deadline=Some(Instant::now()+Duration::from_secs(60));
        self.local_mode=true;
        if thread::Builder::new().name("bibledesk-local-six-editions".into()).spawn(move||{
            #[cfg(feature="clean-distribution")]
            let result=if installed{open_installed_reviewed(&source,super::bundled::starter_bytes())}else{open_local_six(&source)};
            #[cfg(not(feature="clean-distribution"))]
            let result=open_local_six(&source);
            let Ok(reader)=result else{let _=send.send(Reply::Held);return;};
            let views=reader.editions().map(|p|EditionView{id:p.id.clone(),title:p.title.clone(),
                pack_sha256:p.sha256.clone(),publisher_edition:p.source.publisher_edition.clone(),
                rights_context:p.source.rights_context.clone(),attribution:p.source.attribution.clone()}).collect();
            if send.send(Reply::Ready(views)).is_err(){return;}
            while let Ok(req)=requests.recv(){
                let reply=match req{
                    Request::Chapter{generation,id,at}=>Reply::Read(generation,reader.chapter(&id,&at.book,at.chapter)
                        .map_err(|_|Problem::Unavailable).and_then(|c|serde_json::to_value(c).and_then(serde_json::from_value).map(Content::Chapter).map_err(|_|Problem::Unverified))),
                    Request::Compare{generation,ids,at}=>Reply::Read(generation,reader.compare(&ids.iter().map(String::as_str).collect::<Vec<_>>(),&at.book,at.chapter)
                        .map_err(|_|Problem::Unavailable).and_then(|c|serde_json::to_value(c).and_then(serde_json::from_value).map(Content::Compare).map_err(|_|Problem::Unverified))),
                    Request::OptionalWeb=>Reply::OptionalWeb(Ok(None)),
                    Request::DownloadWeb{..}=>Reply::Downloaded(Err(Problem::Unavailable)),
                    Request::LoadCatalog{generation,id}=>Reply::Catalog(generation,build_catalog_from_reader(&reader,&id).map(|c|(id,c))),
                };
                if send.send(reply).is_err(){break;}
            }
        }).is_ok(){self.worker=Some(Worker{commands,replies});}else{self.deadline=None;self.local_mode=false;self.message="Could not start local source verification.";}
    }
    fn close_local_sources(&mut self){
        if self.local_mode{
            self.worker=None;self.deadline=None;self.loading=false;self.local_mode=false;
            self.pending_catalog=None;
            self.editions.clear();self.invalidate();self.message="Local sources closed. Local reader unchanged.";
        }
    }
    fn cache_install(&mut self){
        if self.cache_worker.is_some()||self.loading{return;}
        let path=PathBuf::from(self.cache_path.trim().trim_matches('"'));let journal=self.journal.clone();
        let(tx,rx)=mpsc::sync_channel(1);
        if thread::Builder::new().name("bibledesk-private-cache-install".into()).spawn(move||{
            let result=install_web(&path,&journal).map_err(|_|());let _=tx.send(CacheReply::Install(result));
        }).is_ok(){self.cache_worker=Some(rx);self.cache_notice="Verifying exact reviewed WEB file…";}else{self.cache_notice="Could not start private cache verification.";}
    }
    fn cache_read(&mut self){
        if self.cache_worker.is_some()||self.loading{return;}
        let Some(at)=self.current.clone()else{return;};self.invalidate();let generation=self.generation;
        let journal=self.journal.clone();let(tx,rx)=mpsc::sync_channel(1);
        if thread::Builder::new().name("bibledesk-private-cache-read".into()).spawn(move||{
            let result=open_web(&journal).map_err(|_|()).and_then(|reader|reader.chapter("WEB",&at.book,at.chapter).map_err(|_|())).map(|v|Chapter{api:v.api,edition:v.edition,book:v.book,chapter:v.chapter,pack_sha256:v.pack_sha256,verses:v.verses.into_iter().map(|v|bibledesk_api::private_editions_client::Verse{verse:v.verse,text:v.text}).collect()});
            let _=tx.send(CacheReply::Read(generation,result));
        }).is_ok(){self.cache_worker=Some(rx);self.cache_notice="Opening exact offline WEB chapter…";}else{self.cache_notice="Could not start private cache reader.";}
    }
    fn check_optional(&mut self){
        if self.loading||self.cache_worker.is_some()||self.editions.is_empty(){return;}
        self.optional_web=None;
        if self.worker.as_ref().is_some_and(|w|w.commands.try_send(Request::OptionalWeb).is_ok()){self.loading=true;self.cache_notice="Checking reviewed optional packs…";}
    }
    fn download_web(&mut self){
        if self.loading||self.cache_worker.is_some()||self.optional_web.is_none(){return;}
        if self.worker.as_ref().is_some_and(|w|w.commands.try_send(Request::DownloadWeb{journal:self.journal.clone()}).is_ok()){
            self.loading=true;self.cache_notice="Downloading exact reviewed WEB to this private offline cache…";
        }
    }
    fn invalidate(&mut self){self.content=None;self.revealed=None;self.generation=self.generation.wrapping_add(1);}
    fn poll(&mut self){
        match self.cache_worker.as_ref().map(|w|w.try_recv()){
            Some(Ok(CacheReply::Install(v)))=>{
                self.cache_worker=None;self.cache_notice=match v{Ok(InstallResult::Installed)=>"Reviewed WEB installed for private offline reading.",Ok(InstallResult::AlreadyVerified)=>"Existing exact WEB cache already verified.",Err(_)=>"WEB file unavailable, not exact, or cache changed. Existing files left intact."};
            }
            Some(Ok(CacheReply::Read(g,v)))=>{
                self.cache_worker=None;
                if g==self.generation{match v{Ok(ch)=>{self.content=Some(Content::Chapter(ch));self.cache_notice="Exact cached WEB chapter verified offline.";self.message="Offline private WEB source.";}Err(_)=>{self.content=None;self.cache_notice="Cached WEB missing or altered; no substitute text.";}}}
                else{self.cache_notice="Reading selection changed. Choose Read cached WEB again.";}
            }
            Some(Err(TryRecvError::Disconnected))=>{self.cache_worker=None;self.cache_notice="Private cache operation unavailable.";}
            _=>{}
        }
        let result=self.worker.as_ref().map(|w|w.replies.try_recv());
        match result{
            Some(Ok(Reply::Ready(editions)))=>{self.editions=editions;self.deadline=None;
                if !self.editions.iter().any(|e|e.id==self.chosen){if let Some(e)=self.editions.first(){self.chosen=e.id.clone();}}
                self.compare.retain(|id|self.editions.iter().any(|e|&e.id==id));
                if self.compare.len()<2{self.compare=self.editions.iter().take(2).map(|e|e.id.clone()).collect();}
                self.message=if self.local_mode{"Exact reviewed local sources verified. Only installed admitted choices are shown; US editions."}else{"Edition sources verified. Select a chapter or comparison."};}
            Some(Ok(Reply::Held))|Some(Err(TryRecvError::Disconnected))=>{
                self.worker=None;self.deadline=None;self.loading=false;self.content=None;self.editions.clear();self.optional_web=None;self.message=if self.local_mode{"Local source directory incomplete, changed, or unavailable. No text admitted."}else{"Edition service unavailable. Local reader unchanged."};self.local_mode=false;
            }
            Some(Ok(Reply::OptionalWeb(v)))=>{
                self.loading=false;
                match v{Ok(Some(m))=>{self.optional_web=Some(m);self.cache_notice="Reviewed WEB available from this private host. Choose Download explicitly.";}
                    Ok(None)|Err(_)=>{self.optional_web=None;self.cache_notice="Reviewed optional WEB unavailable. Local import is still available.";}}
            }
            Some(Ok(Reply::Downloaded(v)))=>{
                self.loading=false;self.optional_web=None;
                self.cache_notice=match v{Ok(InstallResult::Installed)=>"Exact WEB downloaded and installed. Offline reading available.",Ok(InstallResult::AlreadyVerified)=>"Existing exact WEB cache verified. Offline reading available.",Err(_)=>"Download not admitted or existing cache changed. Nothing overwritten."};
            }
            Some(Ok(Reply::Read(g,r)))=>{
                self.loading=false;
                if g==self.generation{match r{
                    Ok(content)=>{self.content=Some(content);self.message="Exact private source response verified.";}
                    Err(_)=>{self.content=None;self.message="Source chapter unavailable or changed. No substitute text.";}
                }}else{self.message="Reading selection changed. Choose Load again.";}
            }
            Some(Ok(Reply::Catalog(g,r)))=>{
                self.loading=false;
                if g==self.generation{match r{
                    Ok(item)=>{self.pending_catalog=Some(item);self.message="";}
                    Err(_)=>{self.message="Source edition unavailable or unverified. Current reader unchanged.";}
                }}else{self.message="Edition selection changed. Choose Open again.";}
            }
            _=>{}
        }
        if self.deadline.is_some_and(|d|Instant::now()>=d){
            self.worker=None;self.deadline=None;self.editions.clear();self.content=None;self.loading=false;self.message="Edition verification timed out. Local reader unchanged.";self.local_mode=false;
        }
    }
    fn submit(&mut self,ids:Option<Vec<String>>){
        if self.loading||self.cache_worker.is_some()||self.editions.is_empty(){return;}
        let Some(at)=self.current.clone()else{return;};self.invalidate();
        let request=match ids{
            None=>Request::Chapter{generation:self.generation,id:self.chosen.clone(),at},
            Some(ids)=>{if !(2..=5).contains(&ids.len()){return;}Request::Compare{generation:self.generation,ids,at}}
        };
        if self.worker.as_ref().is_some_and(|w|w.commands.try_send(request).is_ok()){self.loading=true;self.message="Loading edition…";}else{self.message="Edition service unavailable.";}
    }
    pub(crate) fn active(&self)->bool{self.active}
    pub(crate) fn admitted_ids(&self) -> Vec<String> {
        // The remote worker can compare chapters but cannot supply a reader catalog.
        if !self.local_mode { return Vec::new(); }
        self.editions.iter().map(|e| e.id.clone()).collect()
    }
    pub(crate) fn check_installed(&mut self) {
        self.open = true;
        if self.worker.is_none() && self.cache_worker.is_none() && !self.loading {
            self.open_installed_sources();
        }
    }
    pub(crate) fn take_open_catalog(&mut self)->Option<(String,bibledesk_native_reader::catalog::Catalog)>{self.pending_catalog.take()}
    pub(crate) fn request_open_in_reader(&mut self,id:&str){
        if self.loading||self.cache_worker.is_some()||!self.editions.iter().any(|e|e.id==id){
            self.message="Edition unavailable or unverified. Current reader and notes unchanged.";
            return;
        }
        self.pending_catalog=None;
        self.generation=self.generation.wrapping_add(1);
        let request=Request::LoadCatalog{generation:self.generation,id:id.to_owned()};
        if self.worker.as_ref().is_some_and(|w|w.commands.try_send(request).is_ok()){
            self.loading=true;
            self.message="Loading verified edition for main reader…";
        }else{
            self.message="Edition service unavailable.";
        }
    }
    pub(crate) fn toolbar(&mut self,ui:&mut egui::Ui){
        if self.active {
            let btn=ui.button("Editions…");
            btn.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,ui.is_enabled(),"Open edition reading and comparison"));
            if btn.clicked(){self.open=true;}
            if self.open {self.opener_id=Some(btn.id);}
        }
    }
    pub(crate) fn render(&mut self,ui:&mut egui::Ui,passage:&Passage,prefs:&super::preferences::Options){
        if !self.active{return;}
        let at=Coordinate{book:passage.book.clone(),chapter:passage.chapter};
        if self.current.as_ref()!=Some(&at){self.current=Some(at);self.invalidate();if !self.editions.is_empty(){self.message="Current reader chapter changed. Choose Load again.";}}
        self.poll();
        if self.deadline.is_some()||self.loading||self.cache_worker.is_some(){ui.ctx().request_repaint_after(Duration::from_millis(100));}
        // The owning Session supplies one shared compact utility strip.
        if !self.open{return;}
        let mut open=self.open;
        let mut dismiss=false;
        let popup_open=egui::Popup::is_any_open(ui.ctx())||ui.ctx().any_popup_open();
        if !popup_open&&ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){dismiss=true;}
        // The window has its own UI. Use reader styling without changing global chrome.
        let mut themed = ui.new_child(egui::UiBuilder::new());
        super::surface_style(&mut themed, prefs.night);
        let bounds = ui.available_rect_before_wrap().shrink(8.);
        let size = bounds.size().min(egui::vec2(1080., 840.));
        egui::Window::new("Edition reading & comparison").open(&mut open)
            .frame(egui::Frame::window(themed.style()))
            .title_frame(egui::Frame::window(&ui.ctx().global_style()))
            .constrain_to(bounds).max_size(bounds.size()).default_size(size)
            .default_pos(bounds.center() - size * 0.5).resizable(true).vscroll(true)
            .show(ui.ctx(),|ui|{
            ui.set_style(themed.style().clone());
            ui.horizontal_wrapped(|ui|{
                ui.heading(format!("{} {} • selected verse {}",passage.book,passage.chapter,passage.verse));
                let close=ui.button("Close editions");
                close.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,ui.is_enabled(),"Close edition reading and comparison (Escape)"));
                if close.clicked(){dismiss=true;}
            });
            ui.label("Read-only private source review. Your local edition and Notebook remain unchanged.");
            ui.label(self.message);
            egui::CollapsingHeader::new(if cfg!(feature="clean-distribution"){"Optional reviewed editions"}else{"Open five reviewed local editions"}).default_open(true).show(ui,|ui|{
                ui.label("Open installed editions or choose a folder containing the verified source files. Reading works offline.");
                ui.small(if cfg!(feature="clean-distribution"){"Compare WEB Classic with installed editions of ASV, Darby, Young’s Literal and Berean Standard."}else{"ASV, WEB Classic, DBY, YLT, BSB. All five must pass exact source checks; no substitution."});
                if self.local_mode{
                    if ui.button("Close local sources").clicked(){self.close_local_sources();}
                }else if self.worker.is_some(){ui.small("Local opening is unavailable while a private host session is active.");}
                else{
                    if ui.add_enabled(!self.loading&&self.cache_worker.is_none(),egui::Button::new(if cfg!(feature="clean-distribution"){"Open installed optional editions (verify exact files)"}else{"Open installed editions (verify all five)"})).clicked(){self.open_installed_sources();}
                    ui.small("If no approved installer pack is present, BibleDesk reports it unavailable without changing your library. The normal WEB Classic reader remains available.");
                    ui.separator();
                    let folder_label=ui.label("Advanced: choose exact reviewed local source folder");
                    ui.horizontal_wrapped(|ui|{
                        ui.add(egui::TextEdit::singleline(&mut self.local_folder).hint_text("Full local source folder path").desired_width(300.)).labelled_by(folder_label.id);
                        let choose=ui.button("Choose source folder via web.json…");
                        choose.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,ui.is_enabled(),"Choose local source folder via web.json"));
                        if choose.clicked(){match browse_web(){Ok(Some(path))=>{if let Some(parent)=PathBuf::from(path).parent(){self.local_folder=parent.to_string_lossy().into_owned();}},Ok(None)=>{},Err(_)=>self.message="Browse unavailable. Enter a full local folder path."}}
                    });
                    if ui.add_enabled(!self.loading&&self.cache_worker.is_none()&&!self.local_folder.trim().is_empty(),egui::Button::new("Verify and open five US editions")).clicked(){self.open_local_sources();}
                }
            });
            ui.collapsing("Optional offline WEB pack",|ui|{
                ui.label("Install only the reviewed WEB source from an explicitly selected local web.json. It stays on this device. No account or network required.");
                ui.horizontal_wrapped(|ui|{
                    let cache_edit=ui.add(egui::TextEdit::singleline(&mut self.cache_path).hint_text("Full local web.json path").desired_width(250.));
                    cache_edit.widget_info(||egui::WidgetInfo::labeled(egui::Role::TextInput,ui.is_enabled(),"Local reviewed web.json file path"));
                    let browse=ui.button("Browse…");
                    browse.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,ui.is_enabled(),"Browse for reviewed local web.json file"));
                    if browse.clicked(){match browse_web(){Ok(Some(path))=>self.cache_path=path,Ok(None)=>{},Err(_)=>self.cache_notice="Browse unavailable. Enter a full local path."}}
                });
                let available=self.cache_worker.is_none()&&!self.loading;
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(available&&!self.cache_path.trim().is_empty(),egui::Button::new("Install reviewed WEB")).clicked(){self.cache_install();}
                    if ui.add_enabled(available,egui::Button::new("Read cached WEB chapter")).clicked(){self.cache_read();}
                });
                if self.cache_worker.is_some(){ui.spinner();}
                ui.label(self.cache_notice);
                if !self.editions.is_empty()&&!self.local_mode{
                    if ui.add_enabled(available,egui::Button::new("Check optional WEB from private host")).clicked(){self.check_optional();}
                    if let Some(m)=&self.optional_web{
                        ui.small(format!("Reviewed WEB • {} bytes • {}",m.bytes,m.attribution));ui.small(&m.rights_context);
                        if ui.add_enabled(available,egui::Button::new("Download reviewed WEB to this device")).clicked(){self.download_web();}
                    }
                }
                ui.small("This cache is WEB only. The five-source local reader above uses the exact files in place. No automatic download.");
            });
            if !self.editions.is_empty(){
                let mut new=self.chosen.clone();
                let edition_label=ui.label("Edition to read");
                egui::ComboBox::from_id_salt("private-edition-select").selected_text(&new).show_ui(ui,|ui|{
                    for e in &self.editions{ui.selectable_value(&mut new,e.id.clone(),format!("{} — {}",e.id,e.title));}
                }).response.labelled_by(edition_label.id);
                if new!=self.chosen{self.chosen=new;self.invalidate();}
                if let Some(e)=self.editions.iter().find(|e|e.id==self.chosen){
                    ui.small(format!("{} • {}",e.publisher_edition,e.attribution));ui.small(&e.rights_context);
                }
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(!self.loading&&self.cache_worker.is_none(),egui::Button::new("Read current chapter")).clicked(){self.submit(None);}
                    if ui.add_enabled(!self.loading&&self.cache_worker.is_none()&&self.local_mode,egui::Button::new("Open in main reader")).clicked(){
                        let id=self.chosen.clone();
                        self.request_open_in_reader(&id);
                    }
                });
                ui.separator();ui.label("Compare source-numbered verses");
                let mut selection=self.compare.clone();
                ui.horizontal_wrapped(|ui|{for e in &self.editions{
                    let mut selected=selection.contains(&e.id);
                    let cb=ui.checkbox(&mut selected,&e.id);
                    cb.widget_info(||egui::WidgetInfo::selected(egui::Role::CheckBox,ui.is_enabled(),selected,format!("Compare edition {}",e.id)));
                    if cb.changed(){if selected{selection.push(e.id.clone());}else{selection.retain(|v|v!=&e.id);}}
                }});
                // Stable canonical source ordering, independent of checkbox timing.
                let selection=self.editions.iter().filter(|e|selection.contains(&e.id)).map(|e|e.id.clone()).collect::<Vec<_>>();
                if selection!=self.compare{self.compare=selection;self.invalidate();}
                if ui.add_enabled(!self.loading&&self.cache_worker.is_none()&&(2..=5).contains(&self.compare.len()),egui::Button::new("Compare selected editions")).clicked(){self.submit(Some(self.compare.clone()));}
                if self.loading{ui.spinner();}
                ui.separator();
            }
            // A single scroll area keeps long controls and the full chapter reachable.
            match &self.content{
                    Some(Content::Chapter(c))=>{
                        ui.heading(format!("{} • {} {}",c.edition,c.book,c.chapter));
                        ui.small(format!("Reviewed private publisher snapshot • pack {}…",&c.pack_sha256[..12]));
                        for v in &c.verses{ui.group(|ui|{
                            let title=format!("{}",v.verse);
                            if v.verse==passage.verse{ui.label(RichText::new(title).strong());}else{ui.small(title);}
                            if let Some(value)=&v.text{ui.label(value);}else{ui.label("Explicit blank in this source.");}
                        });}
                    }
                    Some(Content::Compare(c))=>{
                        ui.label(&c.coordinate_notice);
                        ui.horizontal_wrapped(|ui|{for(id,sha)in c.editions.iter().zip(&c.pack_sha256){ui.small(format!("{id} {}…",&sha[..12]));}});
                        let font = egui::FontId::new(prefs.size, prefs.reading(ui.ctx()));
                        for row in &c.rows {
                            let selected = c.book == passage.book && c.chapter == passage.chapter
                                && row.verse == passage.verse;
                            let mut frame = egui::Frame::group(ui.style());
                            if selected {
                                frame = frame.fill(ui.visuals().selection.bg_fill)
                                    .stroke(ui.visuals().selection.stroke);
                            }
                            frame.show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let title = if selected { "Selected verse" } else { "Verse" };
                                let heading = ui.strong(format!("{title} {}", row.verse));
                                // Reveal the top, even when six readings exceed a whole screen.
                                if selected && !ui.is_sizing_pass() && self.revealed.as_ref() != Some(passage) {
                                    heading.scroll_to_me_animation(Some(egui::Align::Min), egui::style::ScrollAnimation::none());
                                    self.revealed = Some(passage.clone());
                                }
                                for cell in &row.cells {
                                    let (edition, text) = match cell {
                                        Cell::Text { edition, text } => (edition, text.as_str()),
                                        Cell::ExplicitBlank { edition } => (edition, "Explicit blank in this source."),
                                        Cell::Absent { edition } => (edition, "Numbered coordinate absent from this source."),
                                    };
                                    let line = RichText::new(format!("{edition}  {text}")).font(font.clone());
                                    ui.add(egui::Label::new(line).wrap());
                                }
                            });
                        }
                    }
                    None=>{}
            }
        });
        open &= !dismiss;
        if !open&&self.open{
            self.invalidate();
            if let Some(id)=self.opener_id.take(){ui.ctx().memory_mut(|m|m.request_focus(id));}
        }
        self.open=open;
    }
}

#[cfg(windows)]
fn browse_web()->std::io::Result<Option<String>>{
    use windows_sys::Win32::UI::{Controls::Dialogs::*,Input::KeyboardAndMouse::GetActiveWindow};
    let owner=unsafe{GetActiveWindow()};
    if owner.is_null(){return Err(std::io::Error::other("Browse requires active app."));}
    let filter:Vec<u16>="Reviewed WEB JSON (web.json)\0web.json\0\0".encode_utf16().collect();
    let title:Vec<u16>="Choose reviewed local WEB pack\0".encode_utf16().collect();let mut name=vec![0u16;32768];
    let mut request=OPENFILENAMEW{lStructSize:std::mem::size_of::<OPENFILENAMEW>() as u32,hwndOwner:owner,lpstrFilter:filter.as_ptr(),nFilterIndex:1,
        lpstrFile:name.as_mut_ptr(),nMaxFile:name.len() as u32,lpstrTitle:title.as_ptr(),
        Flags:OFN_EXPLORER|OFN_FILEMUSTEXIST|OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR|OFN_DONTADDTORECENT|OFN_NODEREFERENCELINKS|OFN_NONETWORKBUTTON|OFN_HIDEREADONLY,..Default::default()};
    if unsafe{GetOpenFileNameW(&mut request)}==0{return if unsafe{CommDlgExtendedError()}==0{Ok(None)}else{Err(std::io::Error::other("Browse unavailable."))};}
    let end=name.iter().position(|&u|u==0).ok_or_else(||std::io::Error::other("Path too long."))?;
    Ok(Some(String::from_utf16(&name[..end]).map_err(std::io::Error::other)?))
}
#[cfg(not(windows))] fn browse_web()->std::io::Result<Option<String>>{Err(std::io::Error::other("Use a full local path."))}

#[cfg(test)]
mod startup_tests {
    use super::*;
    #[test]
    fn compare_reveals_selected_verse_once() {
        use bibledesk_api::private_editions_client::CompareRow;
        for (width, height, night) in [(1280., 672., false), (1024., 576., true)] {
            let ctx = egui::Context::default();
            ctx.global_style_mut(|style| style.animation_time = 0.);
            let mut prefs = super::super::preferences::Options::default();
            prefs.night = night;
            prefs.mono = night;
            prefs.size = if night { 24. } else { 20. };
            let mut panel = PrivateEditionsPanel::offline(PathBuf::new());
            panel.open = true;
            panel.current = Some(Coordinate { book: "John".into(), chapter: 3 });
            let editions: Vec<_> = (1..=6).map(|n| format!("QA{n}")).collect();
            panel.local_mode = true;
            panel.compare = editions.clone();
            panel.chosen = editions[0].clone();
            panel.editions = editions.iter().map(|id| EditionView {
                id: id.clone(), title: id.clone(), pack_sha256: "0".repeat(64),
                publisher_edition: "Fixture".into(), rights_context: String::new(), attribution: String::new(),
            }).collect();
            panel.content = Some(Content::Compare(Comparison {
                book: "John".into(), chapter: 3, schema: String::new(), catalog_sha256: String::new(),
                coordinate_notice: "Fixture".into(), pack_sha256: vec!["0".repeat(64); 6],
                rows: (1..=20).map(|verse| CompareRow {
                    verse, cells: editions.iter().map(|id| match (verse, id.as_str()) {
                        (17, "QA5") => Cell::ExplicitBlank { edition: id.clone() },
                        (17, "QA6") => Cell::Absent { edition: id.clone() },
                        _ => Cell::Text { edition: id.clone(), text: format!("Fixture {verse}") },
                    }).collect(),
                }).collect(), editions,
            }));
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            let mut frame = |verse, wheel| {
                let mut input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                input.events.push(egui::Event::PointerMoved(screen.center()));
                if wheel {
                    input.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0., 140.),
                        phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let at = Passage { edition: "WEB".into(), book: "John".into(), chapter: 3, verse };
                let output = ctx.run_ui(input, |ui| panel.render(ui, &at, &prefs));
                let mut y = None;
                let mut count = 0;
                for shape in &output.shapes {
                    if let egui::Shape::Text(t) = &shape.shape {
                        if t.galley.text() == format!("Selected verse {verse}") && shape.clip_rect.contains(t.pos) {
                            y = Some(t.pos.y);
                        }
                        if t.galley.text().ends_with(&format!("  Fixture {verse}")) || (verse == 17 &&
                            matches!(t.galley.text(), "QA5  Explicit blank in this source." |
                                "QA6  Numbered coordinate absent from this source.")) {
                            let ink = if night { (239, 235, 226) } else { (47, 43, 37) };
                            let color = t.override_text_color.unwrap_or(t.fallback_color);
                            assert_eq!((color.r(), color.g(), color.b()), ink);
                            assert_eq!(t.galley.job.sections[0].format.font_id.size, prefs.size);
                            assert_eq!(t.galley.job.sections[0].format.font_id.family == egui::FontFamily::Monospace, night);
                            if shape.clip_rect.contains_rect(t.galley.rect.translate(t.pos.to_vec2())) { count += 1; }
                        }
                    }
                }
                output.drop_without_applying_deltas();
                (y, count)
            };
            for _ in 0..4 { frame(16, false); }
            let (top, lines) = frame(16, false);
            assert_eq!(lines, 6);
            frame(16, true);
            for _ in 0..12 { frame(16, false); }
            let scrolled = frame(16, false).0.unwrap();
            assert!(scrolled > top.unwrap() + 30., "manual scroll was reset");
            for _ in 0..2 { frame(17, false); }
            let (next, lines) = frame(17, false);
            assert_eq!(lines, 6);
            assert!((next.unwrap() - top.unwrap()).abs() < 2.);
            println!("{width}x{height} night={night} y16={top:?} after wheel={scrolled} y17={next:?} cells={lines}");
            assert_eq!(panel.generation, 0);
        }
    }
    #[test]
    fn private_offline_edition_panel_is_opt_in() {
        let panel=PrivateEditionsPanel::offline(PathBuf::from("synthetic-qa.state"));
        assert!(panel.active());
        assert!(!panel.open, "edition tools must not cover the reading surface at startup");
        assert!(panel.editions.is_empty());assert!(!panel.local_mode);
    }
    #[test]
    fn installed_source_path_is_separate_from_user_library(){
        let exe=std::env::temp_dir().join("BibleDesk").join("BibleDesk.exe");
        let path=installed_source_folder(&exe).unwrap();
        assert_eq!(path,exe.parent().unwrap().join("approved-private-us-editions"));
        assert!(installed_source_folder(std::path::Path::new("BibleDesk.exe")).is_none());
    }
    #[test]
    fn nonexistent_local_sources_admit_nothing(){
        let mut panel=PrivateEditionsPanel::offline(PathBuf::from("synthetic-qa.state"));
        panel.local_folder="relative-not-admissible".into();
        panel.open_local_sources();
        for _ in 0..100{panel.poll();if panel.worker.is_none(){break;}std::thread::sleep(Duration::from_millis(5));}
        assert!(panel.editions.is_empty());assert!(panel.content.is_none());assert!(!panel.local_mode);
    }
}

#[cfg(all(test,feature="clean-distribution"))]
#[test]
fn clean_installed_registry_actual_subset_and_fail_closed(){
    let source=std::path::PathBuf::from(std::env::var_os("BD_CLEAN_TEST_OPTIONAL_DIR").expect("exact isolated optional QA folder required"));
    let starter=super::bundled::starter_bytes();
    let reader=open_installed_reviewed(&source,starter).unwrap();
    assert_eq!(reader.editions().map(|e|e.id.as_str()).collect::<Vec<_>>(),vec!["ASV","WEB"]);
    assert!(reader.chapter("ASV","John",3).unwrap().verses.len()>0);
    assert!(reader.chapter("WEB","John",3).unwrap().verses.len()>0);
    assert!(reader.chapter("KJV","John",3).is_err());
    let catalog = build_catalog_from_reader(&reader, "ASV").unwrap();
    let key = &catalog.first().unwrap().address.edition;
    assert_eq!(super::bundled::reviewed_parts(key).unwrap().0, "ASV");
    assert!(catalog.lookup(&Passage::new("John", 3, 16, key).unwrap()).is_some());
    assert!(catalog.lookup(&Passage::new("John", 3, 16, "ASV").unwrap()).is_none());
    assert!(build_catalog_from_reader(&reader, "KJV").is_err());
    let starter_catalog = build_catalog_from_reader(&reader, "WEB").unwrap();
    assert_eq!(starter_catalog.first().unwrap().address.edition, super::bundled::STARTER_WEB);
    assert!(reader.compare(&["ASV","WEB"],"Acts",8).unwrap().rows.len()>0);
    let other=std::env::temp_dir().join(format!("bd-clean-registry-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&other).unwrap();
    assert!(open_installed_reviewed(&other,starter).is_err());
    std::fs::write(other.join("asv.json"),b"invalid QA fixture").unwrap();
    assert!(open_installed_reviewed(&other,starter).is_err());
    assert_eq!(std::fs::read(other.join("asv.json")).unwrap(),b"invalid QA fixture");
}

#[cfg(all(test, feature="clean-distribution"))]
#[test]
fn installed_book_switches_restart_and_refuse_missing_pack() {
    use super::{Reader, bundled};
    let temp = std::env::temp_dir().join(format!("bd-reopen-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&temp).unwrap();
    let journal=temp.join("disposable.state");
    let source=PathBuf::from(std::env::var_os("BD_TEST_ALL_FIVE").unwrap());
    let verified=open_installed_reviewed(&source,super::bundled::starter_bytes()).unwrap();
    let admitted: Vec<_> = verified.editions().map(|p|p.id.clone()).collect();
    assert_eq!(admitted.len(),5);
    let mut reader=Reader::startup(journal.clone()).unwrap();
    reader.navigate(Passage::new("John",3,16,bundled::STARTER_WEB).unwrap());
    let pack_dir=installed_source_folder(&std::env::current_exe().unwrap()).unwrap();
    let present=pack_dir.is_dir();
    for code in ["ASV","DBY","YLT","BSB","WEB"] {
        let catalog=build_catalog_from_reader(&verified,code).unwrap();
        let key=catalog.first().unwrap().address.edition.clone();
        assert_ne!(key,code);
        assert!(catalog.lookup(&Passage::new("John",3,16,code).unwrap()).is_none());
        let other=Reader::from_catalog(journal.clone(),String::new(),catalog,false).unwrap();
        reader.select(other).unwrap();
        assert_eq!(reader.current,Passage::new("John",3,16,&key).unwrap());
        let choices=super::edition_picker_options(&admitted,&key,true);
        assert_eq!(choices.iter().filter(|v|v.active).count(),1);
        assert!(choices.iter().all(|v|v.available));
        let before=std::fs::read(&journal).unwrap();
        let opened=Reader::startup(journal.clone()).unwrap();
        if present || code=="WEB" {
            assert!(opened.error.is_none(),"{code}: {:?}",opened.error);
            assert_eq!(opened.current, reader.current);
        } else {
            assert!(opened.error.unwrap().contains("Saved edition unavailable"));
        }
        assert_eq!(before,std::fs::read(&journal).unwrap());
    }
}
