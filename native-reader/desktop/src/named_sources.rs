//! Exact pinned local human/source-authored projections. No profile, network, inference or public export.
use bibledesk_native_reader::{catalog::Catalog,Passage};
use sha2::{Digest,Sha256};
use std::{collections::{HashMap,HashSet},io::Read,sync::OnceLock};
pub(crate) const TIPNR_SHA:&str="558D744B56274CDAB5F6F003E9BBCE2ACA3BF3E763AC40A081B2E04711EAABFA";
pub(crate) const EASTON_SHA:&str="82E3F39340DF84E0C61BA90701BD4728C5C208AE51D7565BAF7B15662E40D488";
const EASTON_PLAIN_SHA:&str="F6EA2E7A57889294BDF9EA7DA6177148B918C8EB2ADF31BD8B202140426B4765";
const TIPNR_HEADER:&str="header_line\tsubrecord_line\treference_ordinal\tentity_kind\tentity_source_id\toccurrence_source_tag\traw_source_reference";
const TIPNR_BOOKS:&str="Gen Exo Lev Num Deu Jos Jdg Rut 1Sa 2Sa 1Ki 2Ki 1Ch 2Ch Ezr Neh Est Job Psa Pro Ecc Sng Isa Jer Lam Ezk Dan Hos Jol Amo Oba Jon Mic Nam Hab Zep Hag Zec Mal Mat Mrk Luk Jhn Act Rom 1Co 2Co Gal Eph Php Col 1Th 2Th 1Ti 2Ti Tit Phm Heb Jas 1Pe 2Pe 1Jn 2Jn 3Jn Jud Rev";
const EASTON_BOOKS:&str="Gen Exod Lev Num Deut Josh Judg Ruth 1Sam 2Sam 1Kgs 2Kgs 1Chr 2Chr Ezra Neh Esth Job Ps Prov Eccl Song Isa Jer Lam Ezek Dan Hos Joel Amos Obad Jonah Mic Nah Hab Zeph Hag Zech Mal Matt Mark Luke John Acts Rom 1Cor 2Cor Gal Eph Phil Col 1Thess 2Thess 1Tim 2Tim Titus Phlm Heb Jas 1Pet 2Pet 1John 2John 3John Jude Rev";
const CANON:[&str;66]=["Genesis","Exodus","Leviticus","Numbers","Deuteronomy","Joshua","Judges","Ruth","1 Samuel","2 Samuel","1 Kings","2 Kings","1 Chronicles","2 Chronicles","Ezra","Nehemiah","Esther","Job","Psalms","Proverbs","Ecclesiastes","Song of Solomon","Isaiah","Jeremiah","Lamentations","Ezekiel","Daniel","Hosea","Joel","Amos","Obadiah","Jonah","Micah","Nahum","Habakkuk","Zephaniah","Haggai","Zechariah","Malachi","Matthew","Mark","Luke","John","Acts","Romans","1 Corinthians","2 Corinthians","Galatians","Ephesians","Philippians","Colossians","1 Thessalonians","2 Thessalonians","1 Timothy","2 Timothy","Titus","Philemon","Hebrews","James","1 Peter","2 Peter","1 John","2 John","3 John","Jude","Revelation"];
#[cfg(tipnr_source)] const TIPNR:&[u8]=include_bytes!("../tipnr-person-place.tsv");
#[cfg(not(tipnr_source))] const TIPNR:&[u8]=b"";
#[cfg(easton_source)] const EASTON:&[u8]=include_bytes!("../easton-explicit-entries.jsonl.gz");
#[cfg(not(easton_source))] const EASTON:&[u8]=b"";
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)] pub(crate) enum NamedKind{Person,Place}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,PartialOrd,Ord)] struct Coordinate{book:usize,chapter:u16,verse:Option<u16>}
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub(crate) struct Reference{first:Coordinate,last:Coordinate}
#[derive(Clone,Debug,PartialEq,Eq)] pub(crate) enum Reading{Available(Passage,Passage),Missing,Unsupported}
fn positive(s:&str,max:u32)->Option<u32>{if s.starts_with('0')||s.is_empty()||!s.bytes().all(|x|x.is_ascii_digit()){return None;}s.parse::<u32>().ok().filter(|n|*n>0&&*n<=max)}
fn coordinate(s:&str,books:&str,allow_chapter:bool,allow_suffix:bool)->Option<Coordinate>{
 let mut p=s.split('.');let code=p.next()?;let book=books.split_whitespace().position(|x|x==code)?;
 let chapter=positive(p.next()?,150)? as u16;
 let verse=match p.next(){Some(s)=>{let bare=if allow_suffix&&s.as_bytes().last().is_some_and(|x|matches!(*x,b'a'..=b'e')){&s[..s.len()-1]}else{s};Some(positive(bare,176)? as u16)},None if allow_chapter=>None,_=>return None};
 if p.next().is_some(){return None;}Some(Coordinate{book,chapter,verse})
}
fn tipnr_ref(s:&str)->Option<Reference>{let c=coordinate(s,TIPNR_BOOKS,false,true)?;Some(Reference{first:c,last:c})}
fn easton_ref(s:&str)->Option<Reference>{let s=s.strip_prefix("Bible:")?;let(a,b)=s.split_once('-').unwrap_or((s,s));let first=coordinate(a,EASTON_BOOKS,true,false)?;let last=coordinate(b,EASTON_BOOKS,true,false)?;(first<=last).then_some(Reference{first,last})}
impl Reference{
 fn endpoints(self)->impl Iterator<Item=Coordinate>{[self.first, self.last].into_iter().filter(|x|x.verse.is_some())}
 pub(crate) fn reading(self,catalog:&Catalog,edition:&str)->Reading{
  let (Some(first),Some(last))=(self.first.verse,self.last.verse)else{return Reading::Unsupported};
  // No inferred chapter expansion or cross-chapter/book mapping. Same-chapter
  // range only if every numerical verse exists, as in the existing crossref gate.
  if (self.first.book,self.first.chapter)!=(self.last.book,self.last.chapter){return Reading::Unsupported;}
  for v in first..=last{let Ok(p)=Passage::new(CANON[self.first.book],self.first.chapter,v,edition)else{return Reading::Unsupported};if catalog.lookup(&p).is_none(){return Reading::Missing;}}
  match(Passage::new(CANON[self.first.book],self.first.chapter,first,edition),Passage::new(CANON[self.last.book],self.last.chapter,last,edition)){(Ok(a),Ok(b))=>Reading::Available(a,b),_=>Reading::Unsupported}
 }
}
fn point(p:&Passage)->Option<Coordinate>{let book=CANON.iter().position(|x|*x==p.book)?;Some(Coordinate{book,chapter:p.chapter,verse:Some(p.verse)})}
fn text(s:&str,max:usize)->bool{!s.is_empty()&&s.len()<=max&&!s.chars().any(|c|c.is_control())}
fn named_field(s:&str)->bool{text(s,120)&&s==s.trim()&&!s.bytes().any(|b|matches!(b,b'?'|b'['|b']'))}
fn named_identity(entity:&str,tag:&str)->bool{
 if !named_field(entity)||!named_field(tag){return false;}
 let Some((root,key))=entity.split_once('=') else{return false;};
 let Some((name,address))=root.split_once('@') else{return false;};
 let coordinate=address.split_once('-').map_or(address,|(c,_)|c);
 let key=key.as_bytes();
 !name.is_empty()&&named_field(name)&&tipnr_ref(coordinate).is_some()&&key.len()>=5&&matches!(key[0],b'H'|b'G')&&key[1..5].iter().all(u8::is_ascii_digit)&&key[5..].iter().all(u8::is_ascii_alphabetic)&&tag.rsplit('|').next()==Some(root)
}
fn id(s:&str)->bool{text(s,120)&&s.bytes().all(|x|x.is_ascii_alphanumeric()||matches!(x,b'-'|b'_'|b'.'))}
fn sha(data:&[u8])->String{format!("{:X}",Sha256::digest(data))}
#[derive(Clone,Debug)] pub(crate) struct NamedRow{pub(crate) header:u32,pub(crate) line:u32,pub(crate) ordinal:u32,pub(crate) kind:NamedKind,pub(crate) entity:String,pub(crate) tag:String,pub(crate) raw:String,pub(crate) reference:Reference}
pub(crate) struct NamedIndex{rows:Vec<NamedRow>,by_point:HashMap<Coordinate,Vec<usize>>,by_entity:HashMap<(NamedKind,String),Vec<usize>>}
impl NamedIndex{
 fn parse(data:&[u8],expected:usize)->Option<Self>{
  if data.len()>3*1024*1024||!data.ends_with(b"\n")||!data.is_ascii(){return None;}
  let mut lines=std::str::from_utf8(data).ok()?.lines();if lines.next()?!=TIPNR_HEADER||data.contains(&b'\r'){return None;}
  let mut result=Self{rows:Vec::new(),by_point:HashMap::new(),by_entity:HashMap::new()};let mut locators=HashSet::new();let mut identity=HashMap::new();let mut previous=None;
  for line in lines{if result.rows.len()>=expected||line.len()>512{return None;}let f:Vec<_>=line.split('\t').collect();if f.len()!=7{return None;}
   let(header,line,ordinal)=(positive(f[0],100000)?,positive(f[1],100000)?,positive(f[2],10000)?);let locator=(header,line,ordinal);
   if line<=header||!locators.insert(locator)||previous.is_some_and(|p|p>=locator){return None;}previous=Some(locator);
   let kind=match f[3]{"person"=>NamedKind::Person,"place"=>NamedKind::Place,_=>return None};if !named_identity(f[4],f[5]){return None;}
   if identity.insert((kind,f[4]),header).is_some_and(|h|h!=header){return None;}
   let reference=tipnr_ref(f[6])?;let n=result.rows.len();result.by_point.entry(reference.first).or_default().push(n);result.by_entity.entry((kind,f[4].into())).or_default().push(n);
   result.rows.push(NamedRow{header,line,ordinal,kind,entity:f[4].into(),tag:f[5].into(),raw:f[6].into(),reference});
  }(result.rows.len()==expected).then_some(result)
 }
 pub(crate) fn by_verse(&self,p:&Passage,kind:NamedKind)->Option<Vec<&NamedRow>>{let key=point(p)?;Some(self.by_point.get(&key).into_iter().flatten().map(|&n|&self.rows[n]).filter(|r|r.kind==kind).collect())}
 pub(crate) fn by_entity(&self,k:NamedKind,id:&str)->Option<Vec<&NamedRow>>{Some(self.by_entity.get(&(k,id.into()))?.iter().map(|&n|&self.rows[n]).collect())}
}
#[derive(Clone,Debug)] pub(crate) struct Citation{pub(crate) id:String,pub(crate) passage:String,pub(crate) raw:String,pub(crate) labels:Vec<Reference>}
#[derive(Clone,Debug)] pub(crate) struct DictionaryEntry{pub(crate) term:String,pub(crate) definition:String,pub(crate) headword:String,pub(crate) historical_text:String,pub(crate) citations:Vec<Citation>}
pub(crate) struct DictionaryIndex{entries:Vec<DictionaryEntry>,by_entry:HashMap<String,usize>,by_point:HashMap<Coordinate,Vec<(usize,usize,usize)>>}
type WireEntry=(String,String,String,String,Vec<(String,String,String)>);
impl DictionaryIndex{
 fn parse(data:&[u8],expected:usize,expected_refs:usize)->Option<Self>{
  if data.len()>5*1024*1024||!data.ends_with(b"\n")||data.contains(&b'\r'){return None;}let data=std::str::from_utf8(data).ok()?;
  let mut result=Self{entries:Vec::new(),by_entry:HashMap::new(),by_point:HashMap::new()};let mut ids=HashSet::new();let mut refs=0;
  for line in data.lines(){if result.entries.len()>=expected||line.len()>100*1024{return None;}let (term,definition,headword,historical_text,citations):WireEntry=serde_json::from_str(line).ok()?;
   if !id(&term)||!id(&definition)||!ids.insert(term.clone())||!ids.insert(definition.clone())||!text(&headword,200)||!text(&historical_text,64*1024)||citations.is_empty()||citations.len()>256{return None;}
   let mut parsed=Vec::new();let n=result.entries.len();
   for (i,(id_value,passage,raw)) in citations.into_iter().enumerate(){if !id(&id_value)||!ids.insert(id_value.clone())||!text(&passage,512)||!text(&raw,512){return None;}
    let labels:Vec<_>=raw.split(' ').map(easton_ref).collect::<Option<Vec<_>>>()?;if labels.is_empty()||labels.len()>16{return None;}
    // Index only explicit endpoints; never expand ranges or chapter-only citations.
    for(j,r)in labels.iter().enumerate(){let mut seen=HashSet::new();for p in r.endpoints(){if seen.insert(p){result.by_point.entry(p).or_default().push((n,i,j));}}}
    refs+=1;if refs>expected_refs{return None;}parsed.push(Citation{id:id_value,passage,raw,labels});
   }
   result.by_entry.insert(format!("{term}/{definition}"),n);result.entries.push(DictionaryEntry{term,definition,headword,historical_text,citations:parsed});
  }(result.entries.len()==expected&&refs==expected_refs).then_some(result)
 }
 pub(crate) fn by_verse(&self,p:&Passage)->Option<Vec<(&DictionaryEntry,&Citation,usize)>>{let key=point(p)?;Some(self.by_point.get(&key).into_iter().flatten().map(|&(n,i,j)|(&self.entries[n],&self.entries[n].citations[i],j)).collect())}
 pub(crate) fn entry(&self,key:&str)->Option<&DictionaryEntry>{self.by_entry.get(key).map(|&n|&self.entries[n])}
}
fn decode(data:&[u8],size:usize)->Option<Vec<u8>>{if data.len()>2*1024*1024||size>5*1024*1024{return None;}
 // Single-member buffered decoder; reject any trailing data/member after checksum.
 let mut reader=flate2::bufread::GzDecoder::new(data);let mut out=Vec::new();reader.by_ref().take(size as u64+1).read_to_end(&mut out).ok()?;
 if out.len()!=size||!reader.into_inner().is_empty(){return None;}Some(out)
}
fn load_tipnr(data:&[u8])->Option<NamedIndex>{if data.len()!=2270639||sha(data)!=TIPNR_SHA{return None;}NamedIndex::parse(data,32211)}
pub(crate) fn tipnr()->Option<&'static NamedIndex>{static INDEX:OnceLock<Option<NamedIndex>>=OnceLock::new();INDEX.get_or_init(||load_tipnr(TIPNR)).as_ref()}
fn load_easton(data:&[u8])->Option<DictionaryIndex>{if data.len()!=1319095||sha(data)!=EASTON_SHA{return None;}let data=decode(data,3687075)?;if sha(&data)!=EASTON_PLAIN_SHA{return None;}DictionaryIndex::parse(&data,3866,23622)}
pub(crate) fn easton()->Option<&'static DictionaryIndex>{static INDEX:OnceLock<Option<DictionaryIndex>>=OnceLock::new();INDEX.get_or_init(||load_easton(EASTON)).as_ref()}
#[cfg(test)] mod tests{
 use super::*;
 #[test] fn named_literal_distinct_suffix_and_identity(){let data=format!("{TIPNR_HEADER}\n91\t93\t1\tperson\tAaron@Exo.4.14=H0175A\tAaron@Exo.4.14\tExo.7.10a\n91\t93\t2\tperson\tAaron@Exo.4.14=H0175A\tAaron@Exo.4.14\tExo.7.10b\n136\t138\t1\tperson\tAbel@Gen.4.2=H1893A\tAbel@Gen.4.2\tGen.4.2a\n13399\t13400\t1\tplace\tAbel@1Sa.6.18=H0059A\tstone|Abel@1Sa.6.18\t1Sa.6.18\n");let ix=NamedIndex::parse(data.as_bytes(),4).unwrap();let rows=ix.by_entity(NamedKind::Person,"Aaron@Exo.4.14=H0175A").unwrap();assert_eq!(rows.len(),2);assert_ne!(rows[0].raw,rows[1].raw);assert_eq!(rows[0].reference,rows[1].reference);assert!(ix.by_entity(NamedKind::Place,"Abel@Gen.4.2=H1893A").is_none());assert!(NamedIndex::parse(data.replace("\t2\tperson","\t1\tperson").as_bytes(),4).is_none());}
 #[test] fn dictionary_explicit_only_range_chapter_and_duplicates(){let data=b"[\"t\",\"d\",\"Name\",\"Historical text\",[[\"r1\",\"Gen. 4:1-16\",\"Bible:Gen.4.1-Gen.4.16\"],[\"r2\",\"Gen. 4\",\"Bible:Gen.4\"],[\"r3\",\"Gen. 4:1\",\"Bible:Gen.4.1\"]]]\n";let ix=DictionaryIndex::parse(data,1,3).unwrap();let p=Passage::new("Genesis",4,1,"ASV").unwrap();assert_eq!(ix.by_verse(&p).unwrap().len(),2);let middle=Passage::new("Genesis",4,8,"ASV").unwrap();assert!(ix.by_verse(&middle).unwrap().is_empty());assert!(easton_ref("Bible:Gen.4.16-Gen.4.1").is_none());assert!(easton_ref("Bible:1Macc.1.1").is_none());assert!(DictionaryIndex::parse(data,1,2).is_none());assert!(decode(b"bad",1).is_none());}
 #[test] fn missing_and_wrong_pack_rejected_before_decode(){assert!(load_tipnr(b"").is_none());assert!(load_easton(b"").is_none());assert!(load_tipnr(&vec![0;2270639]).is_none());assert!(load_easton(&vec![0;1319095]).is_none());}
 #[test] fn malformed_named_fields_and_bounds_rejected(){
  let row="91\t93\t1\tperson\tAaron@Exo.4.14=H0175A\tAaron@Exo.4.14\tExo.4.14";
  for bad in [row.replace("91\t93","91\t90"),row.replace("91\t93\t1","91\t93\t0"),row.replace("person","group"),row.replace("\tAaron@Exo.4.14\t","\tDifferent@Exo.4.14\t"),row.replace("H0175A","H17"),row.replace("Exo.4.14=","Exo.0.14="),row.replace("\tExo.4.14","\t"),format!("{row}{}","x".repeat(600))]{let data=format!("{TIPNR_HEADER}\n{bad}\n");assert!(NamedIndex::parse(data.as_bytes(),1).is_none(),"bad row admitted");}
  let mut utf8=format!("{TIPNR_HEADER}\n{row}\n").into_bytes();utf8[10]=0xff;assert!(NamedIndex::parse(&utf8,1).is_none());assert!(NamedIndex::parse(&vec![b'a';3*1024*1024+1],1).is_none());
 }
 #[test] fn malformed_dictionary_and_gzip_member_rejected(){
  use std::io::Write;let valid=b"[\"t\",\"d\",\"Name\",\"Historical\",[[\"r\",\"Gen 1:1\",\"Bible:Gen.1.1\"]]]\n";assert!(DictionaryIndex::parse(valid,1,1).is_some());
  let mut bad=valid.to_vec();bad[1]=0xff;assert!(DictionaryIndex::parse(&bad,1,1).is_none());assert!(DictionaryIndex::parse(&vec![b'a';5*1024*1024+1],1,1).is_none());assert!(DictionaryIndex::parse(b"[\"t\",\"d\",\"Name\",\"\",[]]\n",1,0).is_none());
  let mut enc=flate2::write::GzEncoder::new(Vec::new(),flate2::Compression::fast());enc.write_all(valid).unwrap();let gz=enc.finish().unwrap();assert_eq!(decode(&gz,valid.len()).unwrap(),valid);assert!(decode(&gz,valid.len()-1).is_none());let mut trailing=gz.clone();trailing.push(0);assert!(decode(&trailing,valid.len()).is_none());let mut two=gz.clone();two.extend_from_slice(&gz);assert!(decode(&two,valid.len()).is_none());assert!(decode(&gz[..gz.len()-1],valid.len()).is_none());
 }
 #[test] fn exact_pack_golden_requires_both(){
  let ix=tipnr().expect("exact pinned TIPNR required, absence is not a test pass");let r=ix.by_entity(NamedKind::Person,"Aaron@Exo.4.14=H0175A").unwrap();assert_eq!((r[0].header,r[0].line,r[0].ordinal,r[0].raw.as_str()),(91,93,1,"Exo.4.14"));assert!(r.iter().any(|x|x.raw=="Exo.7.10a"));assert!(r.iter().any(|x|x.raw=="Exo.7.10b"));
  for id in ["Abdi@1Ch.6.44=H5660A","Abdi@2Ch.29.12=H5660B","Abdi@Ezr.10.26=H5660C"]{assert!(!ix.by_entity(NamedKind::Person,id).unwrap().is_empty());}
  assert!(ix.by_entity(NamedKind::Person,"Abel@1Sa.6.18=H0059A").is_none());assert!(ix.by_entity(NamedKind::Place,"Abel@Gen.4.2=H1893A").is_none());let place=ix.by_entity(NamedKind::Place,"Abel@1Sa.6.18=H0059A").unwrap();assert_eq!(place[0].tag,"stone|Abel@1Sa.6.18");
  let ix=easton().expect("exact pinned Easton required, absence is not a test pass");for(key,count)in [("a-p1.11/a-p1.12",23),("a-p27.2/a-p27.3",9),("g-p231.4/g-p231.5",13),("j-p265.3/j-p265.4",38)]{assert_eq!(ix.entry(key).unwrap().citations.len(),count);}let r=ix.entry("a-p1.11/a-p1.12").unwrap();assert_eq!(r.headword,"Aaron");assert!(r.citations.iter().any(|x|x.id=="a-p2.3"&&x.raw=="Bible:Exod.4.14"));
 }
}
