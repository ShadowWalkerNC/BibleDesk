mod annotations;
mod connected_sync;
mod margin;
use super::*;
use serde::{Deserialize, Serialize};
use std::{fs::OpenOptions, io::{Read,Write}, path::Path};

use bibledesk_native_reader::study::{Entry, StudyRepository};
#[cfg(test)] use bibledesk_native_reader::study::study_path as path;

#[derive(Default)]
pub(super) struct Study {
    pub(super) palette: annotations::Palette,
    pub(super) sync_ui: connected_sync::SyncUi,
    marks: Marks,
    notice: Option<String>,
    pub(super) exported: Option<PathBuf>,
    repository: Option<StudyRepository>,
    draft: String,
    restored: Option<(Passage, String)>,
    draft_snapshot: Option<Vec<u8>>,
    draft_problem: Option<String>,
    pub(super) close_pending: bool,
    close_confirmed: Option<(Passage,String)>,
    search: String,
    bookmarks_only: bool,
    pub(super) visible: bool,
    unavailable: Option<String>,
    margin_anchor: Option<Passage>,
    margin_remove_confirm: bool,
    margin_focus: bool,
    margin_return_focus: bool,
}

fn notebook_draft_id(p: &Passage) -> egui::Id {
    egui::Id::unique(("notebook-note-draft", p.book.clone(), p.chapter, p.verse, p.edition.clone()))
}

fn draft_path(journal: &Path) -> PathBuf {
    journal.with_extension("state.draft.json")
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftFile {
    edition: String,
    book: String,
    chapter: u16,
    verse: u16,
    text: String,
}

const DRAFT_TEXT_BYTES:usize=8000;
const DRAFT_FILE_BYTES:u64=64*1024;
fn read_draft_snapshot(journal:&Path)->io::Result<Option<((Passage,String),Vec<u8>)>>{
    let path=draft_path(journal);
    match std::fs::symlink_metadata(&path){Ok(meta) if !meta.is_file()||meta.file_type().is_symlink()=>return Err(io::Error::other("Recovered draft is not a regular file; retained.")),Ok(_)=>{},Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e)}
    let file=match std::fs::File::open(path){Ok(file)=>file,Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e)};
    let meta=file.metadata()?;if !meta.is_file()||meta.len()>DRAFT_FILE_BYTES{return Err(io::Error::other("Recovered draft file is oversized or not regular; retained."));}
    let mut bytes=Vec::new();file.take(DRAFT_FILE_BYTES+1).read_to_end(&mut bytes)?;
    if bytes.len() as u64>DRAFT_FILE_BYTES{return Err(io::Error::other("Recovered draft file is oversized; retained."));}
    let file:DraftFile=serde_json::from_slice(&bytes).map_err(|_|io::Error::other("Recovered draft file is malformed; retained."))?;
    if file.text.len()>DRAFT_TEXT_BYTES{return Err(io::Error::other("Recovered draft exceeds 8,000 UTF-8 bytes; retained."));}
    let p=Passage::new(&file.book,file.chapter,file.verse,&file.edition)?;Ok(Some(((p,file.text),bytes)))
}
#[cfg(test)]
fn read_draft(journal:&Path)->Option<(Passage,String)>{read_draft_snapshot(journal).ok().flatten().map(|(record,_)|record)}

impl Study {
    pub(super) fn open(journal: &Path, current: &Passage) -> Self {
        match Self::read(journal) {
            Ok(mut study) => {
                study.palette = annotations::Palette::open(journal);
                match read_marks(journal) {
                    Ok(m) => study.marks = m,
                    Err(e) => study.notice = Some(format!("Cannot read highlights. {e}")),
                }
                study.draft = study.entry(current).note;
                match read_draft_snapshot(journal){
                    Ok(Some((record,bytes)))=>{study.restored=Some(record);study.draft_snapshot=Some(bytes);}
                    Ok(None)=>{},Err(e)=>study.draft_problem=Some(e.to_string()),
                }
                if let Some((p,text))=&study.restored{if p==current{study.draft=text.clone();}}

                study
            }
            Err(e) => Self {
                unavailable: Some(format!(
                    "Study file unavailable. {e} Back up and inspect the .study file before reopening."
                )),
                ..Default::default()
            },
        }
    }

    /// Read-only gate for a label without a verified imported-edition binding.
    /// Any existing anchor or unreadable store holds admission; no data is rewritten.
    pub(super) fn legacy_anchor_present(journal:&Path,id:&str)->io::Result<bool>{
        // Unknown prior identity requires a complete trustworthy inspection of
        // the four existing anchor stores. Refuse unusual/oversized files.
        for anchor in [bibledesk_native_reader::study::study_path(journal),mark_path(journal),journal.with_extension("state.annotations.json"),draft_path(journal)]{
            match std::fs::symlink_metadata(&anchor){
                Ok(meta)=>{
                    #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if meta.file_attributes()&0x400!=0{return Err(io::Error::other("Legacy anchor is a reparse point"));}}
                    if !meta.is_file()||meta.file_type().is_symlink()||meta.len()>32*1024*1024{return Err(io::Error::other("Legacy anchor is not a bounded regular file"));}
                },
                Err(e) if e.kind()==io::ErrorKind::NotFound=>{},Err(e)=>return Err(e)
            }
        }
        if StudyRepository::open(journal)?.entries().iter().any(|(p,_)|p.edition==id){return Ok(true);}
        let marks=read_marks(journal)?;
        for (edition,book,ch,v) in &marks{Passage::new(book,*ch,*v,edition)?;}
        if marks.iter().any(|(edition,_,_,_)|edition==id){return Ok(true);}
        if annotations::legacy_anchor_present(journal,id)?{return Ok(true);}
        Ok(read_draft_snapshot(journal)?.is_some_and(|((p,_),_)|p.edition==id))
    }
    fn read(journal: &Path) -> io::Result<Self> {
        Ok(Self {
            repository: Some(StudyRepository::open(journal)?),
            ..Default::default()
        })
    }
    fn entries(&self) -> &[(Passage, Entry)] {
        self.repository
            .as_ref()
            .map(StudyRepository::entries)
            .unwrap_or(&[])
    }
    pub(super) fn annotated(&self, p: &Passage) -> bool {
        self.tagged(p)
            || self
                .entries()
                .iter()
                .any(|(a, e)| a == p && (e.marked || !e.note.is_empty()))
    }
    pub(super) fn saved_context_entry(&self, p:&Passage)->Result<Option<(&Passage,&Entry)>,()>{
        let repo=self.repository.as_ref().ok_or(())?;
        Ok(repo.entries().iter().find(|(a,_)|a==p).map(|(a,e)|(a,e)))
    }
    pub(super) fn margin(&self, p: &Passage) -> String {
        self.entry(p).note
    }
    pub(super) fn nav_dirty(&self,p:&Passage)->bool {self.margin_dirty() || (self.visible && self.draft!=self.entry(p).note)}
    fn draft_access(&self,journal:&Path,p:&Passage)->io::Result<()> {
        if let Some(problem)=&self.draft_problem{return Err(io::Error::other(problem.clone()));}
        if let Some((anchor,_))=&self.restored{if anchor!=p{return Err(io::Error::other(format!("Recovered draft belongs to {} {}:{} ({}). Resolve that passage first.",anchor.book,anchor.chapter,anchor.verse,anchor.edition)));}}
        let actual=read_draft_snapshot(journal)?.map(|(_,bytes)|bytes);
        if actual!=self.draft_snapshot{return Err(io::Error::other("Recovered draft changed on disk. Existing file retained; reopen to inspect."));}
        Ok(())
    }
    fn clear_draft(&mut self,journal:&Path,p:&Passage)->io::Result<()> {
        self.draft_access(journal,p)?;
        match std::fs::remove_file(draft_path(journal)){Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::NotFound=>{},Err(e)=>return Err(e)}
        self.restored=None;self.draft_snapshot=None;Ok(())
    }
    fn commit_note(&mut self,journal:&Path,catalog:&Catalog,p:&Passage,note:String)->io::Result<()> {
        self.draft_access(journal,p)?;
        if note.len()>DRAFT_TEXT_BYTES{return Err(io::Error::other("Note exceeds 8,000 UTF-8 bytes."));}
        let marked=self.entry(p).marked;self.save(journal,catalog,p,Entry{marked,note})?;self.search.clear();self.bookmarks_only=false;Ok(())
    }
    pub(super) fn close_requires_resolution(&self,p:&Passage)->bool {self.nav_dirty(p)&&!self.close_confirmed.as_ref().is_some_and(|(a,d)|a==p&&d==&self.draft)}
    pub(super) fn consume_close_confirmation(&mut self){self.close_confirmed=None;}
    fn latest_draft_on_disk(&self,journal:&Path,p:&Passage)->bool {self.draft_access(journal,p).is_ok()&&self.restored.as_ref().is_some_and(|(a,text)|a==p&&text==&self.draft)}
    fn entry(&self, p: &Passage) -> Entry {
        self.repository
            .as_ref()
            .map(|r| r.entry(p))
            .unwrap_or_default()
    }
    fn save(&mut self, journal: &Path, catalog: &Catalog, p: &Passage, e: Entry) -> io::Result<()> {
        if self.unavailable.is_some() || catalog.lookup(p).is_none() {
            return Err(io::Error::other("Study file or verse unavailable"));
        }
        let repo = self
            .repository
            .as_mut()
            .filter(|r| r.belongs_to(journal))
            .ok_or_else(|| io::Error::other("Study file unavailable"))?;
        repo.save(p, e)
    }
}

impl Reader {
    #[allow(dead_code)]
    pub(super) fn attach_connected_sync(&mut self, bridge: Box<dyn connected_sync::ConnectedSyncBridge>) {
        self.study.sync_ui.attach(bridge);
    }
    pub(super) fn show_study(&mut self) {
        if self.study.margin_dirty(){self.error=Some("Save or cancel your margin note first.".into());return;}
        self.study.close_margin_if_clean();
        self.study.visible = true;
        self.study.draft = self.study.entry(&self.current).note;
        if let Some((p, text)) = self.study.restored.clone() {
            if p == self.current && text != self.study.draft {
                self.study.draft = text;
            }
        }
    }
    fn autosave_draft(study:&mut Study,journal:&Path,current:&Passage) {
        let entry=study.entry(current);let want=(study.draft!=entry.note).then(||(current.clone(),study.draft.clone()));
        // Even when want=None, never erase a different passage's recovered draft.
        if let Err(e)=study.draft_access(journal,current){study.notice=Some(format!("Draft retained; {e}"));return;}
        if want==study.restored{return;}
        if let Some((p,text))=&want {
            if text.len()>DRAFT_TEXT_BYTES{study.notice=Some("Draft exceeds 8,000 UTF-8 bytes; latest edits remain in memory.".into());return;}
            let file=DraftFile{edition:p.edition.clone(),book:p.book.clone(),chapter:p.chapter,verse:p.verse,text:text.clone()};
            let expected=serde_json::to_vec_pretty(&file).map(|mut bytes|{bytes.push(b'\n');bytes});
            match expected {
                Ok(bytes)=>match library::write_settings(draft_path(journal),&file){
                    Ok(())=>{study.restored=want;study.draft_snapshot=Some(bytes);}
                    Err(e)=>study.notice=Some(format!("Draft kept in memory only. Autosave failed. {e}")),
                },Err(_)=>study.notice=Some("Draft serialization failed; edits remain in memory.".into()),
            }
        } else if let Err(e)=study.clear_draft(journal,current){study.notice=Some(format!("Existing draft retained. Cleanup failed: {e}"));}
    }
    pub(super) fn note_close_confirmation(&mut self,ctx:&egui::Context){
        if !self.study.close_pending{return;}
        if !self.study.nav_dirty(&self.current){self.study.close_pending=false;return;}
        let persisted=self.study.latest_draft_on_disk(&self.journal,&self.current);
        let mut close=false;let mut keep=false;
        egui::Window::new("Unsaved private note").default_width(320.).collapsible(false).resizable(false).show(ctx,|ui|{
            ui.set_max_width(360.);
            ui.label(if persisted{"Latest edits are saved as a private recovered draft, not a committed note."}else{"Latest edits may exist only in memory. Closing now loses those unsaved edits; existing on-disk draft and saved notes will not be changed."});
            ui.label("Keep editing to save/cancel explicitly, or confirm closing.");
            ui.horizontal_wrapped(|ui|{keep=ui.button("Keep editing").clicked();close=ui.button(if persisted{"Close and keep recovered draft"}else{"Close without saving latest edits"}).clicked();});
        });
        if keep{self.study.close_pending=false;}
        if close{self.study.close_pending=false;self.study.close_confirmed=Some((self.current.clone(),self.study.draft.clone()));ctx.send_viewport_cmd(egui::ViewportCommand::Close);}
    }
    pub(super) fn study_panel(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.study.visible{return false;}
        // One principal Notebook scroll keeps the note and saved list accessible
        // on short logical screens instead of starving the second list.
        egui::ScrollArea::vertical().id_salt("notebook-page").auto_shrink([false,false]).show(ui,|ui|{
            self.notebook_content(ui);controller::scroll_page(ui);
        });
        true
    }
    fn notebook_content(&mut self,ui:&mut egui::Ui)->bool{
        let compact = ui.available_rect_before_wrap().intersect(ui.clip_rect()).height() < 680.;
        if compact {
            ui.spacing_mut().item_spacing.y = 4.;
            ui.spacing_mut().button_padding.y = 4.;
            ui.spacing_mut().interact_size.y = controller::layout(ui).control_height.max(24.);
        }
        if let Some((anchor,_))=self.study.restored.clone().filter(|(anchor,_)|anchor!=&self.current){
            ui.label(format!("Recovered draft: {} {}:{} ({}). The note editor is locked on other passages.",anchor.book,anchor.chapter,anchor.verse,anchor.edition));
            if ui.add_enabled(self.catalog.lookup(&anchor).is_some(),Button::new("Resolve recovered draft")).clicked(){self.navigate(anchor);if self.error.is_none(){self.show_study();}return true;}
            if self.catalog.lookup(&anchor).is_none(){ui.small("Open the matching edition and exact passage to resolve the draft. No note is moved.");}
        }
        let p = &self.current;
        let entry = self.study.entry(p);
        let dirty = self.study.draft != entry.note;
        let access=self.study.draft_access(&self.journal,p);
        let editable=access.is_ok();
        if let Err(e)=access{ui.label(e.to_string());}
        if ui
            .add_enabled(!dirty, Button::new("Back to reader"))
            .clicked()
        {
            self.study.visible = false;return true;
        }
        ui.horizontal_wrapped(|ui|{ui.label(RichText::new("Notebook").size(if compact{22.}else{28.}).strong());ui.label(RichText::new("PRIVATE").size(12.).strong().color(ui.visuals().hyperlink_color));});
        ui.label(RichText::new(format!("{} {}:{}",p.book,p.chapter,p.verse)).size(if compact { 18. } else { 21. }).strong());
        ui.label(RichText::new(format!("Reading {} · Notes, bookmarks and study context",p.edition)).size(15.));
        ui.separator();
        if self
            .modules
            .study(ui, p, &self.catalog.lookup(p).unwrap().text, dirty)
        {
            return true;
        }
        if let Some(msg) = &self.study.unavailable {
            ui.label(msg);
            return true;
        }
        egui::ScrollArea::vertical()
            .id_salt("context")
            .max_height(if compact { 45. } else { 70. })
            .show(ui, |ui| {
                surface_card(ui).show(ui,|ui| {
                    ui.label(RichText::new(&self.catalog.lookup(p).unwrap().text).size(18.).color(ui.visuals().text_color()));
                });
            });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!dirty, Button::new("Colors and tags"))
                .clicked()
            {
                self.study.begin_tags(p);
            }
            let label = if self.study.highlighted(p) {
                "Remove highlight"
            } else {
                "Highlight verse"
            };
            if ui.button(label).clicked() {
                self.study.notice = Some(match self.study.toggle_mark(&self.journal, p, self.preferences.active.color) {
                    Ok(()) => if self.study.highlighted(p) {
                        "Verse highlight saved; highlight filters reset.".into()
                    } else { "Verse highlight removed.".into() },
                    Err(e) => e.to_string(),
                });
            }
            if ui
                .add_enabled(!dirty, Button::new("Export all saved notes"))
                .clicked()
            {
                match self.study.export(&self.journal) {
                    Ok(path) => {
                        self.study.notice =
                            Some(format!("Private plain text saved to {}", path.display()));
                        self.study.exported = Some(path);
                    }
                    Err(e) => self.study.notice = Some(e.to_string()),
                }
            }
        });
        self.study.sync_ui.show(ui, &self.journal, &self.source, p, dirty || !editable || self.study.restored.is_some() || self.study.nav_dirty(p), &mut self.study.notice);
        if let Some(msg) = &self.study.notice {
            ui.label(msg);
        }
        if !compact {
            ui.weak("Bookmarks and personal notes are saved separately from highlights and tags.");
        }
        ui.heading("Current note");
        let toggle = ui
            .button(if entry.marked {
                "Remove bookmark"
            } else {
                "Add bookmark"
            })
            .clicked();
        egui::ScrollArea::vertical()
            .id_salt("draft")
            .max_height(if compact { 100. } else { 150. })
            .show(ui, |ui| {
                ui.add_enabled(editable,
                    egui::TextEdit::multiline(&mut self.study.draft)
                        .id(notebook_draft_id(p))
                        .font(self.preferences.active.note_font())
                        .desired_width(f32::INFINITY)
                        .desired_rows(if compact { 3 } else { 5 })
                        .hint_text("Personal note")
                        .char_limit(8000),
                );
            });
        let dirty = self.study.draft != entry.note;
        let bounded=self.study.draft.len()<=DRAFT_TEXT_BYTES;
        if editable&&bounded {Self::autosave_draft(&mut self.study,&self.journal,p);}
        if !bounded{ui.label("Over 8,000 UTF-8 bytes; shorten before saving. Latest edits remain in memory.");}
        let mut save = false;
        ui.horizontal(|ui| {
            save = ui.add_enabled(dirty&&editable&&bounded, Button::new("Save note")).clicked();
            if ui
                .add_enabled(dirty&&editable, Button::new("Discard edits"))
                .clicked()
            {
                match self.study.clear_draft(&self.journal,p){Ok(())=>self.study.draft=entry.note.clone(),Err(e)=>self.study.notice=Some(format!("Draft retained: {e}"))}
            }
            if dirty {
                ui.label("Unsaved changes");
            }
        });
        if save {
            let note=self.study.draft.clone();
            match self.study.commit_note(&self.journal,&self.catalog,p,note){
                Ok(())=>{self.error=None;self.study.notice=Some(match self.study.clear_draft(&self.journal,p){Ok(())=>"Note saved to Saved passages.".into(),Err(e)=>format!("Note saved; existing draft cleanup failed: {e}")});}
                Err(e)=>self.error=Some(format!("Note not saved; draft retained. {e}")),
            }
        }
        if toggle {
            let change=Entry{marked:!entry.marked,note:entry.note};
            match self.study.save(&self.journal,&self.catalog,p,change){
                Ok(())=>{self.error=None;let marked=self.study.entry(p).marked;if marked{self.study.search.clear();self.study.bookmarks_only=false;}self.study.notice=Some(if marked{"Bookmark added to Saved passages."}else{"Bookmark removed."}.into());}
                Err(e)=>self.error=Some(e.to_string()),
            }
        }
        if let Some(msg) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, msg);
        }
        ui.separator();
        let saved=self.study.entries();let notes=saved.iter().filter(|(_,e)|!e.note.is_empty()).count();let bookmarks=saved.iter().filter(|(_,e)|e.marked).count();
        ui.heading("Saved passages");ui.small(format!("{notes} notes · {bookmarks} bookmarks. Open the matching verified edition to visit unavailable entries."));
        if self.study.entries().is_empty() {
            ui.weak("No bookmarks or notes yet.");
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.study.search)
                    .hint_text("Find note, reference or edition")
                    .desired_width(230.)
                    .char_limit(160),
            );
            ui.checkbox(&mut self.study.bookmarks_only, "Bookmarks only");
            if ui.button("Reset filters").clicked() {
                self.study.search.clear();
                self.study.bookmarks_only = false;
            }
        });
        let query = self.study.search.trim().to_lowercase();
        let mut found = false;
        let mut visit = None;
        ui.vertical(|ui| {
                for (a, e) in self.study.entries().iter().rev() {
                    if self.study.bookmarks_only && !e.marked {
                        continue;
                    }
                    if !query.is_empty()
                        && !format!("{} {}:{} ({})", a.book, a.chapter, a.verse, a.edition)
                            .to_lowercase()
                            .contains(&query)
                        && !e.note.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    found = true;
                    let available = self.catalog.lookup(a).is_some();
                    let kind = if e.marked { "Bookmark" } else { "Note" };
                    let label = format!(
                        "{kind} | {} {}:{} ({}){}",
                        a.book,
                        a.chapter,
                        a.verse,
                        a.edition,
                        if available { "" } else { " — unavailable" }
                    );
                    if ui
                        .add_enabled(available && !dirty, Button::new(label))
                        .clicked()
                    {
                        visit = Some(a.clone());
                    }
                    if !e.note.is_empty() {
                        ui.label(e.note.chars().take(90).collect::<String>());
                    }
                }
            });
        if !found && !self.study.entries().is_empty() {
            ui.label("No matching saved passages.");
        }
        if let Some(a) = visit {
            self.navigate(a);
            if self.error.is_none() {
                self.study.visible = false;
            }
        }
        true
    }
}
#[test]
fn editions_and_missing_verses() {
    use std::fs;
    let dir = env::temp_dir().join(format!(
        "study-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let journal = dir.join("test.state");
    let source = dir.join("fixture.tsv");
    let load = |edition: &str, verse: u16| {
        fs::write(
            &source,
            format!("edition\tbook\tchapter\tverse\ttext\n{edition}\tBook\t1\t{verse}\tExample\n"),
        )
        .unwrap();
        Reader::load(journal.clone(), source.to_string_lossy().into()).unwrap()
    };
    let mut a = load("A", 1);
    let original = a.current.clone();
    let note = Entry {
        marked: true,
        note: "Line one\n%0A\tCafé".into(),
    };
    a.study
        .save(&journal, &a.catalog, &original, note.clone())
        .unwrap();
    drop(a);
    let mut b = load("B", 1);
    assert_eq!(b.study.entry(&b.current), Entry::default());
    b.study
        .save(
            &journal,
            &b.catalog,
            &b.current,
            Entry {
                marked: false,
                note: "Second".into(),
            },
        )
        .unwrap();
    let before = fs::read(path(&journal)).unwrap();
    fs::write(&source,"edition\tbook\tchapter\tverse\ttext\nA\tBook\t1\t2\tChanged\n").unwrap();
    assert!(Reader::load(journal.clone(),source.to_string_lossy().into()).is_err());
    let mut missing=load("A",1);let absent=Passage::new("Book",1,2,"A").unwrap();
    missing.navigate(absent.clone());assert_eq!(missing.current,original);
    assert!(
        missing
            .study
            .save(&journal, &missing.catalog, &absent, Entry::default())
            .is_err()
    );
    assert_eq!(before, fs::read(path(&journal)).unwrap());
    assert_eq!(load("A", 1).study.entry(&original), note);
    assert_eq!(load("B", 1).study.entry(&b.current).note, "Second");
    let mut damaged = before;
    damaged.extend_from_slice(b"partial");
    fs::write(path(&journal), &damaged).unwrap();
    let mut blocked = load("A", 1);
    assert!(blocked.study.unavailable.is_some());
    assert!(
        blocked
            .study
            .save(&journal, &blocked.catalog, &original, Entry::default())
            .is_err()
    );
    assert_eq!(damaged, fs::read(path(&journal)).unwrap());
    for file in [path(&journal),journal.clone(),source,journal.with_file_name("test.state.library.json")] {
        fs::remove_file(file).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn note_draft_autosaves_and_restores() {
    let dir = env::temp_dir().join(format!(
        "bd-draft-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let journal = dir.join("reading.state");
    let ctx = egui::Context::default();
    let mut reader = Reader::open(journal.clone()).unwrap();
    let origin = reader.current.clone();
    reader.show_study();
    reader.set_draft("Autosaved half-written note");
    ctx.run_ui(Default::default(), |ui| reader.render(ui))
        .drop_without_applying_deltas();
    let draft = draft_path(&journal);
    assert!(draft.exists(), "edited draft should autosave to disk");
    drop(reader);
    let mut reader = Reader::open(journal.clone()).unwrap();
    assert_eq!(reader.current, origin);
    assert_eq!(reader.study.draft, "Autosaved half-written note");
    reader.show_study();
    assert_eq!(reader.study.draft, "Autosaved half-written note");
    let click = test_clicks(ctx, std::cell::Cell::new(true));
    click(&mut reader, "Save note");
    assert_eq!(reader.saved_note(), "Autosaved half-written note");
    click(&mut reader, "Back to reader");
    assert!(
        !draft.exists(),
        "saved draft should clear the autosave file"
    );
    click(&mut reader, "Bookmarks and notes");
    reader.set_draft("Second half-written note");
    click(&mut reader, "Reset filters");
    assert!(draft.exists(), "second draft should autosave to disk");
    click(&mut reader, "Discard edits");
    click(&mut reader, "Back to reader");
    assert!(
        !draft.exists(),
        "discarded draft should clear the autosave file"
    );
    assert_eq!(reader.study.draft, "Autosaved half-written note");
}

#[cfg(test)]
impl Reader {
    pub(super) fn set_draft(&mut self, text: &str) {
        self.study.draft = text.into();
    }
    pub(super) fn saved_note(&self) -> String {
        self.study.entry(&self.current).note
    }
}
type Marks = std::collections::BTreeSet<(String, String, u16, u16)>;
fn key(p: &Passage) -> (String, String, u16, u16) {
    (p.edition.clone(), p.book.clone(), p.chapter, p.verse)
}
fn mark_path(journal: &Path) -> PathBuf {
    let mut name = journal.as_os_str().to_owned();
    name.push(".highlights.json");
    name.into()
}
fn read_marks(journal: &Path) -> io::Result<Marks> {
    match std::fs::read(mark_path(journal)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Marks::new()),
        Err(e) => Err(e),
    }
}
impl Study {
    pub(super) fn highlighted(&self, p: &Passage) -> bool {
        self.color(p).is_some()
    }
    fn toggle_mark(&mut self, journal: &Path, p: &Passage, default_color: usize) -> io::Result<()> {
        let active = self.highlighted(p);
        if self.palette.custom(&key(p)) || (!active && default_color != 0) {
            self.palette
                .set_color(journal, key(p), (!active).then_some(default_color))?;
            if !active { self.palette.reset_filters(); }
            return Ok(());
        }
        if read_marks(journal)? != self.marks {
            return Err(io::Error::other("Highlights changed. Reopen the reader."));
        }
        let mut next = self.marks.clone();
        if !next.remove(&key(p)) {
            next.insert(key(p));
        }
        library::write_settings(mark_path(journal), &next)?;
        self.marks = next;
        if !active { self.palette.reset_filters(); }
        Ok(())
    }
    fn export(&self, journal: &Path) -> io::Result<PathBuf> {
        let mut data = String::new();
        for (p, e) in self.entries() {
            if !e.note.trim().is_empty() {
                data.push_str(&format!(
                    "{} {}:{} ({})\n{}\n\n",
                    p.book, p.chapter, p.verse, p.edition, e.note
                ));
            }
        }
        if data.is_empty() {
            return Err(io::Error::other("No saved notes to export"));
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let dest = journal.with_file_name(format!("BibleDesk-notes-{stamp}.txt"));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&dest)?;
        file.write_all(data.as_bytes())?;
        file.sync_all()?;
        Ok(dest)
    }
}

#[cfg(test)]
mod draft_boundary_tests {
    use super::*;
    fn fixture(name:&str)->PathBuf{let dir=env::temp_dir().join(format!("bd-draft-{name}-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();dir.join("fixture.state")}
    #[test] fn margin_draft_foreign_notebook_preserves_and_resolves_exact_anchor(){
        let journal=fixture("foreign");let mut reader=Reader::load(journal.clone(),"ASV".into()).unwrap();let a=reader.current.clone();let b=reader.catalog.next(&a).unwrap().address.clone();reader.show_study();reader.study.draft="Recovered A".into();Reader::autosave_draft(&mut reader.study,&journal,&a);let bytes=std::fs::read(draft_path(&journal)).unwrap();
        let mut reader=Reader::load(journal.clone(),"ASV".into()).unwrap();reader.navigate(b.clone());reader.show_study();assert!(reader.study.draft_access(&journal,&b).is_err());Reader::autosave_draft(&mut reader.study,&journal,&b);assert!(reader.study.commit_note(&journal,&reader.catalog,&b,"Wrong anchor".into()).is_err());assert!(reader.study.clear_draft(&journal,&b).is_err());assert_eq!(std::fs::read(draft_path(&journal)).unwrap(),bytes);assert!(!reader.study.close_requires_resolution(&b));
        // Bookmark/highlight remain independent while the foreign note is locked.
        reader.study.save(&journal,&reader.catalog,&b,Entry{marked:true,note:String::new()}).unwrap();reader.study.toggle_mark(&journal,&b,0).unwrap();assert_eq!(std::fs::read(draft_path(&journal)).unwrap(),bytes);
        reader.navigate(a.clone());reader.show_study();assert_eq!(reader.study.draft,"Recovered A");assert!(reader.study.close_requires_resolution(&a));assert!(reader.study.latest_draft_on_disk(&journal,&a));reader.study.commit_note(&journal,&reader.catalog,&a,reader.study.draft.clone()).unwrap();reader.study.clear_draft(&journal,&a).unwrap();assert_eq!(reader.study.entry(&a).note,"Recovered A");assert!(reader.study.entry(&b).marked&&reader.study.highlighted(&b));assert!(!reader.study.close_requires_resolution(&a));
    }
    #[test] fn margin_draft_bounded_utf8_malformed_and_stale_snapshot(){
        let journal=fixture("bounds");let p=Passage::new("John",1,1,"ASV").unwrap();let c=bundled::edition("ASV").unwrap();
        for bytes in [b"not json".to_vec(),vec![b'x';DRAFT_FILE_BYTES as usize+1]]{std::fs::write(draft_path(&journal),&bytes).unwrap();let mut s=Study::open(&journal,&p);assert!(s.draft_problem.is_some());assert!(s.draft_access(&journal,&p).is_err());s.draft="memory".into();Reader::autosave_draft(&mut s,&journal,&p);assert!(s.clear_draft(&journal,&p).is_err());assert_eq!(std::fs::read(draft_path(&journal)).unwrap(),bytes);}
        std::fs::remove_file(draft_path(&journal)).unwrap();let mut s=Study::open(&journal,&p);s.visible=true;s.draft="\u{00e9}".repeat(4000);assert_eq!(s.draft.len(),8000);Reader::autosave_draft(&mut s,&journal,&p);let original=std::fs::read(draft_path(&journal)).unwrap();assert_eq!(read_draft(&journal).unwrap().1,s.draft);assert!(s.latest_draft_on_disk(&journal,&p));s.draft.push('x');assert!(s.close_requires_resolution(&p));assert!(!s.latest_draft_on_disk(&journal,&p));Reader::autosave_draft(&mut s,&journal,&p);assert_eq!(std::fs::read(draft_path(&journal)).unwrap(),original);assert!(s.commit_note(&journal,&c,&p,s.draft.clone()).is_err());
        // Same decoded value with different bytes is stale, not permission to overwrite/remove.
        let mut changed=original.clone();changed.push(b' ');std::fs::write(draft_path(&journal),&changed).unwrap();s.draft="new memory".into();assert!(s.draft_access(&journal,&p).is_err());Reader::autosave_draft(&mut s,&journal,&p);assert!(s.clear_draft(&journal,&p).is_err());assert!(s.commit_note(&journal,&c,&p,s.draft.clone()).is_err());assert_eq!(std::fs::read(draft_path(&journal)).unwrap(),changed);assert!(s.close_requires_resolution(&p));s.close_confirmed=Some((p.clone(),s.draft.clone()));assert!(!s.close_requires_resolution(&p));s.draft.push('!');assert!(s.close_requires_resolution(&p));assert_eq!(std::fs::read(draft_path(&journal)).unwrap(),changed);
    }
}

#[test]
fn dirty_note_rejects_prepared_import_without_registering_or_writing_position(){
    let dir=env::temp_dir().join(format!("bd-dirty-import-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();
    let journal=dir.join("fixture.state");let source=dir.join("fixture.tsv");std::fs::write(&source,"edition\tbook\tchapter\tverse\ttext\nLocalUnique\tBook\t1\t1\tFixture\n").unwrap();
    let mut reader=Reader::load(journal.clone(),"ASV".into()).unwrap();reader.show_study();reader.study.draft="Still unsaved".into();assert!(reader.study.nav_dirty(&reader.current));
    let before=std::fs::read(&journal).unwrap();let library=dir.join("fixture.state.library.json");assert!(!library.exists());
    let prepared=Reader::load_with(journal.clone(),source.to_str().unwrap().into(),false).unwrap();assert!(!library.exists());assert_eq!(std::fs::read(&journal).unwrap(),before);
    assert!(reader.select(prepared).is_err());assert_eq!(reader.current.edition,"ASV");assert_eq!(reader.study.draft,"Still unsaved");assert!(!library.exists());assert_eq!(std::fs::read(&journal).unwrap(),before);
}

#[test]
fn notebook_current_note_saved_list_and_short_view_preserve_draft(){
    let dir=env::temp_dir().join(format!("bd-notebook-layout-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");let mut r=Reader::open(journal.clone()).unwrap();let anchor=r.current.clone();r.show_study();r.study.draft="Fictional unsaved notebook text".into();
    let ctx=egui::Context::default();let render=|r:&mut Reader,w,h|ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(w,h))),..Default::default()},|ui|r.render(ui));
    let large=render(&mut r,1280.,900.);let labels=large.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>().join(" ");assert!(labels.contains("Current note")&&labels.contains("Saved passages")&&labels.contains("Notebook"));large.drop_without_applying_deltas();
    let compact=render(&mut r,800.,480.);compact.drop_without_applying_deltas();assert_eq!(r.current,anchor);assert_eq!(r.study.draft,"Fictional unsaved notebook text");assert!(r.study.nav_dirty(&anchor));assert!(r.study.entry(&anchor).note.is_empty());
}

#[test]
fn notebook_editor_keeps_stable_focus_across_first_keystroke(){
    let dir=env::temp_dir().join(format!("bd-notebook-focus-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();
    let journal=dir.join("fixture.state");let mut r=Reader::load(journal.clone(),"ASV".into()).unwrap();let p=r.current.clone();
    r.show_study();
    let ctx=egui::Context::default();
    let screen=egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1280.,720.));
    let expected=notebook_draft_id(&p);
    let render=|r:&mut Reader,events:Vec<egui::Event>| ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,..Default::default()},|ui|{ r.notebook_content(ui); });
    render(&mut r,vec![]).drop_without_applying_deltas();
    ctx.memory_mut(|m| m.request_focus(expected));
    render(&mut r,vec![]).drop_without_applying_deltas();
    assert_eq!(ctx.memory(|m| m.focused()),Some(expected));
    // Simulate first keystroke flipping clean -> dirty -> autosave_draft -> Unsaved changes
    render(&mut r,vec![egui::Event::Text("A".into())]).drop_without_applying_deltas();
    assert_eq!(r.study.draft,"A");
    assert!(r.study.nav_dirty(&p));
    render(&mut r,vec![]).drop_without_applying_deltas();
    assert_eq!(ctx.memory(|m| m.focused()),Some(expected),"Notebook editor must keep focus across first keystroke");
    let _ = std::fs::remove_dir_all(&dir);
}
