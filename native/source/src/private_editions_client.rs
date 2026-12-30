//! Read-only private edition native client. No account token, URL entry, fallback,
//! external bind, persistence, download or interpretation. Local authority only.
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest,Sha256};
use std::{io::{Read,Write},net::{Ipv4Addr,SocketAddr,TcpStream},time::{Duration,Instant}};
use zeroize::Zeroizing;
const PREFIX:&str="/internal/v1/private-editions";
const MANIFEST:&[u8]=include_bytes!("../private-us-editions-manifest.json");
pub const CATALOG_SHA:&str="dae15207dc662027cf262889f3d32f6c840010cfad4adc2fce6e78b97b1c0f04";
const IDS:[&str;5]=["ASV","WEB","DBY","YLT","BSB"];
const MAX_BODY:usize=2*1024*1024;const MAX_HEAD:usize=8192;
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub enum Problem{Invalid,Unavailable,Unverified}
type Result<T>=std::result::Result<T,Problem>;
fn hex(v:&str)->bool{v.len()==64&&v.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn token(v:&str)->bool{hex(v)&&v.bytes().any(|b|b!=v.as_bytes()[0])}
pub struct EditionBoot{port:u16,capability:Zeroizing<String>,artifact:String}
impl EditionBoot{
    /// Exact trusted one-shot separate read capability, never account credentials.
    pub fn read_private_pipe(input:impl Read)->Result<Self>{
        let mut raw=Zeroizing::new(Vec::new());input.take(139).read_to_end(&mut raw).map_err(|_|Problem::Unavailable)?;
        if raw.len()!=138||&raw[..8]!=b"BDEDIT1\0"{return Err(Problem::Unverified);}
        let capability=Zeroizing::new(std::str::from_utf8(&raw[10..74]).map_err(|_|Problem::Unverified)?.to_owned());
        let artifact=std::str::from_utf8(&raw[74..]).map_err(|_|Problem::Unverified)?.to_owned();
        let port=u16::from_be_bytes([raw[8],raw[9]]);
        if port==0||!token(&capability)||!hex(&artifact){return Err(Problem::Unverified);}
        Ok(Self{port,capability,artifact})
    }
}
#[derive(Clone,Deserialize,PartialEq)]
#[serde(deny_unknown_fields)] pub struct Manifest{schema:u8,scope:String,public_distribution:bool,book_order:Vec<String>,editions:Vec<Value>}
#[derive(Clone)] pub struct EditionView{pub id:String,pub title:String,pub pack_sha256:String,pub publisher_edition:String,pub rights_context:String,pub attribution:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)] struct Health{api:String,schema:String,profile:String,catalog_sha256:String,artifact_sha256:String,ready:bool,public_distribution:bool,compare_enabled:bool,sync_routes:bool,hosted_issuer:bool}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)] struct Catalog{api:String,schema:String,profile:String,catalog_sha256:String,public_distribution:bool,editions:Vec<Value>}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
pub struct Chapter{pub api:String,pub edition:String,pub book:String,pub chapter:u16,pub pack_sha256:String,pub verses:Vec<Verse>}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
pub struct Verse{pub verse:u16,#[serde(deserialize_with="required_text")] pub text:Option<String>}
fn required_text<'de,D:serde::Deserializer<'de>>(d:D)->std::result::Result<Option<String>,D::Error>{Option::<String>::deserialize(d)}
#[derive(Deserialize)] #[serde(tag="state",rename_all="snake_case",deny_unknown_fields)]
pub enum Cell{Text{edition:String,text:String},ExplicitBlank{edition:String},Absent{edition:String}}
impl Cell{fn edition(&self)->&str{match self{Self::Text{edition,..}|Self::ExplicitBlank{edition}|Self::Absent{edition}=>edition}}}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct CompareRow{pub verse:u16,pub cells:Vec<Cell>}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct Comparison{pub schema:String,pub catalog_sha256:String,pub book:String,pub chapter:u16,pub editions:Vec<String>,pub pack_sha256:Vec<String>,pub coordinate_notice:String,pub rows:Vec<CompareRow>}
pub struct EditionClient{boot:EditionBoot,manifest:Manifest}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct OptionalListing{schema:String,public_distribution:bool,optional:bool,assets:Vec<OptionalEntry>}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct OptionalEntry{id:String,kind:String,filename:String,sha256:String,bytes:usize,source_url:String,source_revision:String,rights_url:String,attribution:String,rights_note:String,download_path:String}
#[derive(Clone)] pub struct WebOptionalView{pub bytes:usize,pub attribution:String,pub rights_context:String}

fn parse_manifest()->Result<Manifest>{
    if format!("{:x}",Sha256::digest(MANIFEST))!=CATALOG_SHA{return Err(Problem::Unverified);}
    let m:Manifest=serde_json::from_slice(MANIFEST).map_err(|_|Problem::Unverified)?;
    if m.schema!=1||m.scope!="windows-us-public-domain-1.0.0"||!m.public_distribution||m.book_order.len()!=66||m.editions.len()!=5{return Err(Problem::Unverified);}
    for (i,e) in m.editions.iter().enumerate(){if e["id"].as_str()!=Some(IDS[i])||!e["sha256"].as_str().is_some_and(hex){return Err(Problem::Unverified);}}
    Ok(m)
}
fn remaining(end:Instant)->Result<Duration>{let v=end.saturating_duration_since(Instant::now());if v.is_zero(){Err(Problem::Unavailable)}else{Ok(v.min(Duration::from_secs(2)))}}
fn response(raw:&[u8])->Result<&[u8]>{response_typed(raw,"application/json",MAX_BODY,None)}
fn response_typed<'a>(raw:&'a [u8],mime:&str,max_body:usize,disposition:Option<&str>)->Result<&'a [u8]>{
    let split=raw.windows(4).position(|v|v==b"\r\n\r\n").ok_or(Problem::Unverified)?;
    if split>MAX_HEAD{return Err(Problem::Unverified);}
    let head=std::str::from_utf8(&raw[..split]).map_err(|_|Problem::Unverified)?;
    let mut lines=head.split("\r\n");
    if lines.next()!=Some("HTTP/1.1 200 OK"){return Err(Problem::Unavailable);}
    let mut size=None;let mut content=false;let mut cache=false;let mut attachment=None;let mut count=0;
    for line in lines{
        count+=1;if count>32{return Err(Problem::Unverified);}
        let (name,value)=line.split_once(':').ok_or(Problem::Unverified)?;
        let value=value.trim();
        if name.eq_ignore_ascii_case("content-length"){
            if size.is_some()||value.is_empty()||!value.bytes().all(|b|b.is_ascii_digit()){return Err(Problem::Unverified);}
            size=Some(value.parse::<usize>().map_err(|_|Problem::Unverified)?);
        }else if name.eq_ignore_ascii_case("content-type"){
            if content||value!=mime{return Err(Problem::Unverified);}content=true;
        }else if name.eq_ignore_ascii_case("cache-control"){
            if cache||value!="private, no-store, max-age=0"{return Err(Problem::Unverified);}cache=true;
        }else if name.eq_ignore_ascii_case("content-disposition"){if attachment.replace(value).is_some(){return Err(Problem::Unverified);}}else if name.eq_ignore_ascii_case("transfer-encoding")||name.eq_ignore_ascii_case("location"){return Err(Problem::Unverified);}
    }
    let body=&raw[split+4..];
    if !cache||!content||size!=Some(body.len())||body.len()>max_body||attachment!=disposition{return Err(Problem::Unverified);}
    Ok(body)
}
impl EditionClient{
    fn fetch<T:serde::de::DeserializeOwned>(&self,path:&str)->Result<T>{
        let raw=self.fetch_wire(path,MAX_BODY,Duration::from_secs(4))?;
        serde_json::from_slice(response(&raw)?).map_err(|_|Problem::Unverified)
    }
    fn fetch_wire(&self,path:&str,max_body:usize,total:Duration)->Result<Zeroizing<Vec<u8>>>{

        let address=SocketAddr::from((Ipv4Addr::LOCALHOST,self.boot.port));
        let end=Instant::now()+total;
        let mut stream=TcpStream::connect_timeout(&address,remaining(end)?).map_err(|_|Problem::Unavailable)?;
        let request=Zeroizing::new(format!("GET {PREFIX}/{path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",&*self.boot.capability));
        let mut req=request.as_bytes();while !req.is_empty(){stream.set_write_timeout(Some(remaining(end)?)).map_err(|_|Problem::Unavailable)?;let n=stream.write(req).map_err(|_|Problem::Unavailable)?;if n==0{return Err(Problem::Unavailable);}req=&req[n..];}
        let mut raw=Zeroizing::new(Vec::new());let mut chunk=[0u8;8192];
        loop{stream.set_read_timeout(Some(remaining(end)?)).map_err(|_|Problem::Unavailable)?;let n=stream.read(&mut chunk).map_err(|_|Problem::Unavailable)?;if n==0{break;}if raw.len()+n>MAX_HEAD+4+max_body{return Err(Problem::Unverified);}raw.extend_from_slice(&chunk[..n]);}
        Ok(raw)
    }
    pub fn connect(boot:EditionBoot)->Result<Self>{
        let client=Self{boot,manifest:parse_manifest()?};
        let h:Health=client.fetch("health")?;
        if h.api!="v1"||h.schema!="bibledesk.private-edition-review.v1"||h.profile!=client.manifest.scope||h.catalog_sha256!=CATALOG_SHA||h.artifact_sha256!=client.boot.artifact||!h.ready||h.public_distribution||!h.compare_enabled||h.sync_routes||h.hosted_issuer{return Err(Problem::Unverified);}
        let c:Catalog=client.fetch("catalog")?;
        if c.api!="v1"||c.schema!=h.schema||c.profile!=h.profile||c.catalog_sha256!=CATALOG_SHA||c.public_distribution||c.editions!=client.manifest.editions{return Err(Problem::Unverified);}
        Ok(client)
    }
    pub fn editions(&self)->Vec<EditionView>{self.manifest.editions.iter().map(|e|EditionView{id:e["id"].as_str().unwrap_or("").into(),title:e["title"].as_str().unwrap_or("").into(),pack_sha256:e["sha256"].as_str().unwrap_or("").into(),publisher_edition:e["source"]["publisher_edition"].as_str().unwrap_or("").into(),rights_context:e["source"]["rights_context"].as_str().unwrap_or("").into(),attribution:e["source"]["attribution"].as_str().unwrap_or("").into()}).collect()}
    fn meta(&self,id:&str)->Result<&Value>{self.manifest.editions.iter().find(|e|e["id"]==id).ok_or(Problem::Invalid)}
    fn reference(&self,book:&str,ch:u16)->Result<String>{
        if ch==0||!self.manifest.book_order.iter().any(|b|b==book){return Err(Problem::Invalid);}
        Ok(format!("{}/{}",book.replace(' ',"%20"),ch))
    }
    fn blank(&self,id:&str,book:&str,ch:u16,v:u16)->bool{
        self.meta(id).ok().and_then(|e|e["blanks"].as_array()).is_some_and(|a|a.iter().any(|x|x[0]==book&&x[1].as_u64()==Some(ch.into())&&x[2].as_u64()==Some(v.into())))
    }
    fn all_blanks(&self,id:&str,book:&str,ch:u16)->Vec<u16>{
        self.meta(id).ok().and_then(|e|e["blanks"].as_array()).into_iter().flatten().filter_map(|x|(x[0]==book&&x[1].as_u64()==Some(ch.into())).then(||x[2].as_u64().and_then(|v|u16::try_from(v).ok())).flatten()).collect()
    }
    fn optional_web_entry(&self)->Result<Option<OptionalEntry>>{
        let listing:OptionalListing=self.fetch("packs")?;
        if listing.schema!="bibledesk.private-optional-packs.v1"||listing.public_distribution||!listing.optional||listing.assets.len()>8||
            listing.assets.iter().map(|v|&v.id).collect::<std::collections::BTreeSet<_>>().len()!=listing.assets.len(){return Err(Problem::Unverified);}
        let Some(e)=listing.assets.into_iter().find(|v|v.id=="WEB")else{return Ok(None);};
        let p=self.meta("WEB")?;let source=&p["source"];
        if e.kind!="translation"||e.filename!="web.json"||p["file"]!=e.filename||p["sha256"]!=e.sha256||p["bytes"].as_u64()!=Some(e.bytes as u64)||e.bytes==0||e.bytes>16*1024*1024||
            source["source_url"]!=e.source_url||source["snapshot_date"]!=e.source_revision||source["rights_url"]!=e.rights_url||source["attribution"]!=e.attribution||source["rights_context"]!=e.rights_note||
            e.download_path!=format!("{PREFIX}/packs/{}",e.sha256){return Err(Problem::Unverified);}
        Ok(Some(e))
    }
    /// Explicit metadata check; never downloads a pack or exposes held entries.
    pub fn optional_web(&self)->Result<Option<WebOptionalView>>{
        Ok(self.optional_web_entry()?.map(|e|WebOptionalView{bytes:e.bytes,attribution:e.attribution,rights_context:e.rights_note}))
    }
    /// Explicit reviewed WEB download only. Recheck manifest at action time,
    /// fixed path from pinned digest; independently verify bytes before storage.
    pub fn download_web(&self,journal:&std::path::Path)->Result<crate::private_editions::cache::InstallResult>{
        let e=self.optional_web_entry()?.ok_or(Problem::Unavailable)?;
        let raw=self.fetch_wire(&format!("packs/{}",e.sha256),e.bytes,Duration::from_secs(20))?;
        let body=response_typed(&raw,"application/octet-stream",e.bytes,Some("attachment; filename=\"web.json\""))?;
        if body.len()!=e.bytes||format!("{:x}",Sha256::digest(body))!=e.sha256{return Err(Problem::Unverified);}
        crate::private_editions::cache::install_web_bytes(body,journal).map_err(|_|Problem::Unavailable)
    }
    pub fn chapter(&self,id:&str,book:&str,ch:u16)->Result<Chapter>{
        let meta=self.meta(id)?;let path=self.reference(book,ch)?;let r:Chapter=self.fetch(&format!("chapters/{id}/{path}"))?;
        if r.api!="v1"||r.edition!=id||r.book!=book||r.chapter!=ch||meta["sha256"]!=r.pack_sha256||r.verses.is_empty()||r.verses.len()>512{return Err(Problem::Unverified);}
        let mut prev=0;for v in &r.verses{if v.verse<=prev||v.text.as_ref().is_some_and(|s|s.is_empty()||s.len()>16*1024)||v.text.is_none()!=self.blank(id,book,ch,v.verse){return Err(Problem::Unverified);}prev=v.verse;}
        if self.all_blanks(id,book,ch).iter().any(|n|!r.verses.iter().any(|v|v.verse==*n&&v.text.is_none())){return Err(Problem::Unverified);}
        Ok(r)
    }
    pub fn compare(&self,ids:&[String],book:&str,ch:u16)->Result<Comparison>{
        if !(2..=5).contains(&ids.len())||ids.iter().collect::<std::collections::BTreeSet<_>>().len()!=ids.len(){return Err(Problem::Invalid);}
        let hashes=ids.iter().map(|id|self.meta(id).and_then(|e|e["sha256"].as_str().map(str::to_owned).ok_or(Problem::Unverified))).collect::<Result<Vec<_>>>()?;
        let path=self.reference(book,ch)?;let r:Comparison=self.fetch(&format!("compare/{}/{path}",ids.join(",")))?;
        if r.schema!="bibledesk.private-source-coordinate-comparison.v1"||r.catalog_sha256!=CATALOG_SHA||r.book!=book||r.chapter!=ch||r.editions!=ids||r.pack_sha256!=hashes||r.coordinate_notice!="Same source-numbered coordinate only; differing versification is not remapped or treated as semantic equivalence."||r.rows.is_empty()||r.rows.len()>512{return Err(Problem::Unverified);}
        let mut prev=0;for row in &r.rows{if row.verse<=prev||row.cells.len()!=ids.len()||row.cells.iter().all(|c|matches!(c,Cell::Absent{..})){return Err(Problem::Unverified);}prev=row.verse;for (i,c) in row.cells.iter().enumerate(){if c.edition()!=ids[i]||matches!(c,Cell::ExplicitBlank{..})!=self.blank(&ids[i],book,ch,row.verse)||matches!(c,Cell::Text{text,..} if text.is_empty()||text.len()>16*1024){return Err(Problem::Unverified);}}}
        for (i,id) in ids.iter().enumerate(){if self.all_blanks(id,book,ch).iter().any(|n|!r.rows.iter().any(|row|row.verse==*n&&matches!(row.cells[i],Cell::ExplicitBlank{..}))){return Err(Problem::Unverified);}}
        Ok(r)
    }
}
#[cfg(test)] mod tests{
    use super::*;
    #[test] fn strict_boot_and_http_response(){
        let mut b=Vec::from(&b"BDEDIT1\0"[..]);b.extend_from_slice(&1234u16.to_be_bytes());b.extend_from_slice("0123456789abcdef".repeat(4).as_bytes());b.extend_from_slice("a".repeat(64).as_bytes());
        assert!(EditionBoot::read_private_pipe(b.as_slice()).is_ok());b.push(0);assert!(EditionBoot::read_private_pipe(b.as_slice()).is_err());
        let good=b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Type: application/json\r\nCache-Control: private, no-store, max-age=0\r\n\r\n{}";assert_eq!(response(good).unwrap(),b"{}");
        assert!(serde_json::from_str::<Verse>(r#"{"verse":37}"#).is_err());
        assert!(serde_json::from_str::<Verse>(r#"{"verse":37,"text":null}"#).unwrap().text.is_none());
        assert!(response(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\nContent-Type: application/json\r\nCache-Control: private, no-store, max-age=0\r\n\r\n{}").is_err());
    }
}

/// Optional both-capability frame. The two private services have distinct
/// credentials and are never interchangeable or persisted.
#[cfg(feature="private-desktop-host")]
pub fn read_combined_pipe(input:impl Read)->Result<(crate::sync::SupervisorBoot,EditionBoot)>{
    let mut raw=Zeroizing::new(Vec::new());input.take(384).read_to_end(&mut raw).map_err(|_|Problem::Unavailable)?;
    if raw.len()<10+108+138||raw.len()>383||&raw[..8]!=b"BDBOTH1\0"{return Err(Problem::Unverified);}
    let len=u16::from_be_bytes([raw[8],raw[9]]) as usize;
    if !(108..=235).contains(&len)||raw.len()!=10+len+138{return Err(Problem::Unverified);}
    let account=crate::sync::SupervisorBoot::read_private_pipe(&raw[10..10+len]).map_err(|_|Problem::Unverified)?;
    let editions=EditionBoot::read_private_pipe(&raw[10+len..])?;
    Ok((account,editions))
}
