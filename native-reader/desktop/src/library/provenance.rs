//! Optional local publisher/source declaration for one exact imported edition.
//! A user-supplied digest is integrity, not a publisher signature or legal approval.
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::io;

pub(super) const MAX_MANIFEST_BYTES:usize=8192;
pub(super) const MAX_ATTACHMENTS:usize=32;

#[derive(Clone,Serialize)]
struct Registration { manifest_json:String, manifest_sha256:String }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema:u8,
    edition_id:String,
    catalog_sha256:String,
    publisher:String,
    edition_title:String,
    version:String,
    snapshot_date:String,
    source_url:String,
    citation_url:String,
    declared_license:String,
    license_scope:String,
    #[serde(default)] source_archive_sha256:Option<String>,
    #[serde(default)] source_member_sha256:Option<String>,
}

fn invalid(message:&'static str)->io::Error{
    io::Error::new(io::ErrorKind::InvalidData,message)
}
fn sha(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())}
fn digest(raw:&str)->String{format!("{:X}",Sha256::digest(raw.as_bytes()))}
fn field(s:&str,max:usize)->bool{
    !s.is_empty()&&s.trim()==s&&s.len()<=max&&!s.chars().any(|c|
        c.is_control()||matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'|'\u{feff}'))
}
// Plain citations only: no path execution, URL dereferencing, IP literals, userinfo,
// ports, encoded characters, backslashes, or ambiguous/non-public-looking authority.
fn url(s:&str)->bool{
    if s.len()>512||!s.is_ascii(){return false;}
    let Some(rest)=s.strip_prefix("https://") else{return false;};
    let host=rest.split(['/', '?', '#']).next().unwrap_or("");
    if !host.contains('.')||host.len()>253||host.ends_with('.') {return false;}
    let lower=host.to_ascii_lowercase();
    if [".local",".localhost",".internal",".lan",".onion"].iter().any(|suffix|lower.ends_with(suffix)){return false;}
    if !host.split('.').all(|label|!label.is_empty()&&label.len()<=63
        &&label.as_bytes()[0].is_ascii_alphanumeric()
        &&label.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric)
        &&label.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')){return false;}
    let tld=host.rsplit('.').next().unwrap_or("");
    if tld.len()<2||!tld.bytes().all(|b|b.is_ascii_alphabetic()){return false;}
    rest[host.len()..].bytes().all(|b|b.is_ascii_alphanumeric()||b"-._~/?#&=+;,!$'()*:".contains(&b))
}
fn day(s:&str)->bool{
    let b=s.as_bytes();
    if b.len()!=10||b[4]!=b'-'||b[7]!=b'-'||!b.iter().enumerate().all(|(i,v)|matches!(i,4|7)||v.is_ascii_digit()){return false;}
    let Ok(y)=s[..4].parse::<u16>() else{return false;};
    let Ok(m)=s[5..7].parse::<u8>() else{return false;};
    let Ok(d)=s[8..].parse::<u8>() else{return false;};
    let max=match m{1|3|5|7|8|10|12=>31,4|6|9|11=>30,2 if y%4==0&&(y%100!=0||y%400==0)=>29,2=>28,_=>0};
    y!=0&&(1..=max).contains(&d)
}
fn validated(raw:&str,pin:&str,id:&str,catalog_sha:&str)->io::Result<Manifest>{
    if raw.is_empty()||raw.len()>MAX_MANIFEST_BYTES||!sha(pin)||!digest(raw).eq_ignore_ascii_case(pin){
        return Err(invalid("Manifest size or exact supplied SHA-256 does not match."));
    }
    let m:Manifest=serde_json::from_str(raw).map_err(|_|invalid("Manifest schema invalid or contains unknown fields."))?;
    if m.schema!=1||m.edition_id!=id||matches!(id,"ASV"|"WEB"|"demo")
        ||bibledesk_native_reader::Passage::new("Genesis",1,1,id).is_err()
        ||!sha(catalog_sha)||!sha(&m.catalog_sha256)||!m.catalog_sha256.eq_ignore_ascii_case(catalog_sha){
        return Err(invalid("Manifest edition ID or exact loaded TSV SHA-256 does not match."));
    }
    if !field(&m.publisher,120)||!field(&m.edition_title,200)||!field(&m.version,160)||!day(&m.snapshot_date)
        ||!url(&m.source_url)||!url(&m.citation_url)||!field(&m.declared_license,512)||!field(&m.license_scope,1024){
        return Err(invalid("Manifest metadata or HTTPS citation format invalid."));
    }
    match (&m.source_archive_sha256,&m.source_member_sha256){
        (None,None)=>{},(Some(a),Some(b)) if sha(a)&&sha(b)=>{},_=>return Err(invalid("Declared source archive/member SHA-256 must be a valid pair."))
    }
    Ok(m)
}
pub(super) fn attachment(raw:&str,pin:&str,id:&str,catalog_sha:&str)->io::Result<serde_json::Value>{
    validated(raw,pin,id,catalog_sha)?;
    Ok(serde_json::to_value(Registration{manifest_json:raw.into(),manifest_sha256:digest(raw)})?)
}
// Persisted envelope is not trusted. Do not make reading depend on a corrupt optional
// declaration. Validate before display and return an error instead of rendering its claims.
pub(super) fn details(value:&serde_json::Value,id:&str,catalog_sha:&str)->io::Result<Vec<String>>{
    let obj=value.as_object().filter(|o|o.len()==2).ok_or_else(||invalid("Attached declaration envelope invalid."))?;
    let raw=obj.get("manifest_json").and_then(|v|v.as_str()).ok_or_else(||invalid("Attached declaration missing."))?;
    let pin=obj.get("manifest_sha256").and_then(|v|v.as_str()).ok_or_else(||invalid("Attached declaration digest missing."))?;
    let m=validated(raw,pin,id,catalog_sha)?;
    let mut lines=vec![
        "Local declaration: supplied manifest digest and exact loaded TSV bytes matched. Publisher/source claims are not independently authenticated by BibleDesk.".into(),
        format!("Declared publisher: {}",m.publisher),
        format!("Declared edition: {}",m.edition_title),
        format!("Declared version: {} ({})",m.version,m.snapshot_date),
        format!("Source citation: {}",m.source_url),
        format!("Rights citation: {}",m.citation_url),
        format!("Declared license: {}",m.declared_license),
        format!("Declared scope: {}",m.license_scope),
        format!("Attached manifest SHA-256: {}",digest(raw)),
        "Private local metadata only. Redistribution not authorized.".into(),
    ];
    if let (Some(a),Some(b))=(m.source_archive_sha256,m.source_member_sha256){
        lines.push(format!("Declared source archive SHA-256: {a}"));
        lines.push(format!("Declared source member SHA-256: {b}"));
    }
    Ok(lines)
}
