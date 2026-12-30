//! Native adapter for optional local guided practice. Private metadata only, no AI or account.
use super::*;
use crate::guided_learning::{Edition,GuidedLesson,LessonKind,Reading,ReturnAction,SourceAvailability,SourceTool,Stage,TransitionError};
use crate::public_knowledge as knowledge;
use bibledesk_native_reader::reading_plan::{GuidedProgressRepository,GuidedStep};
fn lesson_id(kind: LessonKind)->&'static str{match kind{LessonKind::ReadAndSource=>"read-and-source",LessonKind::NamedSource=>"named-source"}}
fn saved_step(stage:Stage)->GuidedStep{match stage{Stage::Read=>GuidedStep::Read,Stage::Notice=>GuidedStep::Notice,Stage::Explore=>GuidedStep::Explore,Stage::Reflect=>GuidedStep::Reflect}}
fn resume_stage(step:GuidedStep)->Option<Stage>{match step{GuidedStep::Read=>Some(Stage::Read),GuidedStep::Notice=>Some(Stage::Notice),GuidedStep::Explore=>Some(Stage::Explore),GuidedStep::Reflect=>Some(Stage::Reflect),GuidedStep::Completed=>None}}

fn practice_button(ui:&mut egui::Ui,allowed:bool,label:impl Into<egui::WidgetText>)->bool{let response=ui.add_enabled(allowed,Button::new(label));controller::clicked(ui,&response,allowed)}
#[derive(Clone,Copy,Debug)]
enum QuickTool { Word, References, Sources, Note }

// No guessed source matches or private imported-edition identity. The existing
// panels perform their own exact local lookup after a deliberate action.
fn quick_provenance(catalog:&Catalog,p:&Passage)->Result<bundled::Provenance,TransitionError>{
    Edition::parse(&p.edition).ok_or(TransitionError::WrongEdition)?;
    if catalog.lookup(p).is_none(){return Err(TransitionError::UnavailableReading);}
    bundled::provenance(&p.edition).map_err(|_|TransitionError::UnavailableReading)
}
fn quick_error(error:TransitionError)->&'static str{match error{TransitionError::WrongEdition=>"Quick practice requires an installed ASV or WEB edition. Imported editions are not verified for these tools.",TransitionError::UnavailableReading=>"This exact verse or its edition source is unavailable. Select another verified verse.",_=>error_text(error)}}
fn passage(r:Reading)->Option<Passage>{Passage::new(r.book,r.chapter,r.verse,r.edition.id()).ok()}
fn actual_reading(lesson:GuidedLesson,p:&Passage)->Result<Reading,TransitionError>{
    let edition=Edition::parse(&p.edition).ok_or(TransitionError::WrongEdition)?;
    if p.book!=lesson.spec().book{return Err(TransitionError::WrongAnchor);}
    Ok(Reading{edition,book:lesson.spec().book,chapter:p.chapter,verse:p.verse})
}
fn error_text(error:TransitionError)->&'static str{match error{
    TransitionError::UnavailableReading=>"Exact lesson reading is unavailable. Choose an installed ASV or WEB edition.",
    TransitionError::WrongEdition=>"Lesson edition changed. Restart the practice in the selected edition.",
    TransitionError::WrongAnchor=>"Return to the exact lesson reading before continuing.",
    TransitionError::WrongStage=>"Complete the current practice stage first.",
    TransitionError::SourceNotChecked=>"Check the local source or choose Continue without source.",
    TransitionError::SourceUnavailable=>"The exact source is unavailable. Continue without source if you wish.",
    TransitionError::UnsavedNote=>"Save or cancel your private note before continuing practice.",
    TransitionError::ProgressNotSaved=>"Practice progress could not be saved or read safely. Existing progress is unchanged. Reopen BibleDesk or recover the local practice file before retrying.",
}}
// Query only pinned local source graph at the actual selected lesson anchor.
// Availability means the literal source record exists, not that the student read
// it or that any English alignment/identity or interpretation is established.
fn exact_source_status(lesson:GuidedLesson,p:&Passage)->Result<SourceAvailability,TransitionError>{
    let tool=lesson.open_source(actual_reading(lesson,p)?)?;
    let hash=bundled::provenance(&p.edition).map_err(|_|TransitionError::WrongEdition)?.sha256;
    let anchor=knowledge::Node::EditionVerse{passage:p.clone(),edition_sha256:hash};
    let found=match tool{
        SourceTool::Word=>knowledge::graph(anchor,&p.edition,knowledge::Audience::LocalGuest,knowledge::GRAPH_LIMIT).ok().is_some_and(|page|{
            page.source_version.is_some()&&step_index::index().is_some_and(|ix|page.edges.iter().any(|e|matches!(&e.to,knowledge::Node::StepRow{ordinal,..} if knowledge::source_row(ix,*ordinal).is_some_and(|row|row.literal_identifiers.contains(&"G3056")))))
        }),
        SourceTool::Sources=>knowledge::graph_category(anchor,&p.edition,knowledge::Audience::LocalGuest,knowledge::Category::Person,knowledge::GRAPH_LIMIT).ok().is_some_and(|page|page.source_version.is_some()&&page.edges.iter().any(|e|matches!(&e.to,knowledge::Node::SourceRecord{kind:knowledge::RecordKind::Person,authority_id,..} if authority_id=="Aaron@Exo.4.14=H0175A"))),
    };
    Ok(if found{SourceAvailability::Available}else{SourceAvailability::Unavailable})
}
impl Reader {
    fn guided_guard(&self)->Result<(),TransitionError>{if self.nav_locked(){Err(TransitionError::UnsavedNote)}else{Ok(())}}
    fn guided_edition(&self)->Result<Edition,TransitionError>{Edition::parse(&self.current.edition).ok_or(TransitionError::WrongEdition)}
    fn persist_guided(&self,mut lesson:GuidedLesson,step:GuidedStep)->Result<GuidedLesson,TransitionError>{
        let mut repo=GuidedProgressRepository::open(&self.journal).map_err(|_|TransitionError::ProgressNotSaved)?;
        let checkpoint=repo.set(lesson.anchor().edition.id(),lesson_id(lesson.kind()),step,lesson.checkpoint()).map_err(|_|TransitionError::ProgressNotSaved)?;
        lesson.bind_checkpoint(checkpoint);Ok(lesson)
    }
    #[cfg(test)]
    fn guided_start(&mut self,kind:LessonKind)->Result<(),TransitionError>{
        let repo=GuidedProgressRepository::open(&self.journal).map_err(|_|TransitionError::ProgressNotSaved)?;
        self.guided_begin(kind,false,repo.checkpoint())
    }
    fn guided_begin(&mut self,kind:LessonKind,resume:bool,expected:Option<[u8;32]>)->Result<(),TransitionError>{
        self.guided_guard()?;let edition=self.guided_edition()?;
        let repo=GuidedProgressRepository::open(&self.journal).map_err(|_|TransitionError::ProgressNotSaved)?;
        if repo.checkpoint()!=expected{return Err(TransitionError::ProgressNotSaved);}
        let mut lesson=GuidedLesson::start(kind,edition,|r|passage(r).is_some_and(|p|self.catalog.lookup(&p).is_some()))?;
        lesson.bind_checkpoint(expected);
        if resume {let step=repo.step(edition.id(),lesson_id(kind)).map_err(|_|TransitionError::ProgressNotSaved)?.and_then(resume_stage).ok_or(TransitionError::WrongStage)?;lesson.resume_stage(step,expected); }
        let target=passage(lesson.anchor()).ok_or(TransitionError::UnavailableReading)?;
        self.navigate(target.clone());if self.current!=target||self.error.is_some(){return Err(TransitionError::UnavailableReading);}
        if !resume{lesson=self.persist_guided(lesson,GuidedStep::Read)?;}
        self.workspace.guided=Some(lesson);self.workspace.guided_notice=None;self.workspace.open_learning();Ok(())
    }
    pub(super) fn guided_return_to_learning(&mut self)->Result<(),TransitionError>{
        self.guided_guard()?;
        if let Some(lesson)=self.workspace.guided{
            if lesson.return_to_learning()!=ReturnAction::LearningPanel{return Err(TransitionError::WrongStage);}
        }else if !self.workspace.guided_picker{return Err(TransitionError::WrongStage);}
        self.workspace.open_learning();Ok(())
    }
    fn quick_open(&mut self,expected:&Passage,tool:QuickTool)->Result<(),TransitionError>{
        self.guided_guard()?;
        if self.workspace.guided.is_some()||!self.workspace.guided_picker{return Err(TransitionError::WrongStage);}
        if &self.current!=expected{return Err(TransitionError::WrongAnchor);}
        quick_provenance(&self.catalog,expected)?;
        match tool{
            QuickTool::Word=>{self.workspace.words=Default::default();self.workspace.tab=6;},
            QuickTool::References=>{self.workspace.crossrefs=Default::default();self.workspace.tab=1;},
            QuickTool::Sources=>{self.workspace.named=Default::default();self.workspace.tab=12;},
            QuickTool::Note=>self.workspace.keep_margin_editor_visible(),
        }
        self.workspace.drawer=true;Ok(())
    }
    fn quick_panel(&mut self,ui:&mut egui::Ui){
        let id=egui::Id::new(("bibledesk-quick-practice-open",ui.ctx().viewport_id()));
        let mut expanded=ui.ctx().data(|d|d.get_temp::<bool>(id)).unwrap_or(false);
        ui.add_space(8.);
        crate::surface_card(ui).show(ui,|ui|{
            ui.strong("Quick practice: current verse");
            ui.small("A flexible four-step guide, not a saved lesson or a chapter-completion action.");
            if practice_button(ui,true,if expanded{"Hide quick practice"}else{"Practice this verse"}){
                expanded=!expanded;ui.ctx().data_mut(|d|d.insert_temp(id,expanded));
            }
            if !expanded{return;}
            let anchor=self.current.clone();
            let provenance=quick_provenance(&self.catalog,&anchor);
            ui.strong(format!("{} {}:{} ({})",anchor.book,anchor.chapter,anchor.verse,anchor.edition));
            let unlocked=!self.nav_locked();let available=provenance.is_ok()&&unlocked;
            match provenance{
                Ok(p)=>{ui.small(&p.title);ui.collapsing("Exact edition source",|ui|{ui.small(&p.source_revision);ui.small(format!("Catalog SHA-256: {}",p.sha256));ui.small("This identifies the installed reading edition. Links do not establish word alignment or interpret Scripture.");});}
                Err(e)=>{ui.colored_label(ui.visuals().error_fg_color,quick_error(e));}
            }
            if !unlocked{ui.small("Save or cancel your private note before changing tools.");}
            ui.strong("1. Read");ui.label("Read the current verse and nearby verses in your selected edition.");
            ui.strong("2. Notice");ui.label("Choose a word, person, place or detail you want to investigate.");
            ui.strong("3. Explore");ui.label("Use one source tool. Check its exact reference and source label. Missing records or unverified links are not answers.");
            let mut action=None;
            ui.horizontal_wrapped(|ui|{
                if practice_button(ui,available,"Open Word study"){action=Some(QuickTool::Word);}
                if practice_button(ui,available,"Open References"){action=Some(QuickTool::References);}
                if practice_button(ui,available,"Open Sources"){action=Some(QuickTool::Sources);}
            });
            ui.strong("4. Reflect");ui.label("Record your own observation or question if you wish. No automated interpretation or grading.");
            if practice_button(ui,available,"Open private notes (optional)"){action=Some(QuickTool::Note);}
            ui.small("Return to guided learning keeps the reading position. If you visit another reference, Back one passage returns through your reading history. Quick practice follows the current verse.");
            if let Some(tool)=action{
                if let Err(e)=self.quick_open(&anchor,tool){self.workspace.guided_notice=Some(quick_error(e).into());}
                ui.ctx().request_repaint();
            }
        });
    }
    fn guided_return_reading(&mut self,lesson:GuidedLesson)->Result<(),TransitionError>{
        self.guided_guard()?;
        let ReturnAction::Reading(r)=lesson.return_to_reading(self.guided_edition()?,self.nav_locked())? else{return Err(TransitionError::WrongAnchor)};
        let p=passage(r).ok_or(TransitionError::UnavailableReading)?;self.navigate(p.clone());if self.current!=p||self.error.is_some(){return Err(TransitionError::UnavailableReading);}
        Ok(())
    }
    fn guided_confirm_read(&mut self)->Result<(),TransitionError>{
        self.guided_guard()?;let mut lesson=self.workspace.guided.ok_or(TransitionError::WrongStage)?;lesson.confirm_read(actual_reading(lesson,&self.current)?)?;self.workspace.guided=Some(self.persist_guided(lesson,GuidedStep::Notice)?);Ok(())
    }
    fn guided_notice_next(&mut self)->Result<(),TransitionError>{
        self.guided_guard()?;let mut lesson=self.workspace.guided.ok_or(TransitionError::WrongStage)?;
        let actual=actual_reading(lesson,&self.current)?;let spec=lesson.spec();if actual.chapter!=spec.chapter||!(spec.first..=spec.last).contains(&actual.verse){return Err(TransitionError::WrongAnchor);}
        lesson.continue_notice(actual.edition)?;self.workspace.guided=Some(self.persist_guided(lesson,GuidedStep::Explore)?);Ok(())
    }
    fn guided_open_source(&mut self)->Result<(),TransitionError>{
        self.guided_guard()?;let mut lesson=self.workspace.guided.ok_or(TransitionError::WrongStage)?;let tool=lesson.open_source(actual_reading(lesson,&self.current)?)?;
        let status=exact_source_status(lesson,&self.current)?;lesson.report_source(self.guided_edition()?,status)?;self.workspace.guided=Some(lesson);
        // Open the existing source tools, not a new pane or inferred word selection.
        match tool{SourceTool::Word=>{self.workspace.words=Default::default();self.workspace.tab=6;},SourceTool::Sources=>{self.workspace.named=Default::default();self.workspace.tab=12;}}
        self.workspace.drawer=true;Ok(())
    }
    fn guided_explore_next(&mut self,skip:bool)->Result<(),TransitionError>{
        self.guided_guard()?;let mut lesson=self.workspace.guided.ok_or(TransitionError::WrongStage)?;lesson.continue_explore(self.guided_edition()?,skip)?;self.workspace.guided=Some(self.persist_guided(lesson,GuidedStep::Reflect)?);Ok(())
    }
    fn guided_open_note(&mut self)->Result<(),TransitionError>{
        self.guided_guard()?;let lesson=self.workspace.guided.ok_or(TransitionError::WrongStage)?;lesson.note_target(actual_reading(lesson,&self.current)?,self.nav_locked())?;
        self.workspace.keep_margin_editor_visible();Ok(())
    }
    fn guided_finish(&mut self)->Result<(),TransitionError>{
        self.guided_guard()?;let lesson=self.workspace.guided.ok_or(TransitionError::WrongStage)?;
        // Finish at the lesson anchor; no chapter completion or note write is invoked.
        if lesson.anchor()!=actual_reading(lesson,&self.current)?{return Err(TransitionError::WrongAnchor);}
        let _receipt=lesson.finish(self.guided_edition()?,self.nav_locked())?;self.persist_guided(lesson,GuidedStep::Completed)?;self.workspace.guided=None;
        self.workspace.guided_notice=Some("Practice completed on this device. Chapter completion is separate and remains unchanged.".into());self.workspace.guided_picker=true;Ok(())
    }
    fn guided_back(&mut self)->Result<(),TransitionError>{self.guided_guard()?;let mut lesson=self.workspace.guided.ok_or(TransitionError::WrongStage)?;lesson.back(self.guided_edition()?)?;self.workspace.guided=Some(self.persist_guided(lesson,saved_step(lesson.stage()))?);Ok(())}
    fn guided_cancel(&mut self)->Result<(),TransitionError>{self.guided_guard()?;self.workspace.guided=None;self.workspace.guided_notice=Some("Practice closed; saved practice progress is ready to resume. Notes and chapter progress unchanged.".into());Ok(())}
    pub(super) fn guided_panel(&mut self,ui:&mut egui::Ui)->bool{
        if self.workspace.guided.is_none()&&!self.workspace.guided_picker{return false;}
        ui.heading("Guided practice");ui.small("Learn at your own pace. Practice progress is private on this device; no account or generated answers.");
        let Some(lesson)=self.workspace.guided else{
            if let Some(notice)=&self.workspace.guided_notice{ui.label(notice);}
            let edition=self.guided_edition().ok();let repo=GuidedProgressRepository::open(&self.journal);
            let available=edition.is_some()&&!self.nav_locked()&&repo.is_ok();let mut selected=None;
            for kind in LessonKind::ALL{let spec=kind.spec();let name=match kind{LessonKind::ReadAndSource=>"John",LessonKind::NamedSource=>"Exodus"};crate::surface_card(ui).show(ui,|ui|{
                ui.strong(spec.title);ui.label(spec.read);
                let step=repo.as_ref().ok().zip(edition).and_then(|(repo,ed)|repo.step(ed.id(),lesson_id(kind)).ok().flatten());
                if let Some(step)=step{ui.small(format!("Saved: {}",match step{GuidedStep::Read=>"Read",GuidedStep::Notice=>"Notice",GuidedStep::Explore=>"Explore",GuidedStep::Reflect=>"Reflect",GuidedStep::Completed=>"Completed"}));}
                ui.horizontal_wrapped(|ui|{
                    if step.is_some_and(|s|s!=GuidedStep::Completed) && practice_button(ui,available,format!("Resume {name} practice")){selected=Some((kind,true));}
                    if practice_button(ui,available,if step.is_some(){format!("Restart {name} (reset practice)")}else{format!("Start {name} practice")}){selected=Some((kind,false));}
                });
            });}
            if repo.is_err(){ui.colored_label(ui.visuals().error_fg_color,error_text(TransitionError::ProgressNotSaved));}
            if edition.is_none()||self.nav_locked(){ui.label("Choose ASV or WEB and resolve any unsaved note to begin.");}
            ui.small("Progress and notes are edition-specific; resume is always your choice.");
            if let Some((kind,resume))=selected{if let Ok(repo)=repo{match self.guided_begin(kind,resume,repo.checkpoint()){Ok(())=>return true,Err(e)=>self.workspace.guided_notice=Some(error_text(e).into())}}}
            self.quick_panel(ui);
            if practice_button(ui,true,"Back to chapter plan"){self.workspace.guided_picker=false;ui.ctx().request_repaint();}
            return true;
        };
        let spec=lesson.spec();let stage=lesson.stage();ui.strong(spec.title);ui.label(format!("{} {}:{}-{} ({})",spec.book,spec.chapter,spec.first,spec.last,lesson.anchor().edition.id()));
        ui.horizontal_wrapped(|ui|{for (index,label) in ["Read","Notice","Explore","Reflect"].iter().enumerate(){let n=index+1;if n==stage.number() as usize{ui.strong(format!("{n}. {label} — current"));}else{ui.small(format!("{n}. {label}"));}}});
        ui.small(format!("Stage {} of 4. Saving follows your explicit stage actions.",stage.number()));
        ui.label(format!("Current reading: {} {}:{} ({})",self.current.book,self.current.chapter,self.current.verse,self.current.edition));
        if let Some(notice)=&self.workspace.guided_notice{ui.label(notice);}
        let unlocked=!self.nav_locked();let same_anchor=actual_reading(lesson,&self.current).ok()==Some(lesson.anchor());
        let range=actual_reading(lesson,&self.current).ok().is_some_and(|a|a.edition==lesson.anchor().edition&&a.chapter==spec.chapter&&(spec.first..=spec.last).contains(&a.verse));
        let mut action=None;
        if !same_anchor&&practice_button(ui,unlocked,"Return to lesson reading"){action=Some(0);}
        match stage{
            Stage::Read=>{ui.label(spec.read);if practice_button(ui,unlocked&&range,"I've read this passage"){action=Some(1);}}
            Stage::Notice=>{ui.label(spec.notice);if practice_button(ui,unlocked&&range,"Continue to explore"){action=Some(2);}}
            Stage::Explore=>{
                ui.label(spec.worked);ui.label(spec.explore);
                ui.small(match lesson.source_availability(){SourceAvailability::NotChecked=>"Exact source not checked.",SourceAvailability::Available=>"Exact local source record available. Availability is not interpretation.",SourceAvailability::Unavailable=>"Exact local source not available in current bounded source result."});
                let open=match spec.source_tool{SourceTool::Word=>"Check and open Word study",SourceTool::Sources=>"Check and open Sources"};
                if practice_button(ui,unlocked&&same_anchor,open){action=Some(3);}
                if practice_button(ui,unlocked&&lesson.source_availability()==SourceAvailability::Available,"Continue to reflect"){action=Some(4);}
                if practice_button(ui,unlocked,"Continue without source"){action=Some(5);}
            }
            Stage::Reflect=>{ui.label(spec.reflect);if practice_button(ui,unlocked&&same_anchor,"Open private margin note (optional)"){action=Some(6);}if practice_button(ui,unlocked&&same_anchor,"Finish practice"){action=Some(7);}}
        }
        ui.horizontal_wrapped(|ui|{if practice_button(ui,unlocked&&stage!=Stage::Read,"Back stage"){action=Some(8);}if practice_button(ui,unlocked,"Close practice"){action=Some(9);}});
        ui.small("Back stage does not change reading position. Back one passage uses reader history. Finish never marks a chapter complete.");
        if let Some(action)=action{
            self.workspace.guided_notice=None;
            let result=match action{0=>self.guided_return_reading(lesson),1=>self.guided_confirm_read(),2=>self.guided_notice_next(),3=>self.guided_open_source(),4=>self.guided_explore_next(false),5=>self.guided_explore_next(true),6=>self.guided_open_note(),7=>self.guided_finish(),8=>self.guided_back(),_=>self.guided_cancel()};
            if let Err(e)=result{self.workspace.guided_notice=Some(error_text(e).into());}
            ui.ctx().request_repaint();
        }
        true
    }
}
#[cfg(test)] mod tests{
    use super::*;
    use bibledesk_native_reader::reading_plan::ReadingPlanRepository;
    fn reader(name:&str)->Reader{let dir=env::temp_dir().join(format!("bd-guide-{name}-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();Reader::load(dir.join("fixture.state"),"ASV".into()).unwrap()}
    #[test] fn guided_native_exact_navigation_and_no_chapter_completion(){
        let mut r=reader("word");r.guided_start(LessonKind::ReadAndSource).unwrap();assert_eq!(r.current,Passage::new("John",1,1,"ASV").unwrap());r.navigate(Passage::new("Genesis",1,1,"ASV").unwrap());assert_eq!(r.guided_confirm_read(),Err(TransitionError::WrongAnchor));
        let l=r.workspace.guided.unwrap();r.guided_return_reading(l).unwrap();r.guided_confirm_read().unwrap();r.guided_notice_next().unwrap();r.guided_open_source().unwrap();assert_eq!(r.workspace.tab,6);assert_eq!(r.workspace.guided.unwrap().source_availability(),SourceAvailability::Available);
        r.navigate(Passage::new("John",1,14,"ASV").unwrap());let actual=r.current.clone();r.guided_return_to_learning().unwrap();assert_eq!(r.current,actual);assert_eq!(r.workspace.guided.unwrap().stage(),Stage::Explore);assert_eq!(r.guided_open_source(),Err(TransitionError::WrongAnchor));r.guided_explore_next(false).unwrap();assert_eq!(r.guided_finish(),Err(TransitionError::WrongAnchor));
        let l=r.workspace.guided.unwrap();r.guided_return_reading(l).unwrap();r.guided_open_note().unwrap();assert_eq!(r.workspace.tab,0);r.show_study();r.set_draft("Synthetic unsaved reflection");assert_eq!(r.guided_finish(),Err(TransitionError::UnsavedNote));r.set_draft("");r.study.visible=false;r.workspace.open_learning();r.guided_finish().unwrap();assert!(r.workspace.guided.is_none());assert_eq!(ReadingPlanRepository::open(&r.journal).unwrap().total_completed(),0);
    }
    #[test] fn guided_native_named_source_back_stage_and_skip(){
        let mut r=reader("named");r.guided_start(LessonKind::NamedSource).unwrap();let p=r.current.clone();assert_eq!(p,Passage::new("Exodus",4,14,"ASV").unwrap());r.guided_confirm_read().unwrap();r.guided_notice_next().unwrap();r.guided_open_source().unwrap();assert_eq!(r.workspace.tab,12);assert_eq!(r.workspace.guided.unwrap().source_availability(),SourceAvailability::Available);
        r.guided_return_to_learning().unwrap();r.guided_back().unwrap();assert_eq!(r.workspace.guided.unwrap().stage(),Stage::Notice);assert_eq!(r.current,p);r.guided_notice_next().unwrap();assert_eq!(r.workspace.guided.unwrap().source_availability(),SourceAvailability::NotChecked);assert_eq!(r.guided_explore_next(false),Err(TransitionError::SourceNotChecked));r.guided_explore_next(true).unwrap();r.guided_cancel().unwrap();assert!(r.workspace.guided.is_none());assert_eq!(r.current,p);assert_eq!(ReadingPlanRepository::open(&r.journal).unwrap().total_completed(),0);
        r.guided_start(LessonKind::NamedSource).unwrap();let candidate=Reader::load(r.journal.clone(),"WEB".into()).unwrap();r.select(candidate).unwrap();assert!(r.workspace.guided.is_none());r.guided_start(LessonKind::ReadAndSource).unwrap();assert_eq!(r.current,Passage::new("John",1,1,"WEB").unwrap());r.guided_confirm_read().unwrap();r.guided_notice_next().unwrap();r.guided_open_source().unwrap();assert_eq!(r.workspace.guided.unwrap().source_availability(),SourceAvailability::Available);
    }
}


#[test]
fn guided_resume_after_relaunch_does_not_move_or_touch_notes_or_chapters() {
    let dir=env::temp_dir().join(format!("bd-guide-reopen-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let notes=journal.with_extension("state.study");
    let chapter=journal.with_extension("state.john-1-3.v1.json");
    std::fs::write(&notes,b"study1\tASV\tGenesis\t1\t1\t1\tFictional reflection\n").unwrap();
    std::fs::write(&chapter,b"[true,false,false]").unwrap();
    let notes_before=std::fs::read(&notes).unwrap();let chapter_before=std::fs::read(&chapter).unwrap();
    let mut r=Reader::load(journal.clone(),"ASV".into()).unwrap();
    r.guided_start(LessonKind::ReadAndSource).unwrap();r.guided_confirm_read().unwrap();r.guided_notice_next().unwrap();r.guided_open_source().unwrap();
    assert_eq!(r.workspace.guided.unwrap().source_availability(),SourceAvailability::Available);
    let origin=Passage::new("Genesis",2,3,"ASV").unwrap();r.navigate(origin.clone());drop(r);
    let mut r=Reader::load(journal.clone(),"ASV".into()).unwrap();
    assert_eq!(r.current,origin);assert!(r.workspace.guided.is_none());
    let repo=GuidedProgressRepository::open(&journal).unwrap();assert_eq!(repo.step("ASV","read-and-source").unwrap(),Some(GuidedStep::Explore));
    r.guided_begin(LessonKind::ReadAndSource,true,repo.checkpoint()).unwrap();
    let lesson=r.workspace.guided.unwrap();assert_eq!(lesson.stage(),Stage::Explore);assert_eq!(lesson.source_availability(),SourceAvailability::NotChecked);
    assert_eq!(r.guided_explore_next(false),Err(TransitionError::SourceNotChecked));
    r.guided_explore_next(true).unwrap();
    r.show_study();r.set_draft("Fictional dirty draft");
    let path=journal.with_extension("state.guided-practice.v1.json");let before=std::fs::read(&path).unwrap();
    assert_eq!(r.guided_finish(),Err(TransitionError::UnsavedNote));assert_eq!(std::fs::read(&path).unwrap(),before);
    r.set_draft("");r.study.visible=false;r.guided_finish().unwrap();
    assert_eq!(GuidedProgressRepository::open(&journal).unwrap().step("ASV","read-and-source").unwrap(),Some(GuidedStep::Completed));
    assert_eq!(std::fs::read(&notes).unwrap(),notes_before);assert_eq!(std::fs::read(&chapter).unwrap(),chapter_before);
    let web=Reader::load(journal.clone(),"WEB".into()).unwrap();
    assert!(web.workspace.guided.is_none());assert_eq!(GuidedProgressRepository::open(&journal).unwrap().step("WEB","read-and-source").unwrap(),None);
}
#[test]
fn guided_failed_checkpoint_keeps_current_stage_and_external_bytes() {
    let dir=env::temp_dir().join(format!("bd-guide-stale-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let mut r=Reader::load(journal.clone(),"ASV".into()).unwrap();r.guided_start(LessonKind::ReadAndSource).unwrap();
    let mut external=GuidedProgressRepository::open(&journal).unwrap();let token=external.checkpoint();
    external.set("WEB","named-source",GuidedStep::Notice,token).unwrap();
    let path=journal.with_extension("state.guided-practice.v1.json");let bytes=std::fs::read(&path).unwrap();
    assert_eq!(r.guided_confirm_read(),Err(TransitionError::ProgressNotSaved));
    assert_eq!(r.workspace.guided.unwrap().stage(),Stage::Read);assert_eq!(std::fs::read(path).unwrap(),bytes);
}

#[test]
fn render_guided_progress_cards_and_stage_without_writes() {
    let dir=env::temp_dir().join(format!("bd-guide-render-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let mut r=Reader::load(journal.clone(),"ASV".into()).unwrap();r.workspace.open_learning();
    let p=journal.with_extension("state.guided-practice.v1.json");
    let ctx=egui::Context::default();
    let render=|r:&mut Reader| {
        let mut frame=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(800.,480.))),..Default::default()},|ui|{r.guided_panel(ui);});
        frame.textures_delta.clear();fn text(s:&egui::epaint::Shape,out:&mut Vec<String>){match s{egui::epaint::Shape::Text(t)=>out.push(t.galley.job.text.clone()),egui::epaint::Shape::Vec(v)=>{for s in v{text(s,out);}},_=>{}}} let mut labels=Vec::new();for s in &frame.shapes{text(&s.shape,&mut labels);} labels.join("\n")
    };
    let initial=render(&mut r);assert!(initial.contains("Start John practice")&&initial.contains("Start Exodus practice"));assert!(!p.exists());
    r.guided_start(LessonKind::ReadAndSource).unwrap();r.guided_confirm_read().unwrap();
    assert_eq!(r.workspace.guided.unwrap().stage(),Stage::Notice);let saved=std::fs::read(&p).unwrap();let stage=render(&mut r);assert!(stage.contains("2. Notice — current")&&stage.contains("Stage 2 of 4"));
    r.guided_cancel().unwrap();let cards=render(&mut r);assert!(cards.contains("Resume John practice")&&cards.contains("Saved: Notice"));assert_eq!(std::fs::read(&p).unwrap(),saved);
}


#[test]
fn quick_practice_current_exact_anchor_and_storage_unchanged(){
    let dir=env::temp_dir().join(format!("bd-quick-practice-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let mut r=Reader::load(journal.clone(),"ASV".into()).unwrap();
    let anchor=Passage::new("Genesis",2,3,"ASV").unwrap();r.navigate(anchor.clone());r.workspace.open_learning();
    let progress=journal.with_extension("state.guided-practice.v1.json");let notes=journal.with_extension("state.study");let chapters=journal.with_extension("state.john-1-3.v1.json");
    let mut repo=GuidedProgressRepository::open(&journal).unwrap();repo.set("ASV","read-and-source",GuidedStep::Explore,None).unwrap();
    std::fs::write(&chapters,b"[true,false,false]").unwrap();let saved=std::fs::read(&progress).unwrap();let chapter_bytes=std::fs::read(&chapters).unwrap();let journal_bytes=std::fs::read(&journal).unwrap();
    assert_eq!(quick_provenance(&r.catalog,&anchor).unwrap().id,"ASV");
    for (tool,tab) in [(QuickTool::Word,6),(QuickTool::References,1),(QuickTool::Sources,12),(QuickTool::Note,0)]{
        r.quick_open(&anchor,tool).unwrap();assert_eq!(r.workspace.tab,tab);assert_eq!(r.current,anchor);
        r.guided_return_to_learning().unwrap();assert_eq!(r.workspace.tab,9);assert_eq!(r.current,anchor);assert!(r.workspace.guided.is_none());
    }
    assert_eq!(std::fs::read(&progress).unwrap(),saved);assert_eq!(std::fs::read(&chapters).unwrap(),chapter_bytes);assert_eq!(std::fs::read(&journal).unwrap(),journal_bytes);assert!(!notes.exists());
    let target=Passage::new("John",1,1,"ASV").unwrap();r.navigate(target.clone());
    assert_eq!(r.quick_open(&anchor,QuickTool::Word),Err(TransitionError::WrongAnchor));assert_eq!(r.workspace.tab,9);assert_eq!(r.current,target);
    r.quick_open(&target,QuickTool::References).unwrap();r.guided_return_to_learning().unwrap();assert_eq!(r.current,target);
    let back=r.refs.history.last().cloned().unwrap();r.visit(back,false);assert_eq!(r.current,anchor);
    assert_eq!(std::fs::read(&progress).unwrap(),saved);assert_eq!(std::fs::read(&chapters).unwrap(),chapter_bytes);assert!(!notes.exists());
}
#[test]
fn quick_practice_missing_or_unsupported_edition_and_dirty_guard(){
    let dir=env::temp_dir().join(format!("bd-quick-error-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let mut r=Reader::load(journal.clone(),"ASV".into()).unwrap();r.workspace.open_learning();
    let anchor=r.current.clone();let unsupported=Passage::new("Genesis",1,1,"Private").unwrap();
    assert!(matches!(quick_provenance(&r.catalog,&unsupported),Err(TransitionError::WrongEdition)));
    let missing=Passage::new("Acts",8,37,"ASV").unwrap();
    assert!(matches!(quick_provenance(&r.catalog,&missing),Err(TransitionError::UnavailableReading)));
    r.show_study();r.set_draft("Fictional dirty reflection");
    assert_eq!(r.quick_open(&anchor,QuickTool::Word),Err(TransitionError::UnsavedNote));
    assert_eq!(r.guided_return_to_learning(),Err(TransitionError::UnsavedNote));assert_eq!(r.current,anchor);
    assert!(!journal.with_extension("state.guided-practice.v1.json").exists());
}



#[test]
fn quick_practice_render_shows_exact_current_verse_and_no_saved_claim(){
    let dir=env::temp_dir().join(format!("bd-quick-render-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let mut r=Reader::load(journal.clone(),"WEB".into()).unwrap();let anchor=Passage::new("John",3,16,"WEB").unwrap();r.navigate(anchor.clone());r.workspace.open_learning();
    let ctx=egui::Context::default();let id=egui::Id::new(("bibledesk-quick-practice-open",egui::ViewportId::ROOT));ctx.data_mut(|d|d.insert_temp(id,true));
    let mut frame=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(800.,800.))),..Default::default()},|ui|r.quick_panel(ui));
    frame.textures_delta.clear();fn text(s:&egui::epaint::Shape,out:&mut Vec<String>){match s{egui::epaint::Shape::Text(t)=>out.push(t.galley.job.text.clone()),egui::epaint::Shape::Vec(v)=>{for s in v{text(s,out);}},_=>{}}}
    let mut labels=Vec::new();for s in &frame.shapes{text(&s.shape,&mut labels);}let actual=labels.join("\n");
    for expected in ["Quick practice: current verse","not a saved lesson","John 3:16 (WEB)","1. Read","2. Notice","3. Explore","4. Reflect","Open Word study","Open References","Open Sources","Open private notes (optional)","Missing records or unverified links are not answers"]{assert!(actual.contains(expected),"Missing quick practice label: {expected}");}
    assert_eq!(r.current,anchor);assert!(!journal.with_extension("state.guided-practice.v1.json").exists());assert!(!journal.with_extension("state.study").exists());assert!(!journal.with_extension("state.john-1-3.v1.json").exists());
}

