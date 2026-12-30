//! Literal historical Strong tags from a pinned USFM publisher snapshot.
//! An independently pinned plain KJV verse must match every whitespace token
//! before extraction; no links inferred for other editions or skipped tokens.
use crate::private_editions::PrivateEditionReader;
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{collections::BTreeMap,fs,io::{self,Read},path::Path};

pub const EDITION_SHA256:&str="04ad8ec48a94559bd32cfafd53639c48afcee36cdcc279b937882e9846d2ac65";
pub const SOURCE_ARCHIVE_SHA256:&str="66d1480f2ce891547d0006cde812eafca759876d74d928b161770475a1e2e56e";
pub const ALIGNMENT_SHA256:&str="130acd15771eef951df46640dbdf9f5bf4f8ab4b027d3edef152440d4ba870d0";
pub const SOURCE_URL:&str="https://ebible.org/Scriptures/eng-kjv2006_usfm.zip";
pub const RIGHTS_URL:&str="https://ebible.org/eng-kjv2006/copyright.htm";
pub const SIGNER:&str="54D714D76956DA6673DC1EEA5F62009D93505F26";
pub const NOTICE:&str="Literal Strong identifier from the verified KJV publisher tag; not an inferred root, morphology, or alignment for other editions.";
const BYTES:usize=4_875_587;
const LINKS:usize=338_748;
const ROWS:usize=30_982;
type Address=(String,u16,u16);
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {schema:u8,edition:String,edition_sha256:String,source_id:String,source_archive_sha256:String,rows:Vec<(String,u16,u16,Vec<(usize,String)>)>}
#[derive(Clone,Debug,Serialize,PartialEq,Eq)]
pub struct Occurrence {pub book:String,pub chapter:u16,pub verse:u16,pub token_index:usize}
#[derive(Debug,Serialize,PartialEq,Eq)]
pub struct WordLink<'a>{pub literal_strong_id:&'a str,pub source_archive_sha256:&'static str,pub edition_sha256:&'static str,pub source_url:&'static str,pub rights_url:&'static str,pub signer_fingerprint:&'static str,pub attribution:&'static str,pub notice:&'static str}
#[derive(Debug,PartialEq,Eq)]
pub enum LookupError { EditionNotAligned, WrongEdition, InvalidReference, WordMismatch, UnknownIdentifier, InvalidPage}
pub struct KJVLiterals {rows:BTreeMap<Address,Vec<(usize,String)>>,postings:BTreeMap<String,Vec<Occurrence>>}
fn denied()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Private KJV lexical metadata integrity or reference mismatch")}
fn literal(k:&str)->bool{k.len()==5&&matches!(k.as_bytes()[0],b'H'|b'G')&&k.as_bytes()[1..].iter().all(u8::is_ascii_digit)&&k.as_bytes()[1..]!=*b"0000"}
fn edition_is_exact(reader:&PrivateEditionReader)->bool{reader.editions().any(|e|e.id=="KJV"&&e.sha256==EDITION_SHA256)}
impl KJVLiterals {
    /// The private same-owner file must be exactly the reviewed metadata artifact;
    /// no custom inputs, network fetch, automatic source adoption or fallback.
    pub fn open(path:&Path,reader:&PrivateEditionReader)->io::Result<Self>{
        if !edition_is_exact(reader){return Err(denied())}
        let m=fs::symlink_metadata(path)?;
        if !m.is_file()||m.file_type().is_symlink()||m.len()!=BYTES as u64{return Err(denied())}
        let mut raw=Vec::with_capacity(BYTES);
        fs::File::open(path)?.take(BYTES as u64+1).read_to_end(&mut raw)?;
        if raw.len()!=BYTES||format!("{:x}",Sha256::digest(&raw))!=ALIGNMENT_SHA256{return Err(denied())}
        let input:Input=serde_json::from_slice(&raw).map_err(|_|denied())?;
        if input.schema!=1||input.edition!="KJV"||input.edition_sha256!=EDITION_SHA256||input.source_id!="eng-kjv2006"||input.source_archive_sha256!=SOURCE_ARCHIVE_SHA256||input.rows.len()!=ROWS{return Err(denied())}
        let mut rows=BTreeMap::new();let mut postings:BTreeMap<String,Vec<Occurrence>>=BTreeMap::new();
        let mut previous=None;let mut chapter=None;let mut count=0;
        let books=reader.editions().find(|e|e.id=="KJV").ok_or_else(denied)?;
        if books.books!=66{return Err(denied())}
        for (book,c,v,links) in input.rows {
            if previous.as_ref()!=Some(&(book.clone(),c)){
                chapter=Some(reader.chapter("KJV",&book,c).map_err(|_|denied())?);
                previous=Some((book.clone(),c));
            }
            let text=chapter.as_ref().and_then(|ch|ch.verses.iter().find(|r|r.verse==v)).and_then(|r|r.text.as_ref()).ok_or_else(denied)?;
            let tokens=text.split_whitespace().count();
            if links.is_empty()||links.iter().any(|(i,k)|*i>=tokens||!literal(k))||links.windows(2).any(|w|w[0].0>=w[1].0){return Err(denied())}
            if links.iter().any(|(_,k)|k.starts_with('H')!=is_ot(&book)){return Err(denied())}
            for (index,k) in &links {
                postings.entry(k.clone()).or_default().push(Occurrence{book:book.clone(),chapter:c,verse:v,token_index:*index});
                count+=1;
            }
            if rows.insert((book,c,v),links).is_some(){return Err(denied())}
        }
        if count!=LINKS||rows.len()!=ROWS{return Err(denied())}
        Ok(Self{rows,postings})
    }
    /// UI provides exact selected whitespace token and ordinal, not a search
    /// string or guessed spelling. None means no single explicit source link.
    pub fn word<'a>(&'a self,reader:&PrivateEditionReader,edition:&str,book:&str,chapter:u16,verse:u16,index:usize,selected:&str)->Result<Option<WordLink<'a>>,LookupError>{
        if edition!="KJV"{return Err(LookupError::EditionNotAligned)}
        if !edition_is_exact(reader){return Err(LookupError::WrongEdition)}
        let ch=reader.chapter(edition,book,chapter).map_err(|_|LookupError::InvalidReference)?;
        let text=ch.verses.iter().find(|v|v.verse==verse).and_then(|v|v.text.as_deref()).ok_or(LookupError::InvalidReference)?;
        if text.split_whitespace().nth(index)!=Some(selected){return Err(LookupError::WordMismatch)}
        Ok(self.rows.get(&(book.into(),chapter,verse)).and_then(|links|links.binary_search_by_key(&index,|(i,_)|*i).ok().map(|i|WordLink{literal_strong_id:&links[i].1,source_archive_sha256:SOURCE_ARCHIVE_SHA256,edition_sha256:EDITION_SHA256,source_url:SOURCE_URL,rights_url:RIGHTS_URL,signer_fingerprint:SIGNER,attribution:"Crosswire Bible Society and eBible.org; standardized 1769 KJV, Strong numbers added",notice:NOTICE})))
    }
    /// Ordered source occurrence positions, not automatically equivalent meanings.
    pub fn occurrences(&self,id:&str,offset:usize,limit:usize)->Result<(usize,&[Occurrence]),LookupError>{
        if !literal(id){return Err(LookupError::UnknownIdentifier)}
        if !(1..=100).contains(&limit){return Err(LookupError::InvalidPage)}
        let all=self.postings.get(id).ok_or(LookupError::UnknownIdentifier)?;
        if offset>all.len(){return Err(LookupError::InvalidPage)}
        Ok((all.len(),&all[offset..offset.saturating_add(limit).min(all.len())]))
    }
}
fn is_ot(b:&str)->bool{matches!(b,"Genesis"|"Exodus"|"Leviticus"|"Numbers"|"Deuteronomy"|"Joshua"|"Judges"|"Ruth"|"1 Samuel"|"2 Samuel"|"1 Kings"|"2 Kings"|"1 Chronicles"|"2 Chronicles"|"Ezra"|"Nehemiah"|"Esther"|"Job"|"Psalms"|"Proverbs"|"Ecclesiastes"|"Song of Solomon"|"Isaiah"|"Jeremiah"|"Lamentations"|"Ezekiel"|"Daniel"|"Hosea"|"Joel"|"Amos"|"Obadiah"|"Jonah"|"Micah"|"Nahum"|"Habakkuk"|"Zephaniah"|"Haggai"|"Zechariah"|"Malachi")}
#[cfg(test)]
mod tests{
use super::*;
struct TempGuard(std::path::PathBuf);
impl Drop for TempGuard{fn drop(&mut self){let _=std::fs::remove_file(self.0.join("changed.json"));let _=std::fs::remove_dir(&self.0);}}
#[test]
#[ignore="requires exact private pack directory and metadata file"]
fn actual_kjv_source_links(){
 let r=PrivateEditionReader::open(Path::new(&std::env::var("BD_PRIVATE_PACKS").unwrap())).unwrap();
 let metadata=std::env::var("BD_KJV_LINKS").unwrap();let ix=KJVLiterals::open(Path::new(&metadata),&r).unwrap();
 let god=ix.word(&r,"KJV","Genesis",1,1,3,"God").unwrap().unwrap();assert_eq!(god.literal_strong_id,"H0430");
 let (total,hits)=ix.occurrences("H0430",0,100).unwrap();assert!(total>100);assert!(hits.iter().any(|h|h.book=="Genesis"&&h.chapter==1&&h.verse==1&&h.token_index==3));
 let john=r.chapter("KJV","John",3).unwrap();let text=john.verses.iter().find(|v|v.verse==16).unwrap().text.as_ref().unwrap();
 let i=text.split_whitespace().position(|s|s=="God").unwrap();
 let g=ix.word(&r,"KJV","John",3,16,i,"God").unwrap().unwrap();assert_eq!(g.literal_strong_id,"G2316");
 assert_eq!(ix.word(&r,"WEB","Genesis",1,1,3,"God"),Err(LookupError::EditionNotAligned));
 assert_eq!(ix.word(&r,"KJV","Genesis",1,1,3,"god"),Err(LookupError::WordMismatch));
 assert!(ix.word(&r,"KJV","Genesis",1,1,0,"In").unwrap().is_none());
 let ps=r.chapter("KJV","Psalms",3).unwrap();let t=ps.verses[0].text.as_ref().unwrap().split_whitespace().next().unwrap();assert!(ix.word(&r,"KJV","Psalms",3,ps.verses[0].verse,0,t).unwrap().is_none());
 assert_eq!(ix.occurrences("H0430",0,101),Err(LookupError::InvalidPage));assert_eq!(ix.occurrences("H0430A",0,1),Err(LookupError::UnknownIdentifier));
 let temp=std::env::temp_dir().join(format!("bd-kjv-literal-test-{}",std::process::id()));
 std::fs::create_dir(&temp).unwrap();let _guard=TempGuard(temp.clone());
 let changed=temp.join("changed.json");let mut raw=std::fs::read(&metadata).unwrap();raw[10]^=1;std::fs::write(&changed,&raw).unwrap();
 assert!(KJVLiterals::open(&changed,&r).is_err());assert!(KJVLiterals::open(&temp.join("missing.json"),&r).is_err());
 println!("Exact KJV literal H0430 and G2316, linked occurrences {}, withheld source mismatch/untagged/foreign edition and exact selected token.",total);
}
}
