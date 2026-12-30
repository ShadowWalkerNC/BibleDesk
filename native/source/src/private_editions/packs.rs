//! Explicit optional same-owner private download store, never a public asset.
//! Manifest identity comes from existing reviewed edition and lexical pins;
//! all present assets are validated on startup and on each bounded read.
use super::{verified_manifest,MANIFEST};
use serde::Serialize;
use sha2::{Digest,Sha256};
use std::{fs,io::{self,Read},path::{Path,PathBuf}};

const ROUTE:&str="/internal/v1/private-editions/packs";
const MAX_BYTES:usize=16*1024*1024;
#[derive(Clone,Serialize)]
pub struct Entry {
 pub id:String,pub kind:&'static str,pub filename:String,pub sha256:String,pub bytes:usize,
 pub source_url:String,pub source_revision:String,pub rights_url:String,pub attribution:String,pub rights_note:String,
 pub download_path:String,
}
#[derive(Serialize)]
pub struct Manifest<'a>{pub schema:&'static str,pub public_distribution:bool,pub optional:bool,pub assets:&'a [Entry]}
pub struct Store{root:PathBuf,entries:Vec<Entry>}
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Optional private pack unavailable or integrity check failed")}
fn entry(id:&str,kind:&'static str,filename:&str,sha256:&str,bytes:usize,url:&str,revision:&str,rights:&str,attr:&str,note:&str)->Entry{
 Entry{id:id.into(),kind,filename:filename.into(),sha256:sha256.into(),bytes,source_url:url.into(),source_revision:revision.into(),rights_url:rights.into(),attribution:attr.into(),rights_note:note.into(),download_path:format!("{ROUTE}/{sha256}")}
}
fn exact(root:&Path,e:&Entry)->io::Result<Vec<u8>>{
 let file=root.join(&e.filename);let md=fs::symlink_metadata(&file)?;
 if !md.is_file()||md.file_type().is_symlink()||md.len()!=e.bytes as u64||
    file.canonicalize()?.parent()!=Some(root)||e.bytes>MAX_BYTES{return Err(invalid())}
 let mut b=Vec::with_capacity(e.bytes);fs::File::open(file)?.take(e.bytes as u64+1).read_to_end(&mut b)?;
 if b.len()!=e.bytes||format!("{:x}",Sha256::digest(&b))!=e.sha256{return Err(invalid())}
 Ok(b)
}
impl Store {
 pub fn open(directory:&Path)->io::Result<Self>{
  let md=directory.symlink_metadata()?;if !md.is_dir()||md.file_type().is_symlink(){return Err(invalid())}
  let root=directory.canonicalize()?;
  let manifest=verified_manifest(MANIFEST)?;
  let mut candidates=Vec::new();
  for p in manifest.editions {
   candidates.push(entry(&p.id,"translation",&p.file,&p.sha256,p.bytes,&p.source.source_url,&p.source.snapshot_date,&p.source.rights_url,&p.source.attribution,&p.source.rights_context));
  }
  candidates.push(entry("KJV-STRONGS","lexical-alignment","kjv-strongs-alignment.json",crate::kjv_strongs::ALIGNMENT_SHA256,4_875_587,crate::kjv_strongs::SOURCE_URL,"2026-11-15",crate::kjv_strongs::RIGHTS_URL,"Crosswire Bible Society and eBible.org","Literal KJV-only identifiers; plain edition SHA required; U.S. private review, no other edition inferred."));
  candidates.push(entry("STEP-LEXICAL","lexical-metadata","step-lexicon-reviewed.json","4dd4721e67fff1a66ba82ea6b2df4d486cc443396ef34b8f6e9dfdb24d5ed1ed",2_092_969,crate::step_lexicon::SOURCE,crate::step_lexicon::COMMIT,crate::step_lexicon::LICENSE,crate::step_lexicon::ATTRIBUTION,crate::step_lexicon::NOTICE));
  let mut entries=Vec::new();
  for e in candidates {
   match fs::symlink_metadata(root.join(&e.filename)) {
    Err(x) if x.kind()==io::ErrorKind::NotFound=>continue,
    Err(x)=>return Err(x),Ok(_)=>{exact(&root,&e)?;entries.push(e);}
   }
  }
  Ok(Self{root,entries})
 }
 pub fn manifest(&self)->Manifest<'_>{Manifest{schema:"bibledesk.private-optional-packs.v1",public_distribution:false,optional:true,assets:&self.entries}}
 pub fn get(&self,digest:&str)->io::Result<Option<(&Entry,Vec<u8>)>>{
  let Some(e)=self.entries.iter().find(|e|e.sha256==digest)else{return Ok(None)};
  Ok(Some((e,exact(&self.root,e)?)))
 }
}
