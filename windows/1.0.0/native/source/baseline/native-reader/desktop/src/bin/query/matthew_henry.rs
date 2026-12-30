//! Private exact historical commentary locator metadata; no HTML, prose or network.
use bibledesk_native_reader::Passage;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::{collections::HashMap,sync::OnceLock};
const PACK_SHA:&str="801AC69DB2C223CA6E2036BA38DD1221C0659C16667F44A8EE9F731E4A3EC76B";
const MANIFEST_SHA:&str="5C3EC517BDC3E176948E684E085A09E140143920A5A3CC185BC77D2E73E01D8E";
const HEADER:&str="volume\tmember\tanchor\tbook\tchapter\tverse\tpart\tsection_anchor\tasv_same_number_available\tweb_same_number_available";
const BOOKS:[&str;66]=["Genesis","Exodus","Leviticus","Numbers","Deuteronomy","Joshua","Judges","Ruth","1 Samuel","2 Samuel","1 Kings","2 Kings","1 Chronicles","2 Chronicles","Ezra","Nehemiah","Esther","Job","Psalms","Proverbs","Ecclesiastes","Song of Solomon","Isaiah","Jeremiah","Lamentations","Ezekiel","Daniel","Hosea","Joel","Amos","Obadiah","Jonah","Micah","Nahum","Habakkuk","Zephaniah","Haggai","Zechariah","Malachi","Matthew","Mark","Luke","John","Acts","Romans","1 Corinthians","2 Corinthians","Galatians","Ephesians","Philippians","Colossians","1 Thessalonians","2 Thessalonians","1 Timothy","2 Timothy","Titus","Philemon","Hebrews","James","1 Peter","2 Peter","1 John","2 John","3 John","Jude","Revelation"];
const PREFIXES:&str="Ge Ex Le Nu De Jos Jud Ru 1Sa 2Sa 1Ki 2Ki 1Ch 2Ch Ezr Ne Es Job Ps Pr Ec So Isa Jer La Eze Da Ho Joe Am Ob Jon Mic Na Hab Zep Hag Zec Mal Mt Mr Lu Joh Ac Ro 1Co 2Co Ga Eph Php Col 1Th 2Th 1Ti 2Ti Tit Phm Heb Jas 1Pe 2Pe 1Jo 2Jo 3Jo Jude Re";
const ARCHIVE_SHA:[&str;6]=[
 "244195EB5BE93BFA70512C1D49B4B9CE19CB9A75C1885B8E4A8832B74C65D09F","F3866E98F304BFB727EF58F267C75E76264CF24C928D9A1206BF18C6B9F32F81","B618D178987E5F4E81B8B8477F4DF929AFA5DC9AA6EEC1969A5B3AAD3621758D","0E0F1873BE64DDA63FE4CE42C00A40450E167B5450767775482C4A5B7331B6A9","BEC70EACDDE4F5532FB65618734C12198890148C82C797B19C675D2A0E2D772B","FCC11507E8A0F74B6F39954B4F288C8DE817380CEFF01CBF9822CC53205CA902"];
#[cfg(mhc_locator_source)] const PACK:&[u8]=include_bytes!("../../../mhc-verse-anchors.tsv");
#[cfg(not(mhc_locator_source))] const PACK:&[u8]=b"";
#[cfg(mhc_locator_source)] const MANIFEST:&[u8]=include_bytes!("../../../../MHC-LOCATOR-MANIFEST.json");
#[cfg(not(mhc_locator_source))] const MANIFEST:&[u8]=b"";
const LIMIT:usize=30977;
type Key=(usize,u16,u16);
#[derive(Debug)] pub(crate) struct Locator{pub(crate) volume:usize,pub(crate) member:String,pub(crate) anchor:String,pub(crate) section:Option<String>}
type Index=HashMap<Key,Locator>;
fn positive(s:&str,max:u16)->Option<u16>{if s.is_empty()||s.starts_with('0')||!s.bytes().all(|b|b.is_ascii_digit()){return None;}s.parse::<u16>().ok().filter(|n|*n>0&&*n<=max)}
fn volume(book:usize)->usize{match book {0..=4=>1,5..=16=>2,17..=21=>3,22..=38=>4,39..=42=>5,_=>6}}
fn parse(data:&[u8],expected:usize)->Option<Index>{
 if expected>LIMIT||data.len()>2*1024*1024||!data.ends_with(b"\n")||!data.is_ascii()||data.contains(&b'\r'){return None;}
 let mut lines=std::str::from_utf8(data).ok()?.lines();if lines.next()?!=HEADER{return None;}
 let mut out=Index::new();
 for line in lines{
  if out.len()>=expected||line.len()>160{return None;}
  let fields:Vec<_>=line.split('\t').collect();
  let [v,member,anchor,book,ch,vs,part,sec,asv,web]=fields.as_slice() else{return None;};
  let book=BOOKS.iter().position(|b|b==book)?;
  let(ch,vs)=(positive(ch,150)?,positive(vs,176)?);
  let vol=positive(v,6)? as usize;
  if vol!=volume(book)||*member!=format!("MHC{:02}{:03}.HTM",book+1,ch)||*anchor!=format!("{}{ch}_{vs}",PREFIXES.split_whitespace().nth(book)?)||!part.is_empty()||!matches!(*asv,"True"|"False")||!matches!(*web,"True"|"False"){return None;}
  let section=if sec.is_empty(){None}else{positive(sec.strip_prefix("Sec")?,999)?;Some((*sec).to_string())};
  if out.insert((book,ch,vs),Locator{volume:vol,member:(*member).to_string(),anchor:(*anchor).to_string(),section}).is_some(){return None;}
 }
 (out.len()==expected).then_some(out)
}
fn sha(data:&[u8])->String{format!("{:X}",Sha256::digest(data))}
fn load(data:&[u8],manifest:&[u8])->Option<Index>{
 if data.len()!=1602508||manifest.len()>64*1024||sha(data)!=PACK_SHA||sha(manifest)!=MANIFEST_SHA{return None;}
 parse(data,LIMIT)
}
fn index()->Option<&'static Index>{static INDEX:OnceLock<Option<Index>>=OnceLock::new();INDEX.get_or_init(||load(PACK,MANIFEST)).as_ref()}
fn find<'a>(ix:&'a Index,p:&Passage)->Option<&'a Locator>{ix.get(&(BOOKS.iter().position(|&b|b==p.book)?,p.chapter,p.verse))}
/// A native-only presentation boundary over the same admitted index, with no profile or I/O.
#[derive(Debug)]
pub(crate) enum LocatorStatus<'a>{UnsupportedEdition,NotInstalled,NoRecord,Located(&'a Locator)}
#[allow(dead_code)] // The local CLI still emits its versioned metadata report.
pub(crate) fn locator_status(p:&Passage)->LocatorStatus<'static>{
    if !matches!(p.edition.as_str(),"ASV"|"WEB"){return LocatorStatus::UnsupportedEdition;}
    let Some(ix)=index()else{return LocatorStatus::NotInstalled;};
    find(ix,p).map_or(LocatorStatus::NoRecord,LocatorStatus::Located)
}
impl Locator{
    #[allow(dead_code)]
    pub(crate) fn citation_url(&self)->String{format!("https://www.ccel.org/h/henry/mhc2/{}#{}",self.member,self.anchor)}
}
fn source()->Value{json!({"namespace":"ccel_mhc_historical_locator","revision":"CCEL legacy six archives snapshot 2020-04-28","derived_sha256":PACK_SHA,"manifest_sha256":MANIFEST_SHA,"attribution":"Matthew Henry, original commentary (1706–1721); volume VI is posthumous work completed by other contributors. CCEL historical electronic archive.","source_url":"https://www.ccel.org/h/henry/mhc2/MHC00000.HTM","declared_license":"CCEL legacy index declares public-domain text/free distribution; electronic edition, territorial and republication review held.","license_url":"https://www.ccel.org/about/copyright.html","transformation":"Only admitted full-verse named anchors. Section ID only when uniquely and directly adjacent in the source anchor cluster; no inferred span.","versification":"Same-number source label only, not edition alignment.","redistribution_status":"not_granted_by_this_tool"})}
fn collection_from(ix:Option<&Index>,p:&Passage)->Value{
 let row=ix.and_then(|i|find(i,p));
 let records:Vec<_>=row.into_iter().map(|r|json!({
  "relation":"literal_historical_commentary_locator",
  "record":{"type":"historical_commentary_source_locator","volume":r.volume,"archive_sha256":ARCHIVE_SHA[r.volume-1],"member":r.member,"anchor":r.anchor,"direct_adjacent_unique_section_anchor":r.section,
   "source_url":r.citation_url(),
   "text_integrated":false,"commentary_span_inferred":false},
  "mapping":"equal_number_not_alignment","source_locator":format!("{}#{}",r.member,r.anchor),
  "target_availability":"not_applicable","target_reading":null
 })).collect();
 json!({"category":"commentary","availability":if ix.is_none(){"not_installed"}else if records.is_empty(){"no_record"}else{"available_local"},
  "source":if ix.is_some(){source()}else{Value::Null},"total_records":records.len(),"truncated":false,"records":records})
}
pub(super) fn collection(p:&Passage)->Value{collection_from(index(),p)}
#[cfg(test)]mod tests{
 use super::*;
 fn row()->String{format!("{HEADER}\n1\tMHC01001.HTM\tGe1_1\tGenesis\t1\t1\t\tSec1\tTrue\tTrue\n")}
 #[test]fn strict_locator_only_and_bounds(){
  let raw=row();let ix=parse(raw.as_bytes(),1).unwrap();let p=Passage::new("Genesis",1,1,"ASV").unwrap();
  let v=collection_from(Some(&ix),&p);
  assert_eq!(v["records"][0]["record"]["anchor"],"Ge1_1");assert_eq!(v["records"][0]["record"]["commentary_span_inferred"],false);
  assert_eq!(collection_from(None,&p)["availability"],"not_installed");
  let gap=Passage::new("Genesis",1,2,"ASV").unwrap();assert_eq!(collection_from(Some(&ix),&gap)["availability"],"no_record");
  for bad in [raw.replace("Ge1_1","Ge1_1a"),raw.replace("\t\tSec1","\ta\tSec1"),raw.replace("MHC01001.HTM","MHC01002.HTM"),raw.replace("Ge1_1","Ge2_1"),raw.replace("Sec1","Sec0"),raw.replace("\n1\t","\n6\t"),raw.replace("True\tTrue","True\tunknown"),format!("{raw}{}",raw.lines().nth(1).unwrap())+"\n"]{assert!(parse(bad.as_bytes(),1).is_none());}
  assert!(parse(raw.as_bytes(),LIMIT+1).is_none());assert!(parse(&vec![b'a';2*1024*1024+1],1).is_none());assert!(load(raw.as_bytes(),b"wrong").is_none());
 }
 #[test]#[cfg(mhc_locator_source)]fn exact_locator_pack_has_full_verse_and_held_gap(){
  let ix=index().expect("Exact metadata manifest and pack must pass runtime admission");assert_eq!(ix.len(),LIMIT);
  for (book,chapter,verse,member,anchor,vol) in [("Genesis",1,1,"MHC01001.HTM","Ge1_1",1),("Acts",1,1,"MHC44001.HTM","Ac1_1",6)]{
   let p=Passage::new(book,chapter,verse,"ASV").unwrap();let r=find(ix,&p).unwrap();assert_eq!((r.member.as_str(),r.anchor.as_str(),r.volume),(member,anchor,vol));assert_eq!(r.section.as_deref(),Some("Sec1"));
  }
  let gap=Passage::new("Genesis",26,1,"ASV").unwrap();assert_eq!(collection(&gap)["availability"],"no_record");
  assert!(load(PACK,b"wrong").is_none());let mut changed=PACK.to_vec();changed[0]^=1;assert!(load(&changed,MANIFEST).is_none());
 }
}
