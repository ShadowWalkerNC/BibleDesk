//! Bounded literal source retrieval. No profile, network, Church, model, inference or writes.
//! The graph contract is internal until its rights and wire schema are independently accepted.
use crate::{bundled, named_sources, openbible_xref, step_index::{self, Index}};
use bibledesk_native_reader::{catalog::Catalog, Passage};
use std::collections::HashSet;

pub(crate) const STEP_PACK_SHA256: &str = "DE02925076315504EA27C669F80A02C15FB9DAE45237904F29578D4E3D9708FB";
pub(crate) const STEP_REVISION: &str = "5de0a47f35f0fc13dfe1430d104e5db8a4285f9c";
pub(crate) const STEP_MANIFEST_SHA256: &str = "5E04793ECAC67CE9EAFB5B8C6DBCA2F0B55791DEC684F5678C3792C966CC41AE";
pub(crate) const GRAPH_LIMIT: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourceRow<'a> {
    pub(crate) ordinal: usize,
    pub(crate) original_reference: &'a str,
    // Original v1 tag extraction is kept exactly for wire compatibility.
    pub(crate) identifiers: Vec<&'a str>,
    pub(crate) literal_identifiers: Vec<&'a str>,
    // Kept for the already established local v1 protocol, not an admitted graph excerpt.
    pub(crate) legacy_raw: &'a str,
}
// Match the pinned pack's ASCII identifier form [GH]\d{4,}[A-Za-z]* in
// the identifier field, excluding NT morphology after '='. No guessed aliases.
fn literal_tags(tag:&str,nt:bool)->Vec<&str>{
    let tag=if nt {tag.split_once('=').map_or(tag,|(literal,_)|literal)}else{tag};
    let bytes=tag.as_bytes();let mut i=0;let mut ids=Vec::new();
    while i<bytes.len(){
        if !matches!(bytes[i],b'H'|b'G'){i+=1;continue;}
        let mut end=i+1;
        while end<bytes.len()&&bytes[end].is_ascii_digit(){end+=1;}
        if end-i<5{i+=1;continue;}
        while end<bytes.len()&&bytes[end].is_ascii_alphabetic(){end+=1;}
        let key=&tag[i..end];
        if !ids.contains(&key){ids.push(key);}
        i=end;
    }
    ids
}
pub(crate) fn source_row(ix: &Index, ordinal: usize) -> Option<SourceRow<'static>> {
    // The last index record is an exclusive byte-offset sentinel (Index::line reads ordinal+1).
    if ordinal >= ix.idx.len().checked_div(8)?.checked_sub(1)? { return None; }
    let raw = ix.line(ordinal);
    let mut parts = raw.split('\t');
    let original_reference = parts.next()?;
    let nt=ix.address(ordinal)>>24>=39;
    let tag=parts.nth(if nt{2}else{3});
    let identifiers=tag.map(step_index::ids).unwrap_or_default();
    let literal_identifiers=tag.map(|v|literal_tags(v,nt)).unwrap_or_default();
    Some(SourceRow { ordinal, original_reference, identifiers,literal_identifiers,legacy_raw:raw })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OccurrenceSummary {
    pub(crate) source_rows: usize,
    pub(crate) distinct_source_references: usize,
    pub(crate) available_distinct_references: usize,
    // Exact canonical address, first source row at that address, in original posting order.
    pub(crate) previews: Vec<(Passage, usize)>,
}
pub(crate) fn occurrences(ix: &Index, catalog: &Catalog, edition: &str, source_id: &str, limit: usize) -> Option<OccurrenceSummary> {
    let span = *ix.keys.get(source_id)?;
    let mut seen = HashSet::new();
    let mut result = OccurrenceSummary {
        source_rows: span[1], distinct_source_references: 0,
        available_distinct_references: 0, previews: Vec::new(),
    };
    for n in 0..span[1] {
        let row = ix.post(span,n);
        let addr = ix.address(row);
        if !seen.insert(addr) { continue; }
        result.distinct_source_references += 1;
        if let Some(p) = ix.passage(addr, edition).filter(|p| catalog.lookup(p).is_some()) {
            result.available_distinct_references += 1;
            if result.previews.len() < limit.min(GRAPH_LIMIT) { result.previews.push((p,row)); }
        }
    }
    Some(result)
}

// Source categories are part of one typed architecture; their presence in the enum is NOT
// evidence that any particular factual collection has been installed or reviewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Category { OriginalLanguage, CrossReference, Person, Place, History, Archaeology, Science, Dictionary, Commentary }
impl Category {
    pub(crate) const ALL: [Self;9] = [Self::OriginalLanguage,Self::CrossReference,Self::Person,Self::Place,Self::History,Self::Archaeology,Self::Science,Self::Dictionary,Self::Commentary];
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Availability { LocalOnly, NotInstalled, ProvenancePending, PublicApprovalPending, SourceUnavailable, NoRecord, UnsupportedMapping }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Audience { LocalGuest, PublicExport }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HumanOrigin { HumanAuthored, HumanCuratedLiteralSource, Unknown, AiGenerated }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldRights { LocalOnly, CitationOnly, PublicReviewed }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldClass { CitationIdentity, RelationMetadata, SourceExcerpt }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FieldGate {
    pub(crate) origin: HumanOrigin,
    pub(crate) rights: FieldRights,
    pub(crate) field: FieldClass,
    pub(crate) verified_version: bool,
}
impl FieldGate {
    // This admits only source metadata/relationship fields. It grants NO implied excerpt,
    // image or broadcast rights, even when the underlying repository has an open license.
    pub(crate) fn allows(self, audience: Audience, requested: FieldClass) -> bool {
        self.field==requested && self.verified_version
            && matches!(self.origin,HumanOrigin::HumanAuthored|HumanOrigin::HumanCuratedLiteralSource)
            && match (audience,self.rights) {
                (Audience::LocalGuest,FieldRights::CitationOnly) => requested==FieldClass::CitationIdentity,
                (Audience::LocalGuest,_) => true,
                (Audience::PublicExport,FieldRights::PublicReviewed) => true,
                _ => false,
            }
    }
}
pub(crate) const STEP_LITERAL_GATE: FieldGate = FieldGate { origin: HumanOrigin::HumanCuratedLiteralSource, rights: FieldRights::LocalOnly, field:FieldClass::RelationMetadata, verified_version:true };
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourceVersion {
    pub(crate) namespace: &'static str,
    pub(crate) revision: &'static str,
    pub(crate) derived_sha256: &'static str,
    pub(crate) manifest_sha256: &'static str,
    pub(crate) original_snapshot_sha256:Option<&'static str>,
    pub(crate) attribution: &'static str,
    pub(crate) source_url: &'static str,
    pub(crate) license: &'static str,
    pub(crate) license_url: &'static str,
    pub(crate) transformation: &'static str,
    pub(crate) versification: &'static str,
}
pub(crate) const STEP_LITERAL_SOURCE: SourceVersion = SourceVersion {
    namespace:"STEP extended",
    revision:STEP_REVISION,
    derived_sha256:STEP_PACK_SHA256,
    manifest_sha256:STEP_MANIFEST_SHA256,
    original_snapshot_sha256:None, // Per-volume digests pinned by STEP-manifest.
    attribution:"STEPBible.org data based on work at Tyndale House, Cambridge",
    source_url:"https://stepbible.github.io/STEPBible-Data/",
    license:"CC BY 4.0",
    license_url:"https://creativecommons.org/licenses/by/4.0/",
    transformation:"Pinned source tables extracted and indexed; literal row locator and identifier posting only.",
    versification:"STEP source numbering (NRSV); equal-number target mapping only",
};

pub(crate) const OPENBIBLE_LITERAL_GATE:FieldGate=FieldGate{origin:HumanOrigin::HumanCuratedLiteralSource,rights:FieldRights::LocalOnly,field:FieldClass::RelationMetadata,verified_version:true};
pub(crate) const OPENBIBLE_SOURCE:SourceVersion=SourceVersion{
    namespace:"OpenBible.info directed cross-references",
    revision:"2026-12-21",
    derived_sha256:openbible_xref::PACK_SHA256,
    manifest_sha256:openbible_xref::MANIFEST_SHA256,
    original_snapshot_sha256:Some("EB555C29FD4E27C1C6BDE5C8271A20147E834BA9DCDBA93101AE8B36ACA49192"),
    attribution:"OpenBible.info; source mainly Treasury of Scripture Knowledge",
    source_url:"https://www.openbible.info/labs/cross-references/",
    license:"CC BY 4.0",
    license_url:"https://creativecommons.org/licenses/by/4.0/",
    transformation:"Raw source direction, OSIS target/range and signed votes preserved; one-based source ordinal added.",
    versification:"Raw OSIS coordinate labels; selected-edition links equal-number only",
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordKind { Person, Place, EventOrPeriod, HistoricalDocument, ArchaeologicalObservation, ScientificMeasurement, Dictionary, Commentary }
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Node {
    EditionVerse { passage: Passage, edition_sha256: String },
    StepRow { pack_sha256: &'static str, ordinal: usize, original_reference: String },
    ExactStepIdentifier { pack_sha256: &'static str, key: String },
    OpenBibleTarget { source_sha256:&'static str, original_osis:String },
    EditionRange { first:Passage,last:Passage,edition_sha256:String },
    // Reserved for future admitted source versions only; never created from matching names.
    SourceRecord { kind:RecordKind, source_version:String, authority_id:String },
    SourceCitation { source_sha256:&'static str, locator:String, raw_reference:String, raw_label:String },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Relation {
    EqualNumberSourceRow, SourceRowHasIdentifier, ExactIdentifierOccursAt, ExactBriefLexicon,
    SameNumberReading, AlignedSpan, DirectedCrossReference, SourceMentionsPerson, SourceMentionsPlace,
    SourceDescribesEventOrPeriod, ReportsObservation, SourceContextualizes, DictionaryEntryFor,
    CommentaryOn, ExplicitSourceDisagreesWith, SourceAssertsAlias, SourceCitedOccurrence, DictionaryCitesReference,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mapping { EqualNumberNotAlignment, LiteralSourceTag, LiteralSourcePosting, DirectedEditorialEqualNumber }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum TargetAvailability{NotApplicable,Available,MissingSelectedEditionVerse,UnsupportedRangeMapping}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edge {
    pub(crate) from:Node,
    pub(crate) relation:Relation,
    pub(crate) to:Node,
    pub(crate) source:SourceVersion,
    pub(crate) source_selector:String,
    pub(crate) mapping:Mapping,
    pub(crate) target_availability:TargetAvailability,
    pub(crate) raw_votes:Option<i32>, // Source editorial metadata, never confidence.
    pub(crate) original_origin:Option<String>,
    // No inferred assertion or free-form claim is created here.
    pub(crate) target_reading:Option<Node>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CategoryStatus { pub(crate) category:Category, pub(crate) availability:Availability }
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GraphPage {
    pub(crate) categories:Vec<CategoryStatus>,
    pub(crate) source_version:Option<SourceVersion>,
    pub(crate) edges:Vec<Edge>,
    pub(crate) total_edges:usize,
    pub(crate) distinct_source_references:Option<usize>,
    pub(crate) available_distinct_references:Option<usize>,
    pub(crate) truncated:bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GraphError { InvalidLimit, InvalidAnchor, UnsupportedMapping, SourceUnavailable }

fn status(audience:Audience, source_present:bool) -> Vec<CategoryStatus> {
    Category::ALL.into_iter().map(|category| CategoryStatus { category, availability:match category {
        Category::OriginalLanguage if audience==Audience::PublicExport => Availability::PublicApprovalPending,
        Category::OriginalLanguage if source_present => Availability::LocalOnly,
        Category::OriginalLanguage => Availability::SourceUnavailable,
        Category::CrossReference if audience==Audience::PublicExport => Availability::PublicApprovalPending,
        Category::CrossReference if openbible_xref::has_source() => Availability::LocalOnly,
        Category::Person|Category::Place|Category::Dictionary if audience==Audience::PublicExport => Availability::PublicApprovalPending,
        Category::Person|Category::Place if named_sources::tipnr().is_some() => Availability::LocalOnly,
        Category::Person|Category::Place if cfg!(tipnr_source) => Availability::SourceUnavailable,
        Category::Dictionary if named_sources::easton().is_some() => Availability::LocalOnly,
        Category::Dictionary if cfg!(easton_source) => Availability::SourceUnavailable,
        Category::Dictionary => Availability::ProvenancePending,
        _ => Availability::NotInstalled,
    }}).collect()
}
fn empty(audience:Audience, source_present:bool) -> GraphPage {
    GraphPage { categories:status(audience,source_present),source_version:None,edges:Vec::new(),
        total_edges:0,distinct_source_references:None,available_distinct_references:None,truncated:false }
}
fn verse_node(passage:Passage, edition_sha256:&str) -> Node {
    Node::EditionVerse { passage, edition_sha256:edition_sha256.to_owned() }
}
fn row_node(row:&SourceRow<'_>) -> Node {
    Node::StepRow { pack_sha256:STEP_PACK_SHA256,ordinal:row.ordinal,original_reference:row.original_reference.to_owned() }
}
fn key_node(key:&str) -> Node {
    Node::ExactStepIdentifier { pack_sha256:STEP_PACK_SHA256,key:key.to_owned() }
}
/// Literal typed, one-hop outgoing graph for the two verified local editions only.
/// This is not a public network adapter or a replacement for existing CLI/MCP v1.
pub(crate) fn graph(anchor:Node, edition:&str, audience:Audience, limit:usize) -> Result<GraphPage,GraphError> {
    if limit==0 || limit>GRAPH_LIMIT { return Err(GraphError::InvalidLimit); }
    // Deny the new graph's public projection by default *before* opening the local source.
    if !STEP_LITERAL_GATE.allows(audience,FieldClass::RelationMetadata) { return Ok(empty(audience,false)); }
    // Do not promote a different build-valid manifest or pack to the pinned graph identity.
    if !exact_graph_input(){return Ok(empty(audience,false));}
    let ix=match step_index::index() {Some(ix)=>ix,None=>return Ok(empty(audience,false))};
    let provenance=bundled::provenance(edition).map_err(|_|GraphError::UnsupportedMapping)?;
    let catalog=bundled::edition(edition).map_err(|_|GraphError::SourceUnavailable)?;
    graph_with_index(ix,&catalog,&provenance.sha256,anchor,edition,limit)
}
fn exact_graph_input()->bool{
    use sha2::{Digest,Sha256};
    static MANIFEST_MATCH:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    *MANIFEST_MATCH.get_or_init(||format!("{:X}",Sha256::digest(include_bytes!("../../STEP-manifest.json")))==STEP_MANIFEST_SHA256)
        && step_index::pack_sha256()==Some(STEP_PACK_SHA256)
}
fn graph_with_index(ix:&Index,catalog:&Catalog,edition_sha256:&str,anchor:Node,edition:&str,limit:usize)->Result<GraphPage,GraphError>{
    let mut result=empty(Audience::LocalGuest,true);
    result.source_version=Some(STEP_LITERAL_SOURCE);
    let mut add=|to:Node,relation:Relation,selector:String,mapping:Mapping,target_reading:Option<Node>|{
        let target_availability=if target_reading.is_some(){TargetAvailability::Available}
            else if relation==Relation::ExactIdentifierOccursAt{TargetAvailability::MissingSelectedEditionVerse}
            else{TargetAvailability::NotApplicable};
        result.edges.push(Edge{from:anchor.clone(),relation,to,source:STEP_LITERAL_SOURCE,source_selector:selector,
            mapping,target_reading,target_availability,raw_votes:None,original_origin:None});
    };
    match &anchor {
        Node::EditionVerse{passage,edition_sha256:hash}=>{
            if passage.edition!=edition || hash!=edition_sha256 || catalog.lookup(passage).is_none() { return Err(GraphError::InvalidAnchor); }
            let range=ix.range(passage);
            result.total_edges=range.len();
            for ordinal in range.take(limit){
                let row=source_row(ix,ordinal).ok_or(GraphError::SourceUnavailable)?;
                add(row_node(&row),Relation::EqualNumberSourceRow,row.original_reference.into(),Mapping::EqualNumberNotAlignment,None);
            }
        }
        Node::StepRow{pack_sha256,ordinal,original_reference}=>{
            if *pack_sha256!=STEP_PACK_SHA256{return Err(GraphError::InvalidAnchor);}
            let row=source_row(ix,*ordinal).ok_or(GraphError::InvalidAnchor)?;
            if row.original_reference!=original_reference{return Err(GraphError::InvalidAnchor);}
            result.total_edges=row.literal_identifiers.len();
            for key in row.literal_identifiers.iter().take(limit){
                add(key_node(key),Relation::SourceRowHasIdentifier,row.original_reference.into(),Mapping::LiteralSourceTag,None);
            }
        }
        Node::ExactStepIdentifier{pack_sha256,key}=>{
            if *pack_sha256!=STEP_PACK_SHA256 || step_index::ids(key).as_slice()!=[key.as_str()]{return Err(GraphError::InvalidAnchor);}
            if let Some(span)=ix.keys.get(key).copied(){
                let summary=occurrences(ix,catalog,edition,key,0).ok_or(GraphError::SourceUnavailable)?;
                result.total_edges=span[1];
                result.distinct_source_references=Some(summary.distinct_source_references);
                result.available_distinct_references=Some(summary.available_distinct_references);
                // A raw row edge is distinct even when a witness shares the same address.
                // A target reading is optional, exact-number only, never shifted to a nearby verse.
                for n in 0..span[1].min(limit){
                    let ordinal=ix.post(span,n);
                    let row=source_row(ix,ordinal).ok_or(GraphError::SourceUnavailable)?;
                    if !row.literal_identifiers.contains(&key.as_str()){return Err(GraphError::SourceUnavailable);}
                    let target=ix.passage(ix.address(ordinal),edition).filter(|p|catalog.lookup(p).is_some())
                        .map(|p|verse_node(p,edition_sha256));
                    add(row_node(&row),Relation::ExactIdentifierOccursAt,row.original_reference.into(),Mapping::LiteralSourcePosting,target);
                }
            }
        }
        Node::SourceRecord{..}|Node::SourceCitation{..}|Node::OpenBibleTarget{..}|Node::EditionRange{..}=>return Err(GraphError::UnsupportedMapping),
    }
    result.truncated=result.total_edges>limit;
    if result.total_edges==0 { result.categories[0].availability=Availability::NoRecord; }
    Ok(result)
}

/// Choose one typed collection using the same graph page and source evidence.
/// No unbounded fan-out across collections or implicit second hop.
pub(crate) fn graph_category(anchor:Node,edition:&str,audience:Audience,category:Category,limit:usize)->Result<GraphPage,GraphError>{
    if limit==0||limit>GRAPH_LIMIT{return Err(GraphError::InvalidLimit);}
    if audience==Audience::PublicExport{return Ok(empty(audience,false));}
    if category==Category::OriginalLanguage{return graph(anchor,edition,audience,limit);}
    if matches!(category,Category::Person|Category::Place|Category::Dictionary){return named_graph(anchor,edition,category,limit);}
    if category!=Category::CrossReference{return Ok(empty(audience,exact_graph_input()));}
    if !OPENBIBLE_LITERAL_GATE.allows(audience,FieldClass::RelationMetadata){return Ok(empty(audience,false));}
    let mut result=empty(audience,exact_graph_input());
    let Some(ix)=openbible_xref::index()else{
        if openbible_xref::has_source(){result.categories[1].availability=Availability::SourceUnavailable;}
        return Ok(result);
    };
    let provenance=bundled::provenance(edition).map_err(|_|GraphError::UnsupportedMapping)?;
    let catalog=bundled::edition(edition).map_err(|_|GraphError::SourceUnavailable)?;
    let Node::EditionVerse{passage,edition_sha256}= &anchor else{return Err(GraphError::UnsupportedMapping);};
    if passage.edition!=edition||edition_sha256!=&provenance.sha256||catalog.lookup(passage).is_none(){return Err(GraphError::InvalidAnchor);}
    let rows=ix.lookup(passage).ok_or(GraphError::UnsupportedMapping)?;
    result.source_version=Some(OPENBIBLE_SOURCE);
    result.total_edges=rows.len();
    result.truncated=rows.len()>limit;
    if rows.is_empty(){result.categories[1].availability=Availability::NoRecord;}
    for raw in rows.iter().take(limit){
        let (target_availability,target_reading)=match openbible_xref::target_status(&catalog,edition,raw.target){
            openbible_xref::TargetStatus::Available(first,last)=>{
                let mapped=if first==last {verse_node(first,&provenance.sha256)}
                    else{Node::EditionRange{first,last,edition_sha256:provenance.sha256.clone()}};
                (TargetAvailability::Available,Some(mapped))
            }
            openbible_xref::TargetStatus::MissingSelectedEditionVerse=>(TargetAvailability::MissingSelectedEditionVerse,None),
            openbible_xref::TargetStatus::UnsupportedRangeMapping=>(TargetAvailability::UnsupportedRangeMapping,None),
        };
        result.edges.push(Edge{from:anchor.clone(),relation:Relation::DirectedCrossReference,
            to:Node::OpenBibleTarget{source_sha256:openbible_xref::PACK_SHA256,original_osis:raw.target.to_owned()},
            source:OPENBIBLE_SOURCE,source_selector:format!("row:{}",raw.ordinal),
            mapping:Mapping::DirectedEditorialEqualNumber,target_reading,target_availability,
            raw_votes:Some(raw.votes),original_origin:Some(raw.origin.to_owned())});
    }
    Ok(result)
}

const TIPNR_SOURCE:SourceVersion=SourceVersion{namespace:"STEP TIPNR 2021 named occurrences",revision:"5794225339746de6acbf41b029e12eb8f3c5c5d7",derived_sha256:named_sources::TIPNR_SHA,manifest_sha256:"ED3E42E596454AA74CD1C9C3E4B70DC633F83E50154505A130DCB8ED37013F44",original_snapshot_sha256:Some("3EF5A81D92A1E1D366532D69FDF562CAF4BCF1F1D30D559C8B26B603F4FD610F"),attribution:"STEPBible.org scholarly data based on Tyndale House, Cambridge (2021)",source_url:"https://github.com/STEPBible/STEPBible-Data/tree/5794225339746de6acbf41b029e12eb8f3c5c5d7",license:"CC BY 4.0",license_url:"https://creativecommons.org/licenses/by/4.0/",transformation:"Literal person/place occurrence rows; source labels and historical IDs retained. No descriptions, alias or entity inference.",versification:"Source-number candidate only; raw reference suffix retained, no word alignment"};
const EASTON_SOURCE:SourceVersion=SourceVersion{namespace:"Easton historical dictionary",revision:"1897 Third Edition, CCEL XML created 2000-07-09; pinned 2024-06-06 snapshot",derived_sha256:named_sources::EASTON_SHA,manifest_sha256:"A2289E02CA72F5D18450954A0F775E17F4FFDF6CA9E27A7D7D927270E2CBA3F9",original_snapshot_sha256:Some("10E3F432E38EE8197C30A613576DC363AF3F29FA4AA90EBD0782533DF906E5F1"),attribution:"M.G. Easton, Illustrated Bible Dictionary, Thomas Nelson 1897, third edition; CCEL transcription",source_url:"https://www.ccel.org/ccel/e/easton/ebd2.xml",license:"Historical Public Domain declaration; electronic/territorial public export pending",license_url:"https://www.ccel.org/e/easton/ebd/ebd.html",transformation:"Historical glossary entries and explicit upstream scripture tags only. Plain-text whitespace normalization; no inferred citation.",versification:"Literal CCEL OSIS; exact endpoint candidate only, no generated range expansion"};
const EASTON_RELATION_GATE:FieldGate=FieldGate{origin:HumanOrigin::HumanAuthored,rights:FieldRights::LocalOnly,field:FieldClass::RelationMetadata,verified_version:true};
const EASTON_TEXT_GATE:FieldGate=FieldGate{field:FieldClass::SourceExcerpt,..EASTON_RELATION_GATE};
// Local source retrieval only. No network handler or v1 query-operation changes.
pub(crate) fn local_dictionary_entry(key:&str,audience:Audience)->Option<&'static named_sources::DictionaryEntry>{if !EASTON_TEXT_GATE.allows(audience,FieldClass::SourceExcerpt){return None;}named_sources::easton()?.entry(key)}
fn record_node(kind:RecordKind,source:SourceVersion,key:&str)->Node{Node::SourceRecord{kind,source_version:source.derived_sha256.into(),authority_id:key.into()}}
fn named_reading(r:named_sources::Reference,catalog:&Catalog,edition:&str,hash:&str)->(TargetAvailability,Option<Node>){match r.reading(catalog,edition){
 named_sources::Reading::Available(first,last)=>{let node=if first==last{verse_node(first,hash)}else{Node::EditionRange{first,last,edition_sha256:hash.into()}};(TargetAvailability::Available,Some(node))},
 named_sources::Reading::Missing=>(TargetAvailability::MissingSelectedEditionVerse,None),named_sources::Reading::Unsupported=>(TargetAvailability::UnsupportedRangeMapping,None)}}
fn named_graph(anchor:Node,edition:&str,category:Category,limit:usize)->Result<GraphPage,GraphError>{
 let mut result=empty(Audience::LocalGuest,exact_graph_input());
 let (source,kind,relation,index)=match category{Category::Person=>(TIPNR_SOURCE,RecordKind::Person,Relation::SourceMentionsPerson,2),Category::Place=>(TIPNR_SOURCE,RecordKind::Place,Relation::SourceMentionsPlace,3),Category::Dictionary=>(EASTON_SOURCE,RecordKind::Dictionary,Relation::DictionaryEntryFor,7),_=>return Err(GraphError::UnsupportedMapping)};
 let provenance=bundled::provenance(edition).map_err(|_|GraphError::UnsupportedMapping)?;let catalog=bundled::edition(edition).map_err(|_|GraphError::SourceUnavailable)?;
 let verse=match &anchor{Node::EditionVerse{passage,edition_sha256}=>{if passage.edition!=edition||edition_sha256!=&provenance.sha256||catalog.lookup(passage).is_none(){return Err(GraphError::InvalidAnchor);}Some(passage)},Node::SourceRecord{kind:k,source_version,authority_id:_} if *k==kind&&source_version==source.derived_sha256=>None,_=>return Err(GraphError::InvalidAnchor)};
 let mut edges=Vec::new();let mut total=0usize;
 let mut add=|to:Node,relation:Relation,selector:String,raw:String,reading:Option<named_sources::Reference>|{total+=1;if edges.len()>=limit{return;}let (availability,target)=reading.map(|r|named_reading(r,&catalog,edition,&provenance.sha256)).unwrap_or((if relation==Relation::DictionaryCitesReference{TargetAvailability::UnsupportedRangeMapping}else{TargetAvailability::NotApplicable},None));edges.push(Edge{from:anchor.clone(),to,relation,source,source_selector:selector,mapping:Mapping::EqualNumberNotAlignment,target_availability:availability,raw_votes:None,original_origin:Some(raw),target_reading:target});};
 if kind==RecordKind::Dictionary{
  if !EASTON_RELATION_GATE.allows(Audience::LocalGuest,FieldClass::RelationMetadata){return Ok(result);}
  let Some(ix)=named_sources::easton() else{if cfg!(easton_source){result.categories[index].availability=Availability::SourceUnavailable;}return Ok(result);};
  if let Some(p)=verse{for(e,c,j)in ix.by_verse(p).ok_or(GraphError::UnsupportedMapping)?{let key=format!("{}/{}",e.term,e.definition);add(record_node(kind,source,&key),relation,format!("citation:{}/label:{}",c.id,j+1),c.raw.clone(),None);}}
  else if let Node::SourceRecord{authority_id,..}=&anchor{let e=ix.entry(authority_id).ok_or(GraphError::InvalidAnchor)?;for c in &e.citations{let locator=format!("citation:{}",c.id);let reading=if c.labels.len()==1{Some(c.labels[0])}else{None};add(Node::SourceCitation{source_sha256:source.derived_sha256,locator:locator.clone(),raw_reference:c.raw.clone(),raw_label:c.passage.clone()},Relation::DictionaryCitesReference,locator,c.raw.clone(),reading);}}
 }else{
  let Some(ix)=named_sources::tipnr()else{if cfg!(tipnr_source){result.categories[index].availability=Availability::SourceUnavailable;}return Ok(result);};
  let k=if kind==RecordKind::Person{named_sources::NamedKind::Person}else{named_sources::NamedKind::Place};
  let rows=if let Some(p)=verse{ix.by_verse(p,k).ok_or(GraphError::UnsupportedMapping)?}else if let Node::SourceRecord{authority_id,..}=&anchor{ix.by_entity(k,authority_id).ok_or(GraphError::InvalidAnchor)?}else{return Err(GraphError::InvalidAnchor)};
  for r in rows{let locator=format!("header:{}/line:{}/ref:{}",r.header,r.line,r.ordinal);
   if verse.is_some(){add(record_node(kind,source,&r.entity),relation,locator,r.raw.clone(),None);}
   else{add(Node::SourceCitation{source_sha256:source.derived_sha256,locator:locator.clone(),raw_reference:r.raw.clone(),raw_label:r.tag.clone()},Relation::SourceCitedOccurrence,locator,r.raw.clone(),Some(r.reference));}
  }
 }
 result.source_version=Some(source);result.total_edges=total;result.truncated=total>limit;result.edges=edges;if total==0{result.categories[index].availability=Availability::NoRecord;}Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_graph_rights_and_all_category_status(){
        assert_eq!(Category::ALL.len(),9);
        assert_eq!(literal_tags("G3056/G2316=H9999",true),vec!["G3056","G2316"]);
        assert_eq!(literal_tags("H0430G/H0001",false),vec!["H0430G","H0001"]);
        assert!(literal_tags("untagged",true).is_empty());
        for origin in [HumanOrigin::Unknown,HumanOrigin::AiGenerated] {
            let gate=FieldGate{origin,rights:FieldRights::PublicReviewed,field:FieldClass::RelationMetadata,verified_version:true};
            assert!(!gate.allows(Audience::LocalGuest,FieldClass::RelationMetadata)&&!gate.allows(Audience::PublicExport,FieldClass::RelationMetadata));
        }
        assert!(STEP_LITERAL_GATE.allows(Audience::LocalGuest,FieldClass::RelationMetadata));
        assert!(!STEP_LITERAL_GATE.allows(Audience::PublicExport,FieldClass::RelationMetadata));
        assert!(!STEP_LITERAL_GATE.allows(Audience::LocalGuest,FieldClass::SourceExcerpt));
        let citation=FieldGate{origin:HumanOrigin::HumanAuthored,rights:FieldRights::CitationOnly,field:FieldClass::CitationIdentity,verified_version:true};
        assert!(citation.allows(Audience::LocalGuest,FieldClass::CitationIdentity));
        assert!(!citation.allows(Audience::LocalGuest,FieldClass::RelationMetadata));
        let tampered=FieldGate{verified_version:false,..STEP_LITERAL_GATE};
        assert!(!tampered.allows(Audience::LocalGuest,FieldClass::RelationMetadata));
        let published=graph(key_node("H0430G"),"ASV",Audience::PublicExport,8).unwrap();
        assert!(published.edges.is_empty()&&published.source_version.is_none());
        assert_eq!(published.categories[0].availability,Availability::PublicApprovalPending);
        assert_eq!(published.categories[7].availability,Availability::PublicApprovalPending);
        assert_eq!(published.categories[1].availability,Availability::PublicApprovalPending);
        assert_eq!(published.categories.iter().filter(|s| s.availability==Availability::NotInstalled).count(),4);
        assert!(matches!(graph(key_node("H0430G"),"ASV",Audience::LocalGuest,0),Err(GraphError::InvalidLimit)));
        assert!(matches!(graph(key_node("H0430G"),"ASV",Audience::LocalGuest,51),Err(GraphError::InvalidLimit)));
    }

    #[test]
    fn named_source_status_never_claims_unverified_loader(){let statuses=status(Audience::LocalGuest,false);assert_eq!(statuses[2].availability==Availability::LocalOnly,named_sources::tipnr().is_some());assert_eq!(statuses[3].availability==Availability::LocalOnly,named_sources::tipnr().is_some());assert_eq!(statuses[7].availability==Availability::LocalOnly,named_sources::easton().is_some());}
    #[test]
    fn named_graph_golden_requires_exact_packs(){
      assert!(named_sources::tipnr().is_some()&&named_sources::easton().is_some(),"exact named source packs required");
      let hash=bundled::provenance("ASV").unwrap().sha256;let p=Passage::new("Exodus",4,14,"ASV").unwrap();let anchor=verse_node(p,&hash);
      let persons=graph_category(anchor.clone(),"ASV",Audience::LocalGuest,Category::Person,50).unwrap();let a=persons.edges.iter().find(|e|e.to==record_node(RecordKind::Person,TIPNR_SOURCE,"Aaron@Exo.4.14=H0175A")).unwrap();assert_eq!(a.source_selector,"header:91/line:93/ref:1");assert_eq!(a.original_origin.as_deref(),Some("Exo.4.14"));assert_eq!(a.mapping,Mapping::EqualNumberNotAlignment);
      let occurrences=graph_category(a.to.clone(),"ASV",Audience::LocalGuest,Category::Person,50).unwrap();for (n,suffix)in [(21,"Exo.7.10a"),(22,"Exo.7.10b")]{let edge=occurrences.edges.iter().find(|e|e.source_selector==format!("header:91/line:93/ref:{n}")).unwrap();assert!(matches!(&edge.to,Node::SourceCitation{raw_reference,raw_label,..} if raw_reference==suffix&&raw_label=="Aaron@Exo.4.14"));assert_eq!(edge.mapping,Mapping::EqualNumberNotAlignment);}
      for(id,raw)in [("Abdi@1Ch.6.44=H5660A","1Ch.6.44"),("Abdi@2Ch.29.12=H5660B","2Ch.29.12"),("Abdi@Ezr.10.26=H5660C","Ezr.10.26")]{let node=record_node(RecordKind::Person,TIPNR_SOURCE,id);let g=graph_category(node.clone(),"ASV",Audience::LocalGuest,Category::Person,50).unwrap();assert!(g.edges.iter().any(|e|e.from==node&&matches!(&e.to,Node::SourceCitation{raw_reference,..} if raw_reference==raw)));}
      let person=record_node(RecordKind::Person,TIPNR_SOURCE,"Abel@Gen.4.2=H1893A");let place=record_node(RecordKind::Place,TIPNR_SOURCE,"Abel@1Sa.6.18=H0059A");assert_ne!(person,place);assert!(matches!(graph_category(person.clone(),"ASV",Audience::LocalGuest,Category::Place,50),Err(GraphError::InvalidAnchor)));let places=graph_category(place,"ASV",Audience::LocalGuest,Category::Place,50).unwrap();assert!(places.edges.iter().any(|e|matches!(&e.to,Node::SourceCitation{raw_label,..} if raw_label=="stone|Abel@1Sa.6.18")));
      let entries=graph_category(anchor.clone(),"ASV",Audience::LocalGuest,Category::Dictionary,50).unwrap();assert!(entries.edges.iter().any(|e|e.to==record_node(RecordKind::Dictionary,EASTON_SOURCE,"a-p1.11/a-p1.12")));
      let entry=|id|graph_category(record_node(RecordKind::Dictionary,EASTON_SOURCE,id),"ASV",Audience::LocalGuest,Category::Dictionary,50).unwrap();
      let records=entry("a-p27.2/a-p27.3");assert_eq!(records.total_edges,9);assert!(records.edges.iter().any(|e|matches!(&e.to,Node::SourceCitation{raw_reference,..} if raw_reference=="Bible:Gen.4.1-Gen.4.16")));
      let chapter=entry("a-p1.11/a-p1.12");let ch=chapter.edges.iter().find(|e|e.source_selector=="citation:a-p5.1").unwrap();assert_eq!(ch.target_availability,TargetAvailability::UnsupportedRangeMapping);assert!(ch.target_reading.is_none());
      let multi=entry("j-p415.3/j-p415.4");let m=multi.edges.iter().find(|e|e.source_selector=="citation:j-p416.1").unwrap();assert!(matches!(&m.to,Node::SourceCitation{raw_reference,..} if raw_reference=="Bible:Josh.15 Bible:Josh.38"));assert_eq!(m.target_availability,TargetAvailability::UnsupportedRangeMapping);assert!(m.target_reading.is_none());
      let missing=entry("b-p91.15/b-p91.16");let m=missing.edges.iter().find(|e|e.source_selector=="citation:b-p98.2").unwrap();assert_eq!(m.target_availability,TargetAvailability::MissingSelectedEditionVerse);assert!(m.target_reading.is_none());
      let genesis=verse_node(Passage::new("Genesis",1,1,"ASV").unwrap(),&hash);let gen=graph_category(genesis,"ASV",Audience::LocalGuest,Category::Dictionary,50).unwrap();assert!(!gen.edges.iter().any(|e|e.to==record_node(RecordKind::Dictionary,EASTON_SOURCE,"g-p231.4/g-p231.5")));
      assert!(local_dictionary_entry("a-p1.11/a-p1.12",Audience::PublicExport).is_none());for category in Category::ALL{let g=graph_category(anchor.clone(),"ASV",Audience::PublicExport,category,50).unwrap();assert!(g.edges.is_empty()&&g.source_version.is_none());}
    }
    #[test]
    fn source_graph_literal_step_edges_are_bounded_and_reproducible(){
        // This gate must run against the exact pack. A missing pack is separately tested;
        // a missing data input must not masquerade as a green factual graph test.
        let ix=step_index::index().expect("verified STEP pack required for graph fixture");
        assert!(exact_graph_input());
        let first=source_row(ix,0).expect("first data row");
        assert_eq!(first.ordinal,0);
        let count=ix.idx.len()/8-1;
        assert_eq!(source_row(ix,count-1).unwrap().ordinal,count-1);
        assert!(source_row(ix,count).is_none());
        let p=Passage::new("Genesis",1,1,"ASV").unwrap();
        let hash=bundled::provenance("ASV").unwrap().sha256;
        let verse=graph(verse_node(p.clone(),&hash),"ASV",Audience::LocalGuest,50).unwrap();
        assert_eq!(verse.total_edges,7);
        assert!(verse.edges.iter().all(|e| e.relation==Relation::EqualNumberSourceRow && e.mapping==Mapping::EqualNumberNotAlignment));
        let row=verse.edges.iter().find(|e| e.source_selector=="Gen.1.1#03=L").unwrap().to.clone();
        assert_eq!(source_row(ix,2).unwrap().original_reference,"Gen.1.1#03=L");
        let keys=graph(row,"ASV",Audience::LocalGuest,50).unwrap();
        assert!(keys.edges.iter().any(|e| e.to==key_node("H0430G") && e.mapping==Mapping::LiteralSourceTag));
        let rows=graph(key_node("H0430G"),"ASV",Audience::LocalGuest,8).unwrap();
        assert_eq!(rows.total_edges,2385);
        assert_eq!(rows.distinct_source_references,Some(2088));
        assert_eq!(rows.edges.len(),8);
        assert!(rows.truncated);
        assert!(rows.edges.iter().all(|e| e.mapping==Mapping::LiteralSourcePosting && e.relation==Relation::ExactIdentifierOccursAt));
        assert_eq!(rows,graph(key_node("H0430G"),"ASV",Audience::LocalGuest,8).unwrap());
        let bare=graph(key_node("H0430"),"ASV",Audience::LocalGuest,8).unwrap();
        assert!(bare.edges.is_empty());
        assert_eq!(bare.categories[0].availability,Availability::NoRecord);
        assert!(matches!(graph(key_node("H0430/H0001"),"ASV",Audience::LocalGuest,8),Err(GraphError::InvalidAnchor)));
        let missing=Passage::new("Acts",8,37,"ASV").unwrap();
        assert!(matches!(graph(verse_node(missing,&hash),"ASV",Audience::LocalGuest,8),Err(GraphError::InvalidAnchor)));
        let absent=empty(Audience::LocalGuest,false);
        assert_eq!(absent.categories[0].availability,Availability::SourceUnavailable);
    }

    #[test]
    fn source_graph_shared_v1_helpers_preserve_rows_order_and_editions(){
        let ix=step_index::index().expect("verified STEP pack required");
        let c=bundled::edition("WEB").unwrap();
        for key in ["G3056","G2316","H0430J"] {
            let span=ix.keys[key];
            let mut seen=HashSet::new();let mut previews=Vec::new();let mut available=0;
            for n in 0..span[1]{
                let row=ix.post(span,n);let addr=ix.address(row);
                if seen.insert(addr){if let Some(p)=ix.passage(addr,"WEB").filter(|p|c.lookup(p).is_some()){
                    available+=1;if previews.len()<50{previews.push((p,row));}
                }}
            }
            let result=occurrences(ix,&c,"WEB",key,50).unwrap();
            assert_eq!(result.source_rows,span[1]);
            assert_eq!(result.distinct_source_references,seen.len());
            assert_eq!(result.available_distinct_references,available);
            assert_eq!(result.previews,previews);
        }
        let passage=Passage::new("John",1,1,"WEB").unwrap();
        assert_eq!(ix.range(&passage).len(),17);
        for i in ix.range(&passage){
            let raw=ix.line(i);
            let parts:Vec<_>=raw.split('\t').collect();
            let expected=parts.get(3).map(|v|step_index::ids(v)).unwrap_or_default();
            let row=source_row(ix,i).unwrap();
            assert_eq!(row.legacy_raw,raw);
            assert_eq!(row.identifiers,expected);
        }
    }
}

#[test]
fn source_graph_openbible_projection_preserves_ranges_and_raw_ordinal(){
    let hash=bundled::provenance("ASV").unwrap().sha256;
    let anchor=verse_node(Passage::new("Genesis",1,1,"ASV").unwrap(),&hash);
    let result=graph_category(anchor.clone(),"ASV",Audience::LocalGuest,Category::CrossReference,2).unwrap();
    assert_eq!(result.categories[1].availability,Availability::LocalOnly,"exact OpenBible data required");
    assert!(result.total_edges>2&&result.truncated);
    let edge=&result.edges[1];
    assert_eq!(edge.relation,Relation::DirectedCrossReference);
    assert_eq!(edge.source_selector,"row:2");
    assert_eq!(edge.original_origin.as_deref(),Some("Gen.1.1"));
    assert_eq!(edge.raw_votes,Some(79));
    assert_eq!(edge.to,Node::OpenBibleTarget{source_sha256:openbible_xref::PACK_SHA256,original_osis:"Prov.8.22-Prov.8.30".into()});
    assert_eq!(edge.target_availability,TargetAvailability::Available);
    assert!(matches!(&edge.target_reading,Some(Node::EditionRange{first,last,..}) if first.verse==22 && last.verse==30));
    let denied=graph_category(anchor,"ASV",Audience::PublicExport,Category::CrossReference,2).unwrap();
    assert!(denied.edges.is_empty()&&denied.source_version.is_none());
    let missing=graph_category(verse_node(Passage::new("Acts",8,37,"ASV").unwrap(),&hash),"ASV",Audience::LocalGuest,Category::CrossReference,2);
    assert!(matches!(missing,Err(GraphError::InvalidAnchor)));
}
