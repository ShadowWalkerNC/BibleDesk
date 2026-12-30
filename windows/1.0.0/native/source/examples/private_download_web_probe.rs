//! Private exact WEB download and independent no-service offline read fixture.
use bibledesk_api::{private_editions_client::{EditionBoot,EditionClient},private_editions::cache::{InstallResult,open_web,cache_directory}};
use std::{path::PathBuf,fs};
fn main(){
    let mut args=std::env::args_os().skip(1);let first=args.next().unwrap();
    if first=="offline-verify" {
        let j=PathBuf::from(args.next().unwrap());
        let reader=open_web(&j).unwrap();assert_eq!(reader.editions().count(),1);
        let v=reader.chapter("WEB","Acts",8).unwrap();assert!(v.verses.iter().any(|v|v.verse==37&&v.text.is_none()));
        assert!(reader.chapter("KJV","Genesis",1).is_err());drop(reader);
        let path=cache_directory(&j,false).unwrap().join("web.json");let mut changed=fs::read(&path).unwrap();changed[0]^=1;fs::write(&path,&changed).unwrap();
        assert!(open_web(&j).is_err());assert_eq!(fs::read(&path).unwrap(),changed);
        println!("Offline after server exit: exact WEB blank preserved, other editions held, altered cache refused and retained.");
    }else{
        let j=PathBuf::from(first);assert_eq!(args.next().unwrap(),"--resume-profile");assert_eq!(args.next().unwrap(),"--private-editions-bootstrap");
        let c=EditionClient::connect(EditionBoot::read_private_pipe(std::io::stdin().lock()).unwrap()).unwrap();
        assert!(!cache_directory(&j,false).is_ok());
        let listing=c.optional_web().unwrap().unwrap();assert_eq!(listing.bytes,6316321);
        assert_eq!(c.download_web(&j).unwrap(),InstallResult::Installed);
    }
}
