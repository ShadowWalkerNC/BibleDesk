//! Optional whole-passage source citations. No AI answers, identity joins or private data.
use super::*;
const CARD_PAGE:usize=6;
fn category_label(c:Category)->&'static str{match c{Category::Person=>"People",Category::Place=>"Places",Category::Dictionary=>"Dictionary",_=>"Source"}}
fn source_page(p:&Passage,category:Category,selected:Option<&Node>)->Result<GraphPage,GraphError>{
    let hash=bundled::provenance(&p.edition).map_err(|_|GraphError::UnsupportedMapping)?.sha256;
    let anchor=selected.cloned().unwrap_or_else(||Node::EditionVerse{passage:p.clone(),edition_sha256:hash});
    knowledge::graph_category(anchor,&p.edition,Audience::LocalGuest,category,PREVIEW_ROWS)
}
#[derive(Debug,PartialEq,Eq)]
struct RecordCard{title:String,exact_id:String,locator:String,raw:String}
fn record_card(e:&knowledge::Edge)->Option<RecordCard>{
    let Node::SourceRecord{kind,authority_id,..}=&e.to else{return None};
    let title=if *kind==knowledge::RecordKind::Dictionary {
        knowledge::local_dictionary_entry(authority_id,Audience::LocalGuest)?.headword.clone()
    } else {
        // Exact source ID label up to the delimiter, not a modern identity claim.
        authority_id.split_once('@').map_or(authority_id.as_str(),|(name,_)|name).to_owned()
    };
    Some(RecordCard{title,exact_id:authority_id.clone(),locator:e.source_selector.clone(),raw:e.original_origin.clone().unwrap_or_default()})
}
#[derive(Debug,PartialEq,Eq)]
struct CitationCard{title:String,locator:String,raw_label:String,jump:Option<Passage>,unavailable:Option<&'static str>}
fn citation_card(e:&knowledge::Edge,c:&Catalog)->Option<CitationCard>{
    let Node::SourceCitation{raw_reference,raw_label,..}=&e.to else{return None};
    let mut title=raw_reference.clone();
    let mut unavailable=match e.target_availability {
        TargetAvailability::Available=>None,TargetAvailability::MissingSelectedEditionVerse=>Some("Target missing in selected edition."),
        TargetAvailability::UnsupportedRangeMapping=>Some("Chapter, multiple labels or range mapping is not verified."),TargetAvailability::NotApplicable=>Some("No verse target."),
    };
    let jump=match (&e.target_reading,unavailable){
        (Some(Node::EditionVerse{passage,..}),None) if c.lookup(passage).is_some()=>Some(passage.clone()),
        (Some(Node::EditionRange{first,last,..}),None) if first.book==last.book&&first.chapter==last.chapter&&first.edition==last.edition&&first.verse<=last.verse&&(first.verse..=last.verse).all(|v|Passage::new(&first.book,first.chapter,v,&first.edition).ok().is_some_and(|p|c.lookup(&p).is_some()))=>{title.push_str(" (open range start)");Some(first.clone())},
        _=>{if unavailable.is_none(){unavailable=Some("Target unavailable in this edition.");}None}
    };
    Some(CitationCard{title,locator:e.source_selector.clone(),raw_label:raw_label.clone(),jump,unavailable})
}
pub(crate) struct NamedStudy {anchor:Option<Passage>,category:Category,selected:Option<Node>,selected_title:String,selected_citation:String,cached:Option<Result<GraphPage,GraphError>>,page:usize}
impl Default for NamedStudy {fn default()->Self{Self{anchor:None,category:Category::Person,selected:None,selected_title:String::new(),selected_citation:String::new(),cached:None,page:0}}}
impl NamedStudy {
    fn reset_selection(&mut self){self.selected=None;self.selected_title.clear();self.selected_citation.clear();self.cached=None;self.page=0;}
    fn select(&mut self,node:Node,title:String,citation:String){self.selected=Some(node);self.selected_title=title;self.selected_citation=citation;self.cached=None;self.page=0;}
    pub(crate) fn panel(&mut self,ui:&mut egui::Ui,p:&Passage,c:&Catalog)->Option<Passage>{
        if self.anchor.as_ref()!=Some(p){self.anchor=Some(p.clone());self.reset_selection();}
        ui.strong("Sources for this passage");
        ui.small("Human-source records linked by equal verse numbers. Not English word alignment, identity equivalence, or generated explanation.");
        let old=self.category;
        ui.horizontal_wrapped(|ui|{for cat in [Category::Person,Category::Place,Category::Dictionary]{ui.selectable_value(&mut self.category,cat,category_label(cat));}});
        if old!=self.category{self.reset_selection();}
        if self.selected.is_some()&&ui.button("Back to passage sources").clicked(){self.reset_selection();}
        if self.cached.is_none(){self.cached=Some(source_page(p,self.category,self.selected.as_ref()));}
        let page=match self.cached.as_ref().unwrap(){Ok(page)=>page,Err(error)=>{error_label(ui,*error);return None;}};
        let Some(source)=page.source_version else{ui.label("Verified source collection unavailable.");other_sources(ui,page);return None;};
        ui.small(match self.category{Category::Dictionary=>"Easton historical dictionary | 1897 third edition | local only",_=>"STEP TIPNR | 2021 scholarly source | CC BY 4.0"});
        if let Some(Node::SourceRecord{kind,authority_id,..})=&self.selected{
            ui.strong(&self.selected_title);ui.small(format!("Exact source ID: {authority_id}"));ui.small(format!("Selected source citation: {}",self.selected_citation));
            if *kind==knowledge::RecordKind::Dictionary {
                if let Some(entry)=knowledge::local_dictionary_entry(authority_id,Audience::LocalGuest){
                    ui.collapsing("Read historical definition (Easton, 1897)",|ui|{ui.small("Historical authored text, not current scholarly or theological consensus.");ui.label(&entry.historical_text);});
                }else{ui.label("Historical definition unavailable.");}
            }else{ui.small("Literal source label; no alias or relationship inference.");}
        }
        if page.edges.is_empty(){ui.label("No explicit source records for this selection.");}
        let mut selected=None;let mut jump=None;
        if !page.edges.is_empty(){
            self.page=self.page.min(page.edges.len().saturating_sub(1)/CARD_PAGE);let from=self.page*CARD_PAGE;let end=(from+CARD_PAGE).min(page.edges.len());
            ui.label(format!("Showing {}–{} of {} source rows",from+1,end,page.total_edges));
            for e in &page.edges[from..end]{
                if self.selected.is_none(){if let Some(card)=record_card(e){
                    if ui.button(&card.title).clicked(){selected=Some((e.to.clone(),card.title,format!("{} | {}",card.locator,card.raw)));}
                    ui.small(format!("{} | {}",card.raw,card.locator));ui.small(format!("Source ID: {}",card.exact_id));
                }} else if let Some(card)=citation_card(e,c){
                    if ui.add_enabled(card.jump.is_some(),Button::new(card.title)).clicked(){jump=card.jump;}
                    ui.small(format!("{} | {}",card.raw_label,card.locator));if let Some(reason)=card.unavailable{ui.small(reason);}
                }
            }
            ui.horizontal_wrapped(|ui|{if ui.add_enabled(self.page>0,Button::new("Previous sources")).clicked(){self.page-=1;}if ui.add_enabled(end<page.edges.len(),Button::new("More sources")).clicked(){self.page+=1;}});
            if page.truncated{ui.small(format!("Preview limited to first {} literal source rows. Duplicate evidence preserved.",page.edges.len()));}
        }
        source_details(ui,source);other_sources(ui,page);
        if let Some((node,title,citation))=selected{self.select(node,title,citation);ui.ctx().request_repaint();}
        jump
    }
}
#[cfg(test)] mod tests{
    use super::*;
    #[test] fn named_study_presentation_people_places_and_dictionary(){
        let p=Passage::new("Exodus",4,14,"ASV").unwrap();let c=bundled::edition("ASV").unwrap();let people=source_page(&p,Category::Person,None).unwrap();
        let a=people.edges.iter().find(|e|record_card(e).is_some_and(|card|card.exact_id=="Aaron@Exo.4.14=H0175A")).unwrap();let card=record_card(a).unwrap();assert_eq!(card.title,"Aaron");assert_eq!(card.locator,"header:91/line:93/ref:1");assert_eq!(card.raw,"Exo.4.14");
        let r=source_page(&p,Category::Person,Some(&a.to)).unwrap();let ca=citation_card(&r.edges[20],&c).unwrap();let cb=citation_card(&r.edges[21],&c).unwrap();assert_eq!(ca.title,"Exo.7.10a");assert_eq!(cb.title,"Exo.7.10b");assert_ne!(ca.locator,cb.locator);assert_eq!(ca.jump,cb.jump);
        let places=source_page(&Passage::new("1 Samuel",6,18,"ASV").unwrap(),Category::Place,None).unwrap();let place=places.edges.iter().find(|e|record_card(e).is_some_and(|card|card.exact_id=="Abel@1Sa.6.18=H0059A")).unwrap();assert_ne!(place.to,a.to);assert_eq!(record_card(place).unwrap().title,"Abel");
        let dict=source_page(&p,Category::Dictionary,None).unwrap();let entry=dict.edges.iter().find(|e|record_card(e).is_some_and(|card|card.exact_id=="a-p1.11/a-p1.12")).unwrap();assert_eq!(record_card(entry).unwrap().title,"Aaron");assert_ne!(entry.to,a.to);assert!(!knowledge::local_dictionary_entry("a-p1.11/a-p1.12",Audience::LocalGuest).unwrap().historical_text.is_empty());
        let citations=source_page(&p,Category::Dictionary,Some(&entry.to)).unwrap();let chapter=citations.edges.iter().find(|e|e.source_selector=="citation:a-p5.1").unwrap();let card=citation_card(chapter,&c).unwrap();assert_eq!(card.title,"Bible:Lev.8");assert!(card.jump.is_none()&&card.unavailable.is_some());
        let missing_id=Node::SourceRecord{kind:knowledge::RecordKind::Dictionary,source_version:crate::named_sources::EASTON_SHA.into(),authority_id:"b-p91.15/b-p91.16".into()};let missing=source_page(&p,Category::Dictionary,Some(&missing_id)).unwrap();let card=citation_card(missing.edges.iter().find(|e|e.source_selector=="citation:b-p98.2").unwrap(),&c).unwrap();assert_eq!(card.title,"Bible:Acts.8.37");assert!(card.jump.is_none()&&card.unavailable.unwrap().contains("missing"));
    }
}
