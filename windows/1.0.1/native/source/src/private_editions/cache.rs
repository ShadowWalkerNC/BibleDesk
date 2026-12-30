//! Private explicit local WEB asset cache. The verified loader is reused,
//! not an endpoint, download, new edition, fallback, or public redistribution.
use super::{PrivateEditionReader,ReviewedEdition,Manifest,Admitted,verified_manifest,MANIFEST,MANIFEST_SHA,read_exact,json_catalog,tsv_catalog,verify_catalog,invalid};
use crate::{Edition,Pack};
use std::{fs::{self,OpenOptions},io::{self,Write},path::{Path,PathBuf},time::{SystemTime,UNIX_EPOCH}};
use bibledesk_native_reader::profile_lock::ProfileLock;
const WEB_FILE:&str="web.json";
const CACHE_DIR:&str="private-edition-cache";
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub enum InstallResult {Installed,AlreadyVerified}
fn web_manifest()->io::Result<(Manifest,usize)>{
    let m=verified_manifest(MANIFEST)?;let i=m.editions.iter().position(|e|e.id=="WEB"&&e.file==WEB_FILE).ok_or_else(invalid)?;
    Ok((m,i))
}
fn trusted_dir(path:&Path)->io::Result<PathBuf>{
    if !path.is_absolute(){return Err(invalid());}
    #[cfg(windows)]{
        use std::{os::windows::fs::MetadataExt,path::{Component,Prefix}};
        use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
        let drive=match path.components().next(){Some(Component::Prefix(p))=>match p.kind(){Prefix::Disk(d)|Prefix::VerbatimDisk(d)=>d,_=>return Err(invalid())},_=>return Err(invalid())};
        let root=[drive as u16,b':' as u16,b'\\' as u16,0];
        if unsafe{GetDriveTypeW(root.as_ptr())}!=3{return Err(invalid());}
        for ancestor in path.ancestors(){
            let m=fs::symlink_metadata(ancestor)?;
            if !m.is_dir()||m.file_type().is_symlink()||m.file_attributes()&0x400!=0{return Err(invalid());}
        }
    }
    #[cfg(not(windows))]
    for ancestor in path.ancestors(){let m=fs::symlink_metadata(ancestor)?;if !m.is_dir()||m.file_type().is_symlink(){return Err(invalid());}}
    let canonical=path.canonicalize()?;if !canonical.is_dir(){return Err(invalid());}Ok(canonical)
}
fn regular(path:&Path)->io::Result<()>{
    let m=fs::symlink_metadata(path)?;
    if !m.is_file()||m.file_type().is_symlink(){return Err(invalid());}
    #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{return Err(invalid());}}
    Ok(())
}
/// Only the already chosen private native profile's sibling cache.
/// No create when checking availability or reading offline.
pub fn cache_directory(journal:&Path,create:bool)->io::Result<PathBuf>{
    if journal.extension().and_then(|x|x.to_str())!=Some("state"){return Err(invalid());}
    let parent=trusted_dir(journal.parent().ok_or_else(invalid)?)?;
    let dir=parent.join(CACHE_DIR);
    match fs::symlink_metadata(&dir){
        Ok(_)=>{},
        Err(e) if e.kind()==io::ErrorKind::NotFound&&create=>fs::create_dir(&dir)?,
        Err(e)=>return Err(e),
    }
    let dir=trusted_dir(&dir)?;
    if dir.parent()!=Some(parent.as_path()){return Err(invalid());}
    Ok(dir)
}
fn check_bytes(p:&ReviewedEdition,bytes:&[u8],books:&[String])->io::Result<bibledesk_native_reader::catalog::Catalog>{
    // The exact source bytes' length and SHA are checked by read_exact first.
    let catalog=json_catalog(bytes,p,books)?;verify_catalog(&catalog,p,books)?;Ok(catalog)
}
/// Install only exact already-reviewed WEB publisher bytes explicitly selected
/// by the owner. Never copy a held edition or overwrite a different cache.
pub fn install_web(source:&Path,journal:&Path)->io::Result<InstallResult>{
    if source.file_name().and_then(|x|x.to_str())!=Some(WEB_FILE)||!source.is_absolute(){return Err(invalid());}
    let source_dir=trusted_dir(source.parent().ok_or_else(invalid)?)?;
    regular(source)?;
    let (m,i)=web_manifest()?;let p=&m.editions[i];
    let bytes=read_exact(&source_dir,p)?;
    install_web_bytes(&bytes,journal)
}
/// Same private cache admission for independently verified optional loopback
/// download. Even the trusted client cannot bypass exact pinned byte and
/// source-catalog validation; no external file write until all pass.
pub(crate) fn install_web_bytes(bytes:&[u8],journal:&Path)->io::Result<InstallResult>{
    let (m,i)=web_manifest()?;let p=&m.editions[i];
    if bytes.len()!=p.bytes||super::sha(bytes)!=p.sha256{return Err(invalid());}
    let _catalog=check_bytes(p,bytes,&m.book_order)?;
    let dir=cache_directory(journal,true)?;
    let _lock=ProfileLock::acquire(&dir.join("private-pack-cache.state"))?;
    let target=dir.join(WEB_FILE);
    match fs::symlink_metadata(&target){
        Ok(_)=>{regular(&target)?;let existing=read_exact(&dir,p)?;let _=check_bytes(p,&existing,&m.book_order)?;return Ok(InstallResult::AlreadyVerified);}
        Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
        Err(e)=>return Err(e),
    }
    let stamp=SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
    let temp=dir.join(format!(".reviewed-web-{}-{stamp}.tmp",std::process::id()));
    let mut file=OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let result=(||{
        file.write_all(bytes)?;file.sync_all()?;drop(file);
        // Atomic create-only publish; never rename over an existing target.
        // On unsupported local filesystem fail closed, no fallback overwrite.
        fs::hard_link(&temp,&target)?;
        regular(&target)?;
        let exact=read_exact(&dir,p)?;if exact.as_slice()!=bytes{return Err(invalid());}
        Ok(InstallResult::Installed)
    })();
    let cleanup=fs::remove_file(&temp);
    if result.is_ok(){cleanup?;} // Do not claim a clean install if staging remains.
    result
}
/// Explicit US verification of all five pinned local source files, without copying.
pub fn open_local_six(source:&Path)->io::Result<PrivateEditionReader>{
    let dir=trusted_dir(source)?;
    let manifest=verified_manifest(MANIFEST)?;
    for p in &manifest.editions{regular(&dir.join(&p.file))?;}
    PrivateEditionReader::open(&dir)
}
/// Explicit clean-desktop optional private registry: only installed exact approved
/// files are admitted. Missing optional editions are absent; a present altered
/// file holds the whole operation. WEB is the verified embedded starter bytes.
pub fn open_installed_reviewed(source:&Path,starter_bytes:&[u8])->io::Result<PrivateEditionReader>{
    let dir=trusted_dir(source)?;let manifest=verified_manifest(MANIFEST)?;
    let mut editions=Vec::new();
    for p in manifest.editions{
        let file=dir.join(&p.file);
        let installed=match fs::symlink_metadata(&file){
            Ok(_)=>{regular(&file)?;Some(read_exact(&dir,&p)?)}
            Err(e) if e.kind()==io::ErrorKind::NotFound=>None,
            Err(e)=>return Err(e)
        };
        let bytes=if p.id=="WEB"{
            if starter_bytes.len()!=p.bytes||super::sha(starter_bytes)!=p.sha256{return Err(invalid());}
            starter_bytes
        }else if let Some(ref bytes)=installed{bytes.as_slice()}else{continue};
        let catalog=if p.format=="publisher-vpl-json"{json_catalog(bytes,&p,&manifest.book_order)?}else{tsv_catalog(bytes,&p)?};
        verify_catalog(&catalog,&p,&manifest.book_order)?;
        let info=Edition{id:p.id.clone(),title:p.title.clone(),sha256:p.sha256.clone(),populated_verses:p.nonblank,blank_slots:p.blanks.len(),redistribution_status:"US edition. See publisher attribution.".into()};
        let pack=Pack{catalog,info,blanks:p.blanks.clone()};editions.push(Admitted{meta:p,pack});
    }
    if editions.len()<2{return Err(invalid());} // no optional edition actually installed
    Ok(PrivateEditionReader{editions,catalog_sha256:MANIFEST_SHA.into()})
}
/// Re-open exact cached WEB without account, HTTP or external source folder.
/// Unavailable/tampered cache is held; never silently repair, substitute or load held editions.
pub fn open_web(journal:&Path)->io::Result<PrivateEditionReader>{
    let dir=cache_directory(journal,false)?;
    let _lock=ProfileLock::acquire(&dir.join("private-pack-cache.state"))?;
    let (mut m,i)=web_manifest()?;
    let p=m.editions.remove(i);regular(&dir.join(WEB_FILE))?;
    let bytes=read_exact(&dir,&p)?;
    let catalog=check_bytes(&p,&bytes,&m.book_order)?;
    let info=Edition{id:p.id.clone(),title:p.title.clone(),sha256:p.sha256.clone(),populated_verses:p.nonblank,blank_slots:p.blanks.len(),redistribution_status:"Local WEB Classic cache".into()};
    let pack=Pack{catalog,info,blanks:p.blanks.clone()};
    Ok(PrivateEditionReader{editions:vec![Admitted{meta:p,pack}],catalog_sha256:MANIFEST_SHA.into()})
}
#[cfg(test)] mod tests{
    use super::*;
    #[cfg(feature="clean-distribution")]
    #[test]
    fn installed_optional_registry_missing_and_corrupt_are_held(){
        let root=std::env::temp_dir().join(format!("bd-installed-registry-held-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let starter=include_bytes!("../../baseline/native-reader/desktop/approved-web-classic.json");
        assert!(open_installed_reviewed(&root,starter).is_err());
        fs::write(root.join("asv.json"),b"not an approved source").unwrap();
        assert!(open_installed_reviewed(&root,starter).is_err());
        assert!(fs::read(root.join("asv.json")).unwrap()==b"not an approved source");
    }
    #[test]
    fn incomplete_local_six_directory_is_held(){
        let root=std::env::temp_dir().join(format!("bd-local-six-held-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        assert!(open_local_six(&root).is_err());
        assert!(!root.join(CACHE_DIR).exists());
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn missing_cache_does_not_create(){
        let root=std::env::temp_dir().join(format!("bd-cache-held-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();let j=root.join("review.state");
        assert!(open_web(&j).is_err());assert!(!root.join(CACHE_DIR).exists());assert!(install_web(Path::new("web.json"),&j).is_err());
        assert!(!root.join(CACHE_DIR).exists());fs::remove_dir(root).unwrap();
    }
}
