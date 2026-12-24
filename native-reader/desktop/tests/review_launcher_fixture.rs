//! Disposable process fixture for the review launcher smoke harness only.
use std::{env,fs,io::{self,Write},net::{TcpListener,TcpStream},path::{Path,PathBuf},thread,time::Duration};
fn increment(path:&Path){
    let n=fs::read_to_string(path).ok().and_then(|s|s.parse::<usize>().ok()).unwrap_or(0);
    fs::write(path,(n+1).to_string()).unwrap();
}
fn mode(package:&Path)->String{fs::read_to_string(package.join("fixture-mode.txt")).unwrap_or_default()}
fn main(){
    let exe=env::current_exe().unwrap();let args:Vec<_>=env::args_os().skip(1).collect();
    let local=PathBuf::from(env::var_os("LOCALAPPDATA").unwrap());
    if exe.file_name().unwrap()=="bibledesk-church-server.exe"{
        let package=exe.parent().unwrap().parent().unwrap();let mode=mode(package);
        assert_eq!(args.len(),3);assert_eq!(args[0],"serve");assert_eq!(args[2],"45819");
        let db=PathBuf::from(&args[1]);assert!(local.ends_with("BibleDesk Native Local Review"));assert_eq!(db,local.join("church-review.sqlite"));
        let listener=TcpListener::bind("127.0.0.1:45819").unwrap();listener.set_nonblocking(true).unwrap();increment(&db);
        if mode=="no-ready"{thread::sleep(Duration::from_secs(90));return;}
        if mode=="bad-ready"{println!("Synthetic unexpected readiness");io::stdout().flush().unwrap();thread::sleep(Duration::from_secs(90));return;}
        println!("Local church review: http://127.0.0.1:45819");io::stdout().flush().unwrap();
        if mode=="host-exit"{thread::sleep(Duration::from_millis(800));return;}
        loop{if let Ok((socket,_))=listener.accept(){drop(socket);}thread::sleep(Duration::from_millis(20));}
    }else{
        assert_eq!(exe.file_name().unwrap(),"BibleDesk.exe");assert!(args.is_empty());
        assert!(local.ends_with("reader-localappdata"));assert!(env::var_os("BIBLEDESK_TEST_AMBIENT_SECRET").is_none());
        let s=TcpStream::connect("127.0.0.1:45819").unwrap();drop(s);
        if mode(exe.parent().unwrap())=="host-exit"{thread::sleep(Duration::from_millis(1600));}
        increment(&local.join("BibleDesk Review").join("qa-reader.txt"));
    }
}
