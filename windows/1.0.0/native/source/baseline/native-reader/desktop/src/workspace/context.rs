use super::*;
use bibledesk_native_reader::study_context::{Alternate, PublicStudyContext};
impl Reader {
    pub(super) fn context_panel(&mut self, ui: &mut egui::Ui) -> Option<Passage> {
        ui.heading("Study context");
        ui.small("Selected verse only. Scripture, references, historical context and private study remain separate.");
        let p = &self.current;
        if ui.button("Open original-language Word study").clicked() {
            self.workspace.words.selected = None;
            self.workspace.tab = 6;
            return None;
        }
        let reviewed_bundled_edition = matches!(p.edition.as_str(), "ASV" | "WEB");
        if ui
            .add_enabled(reviewed_bundled_edition, Button::new(self.documents.context_button()))
            .clicked()
        {
            if let Err(e) = self
                .documents
                .insert_from_context(&self.journal, &self.catalog, p)
            {
                self.error = Some(e.to_string());
            }
            return None;
        }
        if !reviewed_bundled_edition {
            ui.small("Only bundled ASV or WEB is enabled for direct insertion into a private document. This does not grant redistribution rights.");
        }
        let links =
            (!self.refs.links.is_empty()).then(|| self.refs.links.targets(&self.catalog, p));
        let context = match PublicStudyContext::compose(
            &self.catalog,
            self.workspace.comparison.as_ref(),
            links,
            self.workspace.evidence.collection(),
            p,
        ) {
            Ok(context) => context,
            Err(_) => {
                ui.label("Selected verse unavailable.");
                return None;
            }
        };
        if reviewed_bundled_edition && self.source == p.edition {
            ui.small("A new worksheet includes references and the edition fingerprint only. No verse text or personal notes.");
            if ui.button("Start reference worksheet").clicked() {
                let result = bundled::provenance(&self.source).and_then(|pack| {
                    let sheet = bibledesk_native_reader::document_store::Document::worksheet(
                        &context, &pack.id, &pack.sha256,
                    )?;
                    self.documents.start_worksheet(&self.journal, sheet)
                });
                if let Err(e) = result {
                    self.error = Some(e.to_string());
                }
                return None;
            }
        }
        let private = self.study.saved_context_entry(p);
        let context = context.with_local(private.as_ref().ok().and_then(|entry| *entry));
        let public = &context.public;
        ui.strong("Scripture");
        ui.label(format!(
            "{} {} {}:{}",
            p.edition, p.book, p.chapter, p.verse
        ));
        ui.label(&public.scripture.text);
        ui.strong("Exact alternate edition");
        match &public.alternate {
            Some(Alternate::ExactAddress(r)) => {
                ui.label(format!("{} | {}", r.address.edition, r.text));
            }
            Some(Alternate::Unavailable(p)) => {
                ui.label(format!("{} | Exact verse unavailable", p.edition));
            }
            None => {
                ui.label("No alternate loaded. Use Compare / size to select one.");
            }
        }
        let mut jump = self.workspace.crossrefs.context_preview(ui,p,&self.catalog);
        if ui.button("Open full References").clicked(){
            self.workspace.tab=1;
            return None;
        }
        ui.strong("Your imported directional references");
        if !public.scripture_links_loaded {
            ui.label("No private reference collection loaded. Built-in citations above are separate.");
        } else if public.scripture_links.is_empty() {
            ui.label("No outgoing imported references for the selected verse.");
        }
        for hit in &public.scripture_links {
            match &hit.result {
                Ok((a, b)) => {
                    let label = if a == b {
                        hit.label.clone()
                    } else {
                        format!("{} (range start)", hit.label)
                    };
                    if ui.button(label).clicked() {
                        jump = Some(a.clone());
                    }
                }
                Err(e) => {
                    ui.add_enabled(false, Button::new(&hit.label));
                    ui.small(*e);
                }
            }
        }
        if public.more_scripture_links {
            ui.small("More links are available in the dedicated Links panel.");
        }
        ui.strong("Contextual evidence (not proof)");
        if !public.contextual_evidence_loaded {
            ui.label("No local evidence loaded. Use Evidence context.");
        } else if public.contextual_evidence.is_empty() {
            ui.label("No cited contextual records for this verse.");
        }
        for e in &public.contextual_evidence {
            ui.label(format!(
                "{} | {} | {}",
                e.source.title, e.source.publisher, e.source.date
            ));
            ui.small(format!(
                "Rights: {} | {:?}",
                e.source.license.as_deref().unwrap_or("Not specified"),
                e.source.redistribution
            ));
            ui.label(&e.source.url);
            ui.label(&e.observation);
            ui.small(format!("Interpretation: {}", e.interpretation));
            ui.small(format!("Uncertainty: {}", e.uncertainty));
        }
        if public.more_contextual_evidence {
            ui.small("Open Evidence context for additional records.");
        }
        ui.strong("Private saved note and bookmark");
        match context.personal {
            Some(entry) => {
                if entry.marked {
                    ui.label("Bookmarked");
                }
                if !entry.note.is_empty() {
                    ui.label(&entry.note);
                }
            }
            None if private.is_err() => {
                ui.label("Private study repository unavailable; no saved note shown.");
            }
            None => {
                ui.label("No saved note or bookmark for this exact verse and edition.");
            }
        }
        if ui.button("Edit selected verse note").clicked() {
            self.show_study();
        }
        jump
    }
}
#[test]
#[ignore = "explicit trusted local evidence fixture required"]
fn actual_selected_verse_context() {
    use bibledesk_native_reader::study::{Entry, StudyRepository};
    use bibledesk_native_reader::study_context::{Alternate, PublicStudyContext};
    let dir = std::env::temp_dir().join(format!(
        "bd-context-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let journal = dir.join("fixture.state");
    let p = Passage::new("Joshua", 6, 1, "ASV").unwrap();
    let lock = bibledesk_native_reader::profile_lock::ProfileLock::acquire(&journal).unwrap();
    let mut repo = StudyRepository::open(&journal).unwrap();
    repo.save(
        &p,
        Entry {
            marked: true,
            note: "Fixture observation only".into(),
        },
    )
    .unwrap();
    drop(repo);
    drop(lock);
    let mut r = Reader::load(journal.clone(), "ASV".into()).unwrap();
    r.navigate(p.clone());
    r.workspace.desk = true;
    r.workspace.comparison = Some(super::edition("WEB").unwrap());
    let path = dir.join("links.tsv");
    std::fs::write(&path, "edition\tfrom\tto\nASV\tJoshua 6:1\tPsalms 33:9\n").unwrap();
    r.refs.links = crate::references::import(&path.to_string_lossy(), &r.catalog).unwrap();
    let click = test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    click(&mut r, "Evidence context");
    r.workspace.evidence.path =
        std::env::var("BD_EVIDENCE_LOCAL").expect("Set the curated local test fixture");
    click(&mut r, "Load local evidence");
    let public = PublicStudyContext::compose(
        &r.catalog,
        r.workspace.comparison.as_ref(),
        Some(r.refs.links.targets(&r.catalog, &p)),
        r.workspace.evidence.collection(),
        &p,
    )
    .unwrap();
    assert!(
        !public.scripture.text.is_empty()
            && matches!(public.alternate, Some(Alternate::ExactAddress(_)))
            && public.scripture_links.len() == 1
            && public.contextual_evidence.len() == 2
    );
    assert!(
        public
            .with_local(r.study.saved_context_entry(&p).unwrap())
            .personal
            .unwrap()
            .marked
    );
    click(&mut r, "Study context");
    // The actual tab is selected and links appear. Use the visible link to navigate.
    click(&mut r, "Psalms 33:9");
    assert_eq!(r.current, Passage::new("Psalms", 33, 9, "ASV").unwrap());
    assert!(r.study.saved_context_entry(&r.current).unwrap().is_none());
    r.navigate(p.clone());
    click(&mut r, "Open original-language Word study");
    assert_eq!(r.workspace.tab, 6);
    assert_eq!(r.current, p);
    click(&mut r, "Study context");
    click(&mut r, "Start study guide with selected verse");
    assert!(r.documents.visible);
    click(&mut r, "Save document");
    drop(r);
    let repo = bibledesk_native_reader::document_store::DocumentRepository::open(&journal).unwrap();
    let d = &repo.documents()[0];
    assert_eq!(d.kind, 1);
    assert_eq!(d.title, "Study of Joshua 6:1");
    assert_eq!(d.scripture.len(), 1);
    let catalog = super::edition("ASV").unwrap();
    assert_eq!(
        d.scripture[0],
        bibledesk_native_reader::documents::quote(&catalog, &p, 1).unwrap()
    );
    assert!(!d.text().contains("Fixture observation only") && !d.text().contains("Pleiades"));
}


#[cfg(test)]
fn context_labels_and_jump(r:&mut Reader,ctx:&egui::Context,events:Vec<egui::Event>)->(Vec<(String,egui::Pos2)>,Option<Passage>){
    let mut jump=None;
    let mut frame=ctx.run_ui(egui::RawInput{
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,1500.))),events,..Default::default()
    },|ui|{jump=r.context_panel(ui);});
    fn visit(shape:&egui::Shape,out:&mut Vec<(String,egui::Pos2)>){
        match shape{egui::Shape::Text(t)=>out.push((t.galley.text().to_owned(),t.pos+t.galley.size()*0.5)),egui::Shape::Vec(v)=>for s in v{visit(s,out);},_=>{}}
    }
    let mut labels=Vec::new();for shape in &frame.shapes{visit(&shape.shape,&mut labels);}
    frame.textures_delta.clear();(labels,jump)
}
#[cfg(test)]
fn synthetic_context_journal()->PathBuf{
    let dir=std::env::temp_dir().join(format!("bd-context-ref-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();dir.join("fixture.state")
}
#[test]
fn context_labels_do_not_confuse_builtin_and_imported_references(){
    let mut r=Reader::open(synthetic_context_journal()).unwrap();
    let before=r.current.clone();let ctx=egui::Context::default();
    context_labels_and_jump(&mut r,&ctx,vec![]);
    let(labels,jump)=context_labels_and_jump(&mut r,&ctx,vec![]);
    let text=labels.iter().map(|(s,_)|s.as_str()).collect::<Vec<_>>().join("\n");
    assert!(text.contains("Verified built-in OpenBible references"),"Built-in source status must be explicit even when this edition is unsupported");
    assert!(text.contains("Your imported directional references"),"Private imported collection has separate scope");
    assert!(text.contains("No private reference collection loaded."));
    assert!(!text.contains("No reference collection loaded. Use Cross-references first."));
    assert!(jump.is_none());assert_eq!(r.current,before);
}
#[test]
#[cfg(all(openbible_xref,translation_asv))]
fn packed_context_shows_and_uses_exact_builtin_source_without_import(){
    let mut r=Reader::load(synthetic_context_journal(),"ASV".into()).unwrap();
    let p=Passage::new("Genesis",1,1,"ASV").unwrap();r.navigate(p.clone());
    assert!(r.refs.links.is_empty());
    let ctx=egui::Context::default();context_labels_and_jump(&mut r,&ctx,vec![]);
    let(labels,jump)=context_labels_and_jump(&mut r,&ctx,vec![]);
    assert!(jump.is_none());
    let text=labels.iter().map(|(s,_)|s.as_str()).collect::<Vec<_>>().join("\n");
    assert!(text.contains("Verified built-in OpenBible references")&&text.contains("62 outgoing source rows"));
    assert!(text.contains("No private reference collection loaded."));
    let pos=labels.iter().find(|(s,_)|s=="Jer.51.15").expect("visible exact first source citation").1;
    for pressed in [true,false]{
        let(_,jump)=context_labels_and_jump(&mut r,&ctx,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);
        if !pressed{assert_eq!(jump,Some(Passage::new("Jeremiah",51,15,"ASV").unwrap()));}
    }
    assert_eq!(r.current,p,"The outer workspace owns navigation; preview does not mutate position.");
}
