//! Actual private WEB optional cache proof; no text output.
use bibledesk_api::private_editions::cache::{install_web,open_web,cache_directory,InstallResult};
use std::{path::PathBuf,fs,time::{SystemTime,UNIX_EPOCH}};
fn main(){
    let source=PathBuf::from(std::env::args_os().nth(1).expect("exact staged reviewed WEB path"));
    let root=std::env::temp_dir().join(format!("bd-private-web-cache-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&root).unwrap();let j=root.join("review.state");
    let result=std::panic::catch_unwind(||{
        assert!(open_web(&j).is_err());assert!(cache_directory(&j,false).is_err());
        assert_eq!(install_web(&source,&j).unwrap(),InstallResult::Installed);
        assert_eq!(install_web(&source,&j).unwrap(),InstallResult::AlreadyVerified);
        let reader=open_web(&j).unwrap();
        assert_eq!(reader.editions().count(),1);
        let c=reader.chapter("WEB","Acts",8).unwrap();assert!(c.verses.iter().any(|v|v.verse==37&&v.text.is_none()));
        assert!(reader.chapter("KJV","Genesis",1).is_err());drop(reader);
        let target=cache_directory(&j,false).unwrap().join("web.json");
        let original=fs::read(&target).unwrap();assert_eq!(original,fs::read(&source).unwrap());
        let mut changed=original;changed[0]^=1;fs::write(&target,&changed).unwrap();
        assert!(open_web(&j).is_err());assert!(install_web(&source,&j).is_err());
        assert_eq!(fs::read(&target).unwrap(),changed);
        println!("Exact WEB install and offline explicit blank read, idempotent reopen, non-WEB held, tampered cache retained and refused.");
    });
    fs::remove_dir_all(root).unwrap();result.unwrap();
}
