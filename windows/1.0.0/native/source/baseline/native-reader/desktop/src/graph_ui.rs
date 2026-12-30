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
fn trail_error_label(error:knowledge::TrailError)->&'static str {
    match error {
        knowledge::TrailError::PublicExportDenied=>"Public export is not approved for this study trail.",
        knowledge::TrailError::CategoryUnavailable(_)=>"This source collection is unavailable for trail navigation.",
        knowledge::TrailError::HopCapReached=>"Trail hop limit reached (8 hops). Go back or reset the trail.",
        knowledge::TrailError::InvalidEdge=>"Selected source edge could not be verified.",
        knowledge::TrailError::EditionMismatch=>"Edition mismatch blocked trail navigation.",
        knowledge::TrailError::PackHashMismatch=>"Source pack hash mismatch blocked trail navigation.",
        knowledge::TrailError::UnavailableTarget(_)=>"Target verse is unavailable in this edition.",
        knowledge::TrailError::BlankTargetVerse=>"Blank verse is not a valid navigation target.",
        knowledge::TrailError::Graph(_)=>"Graph lookup failed for this trail step.",
    }
}
fn node_short_label(node:&Node)->String {
    match node {
        Node::EditionVerse{passage,..}=>format!("{} {}:{}",passage.book,passage.chapter,passage.verse),
        Node::EditionRange{first,last,..}=>format!("{} {}:{}–{}",first.book,first.chapter,first.verse,last.verse),
        Node::StepRow{original_reference,..}=>original_reference.clone(),
        Node::ExactStepIdentifier{key,..}=>key.clone(),
        Node::OpenBibleTarget{original_osis,..}=>original_osis.clone(),
        Node::SourceRecord{authority_id,..}=>authority_id.clone(),
        Node::SourceCitation{raw_reference,..}=>raw_reference.clone(),
    }
}
fn trail_follow_crossref(
    trail:&mut Option<knowledge::GraphTrail>,
    notice:&mut Option<&'static str>,
    page:&GraphPage,
    anchor:&Passage,
    edition_sha256:&str,
    edge_index:usize,
    c:&Catalog,
)->Option<Passage> {
    let root=Node::EditionVerse{passage:anchor.clone(),edition_sha256:edition_sha256.to_owned()};
    let mut next=match trail.take() {
        Some(existing) if existing.current_passage()==Some(anchor)&&existing.edition()==anchor.edition=>existing,
        _=>match knowledge::GraphTrail::start(root,&anchor.edition,edition_sha256,Audience::LocalGuest) {
            Ok(started)=>started,
            Err(error)=>{*notice=Some(trail_error_label(error));return None;}
        },
    };
    match next.follow_edge(page,Category::CrossReference,edge_index,c,Audience::LocalGuest) {
        Ok(step)=>{
            let dest=step.target_passage.clone();
            *notice=None;
            *trail=Some(next);
            dest
        }
        Err(error)=>{
            *notice=Some(trail_error_label(error));
            *trail=Some(next);
            None
        }
    }
}
fn trail_back(trail:&mut Option<knowledge::GraphTrail>,notice:&mut Option<&'static str>)->Option<Passage> {
    let t=trail.as_mut()?;
    t.back()?;
    *notice=None;
    let dest=t.current_passage().cloned();
    if !t.can_back(){*trail=None;}
    dest
}
fn trail_reset(trail:&mut Option<knowledge::GraphTrail>,notice:&mut Option<&'static str>)->Option<Passage> {
    let mut t=trail.take()?;
    t.reset();
    *notice=None;
    t.current_passage().cloned()
}
struct PendingTrail {
    origin:Passage,
    destination:Passage,
    next_trail:Option<knowledge::GraphTrail>,
    next_notice:Option<&'static str>,
}
fn stage_trail_follow(
    trail:&Option<knowledge::GraphTrail>,
    notice:&mut Option<&'static str>,
    pending:&mut Option<PendingTrail>,
    page:&GraphPage,
    anchor:&Passage,
    edition_sha256:&str,
    edge_index:usize,
    c:&Catalog,
)->Option<Passage> {
    let mut next_trail=trail.clone();
    let mut next_notice=None;
    match trail_follow_crossref(&mut next_trail,&mut next_notice,page,anchor,edition_sha256,edge_index,c) {
        Some(dest)=>{
            *pending=Some(PendingTrail{origin:anchor.clone(),destination:dest.clone(),next_trail,next_notice});
            Some(dest)
        }
        None=>{
            *pending=None;
            *notice=next_notice;
            None
        }
    }
}
fn stage_trail_back(
    trail:&Option<knowledge::GraphTrail>,
    pending:&mut Option<PendingTrail>,
    anchor:&Passage,
)->Option<Passage> {
    *pending=None;
    let mut next_trail=trail.clone();
    let mut next_notice=None;
    let dest=trail_back(&mut next_trail,&mut next_notice)?;
    *pending=Some(PendingTrail{origin:anchor.clone(),destination:dest.clone(),next_trail,next_notice});
    Some(dest)
}
fn stage_trail_reset(
    trail:&Option<knowledge::GraphTrail>,
    pending:&mut Option<PendingTrail>,
    anchor:&Passage,
)->Option<Passage> {
    *pending=None;
    let mut next_trail=trail.clone();
    let mut next_notice=None;
    let dest=trail_reset(&mut next_trail,&mut next_notice)?;
    *pending=Some(PendingTrail{origin:anchor.clone(),destination:dest.clone(),next_trail,next_notice});
    Some(dest)
}
#[derive(Default)]
pub(super) struct CrossReferences {
    cached:Option<(Passage,Result<GraphPage,GraphError>)>,
    page:usize,
    trail:Option<knowledge::GraphTrail>,
    trail_notice:Option<&'static str>,
    pending:Option<PendingTrail>,
}
impl CrossReferences {
    fn ensure_anchor(&mut self,p:&Passage){
        if !self.cached.as_ref().is_some_and(|(pass,_)|pass==p) {self.cached=Some((p.clone(),crossref_page(p)));self.page=0;}
    }
    pub(super) fn reconcile_navigation(&mut self,actual:&Passage,accepted:bool){
        let Some(pending)=self.pending.take() else {return;};
        if accepted && actual==&pending.destination {
            self.trail=pending.next_trail;
            self.trail_notice=pending.next_notice;
        }
    }
    fn reconcile_pending_on_frame(&mut self,p:&Passage){
        if let Some(pending)=self.pending.take() {
            // Defensive fallback if caller skipped reconcile_navigation:
            // commit only on distinct-passage arrival; never infer same-passage success from equality.
            if pending.destination!=pending.origin && p==&pending.destination {
                self.trail=pending.next_trail;
                self.trail_notice=pending.next_notice;
            }
        }
        if self.trail.as_ref().is_some_and(|t|t.current_passage()!=Some(p)||t.edition()!=p.edition) {
            self.trail=None;
            self.trail_notice=None;
        }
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
            ui.push_id(&edge.source_selector,|ui|{ui.collapsing("Citation details",|ui|{ui.small(card.metadata);});});
            if let Some(reason)=card.unavailable{ui.small(reason);}
        }
        if page.total_edges>3{ui.small("Preview: first three source rows. Open References for more.");}
        jump
    }
    pub(super) fn panel(&mut self,ui:&mut egui::Ui,p:&Passage,c:&Catalog)->Option<Passage> {
        self.reconcile_pending_on_frame(p);
        self.ensure_anchor(p);
        let mut trail_jump=None;
        let show_trail=self.trail.as_ref().is_some_and(|t|t.can_back())||self.trail_notice.is_some();
        if show_trail {
            ui.group(|ui|{
                if let Some(t)=self.trail.as_ref() {
                    ui.small(format!("Study trail: {}/{} hops · {} → {}",t.depth(),knowledge::TRAIL_MAX_HOPS,node_short_label(t.root()),node_short_label(t.current_node())));
                    if let Some(last)=t.steps().last() {
                        let cat=match last.category {
                            Category::CrossReference=>"Cross-reference",
                            Category::OriginalLanguage=>"Original language",
                            Category::Person=>"Person",
                            Category::Place=>"Place",
                            Category::Dictionary=>"Dictionary",
                            _=>"Source",
                        };
                        let sha_prefix=last.edge.source.derived_sha256.get(..12).unwrap_or(last.edge.source.derived_sha256);
                        ui.collapsing("Last trail citation",|ui|{ui.small(format!("{cat} · {} · {} ({sha_prefix})",last.edge.source_selector,last.edge.source.namespace));});
                    }
                }
                if let Some(reason)=self.trail_notice {ui.small(reason);}
                ui.horizontal_wrapped(|ui|{
                    if self.trail.as_ref().is_some_and(|t|t.can_back()) {
                        if ui.button("Back in trail").clicked(){trail_jump=stage_trail_back(&self.trail,&mut self.pending,p);}
                        if ui.button("Reset trail").clicked(){trail_jump=stage_trail_reset(&self.trail,&mut self.pending,p);}
                    }
                });
            });
            if trail_jump.is_some(){return trail_jump;}
        }
        let page=match &self.cached.as_ref().unwrap().1 {Ok(page)=>page,Err(error)=>{error_label(ui,*error);return None;}};
        ui.strong("Directed cross-references");
        if let Some(source)=page.source_version {
            ui.small(format!("OpenBible.info · {}",source.license));
            ui.small("Source-directed links; equal verse numbers only. Signed votes are source metadata, not confidence or endorsement.");
            if page.edges.is_empty(){ui.label("No outgoing source references here.");}
            else {
                self.page=self.page.min(page.edges.len().saturating_sub(1)/CROSSREF_PAGE);
                let from=self.page*CROSSREF_PAGE; let end=(from+CROSSREF_PAGE).min(page.edges.len());
                ui.label(format!("Showing {}–{} of {} source rows",from+1,end,page.total_edges));
                let mut chosen_edge=None;
                for (offset,edge) in page.edges[from..end].iter().enumerate() {
                    let card=crossref_card(edge,c);
                    if ui.add_enabled(card.jump.is_some(),Button::new(card.title)).clicked(){chosen_edge=Some(from+offset);}
                    ui.push_id(&edge.source_selector,|ui|{ui.collapsing("Citation details",|ui|{ui.small(card.metadata);});});
                    if let Some(reason)=card.unavailable {ui.small(reason);}
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(self.page>0,Button::new("Previous references")).clicked(){self.page-=1;}
                    if ui.add_enabled(end<page.edges.len(),Button::new("More references")).clicked(){self.page+=1;}
                });
                if page.truncated {ui.small(format!("Preview limited to first {} original source rows.",page.edges.len()));}
                if let Some(edge_index)=chosen_edge {
                    return match bundled::provenance(&p.edition) {
                        Ok(prov)=>stage_trail_follow(&self.trail,&mut self.trail_notice,&mut self.pending,page,p,&prov.sha256,edge_index,c),
                        Err(_)=>{self.pending=None;self.trail_notice=Some(trail_error_label(knowledge::TrailError::EditionMismatch));None}
                    };
                }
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
    #[test]
    fn study_presentation_crossref_trail_follow_cap_back_and_reset(){
        let c=Catalog::parse("edition\tbook\tchapter\tverse\ttext\nTEST\tGenesis\t1\t1\tSynthetic verse one.\nTEST\tGenesis\t1\t2\tSynthetic verse two.\n").unwrap();
        let ed_hash="SYNTHETIC_EDITION_SHA256";
        let v1=Passage::new("Genesis",1,1,"TEST").unwrap();
        let v2=Passage::new("Genesis",1,2,"TEST").unwrap();
        let mk_page=|from:&Passage,to:&Passage,osis:&str,selector:&str| {
            let categories=Category::ALL.into_iter().map(|category|knowledge::CategoryStatus{
                category,
                availability:if category==Category::CrossReference{Availability::LocalOnly}else{Availability::NotInstalled},
            }).collect();
            let edge=knowledge::Edge{
                from:Node::EditionVerse{passage:from.clone(),edition_sha256:ed_hash.into()},
                relation:knowledge::Relation::DirectedCrossReference,
                to:Node::OpenBibleTarget{source_sha256:openbible_xref::PACK_SHA256,original_osis:osis.into()},
                source:knowledge::OPENBIBLE_SOURCE,
                source_selector:selector.into(),
                mapping:knowledge::Mapping::DirectedEditorialEqualNumber,
                target_availability:TargetAvailability::Available,
                raw_votes:Some(1),
                original_origin:Some("Gen.1.1".into()),
                target_reading:Some(Node::EditionVerse{passage:to.clone(),edition_sha256:ed_hash.into()}),
            };
            GraphPage{categories,source_version:Some(knowledge::OPENBIBLE_SOURCE),edges:vec![edge],total_edges:1,distinct_source_references:None,available_distinct_references:None,truncated:false}
        };
        let p12=mk_page(&v1,&v2,"Gen.1.2","row:1");
        let p21=mk_page(&v2,&v1,"Gen.1.1","row:2");
        let mut trail=None;
        let mut notice=None;
        let mut current=v1.clone();
        for hop in 0..knowledge::TRAIL_MAX_HOPS {
            let page=if hop%2==0{&p12}else{&p21};
            let dest=trail_follow_crossref(&mut trail,&mut notice,page,&current,ed_hash,0,&c).unwrap();
            assert!(notice.is_none());
            current=dest;
        }
        assert_eq!(trail.as_ref().unwrap().depth(),knowledge::TRAIL_MAX_HOPS);
        assert!(trail_follow_crossref(&mut trail,&mut notice,&p12,&current,ed_hash,0,&c).is_none());
        assert!(notice.unwrap().contains("hop limit"));
        let back_dest=trail_back(&mut trail,&mut notice).unwrap();
        assert_eq!(back_dest,v2);
        assert_eq!(trail.as_ref().unwrap().depth(),knowledge::TRAIL_MAX_HOPS-1);
        assert!(notice.is_none());
        let reset_dest=trail_reset(&mut trail,&mut notice).unwrap();
        assert_eq!(reset_dest,v1);
        assert!(trail.is_none());
    }
    fn synthetic_xref_page_for_test(from:&Passage,to:&Passage,ed_hash:&str,osis:&str,selector:&str)->GraphPage {
        let categories=Category::ALL.into_iter().map(|category|knowledge::CategoryStatus{
            category,
            availability:if category==Category::CrossReference{Availability::LocalOnly}else{Availability::NotInstalled},
        }).collect();
        let edge=knowledge::Edge{
            from:Node::EditionVerse{passage:from.clone(),edition_sha256:ed_hash.into()},
            relation:knowledge::Relation::DirectedCrossReference,
            to:Node::OpenBibleTarget{source_sha256:openbible_xref::PACK_SHA256,original_osis:osis.into()},
            source:knowledge::OPENBIBLE_SOURCE,
            source_selector:selector.into(),
            mapping:knowledge::Mapping::DirectedEditorialEqualNumber,
            target_availability:TargetAvailability::Available,
            raw_votes:Some(1),
            original_origin:Some("Gen.1.1".into()),
            target_reading:Some(Node::EditionVerse{passage:to.clone(),edition_sha256:ed_hash.into()}),
        };
        GraphPage{categories,source_version:Some(knowledge::OPENBIBLE_SOURCE),edges:vec![edge],total_edges:1,distinct_source_references:None,available_distinct_references:None,truncated:false}
    }
    #[test]
    fn study_presentation_crossref_trail_prospective_reject_accept_and_same_passage(){
        let c=Catalog::parse("edition\tbook\tchapter\tverse\ttext\nTEST\tGenesis\t1\t1\tSynthetic verse one.\nTEST\tGenesis\t1\t2\tSynthetic verse two.\nTEST\tGenesis\t1\t3\tSynthetic verse three.\nTEST\tGenesis\t1\t4\tSynthetic verse four.\n").unwrap();
        let ed_hash="SYNTHETIC_EDITION_SHA256";
        let v1=Passage::new("Genesis",1,1,"TEST").unwrap();
        let v2=Passage::new("Genesis",1,2,"TEST").unwrap();
        let v3=Passage::new("Genesis",1,3,"TEST").unwrap();
        let v4=Passage::new("Genesis",1,4,"TEST").unwrap();
        let p12=synthetic_xref_page_for_test(&v1,&v2,ed_hash,"Gen.1.2","row:1");
        let p23=synthetic_xref_page_for_test(&v2,&v3,ed_hash,"Gen.1.3","row:2");
        let p34=synthetic_xref_page_for_test(&v3,&v4,ed_hash,"Gen.1.4","row:3");
        let p21=synthetic_xref_page_for_test(&v2,&v1,ed_hash,"Gen.1.1","row:4");
        let p11=synthetic_xref_page_for_test(&v1,&v1,ed_hash,"Gen.1.1","row:5");
        struct Nav { current:Passage, dirty_margin:bool, remember_ok:bool, history:Vec<Passage>, journal_writes:usize, error:Option<&'static str> }
        impl Nav {
            fn navigate(&mut self,dest:Passage)->bool {
                if self.dirty_margin && dest!=self.current { self.error=Some("dirty"); return false; }
                if !self.remember_ok { self.error=Some("remember"); return false; }
                self.journal_writes+=1;
                if self.current!=dest { self.history.push(self.current.clone()); }
                self.current=dest;
                self.error=None;
                true
            }
        }
        let mut cr=CrossReferences::default();
        let mut nav=Nav{current:v1.clone(),dirty_margin:false,remember_ok:true,history:Vec::new(),journal_writes:0,error:None};
        // Establish 2-hop trail: v1 -> v2 -> v3.
        for page in [&p12,&p23] {
            let dest=stage_trail_follow(&cr.trail,&mut cr.trail_notice,&mut cr.pending,page,&nav.current,ed_hash,0,&c).unwrap();
            let accepted=nav.navigate(dest);
            assert!(accepted);
            cr.reconcile_navigation(&nav.current,accepted);
        }
        assert_eq!(nav.current,v3);
        assert_eq!(nav.history,vec![v1.clone(),v2.clone()]);
        assert_eq!(nav.journal_writes,2);
        assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
        // Dirty-margin rejection: Forward, Back, Reset all preserve prior trail and history/journal.
        nav.dirty_margin=true;
        for op in 0..3 {
            let dest=match op {
                0=>stage_trail_follow(&cr.trail,&mut cr.trail_notice,&mut cr.pending,&p34,&nav.current,ed_hash,0,&c),
                1=>stage_trail_back(&cr.trail,&mut cr.pending,&nav.current),
                _=>stage_trail_reset(&cr.trail,&mut cr.pending,&nav.current),
            }.unwrap();
            assert!(cr.pending.is_some());
            let accepted=nav.navigate(dest);
            assert!(!accepted);
            assert_eq!(nav.error,Some("dirty"));
            cr.reconcile_navigation(&nav.current,accepted);
            assert!(cr.pending.is_none());
            cr.reconcile_pending_on_frame(&nav.current);
            assert_eq!(nav.current,v3);
            assert_eq!(nav.history,vec![v1.clone(),v2.clone()]);
            assert_eq!(nav.journal_writes,2);
            assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
            assert_eq!(cr.trail.as_ref().unwrap().current_passage(),Some(&v3));
        }
        // Persistence rejection: Back and Reset preserve prior trail and history/journal.
        nav.dirty_margin=false;
        nav.remember_ok=false;
        for op in 0..2 {
            let dest=if op==0 {
                stage_trail_back(&cr.trail,&mut cr.pending,&nav.current)
            } else {
                stage_trail_reset(&cr.trail,&mut cr.pending,&nav.current)
            }.unwrap();
            assert!(cr.pending.is_some());
            let accepted=nav.navigate(dest);
            assert!(!accepted);
            assert_eq!(nav.error,Some("remember"));
            cr.reconcile_navigation(&nav.current,accepted);
            assert!(cr.pending.is_none());
            cr.reconcile_pending_on_frame(&nav.current);
            assert_eq!(nav.current,v3);
            assert_eq!(nav.journal_writes,2);
            assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
        }
        // Accepted Forward -> Back -> Reset.
        nav.remember_ok=true;
        let d_fwd=stage_trail_follow(&cr.trail,&mut cr.trail_notice,&mut cr.pending,&p34,&nav.current,ed_hash,0,&c).unwrap();
        let ok_fwd=nav.navigate(d_fwd);
        cr.reconcile_navigation(&nav.current,ok_fwd);
        assert_eq!((&nav.current,cr.trail.as_ref().unwrap().depth()),(&v4,3));
        let d_back=stage_trail_back(&cr.trail,&mut cr.pending,&nav.current).unwrap();
        let ok_back=nav.navigate(d_back);
        cr.reconcile_navigation(&nav.current,ok_back);
        assert_eq!((&nav.current,cr.trail.as_ref().unwrap().depth()),(&v3,2));
        let d_reset=stage_trail_reset(&cr.trail,&mut cr.pending,&nav.current).unwrap();
        let ok_reset=nav.navigate(d_reset);
        cr.reconcile_navigation(&nav.current,ok_reset);
        assert_eq!(nav.current,v1);
        assert!(cr.trail.is_none());
        // Same-passage cycle: v1 -> v2 -> v1 (origin == root == v1).
        for page in [&p12,&p21] {
            let dest=stage_trail_follow(&cr.trail,&mut cr.trail_notice,&mut cr.pending,page,&nav.current,ed_hash,0,&c).unwrap();
            let accepted=nav.navigate(dest);
            cr.reconcile_navigation(&nav.current,accepted);
        }
        assert_eq!(nav.current,v1);
        assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
        let hist_before=nav.history.len();
        let writes_before=nav.journal_writes;
        // Same-passage Reset rejected by remember failure.
        nav.remember_ok=false;
        let d_same_reset=stage_trail_reset(&cr.trail,&mut cr.pending,&nav.current).unwrap();
        assert_eq!(d_same_reset,v1);
        let ok_same_reset=nav.navigate(d_same_reset);
        assert!(!ok_same_reset);
        cr.reconcile_navigation(&nav.current,ok_same_reset);
        assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
        assert_eq!(nav.history.len(),hist_before);
        assert_eq!(nav.journal_writes,writes_before);
        // Same-passage Forward rejected by remember failure.
        let d_same_fwd=stage_trail_follow(&cr.trail,&mut cr.trail_notice,&mut cr.pending,&p11,&nav.current,ed_hash,0,&c).unwrap();
        assert_eq!(d_same_fwd,v1);
        let ok_same_fwd=nav.navigate(d_same_fwd);
        assert!(!ok_same_fwd);
        cr.reconcile_navigation(&nav.current,ok_same_fwd);
        assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
        // Defensive frame fallback never infers same-passage commit from equality alone.
        let _=stage_trail_reset(&cr.trail,&mut cr.pending,&nav.current).unwrap();
        cr.reconcile_pending_on_frame(&nav.current);
        assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
        // Same-passage Forward accepted commits without pushing duplicate history.
        nav.remember_ok=true;
        let d_same_fwd_ok=stage_trail_follow(&cr.trail,&mut cr.trail_notice,&mut cr.pending,&p11,&nav.current,ed_hash,0,&c).unwrap();
        let ok_same_fwd_ok=nav.navigate(d_same_fwd_ok);
        assert!(ok_same_fwd_ok);
        cr.reconcile_navigation(&nav.current,ok_same_fwd_ok);
        assert_eq!(cr.trail.as_ref().unwrap().depth(),3);
        assert_eq!(nav.history.len(),hist_before);
        assert_eq!(nav.journal_writes,writes_before+1);
        // Same-passage Reset accepted clears trail without pushing duplicate history.
        let d_same_reset_ok=stage_trail_reset(&cr.trail,&mut cr.pending,&nav.current).unwrap();
        let ok_same_reset_ok=nav.navigate(d_same_reset_ok);
        assert!(ok_same_reset_ok);
        cr.reconcile_navigation(&nav.current,ok_same_reset_ok);
        assert!(cr.trail.is_none());
        assert_eq!(nav.history.len(),hist_before);
        assert_eq!(nav.journal_writes,writes_before+2);
        // Unrelated navigation clears established trail normally.
        let dest=stage_trail_follow(&cr.trail,&mut cr.trail_notice,&mut cr.pending,&p12,&nav.current,ed_hash,0,&c).unwrap();
        let ok=nav.navigate(dest);
        cr.reconcile_navigation(&nav.current,ok);
        assert_eq!(cr.trail.as_ref().unwrap().depth(),1);
        cr.reconcile_pending_on_frame(&v4);
        assert!(cr.trail.is_none());
    }
    #[test]
    fn study_presentation_crossref_trail_reader_navigate_and_remember_guard(){
        let dir=std::env::temp_dir().join(format!("bd-trail-nav-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let journal=dir.join("fixture.state");
        let mut r=Reader::open(journal.clone()).unwrap();
        let ed_hash="SYNTHETIC_DEMO_SHA256";
        let v1=Passage::new("Sample Book",2,4,"demo").unwrap();
        let v2=Passage::new("Sample Book",3,7,"demo").unwrap();
        let v3=Passage::new("Sample Book",3,8,"demo").unwrap();
        let v4=Passage::new("Sample Book",4,1,"demo").unwrap();
        assert_eq!(r.current,v1);
        let p12=synthetic_xref_page_for_test(&v1,&v2,ed_hash,"Gen.1.2","row:1");
        let p23=synthetic_xref_page_for_test(&v2,&v3,ed_hash,"Gen.1.3","row:2");
        let p34=synthetic_xref_page_for_test(&v3,&v4,ed_hash,"Gen.1.4","row:3");
        let p21=synthetic_xref_page_for_test(&v2,&v1,ed_hash,"Gen.1.1","row:4");
        let mut cr=CrossReferences::default();
        for page in [&p12,&p23] {
            let dest=stage_trail_follow(&cr.trail,&mut cr.trail_notice,&mut cr.pending,page,&r.current,ed_hash,0,&r.catalog).unwrap();
            let target=dest.clone();
            r.navigate(dest);
            cr.reconcile_navigation(&r.current,r.current==target && r.error.is_none());
        }
        assert_eq!(r.current,v3);
        assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
        let saved_history=r.refs.history.clone();
        let saved_journal=std::fs::read(&journal).ok();
        let saved_note=r.saved_note();
        // Force real remember() failure by pointing journal at a directory path.
        r.journal=dir.clone();
        for op in 0..3 {
            let dest=match op {
                0=>stage_trail_follow(&cr.trail,&mut cr.trail_notice,&mut cr.pending,&p34,&r.current,ed_hash,0,&r.catalog),
                1=>stage_trail_back(&cr.trail,&mut cr.pending,&r.current),
                _=>stage_trail_reset(&cr.trail,&mut cr.pending,&r.current),
            }.unwrap();
            assert!(cr.pending.is_some());
            let target=dest.clone();
            r.navigate(dest);
            assert!(r.error.as_deref().is_some_and(|e|e.contains("Could not save position")));
            cr.reconcile_navigation(&r.current,r.current==target && r.error.is_none());
            assert!(cr.pending.is_none());
            cr.reconcile_pending_on_frame(&r.current);
            assert_eq!(r.current,v3);
            assert_eq!(r.refs.history,saved_history);
            assert_eq!(std::fs::read(&journal).ok(),saved_journal);
            assert_eq!(r.saved_note(),saved_note);
            assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
        }
        // Restore valid journal and complete real Back, Reset, and same-passage cycle.
        r.journal=journal.clone();
        let d_back=stage_trail_back(&cr.trail,&mut cr.pending,&r.current).unwrap();
        let t_back=d_back.clone();
        r.navigate(d_back);
        cr.reconcile_navigation(&r.current,r.current==t_back && r.error.is_none());
        assert_eq!((&r.current,cr.trail.as_ref().unwrap().depth()),(&v2,1));
        let d_reset=stage_trail_reset(&cr.trail,&mut cr.pending,&r.current).unwrap();
        let t_reset=d_reset.clone();
        r.navigate(d_reset);
        cr.reconcile_navigation(&r.current,r.current==t_reset && r.error.is_none());
        assert_eq!(r.current,v1);
        assert!(cr.trail.is_none());
        for page in [&p12,&p21] {
            let dest=stage_trail_follow(&cr.trail,&mut cr.trail_notice,&mut cr.pending,page,&r.current,ed_hash,0,&r.catalog).unwrap();
            let target=dest.clone();
            r.navigate(dest);
            cr.reconcile_navigation(&r.current,r.current==target && r.error.is_none());
        }
        assert_eq!(r.current,v1);
        assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
        let cycle_history=r.refs.history.clone();
        r.journal=dir.clone();
        let d_cyc_fail=stage_trail_reset(&cr.trail,&mut cr.pending,&r.current).unwrap();
        let t_cyc_fail=d_cyc_fail.clone();
        r.navigate(d_cyc_fail);
        cr.reconcile_navigation(&r.current,r.current==t_cyc_fail && r.error.is_none());
        assert_eq!(cr.trail.as_ref().unwrap().depth(),2);
        assert_eq!(r.refs.history,cycle_history);
        r.journal=journal;
        let d_cyc_ok=stage_trail_reset(&cr.trail,&mut cr.pending,&r.current).unwrap();
        let t_cyc_ok=d_cyc_ok.clone();
        r.navigate(d_cyc_ok);
        cr.reconcile_navigation(&r.current,r.current==t_cyc_ok && r.error.is_none());
        assert!(cr.trail.is_none());
        assert_eq!(r.refs.history,cycle_history);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
