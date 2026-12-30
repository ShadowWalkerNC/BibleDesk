//! Private, verse-anchored typed margin notes. Existing journal, draft and highlight stores only.
use super::*;
const DRAFT_BYTES:usize=8000;
fn margin_draft_id(p:&Passage)->egui::Id {
    egui::Id::unique(("margin-note-draft",p.book.clone(),p.chapter,p.verse,p.edition.clone()))
}
fn preview(text:&str)->String {
    let line=text.lines().find(|line|!line.trim().is_empty()).unwrap_or("");
    let mut chars=line.chars();let mut head:String=chars.by_ref().take(80).collect();
    if chars.next().is_some()||text.lines().count()>1{head.push_str("...");}head
}
impl Study {
    pub(crate) fn margin_dirty(&self)->bool {self.margin_anchor.as_ref().is_some_and(|p|self.draft!=self.entry(p).note)}
    pub(crate) fn close_margin_if_clean(&mut self){if !self.margin_dirty(){self.margin_anchor=None;self.margin_remove_confirm=false;self.margin_focus=false;self.margin_return_focus=false;}}
    fn begin_margin(&mut self,journal:&Path,p:&Passage)->io::Result<()> {
        if self.repository.is_none()||self.unavailable.is_some(){return Err(io::Error::other("Local study journal unavailable."));}
        if self.margin_dirty(){return Err(io::Error::other("Save or cancel the open margin note first."));}
        self.draft_access(journal,p)?;
        self.draft=self.entry(p).note;
        if let Some((anchor,text))=&self.restored{if anchor==p{self.draft=text.clone();}}
        self.margin_anchor=Some(p.clone());self.margin_remove_confirm=false;self.margin_focus=true;self.notice=None;Ok(())
    }
    fn save_margin(&mut self,journal:&Path,catalog:&Catalog,p:&Passage,remove:bool)->io::Result<()> {
        if self.margin_anchor.as_ref()!=Some(p){return Err(io::Error::other("Margin anchor changed. Reopen the note."));}
        if !remove&&self.draft.len()>DRAFT_BYTES{return Err(io::Error::other("Note exceeds 8,000 UTF-8 bytes. Shorten it before saving."));}
        if remove && !self.margin_remove_confirm{return Err(io::Error::other("Confirm note removal first."));}
        let note=if remove{String::new()}else{self.draft.clone()};
        self.commit_note(journal,catalog,p,note.clone())?;
        self.draft=note;self.close_margin_if_clean();self.margin_return_focus=true;
        let status=if remove{"Note removed. Bookmark and highlight unchanged."}else{"Private note saved to Saved passages."};
        self.notice=Some(match self.clear_draft(journal,p){Ok(())=>status.into(),Err(e)=>format!("{status} Old draft cleanup failed: {e}")});Ok(())
    }
    fn cancel_margin(&mut self,journal:&Path,p:&Passage)->io::Result<()> {
        if self.margin_anchor.as_ref()!=Some(p){return Err(io::Error::other("Margin anchor changed."));}
        self.clear_draft(journal,p)?;self.draft=self.entry(p).note;self.close_margin_if_clean();self.margin_return_focus=true;self.notice=Some("Unsaved margin edits discarded.".into());Ok(())
    }
    fn marker_text(&self,p:&Passage,active:bool)->Option<String> {
        let entry=self.entries().iter().find(|(anchor,_)|anchor==p).map(|(_,entry)|entry);let mut kinds=Vec::new();if entry.is_some_and(|e|!e.note.is_empty()){kinds.push("Note");}if self.highlighted(p){kinds.push("Highlight");}if entry.is_some_and(|e|e.marked){kinds.push("Bookmark");}if self.tagged(p){kinds.push("Tags");}
        if kinds.is_empty(){active.then(||"Add note".into())}else{Some(kinds.join(" / "))}
    }
    pub(crate) fn margin_marker(&self,ui:&mut egui::Ui,p:&Passage,active:bool)->bool {
        let Some(label)=self.marker_text(p,active)else{return false;};
        ui.add_enabled(!self.margin_dirty()||self.margin_anchor.as_ref()==Some(p),Button::new(RichText::new(format!("v{} {label}",p.verse)).small()).frame(false)).on_hover_text(format!("Private margin for {} {}:{} ({})",p.book,p.chapter,p.verse,p.edition)).clicked()
    }
}
impl Reader {
    pub(crate) fn margin_note_ui(&mut self,ui:&mut egui::Ui){
        let p=self.current.clone();let entry=self.study.entry(&p);
        ui.strong("Private margin note");ui.small(format!("{} {}:{} ({}) | This device",p.book,p.chapter,p.verse,p.edition));
        if let Some(msg)=&self.study.unavailable{ui.label(msg);return;}
        let editing=self.study.margin_anchor.as_ref()==Some(&p);
        if !editing {
            if entry.note.is_empty(){ui.small("No saved note for this verse.");}else{ui.label(preview(&entry.note));ui.collapsing("Read full note",|ui|{ui.label(&entry.note);});}
            let edit=ui.button(if entry.note.is_empty(){"Add note"}else{"Edit note"});
            if self.study.margin_return_focus{edit.request_focus();self.study.margin_return_focus=false;}
            if edit.clicked(){if let Err(e)=self.study.begin_margin(&self.journal,&p){self.study.notice=Some(e.to_string());}}
            if ui.button(if self.study.highlighted(&p){"Remove verse highlight"}else{"Highlight verse"}).clicked(){self.study.notice=Some(match self.study.toggle_mark(&self.journal,&p,self.preferences.active.color){Ok(())=>if self.study.highlighted(&p){"Verse highlight saved.".into()}else{"Verse highlight removed.".into()},Err(e)=>e.to_string()});}
            if ui.button("Open Notebook").clicked(){self.modules.reset();self.show_study();}
        }else{
            let edit=ui.add(egui::TextEdit::multiline(&mut self.study.draft).id(margin_draft_id(&p)).font(self.preferences.active.note_font()).margin(egui::Margin::symmetric(8,6)).desired_width((ui.available_width()-4.).max(1.)).desired_rows(4).char_limit(DRAFT_BYTES).hint_text("Type your private note"));
            if self.study.margin_focus{edit.request_focus();self.study.margin_focus=false;}
            let dirty=self.study.margin_dirty();
            let access=self.study.draft_access(&self.journal,&p);let editable=access.is_ok();if let Err(e)=access{ui.label(e.to_string());}
            let bounded=self.study.draft.len()<=DRAFT_BYTES;
            let want=dirty.then(||(p.clone(),self.study.draft.clone()));
            if bounded&&want!=self.study.restored{Self::autosave_draft(&mut self.study,&self.journal,&p);}
            if dirty{ui.small("Unsaved changes (private draft).");}
            if !bounded{ui.label("Note is over 8,000 UTF-8 bytes. Shorten it; latest edits remain in memory.");}
            let mut save=false;let mut cancel=false;
            ui.horizontal_wrapped(|ui|{save=ui.add_enabled(dirty&&bounded&&editable,Button::new("Save note")).clicked();cancel=ui.add_enabled(editable,Button::new("Cancel edits")).clicked();});
            if !entry.note.is_empty()&&!dirty&&editable{
                if ui.button("Remove saved note...").clicked(){self.study.margin_remove_confirm=true;}
                if self.study.margin_remove_confirm{ui.label("Remove only this saved note? Existing bookmark and verse highlight remain.");ui.horizontal_wrapped(|ui|{if ui.button("Confirm remove note").clicked(){save=true;}if ui.button("Keep note").clicked(){self.study.margin_remove_confirm=false;}});}
            }else{self.study.margin_remove_confirm=false;}
            if save{let remove=self.study.margin_remove_confirm;if let Err(e)=self.study.save_margin(&self.journal,&self.catalog,&p,remove){self.study.notice=Some(format!("Not saved. Draft retained. {e}"));}else{self.error=None;}}
            if cancel{if let Err(e)=self.study.cancel_margin(&self.journal,&p){self.study.notice=Some(format!("Draft not discarded: {e}"));}else{self.error=None;}}
        }
        if let Some(notice)=&self.study.notice{ui.label(notice);}
        ui.small("Typed, verse-level notes/highlights. Not synced or shared.");
    }
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn margin_preview_and_marker_anchoring(){let p=Passage::new("John",1,1,"ASV").unwrap();let study=Study::default();assert!(study.marker_text(&p,false).is_none());assert_eq!(study.marker_text(&p,true).as_deref(),Some("Add note"));assert_eq!(preview("First line\nSecond"),"First line...");assert_eq!(preview(&"x".repeat(100)).chars().count(),83);}
    #[test] fn margin_save_cancel_remove_preserve_separate_highlight_and_bookmark(){
        let dir=env::temp_dir().join(format!("bd-margin-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");let c=bundled::edition("ASV").unwrap();let p=Passage::new("John",1,1,"ASV").unwrap();let other=Passage::new("John",1,1,"WEB").unwrap();let mut s=Study::open(&journal,&p);
        s.save(&journal,&c,&p,Entry{marked:true,note:String::new()}).unwrap();s.toggle_mark(&journal,&p,0).unwrap();s.begin_margin(&journal,&p).unwrap();s.draft="Fictional test note".into();assert!(s.margin_dirty());assert!(s.save_margin(&journal,&c,&other,false).is_err());assert!(s.margin_dirty());s.save_margin(&journal,&c,&p,false).unwrap();assert!(!s.margin_dirty());assert_eq!(s.marker_text(&p,false).as_deref(),Some("Note / Highlight / Bookmark"));assert!(s.marker_text(&other,false).is_none());
        let mut s=Study::open(&journal,&p);assert_eq!(s.entry(&p).note,"Fictional test note");s.begin_margin(&journal,&p).unwrap();s.draft="Unsaved edit".into();Reader::autosave_draft(&mut s,&journal,&p);assert!(draft_path(&journal).exists());s.cancel_margin(&journal,&p).unwrap();assert!(!draft_path(&journal).exists());assert_eq!(s.entry(&p).note,"Fictional test note");s.begin_margin(&journal,&p).unwrap();assert!(s.save_margin(&journal,&c,&p,true).is_err());s.margin_remove_confirm=true;s.save_margin(&journal,&c,&p,true).unwrap();let s=Study::open(&journal,&p);assert!(s.entry(&p).note.is_empty()&&s.entry(&p).marked&&s.highlighted(&p));
    }
    #[test] fn margin_stale_commit_and_other_recovered_draft_fail_closed(){
        let dir=env::temp_dir().join(format!("bd-margin-stale-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");let c=bundled::edition("ASV").unwrap();let p=Passage::new("John",1,1,"ASV").unwrap();let other=Passage::new("John",1,2,"ASV").unwrap();let mut s=Study::open(&journal,&p);
        let mut concurrent=Study::open(&journal,&p);concurrent.save(&journal,&c,&p,Entry{marked:true,note:"Saved elsewhere".into()}).unwrap();s.begin_margin(&journal,&p).unwrap();s.draft="Private unsaved edit".into();assert!(s.save_margin(&journal,&c,&p,false).is_err());assert!(s.margin_dirty());assert_eq!(s.draft,"Private unsaved edit");assert_eq!(Study::open(&journal,&p).entry(&p).note,"Saved elsewhere");
        let mut s=Study::open(&journal,&p);s.begin_margin(&journal,&p).unwrap();s.draft="Recovered fixture".into();Reader::autosave_draft(&mut s,&journal,&p);let mut reopened=Study::open(&journal,&other);assert!(reopened.begin_margin(&journal,&other).is_err());assert_eq!(read_draft(&journal),Some((p.clone(),"Recovered fixture".into())));
    }

    #[test] fn margin_dirty_reader_cannot_navigate_or_replace_edition(){
        let dir=env::temp_dir().join(format!("bd-margin-nav-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");let mut reader=Reader::load(journal.clone(),"ASV".into()).unwrap();let p=reader.current.clone();let next=reader.catalog.next(&p).unwrap().address.clone();reader.study.begin_margin(&journal,&p).unwrap();reader.study.draft="Unsaved fixture".into();assert!(reader.nav_locked());reader.navigate(next.clone());assert_eq!(reader.current,p);let candidate=Reader::load(journal.clone(),"WEB".into()).unwrap();assert!(reader.select(candidate).is_err());assert_eq!(reader.current,p);assert_eq!(reader.study.draft,"Unsaved fixture");reader.study.cancel_margin(&journal,&p).unwrap();reader.navigate(next.clone());assert_eq!(reader.current,next);
    }
    #[test]
    fn margin_editor_keeps_stable_focus_across_clean_to_dirty_frames(){
        let dir=env::temp_dir().join(format!("bd-margin-focus-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");let mut reader=Reader::load(journal.clone(),"ASV".into()).unwrap();let p=reader.current.clone();
        reader.study.begin_margin(&journal,&p).unwrap();
        let ctx=eframe::egui::Context::default();let screen=eframe::egui::Rect::from_min_size(eframe::egui::Pos2::ZERO,eframe::egui::vec2(660.,660.));
        let frame=|reader:&mut Reader| ctx.run_ui(eframe::egui::RawInput{screen_rect:Some(screen),..Default::default()},|ui| reader.margin_note_ui(ui));
        frame(&mut reader).drop_without_applying_deltas();
        let expected=margin_draft_id(&p);
        assert_eq!(ctx.memory(|m| m.focused()),Some(expected));
        frame(&mut reader).drop_without_applying_deltas();
        assert_eq!(ctx.memory(|m| m.focused()),Some(expected));
        reader.study.draft.push_str(" typed");
        assert!(reader.study.margin_dirty());
        frame(&mut reader).drop_without_applying_deltas();
        assert_eq!(ctx.memory(|m| m.focused()),Some(expected),"focus must survive the clean to dirty margin branch");
        assert_ne!(expected,margin_draft_id(&Passage::new("John",1,1,"ASV").unwrap()));
        let next=reader.catalog.next(&p).unwrap().address.clone();
        reader.navigate(next.clone());
        assert_eq!(reader.current,p,"dirty margin still blocks navigation");
        assert_eq!(ctx.memory(|m| m.focused()),Some(expected),"blocked navigation must not drop editor focus");
        reader.study.cancel_margin(&journal,&p).unwrap();
        assert!(!reader.study.margin_dirty());
    }

}
