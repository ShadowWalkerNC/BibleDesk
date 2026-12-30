//! Explicit private-only five-edition review. Reuses native Catalog, Passage,
//! existing Chapter/Verse response and Pack/Edition identity. Does not replace
//! existing dual Reader, mount API routes, embed corpus, or enable public WEB.
//! Caller supplies a trusted local directory; exact reviewed assets are pinned.
use super::{Chapter,Edition,Pack,Verse,API};
use bibledesk_native_reader::{catalog::Catalog,Passage};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,BTreeSet},fmt::Write as _,fs,io::{self,Read},path::Path};

#[cfg(feature="private-edition-http")]
pub mod http;
#[cfg(feature="private-edition-client")]
pub mod cache;

const MANIFEST:&[u8]=include_bytes!("../private-us-editions-manifest.json");
const MANIFEST_SHA:&str="dae15207dc662027cf262889f3d32f6c840010cfad4adc2fce6e78b97b1c0f04";
const IDS:[&str;5]=["ASV","WEB","DBY","YLT","BSB"];
const FILES:[&str;5]=["asv.json","web.json","dby.json","ylt.json","bsb.tsv"];
type Coordinate=(String,u16,u16);
fn sha(raw:&[u8])->String{format!("{:x}",Sha256::digest(raw))}
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Private reviewed edition integrity, provenance or reference validation failed")}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub struct SourceProvenance {
    pub publisher_edition:String,pub snapshot_date:String,pub source_url:String,pub archive_sha256:Option<String>,
    pub source_member_sha256:String,pub proof_sha256:String,pub signer_fingerprint:Option<String>,
    pub rights_url:String,pub rights_context:String,pub attribution:String,pub selection_note:String,
}
#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedEdition {
    pub id:String,pub title:String,pub file:String,pub format:String,pub sha256:String,pub bytes:usize,
    pub books:usize,pub chapters:usize,pub slots:usize,pub nonblank:usize,pub blanks:Vec<Coordinate>,
    pub source:SourceProvenance,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {schema:u8,scope:String,public_distribution:bool,book_order:Vec<String>,editions:Vec<ReviewedEdition>}
fn verified_manifest(bytes:&[u8])->io::Result<Manifest>{
    if sha(bytes)!=MANIFEST_SHA{return Err(invalid());}
    let m:Manifest=serde_json::from_slice(bytes).map_err(|_|invalid())?;
    if m.schema!=1||m.scope!="windows-us-public-domain-1.0.0"||!m.public_distribution||
        m.book_order.len()!=66||m.book_order.iter().collect::<BTreeSet<_>>().len()!=66||m.editions.len()!=5{return Err(invalid());}
    for (i,p) in m.editions.iter().enumerate(){
        if p.id!=IDS[i]||p.file!=FILES[i]||p.bytes==0||p.bytes>16*1024*1024||p.books!=66||p.chapters!=1189||
            p.slots!=p.nonblank+p.blanks.len()||p.nonblank==0||
            p.blanks.iter().collect::<BTreeSet<_>>().len()!=p.blanks.len()||
            p.blanks.iter().any(|(b,c,v)|!m.book_order.contains(b)||*c==0||*v==0)||
            p.format!=if p.id=="BSB"{"publisher-tsv-explicit-ledger"}else{"publisher-vpl-json"} {return Err(invalid());}
    }
    Ok(m)
}
fn read_exact(root:&Path,p:&ReviewedEdition)->io::Result<Vec<u8>>{
    let path=root.join(&p.file);
    let md=fs::symlink_metadata(&path)?;
    if !md.is_file()||md.file_type().is_symlink()||md.len()!=p.bytes as u64||
        path.canonicalize()?.parent()!=Some(root){return Err(invalid());}
    let mut bytes=Vec::with_capacity(p.bytes);
    fs::File::open(&path)?.take(p.bytes as u64+1).read_to_end(&mut bytes)?;
    if bytes.len()!=p.bytes||sha(&bytes)!=p.sha256{return Err(invalid());}
    Ok(bytes)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonModule {id:String,name:String,description:String,books:Vec<JsonBook>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonBook {book_id:String,book_name:String,testament:String,chapters:Vec<JsonChapter>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonChapter {chapter:u16,verses:Vec<JsonVerse>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonVerse {book_id:String,book_name:String,chapter:u16,verse:u16,text:String}

fn json_catalog(bytes:&[u8],p:&ReviewedEdition,books:&[String])->io::Result<Catalog>{
    let data:JsonModule=serde_json::from_slice(bytes).map_err(|_|invalid())?;
    if data.id!=p.id||data.name!=p.title||data.description.trim().is_empty()||data.books.len()!=books.len(){return Err(invalid());}
    let mut tsv=String::from("edition\tbook\tchapter\tverse\ttext\n");
    let mut expected=Vec::with_capacity(p.nonblank);let mut blanks=BTreeSet::new();let mut codes=BTreeSet::new();
    let mut chapter_count=0usize;let mut count=0usize;
    for (index,b) in data.books.iter().enumerate(){
        if b.book_name!=books[index]||b.book_id.is_empty()||!codes.insert(&b.book_id)||
            b.testament!=if index<39{"OT"}else{"NT"}||b.chapters.is_empty(){return Err(invalid());}
        for (ch_index,c) in b.chapters.iter().enumerate(){
            if usize::from(c.chapter)!=ch_index+1||c.verses.is_empty(){return Err(invalid());}
            chapter_count+=1;let mut last=0;
            for v in &c.verses{
                if v.book_id!=b.book_id||v.book_name!=b.book_name||v.chapter!=c.chapter||v.verse<=last{return Err(invalid());}
                last=v.verse;count+=1;
                let coordinate=(b.book_name.clone(),c.chapter,v.verse);
                if v.text.is_empty(){blanks.insert(coordinate);continue;}
                if v.text.chars().any(char::is_control){return Err(invalid());}
                writeln!(tsv,"{}\t{}\t{}\t{}\t{}",p.id,b.book_name,c.chapter,v.verse,v.text).map_err(|_|invalid())?;
                expected.push((coordinate,v.text.as_str()));
            }
        }
    }
    if count!=p.slots||chapter_count!=p.chapters||expected.len()!=p.nonblank||blanks!=p.blanks.iter().cloned().collect(){return Err(invalid());}
    let catalog=Catalog::parse(&tsv).map_err(|_|invalid())?;
    if catalog.readings().len()!=expected.len(){return Err(invalid());}
    for (row,((book,c,v),text)) in catalog.readings().iter().zip(expected){
        if row.address.edition!=p.id||row.address.book!=book||row.address.chapter!=c||row.address.verse!=v||row.text!=text{return Err(invalid());}
    }
    Ok(catalog)
}
fn tsv_catalog(bytes:&[u8],p:&ReviewedEdition)->io::Result<Catalog>{
    let text=std::str::from_utf8(bytes).map_err(|_|invalid())?;
    let catalog=Catalog::parse(text).map_err(|_|invalid())?;
    if catalog.readings().len()!=p.nonblank||text.lines().count()!=p.nonblank+1{return Err(invalid());}
    // Verify exact text fields and coordinates after native parser. BSB's 16
    // omitted publisher-blank cells are restored only from the pinned ledger.
    for (row,line) in catalog.readings().iter().zip(text.lines().skip(1)){
        let cells=line.split('\t').collect::<Vec<_>>();
        if cells.len()!=5||cells[0]!=p.id||row.address.edition!=p.id||row.address.book!=cells[1]||
            cells[2].parse::<u16>().ok()!=Some(row.address.chapter)||cells[3].parse::<u16>().ok()!=Some(row.address.verse)||
            row.text!=cells[4]{return Err(invalid());}
    }
    Ok(catalog)
}
fn verify_catalog(catalog:&Catalog,p:&ReviewedEdition,books:&[String])->io::Result<()>{
    let mut actual_books=Vec::new();let mut chapters=BTreeSet::new();let mut prior:Option<(&str,u16)>=None;
    for row in catalog.readings(){
        if row.address.edition!=p.id{return Err(invalid());}
        let book=row.address.book.as_str();let c=row.address.chapter;
        if prior.is_none_or(|(b,_)|b!=book){actual_books.push(book);if c!=1{return Err(invalid());}}
        if prior.is_none_or(|(b,prev)|b!=book||prev!=c){
            if prior.is_some_and(|(b,prev)|b==book&&prev.checked_add(1)!=Some(c))||row.address.verse!=1{return Err(invalid());}
            chapters.insert((book,c));
        }
        prior=Some((book,c));
    }
    if actual_books!=books.iter().map(String::as_str).collect::<Vec<_>>()||chapters.len()!=p.chapters{return Err(invalid());}
    for (book,c,v) in &p.blanks{
        if !chapters.contains(&(book.as_str(),*c))||catalog.lookup(&Passage::new(book,*c,*v,&p.id).map_err(|_|invalid())?).is_some(){return Err(invalid());}
    }
    Ok(())
}
struct Admitted {meta:ReviewedEdition,pack:Pack}
pub struct PrivateEditionReader {editions:Vec<Admitted>,catalog_sha256:String}
#[derive(Debug,PartialEq,Eq)]
pub enum PrivateReadError {EditionNotAdmitted,InvalidReference,MissingChapter}
#[derive(Debug,Serialize,PartialEq,Eq)]
#[serde(tag="state",rename_all="snake_case")]
pub enum CompareCell { Text{edition:String,text:String}, ExplicitBlank{edition:String}, Absent{edition:String} }
#[derive(Debug,Serialize,PartialEq,Eq)]
pub struct CompareRow {pub verse:u16,pub cells:Vec<CompareCell>}
#[derive(Debug,Serialize,PartialEq,Eq)]
pub struct Comparison {
    pub schema:&'static str,pub catalog_sha256:String,pub book:String,pub chapter:u16,
    pub editions:Vec<String>,pub pack_sha256:Vec<String>,pub coordinate_notice:&'static str,pub rows:Vec<CompareRow>,
}

impl PrivateEditionReader {
    /// Explicit trusted local review directory only. All five must validate;
    /// never substitute or partially authorize a changed/missing input.
    pub fn open(directory:&Path)->io::Result<Self>{
        let root=directory.canonicalize()?;
        if !directory.symlink_metadata()?.is_dir()||directory.symlink_metadata()?.file_type().is_symlink(){return Err(invalid());}
        let manifest=verified_manifest(MANIFEST)?;
        let mut editions=Vec::with_capacity(5);
        for p in manifest.editions{
            let bytes=read_exact(&root,&p)?;
            let catalog=if p.format=="publisher-vpl-json"{json_catalog(&bytes,&p,&manifest.book_order)?}else{tsv_catalog(&bytes,&p)?};
            verify_catalog(&catalog,&p,&manifest.book_order)?;
            let info=Edition{id:p.id.clone(),title:p.title.clone(),sha256:p.sha256.clone(),populated_verses:p.nonblank,
                blank_slots:p.blanks.len(),redistribution_status:"US edition. See publisher attribution.".into()};
            let pack=Pack{catalog,info,blanks:p.blanks.clone()};
            editions.push(Admitted{meta:p,pack});
        }
        Ok(Self{editions,catalog_sha256:MANIFEST_SHA.into()})
    }
    pub fn catalog_sha256(&self)->&str{&self.catalog_sha256}
    pub fn editions(&self)->impl Iterator<Item=&ReviewedEdition>{self.editions.iter().map(|p|&p.meta)}
    fn pack(&self,id:&str)->Result<&Pack,PrivateReadError>{
        self.editions.iter().find(|p|p.meta.id==id).map(|p|&p.pack).ok_or(PrivateReadError::EditionNotAdmitted)
    }
    /// Native Chapter/Verse contract: explicit source blank is null, absent slot
    /// is not invented. Same canonical coordinate validation as existing reader.
    pub fn chapter(&self,edition:&str,book:&str,chapter:u16)->Result<Chapter,PrivateReadError>{
        let pack=self.pack(edition)?;
        if book.trim()!=book||book.contains("  ")||!book.bytes().all(|b|b.is_ascii_alphanumeric()||b==b' '){return Err(PrivateReadError::InvalidReference);}
        let address=Passage::new(book,chapter,1,edition).map_err(|_|PrivateReadError::InvalidReference)?;
        let mut row=pack.catalog.lookup(&address).ok_or(PrivateReadError::MissingChapter)?;
        let mut verses=Vec::new();
        while row.address.book==book&&row.address.chapter==chapter{
            verses.push(Verse{verse:row.address.verse,text:Some(row.text.clone())});
            let Some(next)=pack.catalog.next(&row.address)else{break;};row=next;
        }
        for (b,c,v) in &pack.blanks{if b==book&&*c==chapter{verses.push(Verse{verse:*v,text:None});}}
        verses.sort_unstable_by_key(|v|v.verse);
        Ok(Chapter{api:API.into(),edition:edition.into(),book:book.into(),chapter,pack_sha256:pack.info.sha256.clone(),verses})
    }
    /// Source-coordinate comparison, not a claim that editions share versification.
    /// Union of actual numbered slots, with explicit absent vs publisher blank.
    pub fn compare(&self,editions:&[&str],book:&str,chapter:u16)->Result<Comparison,PrivateReadError>{
        if !(2..=5).contains(&editions.len())||editions.iter().collect::<BTreeSet<_>>().len()!=editions.len(){return Err(PrivateReadError::InvalidReference);}
        let mut inputs=Vec::new();let mut union=BTreeSet::new();
        for id in editions{
            let row=self.chapter(id,book,chapter)?;
            let values=row.verses.into_iter().map(|v|{union.insert(v.verse);(v.verse,v.text)}).collect::<BTreeMap<_,_>>();
            inputs.push((row.edition,row.pack_sha256,values));
        }
        let rows=union.into_iter().map(|verse|CompareRow{verse,cells:inputs.iter().map(|(id,_,values)|match values.get(&verse){
            Some(Some(t))=>CompareCell::Text{edition:id.clone(),text:t.clone()},
            Some(None)=>CompareCell::ExplicitBlank{edition:id.clone()},
            None=>CompareCell::Absent{edition:id.clone()},
        }).collect()}).collect();
        Ok(Comparison{schema:"bibledesk.private-source-coordinate-comparison.v1",catalog_sha256:self.catalog_sha256.clone(),book:book.into(),chapter,
            editions:inputs.iter().map(|(id,_,_)|id.clone()).collect(),pack_sha256:inputs.iter().map(|(_,hash,_)|hash.clone()).collect(),
            coordinate_notice:"Same source-numbered coordinate only; differing versification is not remapped or treated as semantic equivalence.",rows})
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn exact_manifest_cannot_self_authorize(){
        assert_eq!(verified_manifest(MANIFEST).ok().unwrap().editions.len(),5);
        let altered=String::from_utf8_lossy(MANIFEST).replace("windows-us-public-domain-1.0.0","public");
        assert!(verified_manifest(altered.as_bytes()).is_err());
    }
    #[test]
    fn missing_or_same_size_tampered_pack_is_refused(){
        let root=std::env::temp_dir().join(format!("bibledesk-private-pack-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        let root=root.canonicalize().unwrap();
        let m=verified_manifest(MANIFEST).unwrap();let p=&m.editions[0];
        assert!(read_exact(&root,p).is_err());
        let file=root.join(&p.file);
        let fake=vec![0u8;p.bytes];std::fs::write(&file,&fake).unwrap();
        assert!(read_exact(&root,p).is_err());
        assert!(PrivateEditionReader::open(&root).is_err());
        std::fs::remove_file(file).unwrap();std::fs::remove_dir(root).unwrap();
    }
    #[test]
    #[ignore="requires five exact privately reviewed publisher source packs; no default corpus"]
    fn actual_six_edition_chapters_and_missing_blank_comparison(){
        let dir=std::env::var_os("BIBLEDESK_PRIVATE_EDITIONS_QA").expect("trusted exact private review fixture path");
        let reader=PrivateEditionReader::open(Path::new(&dir)).unwrap();
        assert_eq!(reader.catalog_sha256(),MANIFEST_SHA);
        let manifest=verified_manifest(MANIFEST).unwrap();
        for meta in reader.editions(){
            let mut chapters=0;let mut nonblank=0;let mut blanks=0;
            for book in &manifest.book_order{
                let mut ch=1;
                while let Ok(found)=reader.chapter(&meta.id,book,ch){
                    assert_eq!(found.pack_sha256,meta.sha256);
                    for verse in found.verses{
                        if let Some(text)=verse.text{
                            let row=reader.pack(&meta.id).unwrap().catalog.lookup(&Passage::new(book,ch,verse.verse,&meta.id).unwrap()).unwrap();
                            assert!(row.text==text);nonblank+=1;
                        }else{assert!(meta.blanks.contains(&(book.clone(),ch,verse.verse)));blanks+=1;}
                    }
                    chapters+=1;ch+=1;
                }
            }
            assert_eq!((chapters,nonblank,blanks),(meta.chapters,meta.nonblank,meta.blanks.len()));
            println!("{}: {} chapters, {} nonblank, {} explicit blanks; {} source slots",meta.id,chapters,nonblank,blanks,nonblank+blanks);
        }
        for id in ["KJV","ESV","NKJV","NIV","NASB","NLT","KJV2006","asv","UNKNOWN"]{
            assert!(matches!(reader.chapter(id,"Genesis",1),Err(PrivateReadError::EditionNotAdmitted)));
        }
        assert!(matches!(reader.chapter("WEB","genesis",1),Err(PrivateReadError::MissingChapter)));
        assert!(matches!(reader.compare(&["WEB","WEB"],"Genesis",1),Err(PrivateReadError::InvalidReference)));
        let compare=reader.compare(&IDS,"Acts",8).unwrap();
        let row=compare.rows.iter().find(|r|r.verse==37).unwrap();
        assert!(matches!(&row.cells[0],CompareCell::ExplicitBlank{edition} if edition=="ASV"));
        assert!(matches!(&row.cells[1],CompareCell::ExplicitBlank{edition} if edition=="WEB"));
        assert!(matches!(&row.cells[3],CompareCell::Text{edition,text} if edition=="YLT"&&!text.is_empty()));
        assert!(matches!(&row.cells[2],CompareCell::Absent{edition} if edition=="DBY"));
        assert!(matches!(&row.cells[4],CompareCell::ExplicitBlank{edition} if edition=="BSB"));
        let compare=reader.compare(&["WEB","YLT"],"Romans",14).unwrap();
        let row=compare.rows.iter().find(|r|r.verse==25).unwrap();
        assert!(matches!(&row.cells[0],CompareCell::Text{edition,text} if edition=="WEB"&&!text.is_empty()));
        assert!(matches!(&row.cells[1],CompareCell::Absent{edition} if edition=="YLT"));
        let row=reader.compare(&["WEB","YLT"],"Romans",16).unwrap().rows.into_iter().find(|r|r.verse==25).unwrap();
        assert!(matches!(&row.cells[0],CompareCell::ExplicitBlank{edition} if edition=="WEB"));
        assert!(matches!(&row.cells[1],CompareCell::Text{edition,text} if edition=="YLT"&&!text.is_empty()));
        println!("Actual source-coordinate comparisons verified: Acts 8:37 and Romans 14:25/16:25; no text printed or remapped");
    }
}

#[cfg(feature="private-edition-http")]
mod packs;
