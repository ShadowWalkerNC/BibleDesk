//! One-click local REVIEW launcher. It never attaches to an existing host.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env, fs::{self, File, OpenOptions, TryLockError},
    io::{self, BufRead, BufReader, Read},
    net::{SocketAddr, TcpListener}, path::{Path, PathBuf},
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
    sync::mpsc, thread, time::{Duration, Instant},
};

const PROFILE_DIR: &str = "BibleDesk Native Local Review";
const PORT: u16 = 45819;
const READY: &str = "Local church review: http://127.0.0.1:45819";
const SCHEMA: &str = "bibledesk.review-launch.v1";
const TITLE: &str = "BibleDesk local review (not production)";
const HOST_LOST: &str = "The owned local Church service stopped. Do not reconnect to this port. Save your reader work, close BibleDesk, and reopen it with the review launcher. No other process will be stopped or trusted.";

fn failure(message: impl Into<String>) -> io::Error { io::Error::other(message.into()) }
fn reparse(m: &fs::Metadata) -> bool {
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0 || m.file_type().is_symlink()
    }
    #[cfg(not(windows))] { m.file_type().is_symlink() }
}
fn regular(path: &Path) -> io::Result<fs::Metadata> {
    let m=fs::symlink_metadata(path)?;
    if !m.is_file() || reparse(&m) {return Err(failure("Expected a regular local file, not a link or directory."));}
    Ok(m)
}
fn directory(path: &Path) -> io::Result<()> {
    let m=fs::symlink_metadata(path)?;
    if !m.is_dir() || reparse(&m) {return Err(failure("Expected a regular local directory, not a reparse point."));}
    Ok(())
}
fn ensure_subdir(parent: &Path, name: &str) -> io::Result<PathBuf> {
    let path=parent.join(name);
    match fs::create_dir(&path) {
        Ok(())=>{}, Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>{}, Err(e)=>return Err(e),
    }
    directory(&path)?;
    if fs::canonicalize(&path)?.parent()!=Some(fs::canonicalize(parent)?.as_path()) {
        return Err(failure("Review directory is outside its expected parent."));
    }
    Ok(path)
}
fn existing_regular(path: &Path) -> io::Result<()> {
    match regular(path) {Ok(_)=>Ok(()), Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()), Err(e)=>Err(e)}
}
fn hex_digest(path: &Path) -> io::Result<String> {
    regular(path)?;
    let mut file=File::open(path)?;
    let mut digest=Sha256::new();let mut buf=[0;65536];
    loop {let n=file.read(&mut buf)?;if n==0{break;}digest.update(&buf[..n]);}
    Ok(format!("{:x}",digest.finalize()))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest { schema:String, client_sha256:String, service_sha256:String }
fn verify_digest(path: &Path, expected: &str, label: &str) -> io::Result<()> {
    if expected.len()!=64 || !expected.bytes().all(|b|b.is_ascii_hexdigit()) {
        return Err(failure("Review package manifest must contain two SHA-256 hashes."));
    }
    let actual=hex_digest(path).map_err(|_|failure(format!("{label} is missing or is not a regular local executable. Restore the complete verified review package.")))?;
    if !actual.eq_ignore_ascii_case(expected){return Err(failure(format!("{label} does not match the review manifest. Restore the verified package; nothing was launched.")));}
    Ok(())
}
struct Package { root:PathBuf, client:PathBuf, service:PathBuf }
impl Package {
    fn verify(root:&Path)->io::Result<Self>{
        let manifest=root.join("review-launch.json");
        let m=regular(&manifest).map_err(|_|failure("Review package manifest is missing or invalid. Restore review-launch.json beside the launcher."))?;
        if m.len()>4096{return Err(failure("Review package manifest is too large."));}
        let mut bytes=Vec::new();File::open(&manifest)?.take(4097).read_to_end(&mut bytes)?;
        if bytes.len()>4096{return Err(failure("Review package manifest is too large."));}
        let m:Manifest=serde_json::from_slice(&bytes).map_err(|_|failure("Review package manifest is not valid JSON or has unsupported fields."))?;
        if m.schema!=SCHEMA{return Err(failure("Unsupported review package manifest version."));}
        let client=root.join("BibleDesk.exe");let service_dir=root.join("ChurchService");
        directory(&service_dir).map_err(|_|failure("ChurchService folder is missing or is not a regular local directory. Restore the complete review package."))?;
        let service=service_dir.join("bibledesk-church-server.exe");
        verify_digest(&client,&m.client_sha256,"BibleDesk.exe")?;
        verify_digest(&service,&m.service_sha256,"Church service")?;
        Ok(Self{root:root.to_path_buf(),client,service})
    }
}
struct Profile { root:PathBuf, reader:PathBuf, temp:PathBuf, db:PathBuf, _lock:File }
impl Profile {
    fn open(local:&Path)->io::Result<Self>{
        if !local.is_absolute(){return Err(failure("LOCALAPPDATA must be an absolute local directory."));}
        let root=ensure_subdir(local,PROFILE_DIR)?;
        let lock_path=root.join("launcher.lock");existing_regular(&lock_path)?;
        let lock=OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lock_path)?;
        match lock.try_lock(){
            Ok(())=>{}, Err(TryLockError::WouldBlock)=>return Err(failure("Another BibleDesk local review launcher is active. Close that review window first.")),
            Err(TryLockError::Error(e))=>return Err(e),
        }
        let reader=ensure_subdir(&root,"reader-localappdata")?;
        let journal=ensure_subdir(&reader,"BibleDesk Review")?;
        // This is a dedicated review profile. Refuse direct linked entries.
        for entry in fs::read_dir(journal)? {
            if reparse(&fs::symlink_metadata(entry?.path())?){return Err(failure("The dedicated reader review profile contains a linked entry."));}
        }
        let temp=ensure_subdir(&root,"runtime-temp")?;
        for filename in ["church-review.sqlite","church-review.sqlite-wal","church-review.sqlite-shm","church-review.sqlite-journal"] {existing_regular(&root.join(filename))?;}
        let db=root.join("church-review.sqlite");
        Ok(Self{root,reader,temp,db,_lock:lock})
    }
    fn child_environment(&self,command:&mut Command,appdata:&Path){
        // No inherited API keys or account/profile overrides. Keep basic OS settings only.
        command.env_clear();
        for key in ["SYSTEMROOT","WINDIR","PATH","COMSPEC","PATHEXT","SYSTEMDRIVE","LANG","LC_ALL","TZ"] {
            if let Some(v)=env::var_os(key){command.env(key,v);}
        }
        for key in ["LOCALAPPDATA","APPDATA","HOME","USERPROFILE"] {command.env(key,appdata);}
        for key in ["TEMP","TMP"] {command.env(key,&self.temp);}
    }
}
fn loopback()->SocketAddr {SocketAddr::from(([127,0,0,1],PORT))}
fn preflight_port(addr:SocketAddr)->io::Result<()> {
    // This temporary listener is ours. The child must subsequently prove its own bind.
    TcpListener::bind(addr).map(drop).map_err(|_|failure(format!("Local port {} is unavailable. Close the other review/server yourself, then reopen. Nothing was attached to or stopped.",addr.port())))
}
struct OwnedServer(Option<Child>);
impl OwnedServer {
    fn child(&mut self)->&mut Child {self.0.as_mut().expect("owned child")}
    fn stop(&mut self)->io::Result<()> {
        let Some(child)=self.0.as_mut() else{return Ok(());};
        if child.try_wait()?.is_none(){
            if let Err(e)=child.kill(){if child.try_wait()?.is_none(){return Err(e);}}
        }
        child.wait()?;self.0=None;Ok(())
    }
}
impl Drop for OwnedServer {
    fn drop(&mut self){
        // Only the process handle returned by our own spawn can be touched.
        if self.stop().is_err(){if let Some(mut child)=self.0.take(){let _=child.kill();let _=child.wait();}}
    }
}
fn await_owned_ready(server:&mut OwnedServer,timeout:Duration)->io::Result<()> {
    let stdout=server.child().stdout.take().ok_or_else(||failure("Could not read owned service readiness."))?;
    let (send,recv)=mpsc::sync_channel(1);
    thread::Builder::new().name("church-review-readiness".into()).spawn(move||{
        let mut reader=BufReader::new(stdout);let mut line=String::new();
        let ok=reader.by_ref().take(1024).read_line(&mut line).is_ok() && line.ends_with('\n') && line.trim_end_matches(['\r','\n'])==READY;
        let _=send.send(ok);
        // Keep the pipe draining until this exact child exits; never buffer logs.
        let _=io::copy(&mut reader,&mut io::sink());
    })?;
    let deadline=Instant::now()+timeout;
    loop {
        if server.child().try_wait()?.is_some(){return Err(failure("The owned Church service stopped before it was ready. Check the review package or close the process using port 45819 yourself."));}
        let remaining=deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero(){return Err(failure("The owned Church service did not report readiness in time. Nothing else was connected. Try reopening the review launcher."));}
        match recv.recv_timeout(remaining.min(Duration::from_millis(100))){
            Ok(true)=>{
                if server.child().try_wait()?.is_some(){return Err(failure("The owned Church service stopped during startup."));}
                return Ok(());
            }
            Ok(false)|Err(mpsc::RecvTimeoutError::Disconnected)=>return Err(failure("The owned Church service did not confirm its own loopback bind. No other service was trusted.")),
            Err(mpsc::RecvTimeoutError::Timeout)=>{},
        }
    }
}
fn start_server(package:&Package,profile:&Profile)->io::Result<OwnedServer>{
    let mut command=Command::new(&package.service);
    command.arg("serve").arg(&profile.db).arg(PORT.to_string()).current_dir(&profile.root)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    profile.child_environment(&mut command,&profile.root);
    #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x0800_0000);}
    let child=command.spawn().map_err(|_|failure("Could not start the verified Church service. Restore the review package and try again."))?;
    let mut server=OwnedServer(Some(child));
    await_owned_ready(&mut server,Duration::from_secs(20))?;
    Ok(server)
}
fn start_reader(package:&Package,profile:&Profile)->io::Result<Child>{
    let mut command=Command::new(&package.client);
    command.current_dir(&package.root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    profile.child_environment(&mut command,&profile.reader);
    command.spawn().map_err(|_|failure("Could not open the verified BibleDesk reader."))
}
struct Notice(String);
impl eframe::App for Notice{
    fn ui(&mut self,ui:&mut eframe::egui::Ui,_:&mut eframe::Frame){
        ui.heading(TITLE);ui.add_space(12.);ui.label(&self.0);ui.add_space(12.);
        if ui.button("Close").clicked(){ui.ctx().send_viewport_cmd(eframe::egui::ViewportCommand::Close);}
    }
}
fn alert(message:&str,diagnostic:bool){
    if diagnostic {eprintln!("{TITLE}: {message}");return;}
    let options=eframe::NativeOptions{viewport:eframe::egui::ViewportBuilder::default().with_inner_size([520.,230.]).with_resizable(false),..Default::default()};
    let message=message.to_owned();
    let _=eframe::run_native(TITLE,options,Box::new(move |_|Ok(Box::new(Notice(message)))));
}
fn wait_for_reader(client:&mut Child,server:&mut OwnedServer,diagnostic:bool)->io::Result<(ExitStatus,bool)>{
    let mut host_lost=false;
    loop{
        if let Some(exit)=client.try_wait()?{return Ok((exit,host_lost));}
        if !host_lost && server.child().try_wait()?.is_some(){
            host_lost=true;alert(HOST_LOST,diagnostic);
        }
        thread::sleep(Duration::from_millis(200));
    }
}
fn run(diagnostic:bool)->io::Result<ExitCode>{
    let exe=env::current_exe()?;let package=Package::verify(exe.parent().ok_or_else(||failure("Review launcher has no package directory."))?)?;
    preflight_port(loopback())?;
    let local=PathBuf::from(env::var_os("LOCALAPPDATA").ok_or_else(||failure("LOCALAPPDATA is unavailable. No review profile was opened."))?);
    let profile=Profile::open(&local)?;
    let mut service=start_server(&package,&profile)?;
    let mut client=match start_reader(&package,&profile){
        Ok(client)=>client,
        Err(e)=>{service.stop().map_err(|_|failure("Reader launch failed; could not confirm shutdown of the launcher-owned service."))?;return Err(failure(format!("{e} The owned local service has been stopped.")));}
    };
    let (exit,host_lost)=wait_for_reader(&mut client,&mut service,diagnostic)?;
    service.stop()?;
    if host_lost{return Ok(ExitCode::from(1));}
    if !exit.success(){return Err(failure("The BibleDesk review reader exited unexpectedly. Its owned service has been stopped. Reopen the review launcher when ready."));}
    Ok(ExitCode::SUCCESS)
}
fn main()->ExitCode{
    let args:Vec<_>=env::args_os().skip(1).collect();
    let diagnostic=args.len()==1 && args[0]=="--diagnostic";
    if !args.is_empty() && !diagnostic {alert("Open the review launcher without arguments, or use --diagnostic to see errors in a terminal.",false);return ExitCode::from(2);}
    match run(diagnostic){Ok(code)=>code,Err(e)=>{alert(&e.to_string(),diagnostic);ExitCode::from(1)}}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime,UNIX_EPOCH};
    struct Fixture(PathBuf);
    impl Fixture {fn new()->Self {let p=env::temp_dir().join(format!("bd-launch-fixture-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));fs::create_dir(&p).unwrap();Self(p)}}
    impl Drop for Fixture {fn drop(&mut self){
        if let (Ok(path),Ok(parent))=(fs::canonicalize(&self.0),fs::canonicalize(env::temp_dir())) {
            if path.parent()==Some(parent.as_path()) && path.file_name().is_some_and(|n|n.to_string_lossy().starts_with("bd-launch-fixture-")) {let _=fs::remove_dir_all(path);}
        }
    }}
    #[test]
    fn manifest_fails_closed_without_correct_siblings(){
        let f=Fixture::new();let root=&f.0;assert!(Package::verify(root).is_err());
        fs::create_dir(root.join("ChurchService")).unwrap();fs::write(root.join("BibleDesk.exe"),b"fictional reader").unwrap();
        let host=root.join("ChurchService/bibledesk-church-server.exe");fs::write(&host,b"fictional service").unwrap();
        let manifest=serde_json::json!({"schema":SCHEMA,"client_sha256":hex_digest(&root.join("BibleDesk.exe")).unwrap(),"service_sha256":hex_digest(&host).unwrap()});
        fs::write(root.join("review-launch.json"),manifest.to_string()).unwrap();assert!(Package::verify(root).is_ok());
        fs::write(&host,b"changed service").unwrap();assert!(Package::verify(root).err().unwrap().to_string().contains("does not match"));
    }
    #[test]
    fn occupied_loopback_is_never_reused(){
        let blocker=TcpListener::bind("127.0.0.1:0").unwrap();let addr=blocker.local_addr().unwrap();
        assert!(preflight_port(addr).err().unwrap().to_string().contains("Nothing was attached"));
        assert_eq!(blocker.local_addr().unwrap(),addr);drop(blocker);assert!(preflight_port(addr).is_ok());
    }
    #[test]
    fn stable_dedicated_profile_lock_releases_on_close(){
        let f=Fixture::new();let profile=Profile::open(&f.0).unwrap();assert!(profile.root.ends_with(PROFILE_DIR));
        assert!(profile.reader.starts_with(&profile.root));assert_ne!(profile.reader,f.0);
        fs::write(&profile.db,b"fictional review data").unwrap();
        assert!(Profile::open(&f.0).err().unwrap().to_string().contains("Another BibleDesk"));
        let db=profile.db.clone();drop(profile);
        let reopened=Profile::open(&f.0).unwrap();assert_eq!(reopened.db,db);assert_eq!(fs::read(db).unwrap(),b"fictional review data");
    }
}
