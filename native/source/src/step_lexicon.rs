//! Optional, separately pinned, offline STEPBible lexical metadata.
//! The mixed-license Meaning columns are intentionally absent in both languages.
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{collections::BTreeMap,fs,io::{self,Read},path::Path};
const SHA:&str="4dd4721e67fff1a66ba82ea6b2df4d486cc443396ef34b8f6e9dfdb24d5ed1ed";
const BYTES:usize=2_092_969;
pub const COMMIT:&str="5de0a47f35f0fc13dfe1430d104e5db8a4285f9c";
pub const ATTRIBUTION:&str="STEP Bible (STEPBible.org), based on work at Tyndale House Cambridge";
pub const LICENSE:&str="https://creativecommons.org/licenses/by/4.0/";
pub const SOURCE:&str="https://stepbible.github.io/STEPBible-Data/";
pub const NOTICE:&str="Source candidate records only, not a selected contextual sense or English alignment. Mixed-license full definitions are withheld; STEP-created glosses and source metadata only.";
const H_SHA:&str="848eef2ac16753a43694897dbb9e8f266725e7cc9da4809f367ee5b990f05dbb";
const G_SHA:&str="734a5b64a1152f67604bf09d32f15c0ba537151961752fcf168087b41b4d93ea";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {sha256:String,url:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {schema:u8,commit:String,attribution:String,license:String,sources:BTreeMap<String,Source>,hebrew_meaning:String,rows:Vec<RawRow>}
type RawRow=(String,String,String,String,String,String,String,String,Option<String>);
#[derive(Debug,Serialize,PartialEq,Eq)]
pub struct Candidate {
 pub dataset:String,pub extended_id:String,pub disambiguated_source_field:String,pub unified_source_field:String,
 pub original_form:String,pub transliteration:String,pub morphology:String,pub step_gloss:String,
 pub source_sha256:&'static str,pub source_commit:&'static str,pub source_url:&'static str,pub attribution:&'static str,pub license:&'static str,
}
pub struct StepLexicon{rows:Vec<Candidate>,base:BTreeMap<String,Vec<usize>>,extended:BTreeMap<String,Vec<usize>>}
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Reviewed STEP lexical metadata could not be verified")}
fn extended_id(k:&str)->bool{
 let b=k.as_bytes();if !matches!(b.len(),5|6|7)||!matches!(b[0],b'H'|b'G') {return false}
 let digits=b[1..].iter().take_while(|x|x.is_ascii_digit()).count();
 matches!(digits,4|5)&&(1+digits==b.len()||2+digits==b.len()&&b[1+digits].is_ascii_alphabetic())
}
impl StepLexicon {
 pub fn open(path:&Path)->io::Result<Self>{
  let md=fs::symlink_metadata(path)?;
  if !md.is_file()||md.file_type().is_symlink()||md.len()!=BYTES as u64{return Err(invalid())}
  let mut bytes=Vec::with_capacity(BYTES);fs::File::open(path)?.take(BYTES as u64+1).read_to_end(&mut bytes)?;
  if bytes.len()!=BYTES||format!("{:x}",Sha256::digest(&bytes))!=SHA{return Err(invalid())}
  let raw:Input=serde_json::from_slice(&bytes).map_err(|_|invalid())?;
  if raw.schema!=1||raw.commit!=COMMIT||raw.attribution!="STEP Bible / Tyndale House Cambridge"||raw.license!=LICENSE||
     raw.hebrew_meaning!="withheld: source explicitly requires separate Online Bible permission for Meaning; only STEP-created gloss and source lexical metadata included"||
     raw.sources.len()!=2||raw.rows.len()!=22717{return Err(invalid())}
  for (name,hash) in [("TBESH",H_SHA),("TBESG",G_SHA)]{
   let s=raw.sources.get(name).ok_or_else(invalid)?;
   if s.sha256!=hash||!s.url.starts_with(&format!("https://raw.githubusercontent.com/STEPBible/STEPBible-Data/{COMMIT}/Lexicons/")){return Err(invalid())}
  }
  let mut rows=Vec::with_capacity(raw.rows.len());let mut base:BTreeMap<String,Vec<usize>>=BTreeMap::new();let mut extended:BTreeMap<String,Vec<usize>>=BTreeMap::new();let(mut h,mut g)=(0,0);
  for (dataset,id,d,u,form,trans,morph,gloss,meaning) in raw.rows {
   if !extended_id(&id)||meaning.is_some(){return Err(invalid())}
   let source_sha256=match dataset.as_str(){"TBESH" if id.starts_with('H')=>{h+=1;H_SHA},"TBESG" if id.starts_with('G')=>{g+=1;G_SHA},_=>return Err(invalid())};
   let i=rows.len();
   // Original four-digit Strong numbers can have multiple extended entries.
   // Five-digit codes are not original four-digit IDs and must never alias.
   let digits=id.as_bytes()[1..].iter().take_while(|v|v.is_ascii_digit()).count();
   if digits==4{base.entry(id[..5].into()).or_default().push(i)}
   extended.entry(id.clone()).or_default().push(i);
   rows.push(Candidate{dataset,extended_id:id,disambiguated_source_field:d,unified_source_field:u,original_form:form,transliteration:trans,morphology:morph,step_gloss:gloss,source_sha256,source_commit:COMMIT,source_url:SOURCE,attribution:ATTRIBUTION,license:LICENSE});
  }
  if h!=11682||g!=11035{return Err(invalid())}
  Ok(Self{rows,base,extended})
 }
 /// A base KJV tag results in the entire set, never a selected STEP candidate.
 /// Return None when unknown. Page bounds avoid materializing huge responses.
 pub fn base_candidates(&self,id:&str,offset:usize,limit:usize)->Option<(usize,Vec<&Candidate>)>{
  if id.len()!=5||!extended_id(id){return None}
  self.page(self.base.get(id)?,offset,limit)
 }
 /// Exact eStrong field lookup, still potentially several disambiguated rows.
 pub fn extended_candidates(&self,id:&str,offset:usize,limit:usize)->Option<(usize,Vec<&Candidate>)>{
  if !extended_id(id){return None}
  self.page(self.extended.get(id)?,offset,limit)
 }
 fn page(&self,indices:&[usize],offset:usize,limit:usize)->Option<(usize,Vec<&Candidate>)>{
  if !(1..=100).contains(&limit)||offset>indices.len(){return None}
  Some((indices.len(),indices[offset..(offset+limit).min(indices.len())].iter().map(|i|&self.rows[*i]).collect()))
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 #[ignore="requires exact optional STEP candidate"]
 fn exact_step_metadata_candidates(){
  let path=std::env::var("BD_STEP_METADATA").unwrap();let s=StepLexicon::open(Path::new(&path)).unwrap();
  let (n,h)=s.base_candidates("H0430",0,100).unwrap();assert_eq!(n,3);assert_eq!(h.iter().map(|r|r.disambiguated_source_field.split_whitespace().next().unwrap()).collect::<Vec<_>>(),vec!["H0430G","H0430H","H0430I"]);
  assert!(h.iter().all(|r|r.original_form=="אֱלֹהִים"&&r.license==LICENSE&&r.source_sha256==H_SHA));
  let (n,g)=s.base_candidates("G2316",0,100).unwrap();assert_eq!(n,1);assert_eq!(g[0].transliteration,"theos");assert_eq!(g[0].step_gloss,"God");assert_eq!(g[0].source_sha256,G_SHA);
  assert!(s.base_candidates("G23160",0,100).is_none());assert!(s.base_candidates("H0430",0,101).is_none());
  let j=serde_json::to_value(h[0]).unwrap();assert!(j.get("meaning").is_none()&&j.get("definition").is_none());
  let temp=std::env::temp_dir().join(format!("bd-step-metadata-test-{}",std::process::id()));std::fs::create_dir(&temp).unwrap();
  let changed=temp.join("changed.json");let mut raw=std::fs::read(&path).unwrap();raw[12]^=1;std::fs::write(&changed,&raw).unwrap();
  assert!(StepLexicon::open(&changed).is_err());assert!(StepLexicon::open(&temp.join("missing.json")).is_err());std::fs::remove_file(&changed).unwrap();std::fs::remove_dir(&temp).unwrap();
  println!("22,717 exact reviewed metadata rows; H0430 3 candidates, G2316 1 source candidate; both full Meaning fields absent; tampering/missing denied.");
 }
}
