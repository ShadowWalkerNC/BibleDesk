//! Compact local presentation of typed source metadata; no generated interpretation.
use super::*;
use crate::public_knowledge::{self as knowledge, Audience, Availability, Category, GraphError, GraphPage, Node, TargetAvailability};

mod named;
pub(super) use named::NamedStudy;
const PREVIEW_ROWS:usize=50;
const WORD_LINKS:usize=6;
const CROSSREF_PAGE:usize=8;

fn source_details(ui:&mut egui::Ui, source:knowledge::SourceVersion) {
    ui.collapsing("Source and citation details", |ui| {
        ui.label(source.attribution);
        ui.label(format!("Version: {}", source.revision));
        ui.label(source.transformation);
        ui.label(source.versification);
        ui.label(format!("Source pack SHA-256: {}",source.derived_sha256));
        ui.hyperlink_to("Source",source.source_url);
        ui.hyperlink_to(source.license,source.license_url);
    });
}
fn other_sources(ui:&mut egui::Ui,page:&GraphPage) {
    ui.collapsing("Other study collections",|ui| {
        for status in &page.categories {
            let name=match status.category {
                Category::OriginalLanguage=>"Original language",Category::CrossReference=>"Cross-references",
                Category::Person=>"People",Category::Place=>"Places",Category::History=>"History",
                Category::Archaeology=>"Archaeology",Category::Science=>"Science",
                Category::Dictionary=>"Dictionary graph excerpts",Category::Commentary=>"Commentary graph",
            };
            let availability=match status.availability {
                Availability::LocalOnly=>"Verified local source",Availability::NotInstalled=>"Not installed in graph",
                Availability::ProvenancePending=>"Provenance and rights review pending",Availability::PublicApprovalPending=>"Public release not approved",
                Availability::SourceUnavailable=>"Source unavailable",Availability::NoRecord=>"No record for this selection",
                Availability::UnsupportedMapping=>"Mapping unavailable",
            };
            ui.small(format!("{name}: {availability}"));
        }
    });
}
fn error_label(ui:&mut egui::Ui,error:GraphError) {
    ui.label(match error {
        GraphError::UnsupportedMapping=>"Source mapping unavailable for this edition.",
        GraphError::InvalidAnchor=>"No verified source link for this selection.",
        GraphError::SourceUnavailable=>"Verified source unavailable. Check the local data pack.",
        GraphError::InvalidLimit=>"Source preview unavailable.",
    });
}
fn word_page(p:&Passage,ordinal:usize,id:&str)->Result<GraphPage,GraphError> {
    let ix=step_index::index().ok_or(GraphError::SourceUnavailable)?;
    let row=knowledge::source_row(ix,ordinal).ok_or(GraphError::InvalidAnchor)?;
    if !ix.range(p).contains(&ordinal)||!row.literal_identifiers.contains(&id) {return Err(GraphError::InvalidAnchor);}
    knowledge::graph(Node::ExactStepIdentifier{pack_sha256:knowledge::STEP_PACK_SHA256,key:id.to_owned()},&p.edition,Audience::LocalGuest,PREVIEW_ROWS)
}
#[derive(Debug,PartialEq,Eq)]
struct WordLink { passage:Passage, ordinal:usize, citation:String }
fn word_links(page:&GraphPage,current:&Passage,c:&Catalog)->Vec<WordLink> {
    let mut result:Vec<WordLink>=Vec::new();
    for e in &page.edges {
        if e.relation!=knowledge::Relation::ExactIdentifierOccursAt {continue;}
        if let (Node::StepRow{ordinal,..},Some(Node::EditionVerse{passage,..}))=(&e.to,&e.target_reading) {
            if passage==current||c.lookup(passage).is_none()||result.iter().any(|r|r.passage==*passage){continue;}
            result.push(WordLink{passage:passage.clone(),ordinal:*ordinal,citation:e.source_selector.clone()});
            if result.len()==WORD_LINKS {break;}
        }
    }
    result
}
#[derive(Default)]
pub(super) struct WordRelated {
    cached:Option<(Passage,usize,String,Result<GraphPage,GraphError>)>,
}
impl WordRelated {
    pub(super) fn panel(&mut self,ui:&mut egui::Ui,p:&Passage,ordinal:usize,id:&str,c:&Catalog)->Option<(Passage,usize)> {
        if id.is_empty()||id.contains(':') {return None;}
        if !self.cached.as_ref().is_some_and(|(pass,row,key,_)|pass==p&&*row==ordinal&&key==id) {
            self.cached=Some((p.clone(),ordinal,id.to_owned(),word_page(p,ordinal,id)));
        }
        let page=match &self.cached.as_ref().unwrap().3 {Ok(page)=>page,Err(error)=>{error_label(ui,*error);return None;}};
        ui.strong("Related verses · exact source ID");
        if let Some(source)=page.source_version {
            ui.small(format!("{} · {} · {}",source.namespace,&source.revision[..12],source.license));
            ui.small("Equal verse numbers only; not English-word alignment or interpretation.");
            ui.label(format!("{} source rows · {} distinct references · {} available in {}",page.total_edges,page.distinct_source_references.unwrap_or(0),page.available_distinct_references.unwrap_or(0),p.edition));
            let links=word_links(page,p,c);
            let mut jump=None;
            ui.collapsing(format!("Related verse preview ({})",links.len()),|ui| {
                ui.small(format!("First {} source rows; duplicate verse numbers collapsed. Full source-row list below.",page.edges.len()));
                if links.is_empty(){ui.label("No other available verse in this preview.");}
                for link in links {
                    if ui.button(format!("{} {}:{}",link.passage.book,link.passage.chapter,link.passage.verse)).clicked(){jump=Some((link.passage,link.ordinal));}
                    ui.small(format!("STEP {}",link.citation));
                }
            });
            source_details(ui,source);
            return jump;
        }
        ui.label("Verified original-language graph unavailable.");
        None
    }
}

fn crossref_page(p:&Passage)->Result<GraphPage,GraphError> {
    let hash=bundled::provenance(&p.edition).map_err(|_|GraphError::UnsupportedMapping)?.sha256;
    knowledge::graph_category(Node::EditionVerse{passage:p.clone(),edition_sha256:hash},&p.edition,Audience::LocalGuest,Category::CrossReference,PREVIEW_ROWS)
}
#[derive(Debug,PartialEq,Eq)]
struct CrossrefCard { title:String, metadata:String, jump:Option<Passage>, unavailable:Option<&'static str> }
fn crossref_card(e:&knowledge::Edge,c:&Catalog)->CrossrefCard {
    let title=match &e.to {Node::OpenBibleTarget{original_osis,..}=>original_osis.clone(),_=>"Unknown source target".to_owned()};
    let mut unavailable=match e.target_availability {
        TargetAvailability::MissingSelectedEditionVerse=>Some("Target verse missing in this edition."),
        TargetAvailability::UnsupportedRangeMapping=>Some("Full multi-chapter/book range mapping is not verified."),
        TargetAvailability::NotApplicable=>Some("No verse target."),TargetAvailability::Available=>None,
    };
    let jump=match (&e.target_reading,unavailable) {
        (Some(Node::EditionVerse{passage,..}),None) if c.lookup(passage).is_some()=>Some(passage.clone()),
        (Some(Node::EditionRange{first,last,..}),None) if first.book==last.book&&first.chapter==last.chapter&&first.edition==last.edition&&first.verse<=last.verse&&(first.verse..=last.verse).all(|v|Passage::new(&first.book,first.chapter,v,&first.edition).ok().is_some_and(|p|c.lookup(&p).is_some()))=>Some(first.clone()),
        _=>{if unavailable.is_none(){unavailable=Some("Target unavailable in this edition.");}None}
    };
    let title=if jump.is_some()&&matches!(e.target_reading,Some(Node::EditionRange{..})){format!("{title} (open range start)")}else{title};
    let metadata=format!("{} • {} • votes {}",e.original_origin.as_deref().unwrap_or("Unknown origin"),e.source_selector,e.raw_votes.map_or_else(||"unavailable".into(),|v|format!("{v:+}")));
    CrossrefCard{title,metadata,jump,unavailable}
}
#[derive(Default)]
pub(super) struct CrossReferences {
    cached:Option<(Passage,Result<GraphPage,GraphError>)>,
    page:usize,
}
impl CrossReferences {
    fn ensure_anchor(&mut self,p:&Passage){
        if !self.cached.as_ref().is_some_and(|(pass,_)|pass==p) {self.cached=Some((p.clone(),crossref_page(p)));self.page=0;}
    }
    // Small preview from the same source graph/cache/target guard as References.
    // Never conflate imported personal links or imply that source metadata is proof.
    pub(super) fn context_preview(&mut self,ui:&mut egui::Ui,p:&Passage,c:&Catalog)->Option<Passage>{
        self.ensure_anchor(p);
        ui.strong("Verified built-in OpenBible references");
        let page=match &self.cached.as_ref().unwrap().1{
            Ok(page)=>page,
            Err(error)=>{error_label(ui,*error);return None;}
        };
        let Some(source)=page.source_version else{ui.label("Verified OpenBible source unavailable.");return None;};
        ui.small(format!("{} outgoing source rows | OpenBible.info | {}",page.total_edges,source.license));
        ui.small("Directed source citations; equal verse numbers only. Not proof, interpretation or a verified alignment.");
        if page.edges.is_empty(){ui.label("No outgoing source references here.");return None;}
        let mut jump=None;
        for edge in page.edges.iter().take(3){
            let card=crossref_card(edge,c);
            if ui.add_enabled(card.jump.is_some(),Button::new(card.title)).clicked(){jump=card.jump;}
            ui.small(card.metadata);
            if let Some(reason)=card.unavailable{ui.small(reason);}
        }
        if page.total_edges>3{ui.small("Preview: first three source rows. Open References for more.");}
        jump
    }
    pub(super) fn panel(&mut self,ui:&mut egui::Ui,p:&Passage,c:&Catalog)->Option<Passage> {
        self.ensure_anchor(p);
        let page=match &self.cached.as_ref().unwrap().1 {Ok(page)=>page,Err(error)=>{error_label(ui,*error);return None;}};
        ui.strong("Directed cross-references");
        if let Some(source)=page.source_version {
            ui.small(format!("OpenBible.info · {} · {}",source.revision,source.license));
            ui.small("Source-directed links; equal verse numbers only. Signed votes are source metadata, not confidence or endorsement.");
            if page.edges.is_empty(){ui.label("No outgoing source references here.");}
            else {
                self.page=self.page.min(page.edges.len().saturating_sub(1)/CROSSREF_PAGE);
                let from=self.page*CROSSREF_PAGE; let end=(from+CROSSREF_PAGE).min(page.edges.len());
                ui.label(format!("Showing {}–{} of {} source rows",from+1,end,page.total_edges));
                let mut jump=None;
                for edge in &page.edges[from..end] {
                    let card=crossref_card(edge,c);
                    if ui.add_enabled(card.jump.is_some(),Button::new(card.title)).clicked(){jump=card.jump;}
                    ui.small(card.metadata);
                    if let Some(reason)=card.unavailable {ui.small(reason);}
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(self.page>0,Button::new("Previous references")).clicked(){self.page-=1;}
                    if ui.add_enabled(end<page.edges.len(),Button::new("More references")).clicked(){self.page+=1;}
                });
                if page.truncated {ui.small(format!("Preview limited to first {} original source rows.",page.edges.len()));}
                if jump.is_some(){return jump;}
            }
            source_details(ui,source);
        } else {ui.label("Verified OpenBible source unavailable.");}
        other_sources(ui,page);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn study_presentation_exact_word_links_and_no_implicit_alignment(){
        let c=bundled::edition("ASV").unwrap();let p=Passage::new("Genesis",1,1,"ASV").unwrap();
        let graph=word_page(&p,2,"H0430G").unwrap();assert_eq!(graph.total_edges,2385);assert_eq!(graph.distinct_source_references,Some(2088));
        assert!(word_page(&p,2,"H0430").is_err());assert!(word_page(&p,2,"H0430J").is_err());
        let links=word_links(&graph,&p,&c);assert!(!links.is_empty());assert!(links.len()<=WORD_LINKS);assert!(links.iter().all(|l|l.passage!=p&&c.lookup(&l.passage).is_some()));
        let ix=step_index::index().unwrap();assert!(ix.dictionary("H0430J").is_none());
        let john=Passage::new("John",1,1,"ASV").unwrap();let ordinal=ix.range(&john).find(|o|knowledge::source_row(ix,*o).unwrap().literal_identifiers.contains(&"G3056")).unwrap();
        let graph=word_page(&john,ordinal,"G3056").unwrap();assert_eq!(graph.total_edges,332);assert!(!word_links(&graph,&john,&c).is_empty());
    }
    #[test]
    fn study_presentation_crossrefs_range_and_missing_target(){
        let c=bundled::edition("ASV").unwrap();let p=Passage::new("Genesis",1,1,"ASV").unwrap();let graph=crossref_page(&p).unwrap();
        let card=crossref_card(&graph.edges[0],&c);assert_eq!(card.title,"Jer.51.15");assert!(card.metadata.contains("row:1")&&card.metadata.contains("+92"));assert!(card.jump.is_some());
        let card=crossref_card(&graph.edges[1],&c);assert_eq!(card.title,"Prov.8.22-Prov.8.30 (open range start)");assert_eq!(card.jump.unwrap().verse,22);
        let mut missing=graph.edges[1].clone();missing.target_availability=TargetAvailability::MissingSelectedEditionVerse;missing.target_reading=None;missing.raw_votes=Some(-2);
        let card=crossref_card(&missing,&c);assert!(card.jump.is_none());assert!(card.metadata.contains("-2"));assert!(card.unavailable.unwrap().contains("missing"));
        missing.target_availability=TargetAvailability::UnsupportedRangeMapping;let card=crossref_card(&missing,&c);assert!(card.jump.is_none());assert!(card.unavailable.unwrap().contains("not verified"));
        // Actual snapshot rows, not merely synthetic presentation fixtures.
        for (chapter,verse,selector,votes,reason) in [(42,21,"row:11055",4,Some("missing")),(17,10,"row:4049",2,Some("not verified")),(1,2,"row:66",-28,None)] {
            let p=Passage::new("Genesis",chapter,verse,"ASV").unwrap();let graph=crossref_page(&p).unwrap();let edge=graph.edges.iter().find(|e|e.source_selector==selector).unwrap();let card=crossref_card(edge,&c);
            assert_eq!(edge.raw_votes,Some(votes));assert!(card.metadata.contains(&format!("{votes:+}")));
            if let Some(reason)=reason {assert!(card.jump.is_none());assert!(card.unavailable.unwrap().contains(reason));}
        }
    }
}
