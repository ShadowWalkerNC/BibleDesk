//! Explicit local-only passage context, not a public graph/redistribution interface.
//! Projection is metadata only for source packs; never expose legacy raw rows or dictionary prose.
use super::{bundled,catalog,passage,resolved,public_knowledge as graph,step_index,Result};
use graph::{Audience,Availability,Category,Edge,Mapping,Node,RecordKind,Relation,SourceVersion,TargetAvailability};
use serde_json::{json,Value};
#[path = "matthew_henry.rs"] mod matthew_henry;

pub(super) const COMMAND:&str="local-passage-context";
pub(super) const SCHEMA:&str="bibledesk.local-passage-context.v1";
pub(super) const MCP_COMMAND:&str="local-mcp-stdio";
pub(super) const MCP_ACK:&str="--acknowledge-host-may-forward-results";
pub(super) const DISCLOSURE:&str="Local stdio host may log or forward results. Use only an approved local/trusted host; this does not grant public redistribution rights.";
const LIMIT:usize=20;
const IDENTIFIER_LIMIT:usize=16;
const OUTPUT_MAX:usize=128*1024;

fn category_name(c:Category)->&'static str{match c{
 Category::OriginalLanguage=>"original_language",Category::CrossReference=>"cross_reference",
 Category::Person=>"person",Category::Place=>"place",Category::Dictionary=>"dictionary",
 Category::History=>"history",Category::Archaeology=>"archaeology",Category::Science=>"science",Category::Commentary=>"commentary",
}}
fn availability(a:Availability)->&'static str{match a{
 Availability::LocalOnly=>"available_local",Availability::NotInstalled=>"not_installed",Availability::ProvenancePending=>"provenance_pending",
 Availability::PublicApprovalPending=>"public_approval_pending",Availability::SourceUnavailable=>"source_unavailable",
 Availability::NoRecord=>"no_record",Availability::UnsupportedMapping=>"unsupported_mapping",
}}
fn target_availability(a:TargetAvailability)->&'static str{match a{
 TargetAvailability::NotApplicable=>"not_applicable",TargetAvailability::Available=>"available",
 TargetAvailability::MissingSelectedEditionVerse=>"missing_selected_edition_verse",TargetAvailability::UnsupportedRangeMapping=>"unsupported_range_mapping",
}}
fn mapping(m:Mapping)->&'static str{match m{
 Mapping::EqualNumberNotAlignment=>"equal_number_not_alignment",Mapping::LiteralSourceTag=>"literal_source_tag",
 Mapping::LiteralSourcePosting=>"literal_source_posting",Mapping::DirectedEditorialEqualNumber=>"directed_editorial_equal_number",
}}
fn source(s:SourceVersion)->Value{json!({
 "namespace":s.namespace,"revision":s.revision,"derived_sha256":s.derived_sha256,"manifest_sha256":s.manifest_sha256,
 "original_snapshot_sha256":s.original_snapshot_sha256,"attribution":s.attribution,"source_url":s.source_url,
 "declared_license":s.license,"license_url":s.license_url,"transformation":s.transformation,"versification":s.versification,
 "redistribution_status":"not_granted_by_this_tool"
})}
fn reading_target(n:&Node)->Result<Value>{match n{
 Node::EditionVerse{passage:p,edition_sha256}=>Ok(json!({"reference":passage(p),"edition_sha256":edition_sha256})),
 Node::EditionRange{first,last,edition_sha256}=>Ok(json!({"first":passage(first),"last":passage(last),"edition_sha256":edition_sha256})),
 _=>Err(("source_unavailable","Unexpected reading target shape.")),
}}
fn record(e:&Edge,c:Category)->Result<Value>{
 let (relation,identity)=match (&e.to,c,e.relation){
  (Node::StepRow{pack_sha256,ordinal,original_reference},Category::OriginalLanguage,Relation::EqualNumberSourceRow)=>{
   // The graph has already verified the pinned pack. Retrieve only its exact literal identifiers.
   let ix=step_index::index().ok_or(("source_unavailable","Verified STEP data unavailable."))?;
   let row=graph::source_row(ix,*ordinal).filter(|r|r.original_reference==original_reference.as_str()).ok_or(("source_unavailable","STEP locator unavailable."))?;
   let ids:Vec<_>=row.literal_identifiers.iter().take(IDENTIFIER_LIMIT).copied().collect();
   ("equal_number_source_row",json!({"type":"step_row","pack_sha256":pack_sha256,"ordinal":ordinal,"original_reference":original_reference,
    "literal_identifiers":ids,"identifier_total":row.literal_identifiers.len(),"identifiers_truncated":row.literal_identifiers.len()>IDENTIFIER_LIMIT}))
  }
  (Node::OpenBibleTarget{source_sha256,original_osis},Category::CrossReference,Relation::DirectedCrossReference)=>
   ("directed_cross_reference",json!({"type":"openbible_reference","source_sha256":source_sha256,"original_osis":original_osis,"raw_editorial_votes":e.raw_votes})),
  (Node::SourceRecord{kind:RecordKind::Person,source_version,authority_id},Category::Person,Relation::SourceMentionsPerson)=>
   ("source_mentions_person",json!({"type":"named_person_record","source_version":source_version,"authority_id":authority_id})),
  (Node::SourceRecord{kind:RecordKind::Place,source_version,authority_id},Category::Place,Relation::SourceMentionsPlace)=>
   ("source_mentions_place",json!({"type":"named_place_record","source_version":source_version,"authority_id":authority_id})),
  (Node::SourceRecord{kind:RecordKind::Dictionary,source_version,authority_id},Category::Dictionary,Relation::DictionaryEntryFor)=>
   ("dictionary_entry_for",json!({"type":"dictionary_citation_identity","source_version":source_version,"authority_id":authority_id})),
  _=>return Err(("source_unavailable","Unexpected source record shape.")),
 };
 Ok(json!({"relation":relation,"record":identity,"source_locator":e.source_selector,"original_reference":e.original_origin,
  "mapping":mapping(e.mapping),"target_availability":target_availability(e.target_availability),
  "target_reading":e.target_reading.as_ref().map(reading_target).transpose()?}))
}
pub(super) fn query(args:&[String])->Result<Value>{
 let a:Vec<_>=args.iter().map(String::as_str).collect();
 let [COMMAND,edition,input]=a.as_slice() else{return Err(("invalid_input","Use local-passage-context EDITION EXACT_REFERENCE."));};
 let c=catalog(edition)?;let p=resolved(&c,input)?;let provenance=bundled::provenance(edition).map_err(|_|("manifest_unavailable","Edition manifest unavailable."))?;
 let anchor=Node::EditionVerse{passage:p.clone(),edition_sha256:provenance.sha256.clone()};
 let mut groups=Vec::new();
 for collection in [Category::OriginalLanguage,Category::CrossReference,Category::Person,Category::Place,Category::Dictionary]{
  let page=graph::graph_category(anchor.clone(),edition,Audience::LocalGuest,collection,LIMIT).map_err(|_|("source_unavailable","Exact source graph query failed."))?;
  let status=page.categories.iter().find(|x|x.category==collection).ok_or(("source_unavailable","Missing source collection status."))?.availability;
  let records=page.edges.iter().map(|e|record(e,collection)).collect::<Result<Vec<_>>>()?;
  groups.push(json!({"category":category_name(collection),"availability":availability(status),
   "source":page.source_version.map(source),"total_records":page.total_edges,"truncated":page.truncated,"records":records}));
 }
 groups.push(matthew_henry::collection(&p));
 let data=json!({"mode":"local_read_only","host_disclosure":DISCLOSURE,"public_export_approved":false,"profile_access":false,"network_access":false,
  "reference":passage(&p),"reading_text_included":false,"edition_source":{"sha256":provenance.sha256,"source_url":provenance.source_url,
   "source_revision":provenance.source_revision,"license_context":provenance.license_context,"redistribution_status":provenance.redistribution_status},
  "limits":{"max_verse_count":1,"records_per_collection":LIMIT,"identifier_limit_per_row":IDENTIFIER_LIMIT,"graph_depth":1},
  "collections":groups,"not_admitted":["history","archaeology","science"],
  "evidence_boundary":"Literal source citations only; no inferred theological claim, word alignment, equivalent versification or historical proof. No source excerpt or pack export."});
 if serde_json::to_vec(&data).map_err(|_|("source_unavailable","Could not serialize context."))?.len()>OUTPUT_MAX{return Err(("source_unavailable","Context exceeded its output bound."));}
 Ok(data)
}

#[cfg(test)]
mod tests{
 use super::*;
 fn run(args:&[&str])->Result<Value>{query(&args.iter().map(|x|x.to_string()).collect::<Vec<_>>())}
 #[test]
 fn local_context_rejects_invalid_and_extra_args(){
  assert_eq!(run(&[COMMAND,"OTHER","Genesis 1:1"]).unwrap_err().0,"unknown_edition");
  assert_eq!(run(&[COMMAND,"ASV","Acts 8:37"]).unwrap_err().0,"reference_unavailable");
  assert_eq!(run(&[COMMAND,"ASV","Genesis 1:1","extra"]).unwrap_err().0,"invalid_input");
  assert_eq!(run(&[COMMAND,"ASV","Genesis\n1:1"]).unwrap_err().0,"invalid_input");
  assert!(super::super::query(&[COMMAND.into(),"ASV".into(),"Genesis 1:1".into()]).is_err());
 }
 #[test]
 #[cfg(all(step_pack,openbible_xref,tipnr_source,easton_source))]
 fn exact_local_passage_context_is_bounded_cited_and_source_only(){
  let v=run(&[COMMAND,"ASV","Exodus 4:14"]).unwrap();
  assert_eq!(v["reference"]["verse"],14);assert_eq!(v["public_export_approved"],false);
  assert_eq!(v["profile_access"],false);assert_eq!(v["network_access"],false);
  let groups=v["collections"].as_array().unwrap();assert_eq!(groups.len(),6);
  for g in groups{assert!(g["records"].as_array().unwrap().len()<=LIMIT);}
  let step=&groups[0];assert_eq!(step["source"]["derived_sha256"],graph::STEP_PACK_SHA256);
  assert!(step["records"].as_array().unwrap().iter().any(|r|r["record"]["type"]=="step_row"&&r["source_locator"].is_string()&&r["record"]["literal_identifiers"].is_array()));
  assert_eq!(groups[1]["source"]["derived_sha256"],graph::OPENBIBLE_SOURCE.derived_sha256);
  assert!(groups[2]["records"].as_array().unwrap().iter().any(|r|r["record"]["authority_id"]=="Aaron@Exo.4.14=H0175A"&&r["source_locator"]=="header:91/line:93/ref:1"));
  assert!(groups[2]["source"]["attribution"].as_str().unwrap().contains("Tyndale House"));
  assert!(groups[4]["records"].as_array().unwrap().iter().any(|r|r["record"]["authority_id"]=="a-p1.11/a-p1.12"));
  let serialized=serde_json::to_string(&v).unwrap();
  assert!(!serialized.contains("legacy_raw")&&!serialized.contains("historical_text")&&!serialized.contains("\"text\":"));
  let gen=run(&[COMMAND,"ASV","Genesis 1:1"]).unwrap();
  assert!(!gen["collections"][4]["records"].as_array().unwrap().iter().any(|r|r["record"]["authority_id"]=="g-p231.4/g-p231.5"));
 }
}
