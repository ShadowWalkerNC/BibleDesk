//! Signed release metadata and staging verification. No network in this module.
use serde::Deserialize;
use sha2::{Digest,Sha256};
use std::{cmp::Ordering,fs,io::{self,Read},path::Path};
pub const APP_ID:&str="8F4C2E71-3A5D-4B90-9E21-7C6D5A1B0F42";
pub const MAX_MANIFEST:u64=65536;
pub const MAX_ARTIFACT:u64=512*1024*1024;
fn bad(s:&str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,s)}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub struct Version {base:[u32;3], beta:Option<u32>}
impl Version {
 pub fn parse(s:&str)->io::Result<Self>{
  let (base,beta)=match s.split_once("-beta."){Some((a,b))=>(a,Some(number(b)?)),None=>(s,None)};
  let v:Vec<u32>=base.split('.').map(number).collect::<io::Result<_>>()?;
  if v.len()!=3 || beta==Some(0){return Err(bad("Unsupported version"));}
  Ok(Self{base:[v[0],v[1],v[2]],beta})
 }
}
fn number(s:&str)->io::Result<u32>{if s.is_empty() || (s.len()>1 && s.starts_with('0')) || !s.bytes().all(|b|b.is_ascii_digit()){return Err(bad("Invalid version"));}s.parse().map_err(|_|bad("Invalid version"))}
impl Ord for Version{
 fn cmp(&self,o:&Self)->Ordering{self.base.cmp(&o.base).then_with(||match(self.beta,o.beta){(None,None)=>Ordering::Equal,(None,_)=>Ordering::Greater,(_,None)=>Ordering::Less,(Some(a),Some(b))=>a.cmp(&b)})}
}
impl PartialOrd for Version{fn partial_cmp(&self,o:&Self)->Option<Ordering>{Some(self.cmp(o))}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Channel {Stable,Beta}
impl Channel {pub fn label(self)->&'static str{match self{Self::Stable=>"stable",Self::Beta=>"beta"}}}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope{manifest:String,signature:String}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release{
 pub schema:u8,pub installer_protocol:u8,pub app_id:String,pub channel:String,pub version:String,
 pub platform:String,pub notes:String,pub artifact_url:String,pub bytes:u64,pub sha256:String,
 pub installed_exe_sha256:String,pub installed_exe_bytes:u64,
}
pub fn hex(s:&str,n:usize)->io::Result<Vec<u8>>{
 if s.len()!=n*2 || !s.bytes().all(|b|b.is_ascii_hexdigit()){return Err(bad("Invalid hex field"));}
 (0..n).map(|i|u8::from_str_radix(&s[i*2..i*2+2],16).map_err(|_|bad("Invalid hex"))).collect()
}
pub fn https(url:&str)->bool{
 url.len()<2048 && url.starts_with("https://") && !url.chars().any(|c|c.is_whitespace()||c.is_control())
 && { let authority=url[8..].split('/').next().unwrap_or(""); !authority.is_empty() && !authority.contains(['@','\\','?','#']) }
}
pub(crate) fn verified_manifest(bytes:&[u8],key:&[u8;32])->io::Result<String>{
 if bytes.is_empty()||bytes.len() as u64>MAX_MANIFEST{return Err(bad("Manifest size limit"));}
 let env:Envelope=serde_json::from_slice(bytes)?;
 let signature=hex(&env.signature,64)?;
 ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519,key)
  .verify(env.manifest.as_bytes(),&signature).map_err(|_|bad("Manifest signature invalid"))?;
 Ok(env.manifest)
}
pub fn verified_release(bytes:&[u8],key:&[u8;32],channel:Channel,current:&str)->io::Result<Option<Release>>{
 let r:Release=serde_json::from_str(&verified_manifest(bytes,key)?)?;
 let version=Version::parse(&r.version)?; let old=Version::parse(current)?;
 if r.schema!=1||r.installer_protocol!=1||r.app_id!=APP_ID||r.channel!=channel.label()||r.platform!="windows-x64"
   ||(channel==Channel::Stable && version.beta.is_some())||!https(&r.artifact_url)
   ||r.notes.trim().is_empty()||r.notes.len()>10000||r.notes.chars().any(|c|c.is_control()&&!matches!(c,'\n'|'\r'|'\t'))
   ||r.bytes==0||r.bytes>MAX_ARTIFACT||r.installed_exe_bytes==0||r.installed_exe_bytes>MAX_ARTIFACT {return Err(bad("Invalid release fields"));}
 hex(&r.sha256,32)?;hex(&r.installed_exe_sha256,32)?;
 Ok((version>old).then_some(r))
}
pub fn sha_file(path:&Path,max:u64)->io::Result<(u64,String)> {
 let md=fs::symlink_metadata(path)?;
 if !md.is_file()||md.file_type().is_symlink(){return Err(bad("Not an ordinary file"));}
 #[cfg(windows)] {use std::os::windows::fs::MetadataExt;if md.file_attributes()&0x400!=0{return Err(bad("Reparse point"));}}
 if md.len()>max {return Err(bad("File too large"));}
 let mut file=fs::File::open(path)?.take(max+1);let mut hash=Sha256::new();let mut len=0;let mut buf=[0u8;32768];
 loop{let n=file.read(&mut buf)?;if n==0{break;}len+=n as u64;if len>max{return Err(bad("File too large"));}hash.update(&buf[..n]);}
 Ok((len,format!("{:x}",hash.finalize())))
}
pub fn verify_artifact(path:&Path,release:&Release)->io::Result<()>{
 let (len,sha)=sha_file(path,release.bytes)?;
 if len!=release.bytes||!sha.eq_ignore_ascii_case(&release.sha256){return Err(bad("Installer size or signature-bound digest mismatch"));}
 Ok(())
}
pub const COMMON_MANIFEST_SCHEMA: &str = "bibledesk.common-release-manifest.v1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommonManifestBinding {
    pub schema: String,
    pub app_id: String,
    pub public_release: bool,
    pub promoted: bool,
    pub signed_installer_sha256: String,
    pub final_desktop_exe_sha256: String,
    pub rollback_artifact_ref: String,
}

/// Validates a `bibledesk.common-release-manifest.v1` JSON payload fail-closed.
/// Refuses unpromoted, unsigned, wrong-schema, wrong-app_id, or incomplete manifests.
pub fn verify_common_manifest_compatibility(bytes: &[u8]) -> io::Result<CommonManifestBinding> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_MANIFEST {
        return Err(bad("Common manifest size limit"));
    }
    let v: serde_json::Value = serde_json::from_slice(bytes)?;
    let schema = v
        .get("schema")
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("Missing common manifest schema"))?;
    if schema != COMMON_MANIFEST_SCHEMA {
        return Err(bad("Unsupported common manifest schema"));
    }
    let app_id = v
        .get("app_id")
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("Missing common manifest app_id"))?;
    if app_id != APP_ID {
        return Err(bad("Common manifest app_id mismatch"));
    }
    let public_release = v
        .get("public_release")
        .and_then(|x| x.as_bool())
        .ok_or_else(|| bad("Missing public_release flag"))?;
    let promoted = v
        .get("promoted")
        .and_then(|x| x.as_bool())
        .ok_or_else(|| bad("Missing promoted flag"))?;
    if !public_release || !promoted {
        return Err(bad("Common manifest is not promoted for public release"));
    }
    let signed_installer_sha256 = v
        .get("signed_installer_sha256")
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("Unsigned common manifest: missing signed_installer_sha256"))?;
    hex(signed_installer_sha256, 32)?;
    let integrated = v.get("integrated_final_artifacts");
    let final_desktop_exe_sha256 = integrated
        .and_then(|m| m.get("final_desktop_exe_sha256"))
        .or_else(|| v.get("final_desktop_exe_sha256"))
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("Missing final_desktop_exe_sha256"))?;
    hex(final_desktop_exe_sha256, 32)?;
    let rollback_artifact_ref = integrated
        .and_then(|m| m.get("rollback_artifact_ref"))
        .or_else(|| v.get("rollback_artifact_ref"))
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .ok_or_else(|| bad("Missing rollback_artifact_ref"))?;
    Ok(CommonManifestBinding {
        schema: schema.to_owned(),
        app_id: app_id.to_owned(),
        public_release,
        promoted,
        signed_installer_sha256: signed_installer_sha256.to_ascii_lowercase(),
        final_desktop_exe_sha256: final_desktop_exe_sha256.to_ascii_lowercase(),
        rollback_artifact_ref: rollback_artifact_ref.to_owned(),
    })
}
#[cfg(test)] mod tests{
 use super::*;use ring::signature::{Ed25519KeyPair,KeyPair};
 fn envelope(channel:&str,version:&str,artifact:&[u8])->(Vec<u8>,[u8;32]){
  // Fixed fictional seed for tests only. Never used in production configuration.
  let key=Ed25519KeyPair::from_seed_unchecked(&[42;32]).unwrap();
  let body=serde_json::json!({"schema":1,"installer_protocol":1,"app_id":APP_ID,"channel":channel,"version":version,"platform":"windows-x64","notes":"Fictional update fixture","artifact_url":"https://example.invalid/fixture.exe","bytes":artifact.len(),"sha256":format!("{:x}",Sha256::digest(artifact)),"installed_exe_sha256":format!("{:x}",Sha256::digest(artifact)),"installed_exe_bytes":artifact.len()}).to_string();
  let sig=key.sign(body.as_bytes());let signature=sig.as_ref().iter().map(|b|format!("{:02x}",b)).collect::<String>();
  (serde_json::to_vec(&serde_json::json!({"manifest":body,"signature":signature})).unwrap(),key.public_key().as_ref().try_into().unwrap())
 }
 #[test] fn signature_release_channel_and_version(){
  let (m,k)=envelope("beta","1.0.0-beta.28",b"fictional");
  assert!(verified_release(&m,&k,Channel::Beta,"1.0.0-beta.27").unwrap().is_some());
  assert!(verified_release(&m,&k,Channel::Beta,"1.0.0").unwrap().is_none());
  assert!(verified_release(&m,&k,Channel::Stable,"1.0.0-beta.27").is_err());
  assert!(verified_release(&m,&[0;32],Channel::Beta,"1.0.0-beta.27").is_err());
  let (m,k)=envelope("stable","1.0.0",b"fictional");assert!(verified_release(&m,&k,Channel::Stable,"1.0.0-beta.27").unwrap().is_some());
  let (m,k)=envelope("stable","1.0.0-beta.99",b"fictional");assert!(verified_release(&m,&k,Channel::Stable,"1.0.0-beta.27").is_err());
 }
 #[test] fn artifact_tamper_rejected_without_touching_profile(){
  let d=std::env::temp_dir().join(format!("bd-updater-fixture-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));fs::create_dir(&d).unwrap();
  let profile=d.join("fake-note");let artifact=d.join("stage-fixture.exe");
  fs::write(&profile,b"untouched").unwrap();fs::write(&artifact,b"fictional").unwrap();
  let (m,k)=envelope("beta","1.0.0-beta.28",b"fictional");let r=verified_release(&m,&k,Channel::Beta,"1.0.0-beta.27").unwrap().unwrap();
  verify_artifact(&artifact,&r).unwrap();fs::write(&artifact,b"tampering").unwrap();assert!(verify_artifact(&artifact,&r).is_err());assert_eq!(fs::read(profile).unwrap(),b"untouched");
 }
 #[test] fn malformed_versions_and_urls_fail(){
 for v in ["1.0","01.0.0","1.0.0-beta.0","1.0.0-rc.1","1.0.0-beta.x"]{assert!(Version::parse(v).is_err());}
 assert!(Version::parse("1.0.0-beta.10").unwrap()>Version::parse("1.0.0-beta.9").unwrap());
 for u in ["http://example.invalid","https://","https://a@b/","https://a\\b/","https://a b/"]{assert!(!https(u));}
 }
}