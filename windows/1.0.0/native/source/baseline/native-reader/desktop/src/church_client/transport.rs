//! Only explicitly selected hosted HTTPS can resolve a name. No redirects, proxy or fallback.
mod public_https;
use super::Result;
use rustls::{ClientConfig,ClientConnection,RootCertStore,StreamOwned,pki_types::ServerName};
use rustls_pemfile::Item;
use std::{fs::{self,File},io::{self,Read,Write},net::{Ipv4Addr,SocketAddrV4,TcpStream},path::{Component,Path},sync::Arc,time::{Duration,Instant}};

const CA_LIMIT:usize=1024*1024;
const TLS_ERROR:&str="Secure local connection could not be verified. Check the selected CA, server certificate, IP address and port. No credentials were sent.";
const PRIVATE_TLS_ERROR:&str="Secure private connection could not be verified. Check the selected CA, server certificate, IP address and port. No credentials were sent.";
#[derive(Clone)]
pub(super) enum Endpoint{
    LocalHttp(u16),
    HostedHttps{host:String,port:u16},
    LoopbackHttps{port:u16,config:Arc<ClientConfig>},
    PrivateHttps{address:Ipv4Addr,port:u16,config:Arc<ClientConfig>},
}
fn port(value:&str,min:u16)->Result<u16>{
    if value.is_empty()||value.len()>5||!value.bytes().all(|c|c.is_ascii_digit()){
        return Err("Enter a valid decimal local port.".into());
    }
    value.parse::<u16>().ok().filter(|p|*p>=min).ok_or_else(||"Enter a valid local port.".into())
}
// The server separately verifies actual local address ownership and subnet broadcast policy.
// Numeric private/shared address scope alone is never network identity or authorization.
fn private_address(value:&str)->Result<Ipv4Addr>{
    let ip=value.parse::<Ipv4Addr>().map_err(|_|"Enter the approved private IPv4 address, not a URL or hostname.")?;
    if ip.to_string()!=value || !matches!(ip.octets(),[10,..]|[172,16..=31,..]|[192,168,..]|[100,64..=127,..]){
        return Err("Enter one canonical RFC1918 or shared private IPv4 address. Public or loopback addresses are not accepted here.".into());
    }
    Ok(ip)
}
fn private_port(value:&str)->Result<u16>{
    let number=port(value,1024).map_err(|_|"Enter a canonical decimal private server port from 1024 to 65535.")?;
    if number.to_string()!=value{return Err("Enter a canonical decimal private server port from 1024 to 65535.".into());}
    Ok(number)
}
impl Endpoint{
    pub(super) fn hosted(value:&str)->Result<Self>{public_https::parse(value)}
    pub(super) fn hosted_mode(&self)->bool{matches!(self,Self::HostedHttps{..})}
    pub(super) fn local(value:&str)->Result<Self>{Ok(Self::LocalHttp(port(value,1)?))}
    pub(super) fn secure(value:&str,path:&str)->Result<Self>{
        let port=port(value,1024)?;
        let bytes=read_ca(Path::new(path.trim()))?;
        Ok(Self::LoopbackHttps{port,config:config_from_ca(&bytes)?})
    }
    pub(super) fn private(address:&str,value:&str,path:&str)->Result<Self>{
        let address=private_address(address)?;
        let port=private_port(value)?;
        let bytes=read_ca(Path::new(path.trim()))?;
        Ok(Self::PrivateHttps{address,port,config:config_from_ca(&bytes)?})
    }
    pub(super) fn private_mode(&self)->bool{matches!(self,Self::PrivateHttps{..})}
    pub(super) fn secure_mode(&self)->bool{!matches!(self,Self::LocalHttp(_))}
    fn port(&self)->u16{match self{Self::HostedHttps{port,..}|Self::LocalHttp(port)|Self::LoopbackHttps{port,..}|Self::PrivateHttps{port,..}=>*port}}
    fn address(&self)->Ipv4Addr{match self{Self::PrivateHttps{address,..}=>*address,Self::HostedHttps{..}=>unreachable!("hosted addresses require DNS"),_=>Ipv4Addr::LOCALHOST}}
    pub(super) fn authority(&self)->String{
        match self{
            Self::HostedHttps{host,port:443}=>host.clone(),
            Self::HostedHttps{host,port}=>format!("{host}:{port}"),
            _=>format!("{}:{}",self.address(),self.port()),
        }
    }
    pub(super) fn origin(&self)->String{format!("{}://{}",if self.secure_mode(){"https"}else{"http"},self.authority())}
}

// Win32 GetDriveTypeW return codes: removable=2, fixed=3, RAM disk=6.
// Mapped/remote, unknown, no root, and optical drives are not accepted.
#[cfg(windows)]
fn local_drive_type(kind:u32)->bool{matches!(kind,2|3|6)}
#[cfg(windows)]
fn local_drive(drive:u8)->bool{
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let root=[drive.to_ascii_uppercase() as u16,b':' as u16,b'\\' as u16,0];
    // SAFETY: root is an exact NUL-terminated UTF-16 drive-root string;
    // pointer lives for this synchronous read-only OS query.
    local_drive_type(unsafe{GetDriveTypeW(root.as_ptr())})
}
#[cfg(windows)]
fn path_identity(path:&Path,allow_verbatim:bool)->Option<(u8,Vec<Vec<u16>>)>{
    use std::{os::windows::ffi::OsStrExt,path::Prefix};
    let mut parts=path.components();
    let drive=match parts.next()?{
        Component::Prefix(p)=>match p.kind(){Prefix::Disk(d)=>d,Prefix::VerbatimDisk(d) if allow_verbatim=>d,_=>return None},
        _=>return None,
    };
    if !drive.is_ascii_alphabetic()||!matches!(parts.next(),Some(Component::RootDir)){return None;}
    let mut names=Vec::new();
    for part in parts{
        let Component::Normal(name)=part else{return None;};
        let units:Vec<u16>=name.encode_wide().collect();
        // No Win32 alternate data stream, device/punctuation, trailing normalization.
        if units.is_empty()||units.last().is_some_and(|c|matches!(*c,32|46))
            ||units.iter().any(|&u|u<32||matches!(u,34|42|47|58|60|62|63|92|124)){return None;}
        let text=String::from_utf16(&units).ok()?;
        let stem=text.split('.').next()?.trim_end_matches(' ').to_ascii_uppercase();
        let device=matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")
            ||(stem.starts_with("COM")||stem.starts_with("LPT"))&&stem.chars().count()==4
            &&stem.chars().last().is_some_and(|c|c.is_ascii_digit()||matches!(c,'¹'|'²'|'³'));
        if device{return None;}
        // Conservative comparison: ASCII case-insensitive; non-ASCII exact.
        names.push(units.into_iter().map(|u|if (65..=90).contains(&u){u+32}else{u}).collect());
    }
    if names.is_empty(){return None;}
    Some((drive.to_ascii_uppercase(),names))
}
#[cfg(windows)]
fn handle_path(file:&File)->io::Result<std::path::PathBuf>{
    use std::{ffi::OsString,os::windows::{ffi::OsStringExt,io::AsRawHandle}};
    use windows_sys::Win32::Storage::FileSystem::{GetFinalPathNameByHandleW,FILE_NAME_NORMALIZED,VOLUME_NAME_DOS};
    let mut buffer=vec![0u16;32768];
    // SAFETY: live Rust File handle, correctly aligned writable bounded UTF-16
    // buffer, API receives actual capacity; no pointer retained.
    let n=unsafe{GetFinalPathNameByHandleW(file.as_raw_handle(),buffer.as_mut_ptr(),buffer.len() as u32,FILE_NAME_NORMALIZED|VOLUME_NAME_DOS)};
    if n==0{return Err(io::Error::last_os_error());}
    if n as usize>=buffer.len(){return Err(io::Error::other("Resolved path too long"));}
    Ok(std::path::PathBuf::from(OsString::from_wide(&buffer[..n as usize])))
}
#[cfg(windows)]
fn regular_handle(file:&File)->io::Result<u64>{
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let m=file.metadata()?;
    if !m.is_file()||m.file_attributes()&FILE_ATTRIBUTE_REPARSE_POINT!=0||m.len()==0||m.len()>CA_LIMIT as u64{
        return Err(io::Error::other("Expected bounded regular CA file handle"));
    }
    Ok(m.len())
}
// Explicit local file. Pre-check ancestors; use a no-reparse final-component
// handle; verify the resolved handle before and after reading bounded bytes.
// This rejects substituted/redirected file contents, not a guarantee that an
// external process cannot race OS resolution of an ancestor before open.
#[cfg(windows)]
fn read_ca(path:&Path)->Result<Vec<u8>>{
    use std::os::windows::fs::{MetadataExt,OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT,FILE_FLAG_OPEN_REPARSE_POINT,FILE_SHARE_READ};
    let bad=||"Select one trusted CA certificate PEM (up to 1 MiB) on a local drive. No network, linked, redirected or private key files.".to_owned();
    // Reject UNC, mapped drives, nonlocal/unknown roots before file metadata or open.
    let expected=path_identity(path,false).ok_or_else(&bad)?;
    if !local_drive(expected.0){return Err(bad());}
    for part in path.ancestors(){
        let m=fs::symlink_metadata(part).map_err(|_|bad())?;
        if m.is_symlink()||m.file_attributes()&FILE_ATTRIBUTE_REPARSE_POINT!=0||
            if part==path{!m.is_file()||m.len()==0||m.len()>CA_LIMIT as u64}else{!m.is_dir()}{return Err(bad());}
    }
    // Don't follow a substituted final reparse component; deny write/delete
    // sharing while the handle is used. An incompatible concurrent open fails.
    let file=fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).map_err(|_|bad())?;
    let length=regular_handle(&file).map_err(|_|bad())?;
    let valid_handle=||handle_path(&file).ok().and_then(|p|path_identity(&p,true)).is_some_and(|actual|actual==expected&&local_drive(actual.0));
    if !valid_handle(){return Err(bad());}
    let mut data=Vec::new();(&file).take(CA_LIMIT as u64+1).read_to_end(&mut data).map_err(|_|bad())?;
    if data.len() as u64!=length||data.len()>CA_LIMIT||regular_handle(&file).map_err(|_|bad())?!=length||!valid_handle(){return Err(bad());}
    Ok(data)
}
// Keep plaintext loopback available everywhere; explicit CA-file selection
// needs an equivalent local-handle validation policy before other OSes ship.
#[cfg(not(windows))]
fn read_ca(_path:&Path)->Result<Vec<u8>>{
    Err("Secure local CA-file selection is currently supported only on Windows.".into())
}
fn config_from_ca(data:&[u8])->Result<Arc<ClientConfig>>{
    let bad=||"The selected trust file must contain exactly one valid certificate PEM, not a key or bundle.".to_owned();
    if data.is_empty()||data.len()>CA_LIMIT{return Err(bad());}
    let text=std::str::from_utf8(data).map_err(|_|bad())?.trim();
    let mut lines=text.lines();
    if lines.next()!=Some("-----BEGIN CERTIFICATE-----")||lines.next_back()!=Some("-----END CERTIFICATE-----"){return Err(bad());}
    if !lines.all(|line|!line.is_empty()&&line.bytes().all(|c|c.is_ascii_alphanumeric()||b"+/=".contains(&c))){return Err(bad());}
    let mut input=data;
    let certificate=match rustls_pemfile::read_one(&mut input).map_err(|_|bad())?{Some(Item::X509Certificate(cert))=>cert,_=>return Err(bad())};
    if rustls_pemfile::read_one(&mut input).map_err(|_|bad())?.is_some(){return Err(bad());}
    let mut roots=RootCertStore::empty();roots.add(certificate).map_err(|_|bad())?;
    config_from_roots(roots)
}
fn config_from_roots(roots:RootCertStore)->Result<Arc<ClientConfig>>{
    let bad=||"Could not initialize TLS verification.".to_owned();
    let mut config=ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13,&rustls::version::TLS12]).map_err(|_|bad())?
        .with_root_certificates(roots).with_no_client_auth();
    config.alpn_protocols=vec![b"http/1.1".to_vec()];
    config.enable_early_data=false;
    config.resumption=rustls::client::Resumption::disabled();
    Ok(Arc::new(config))
}
fn negotiate(io:&mut (impl Read+Write),config:Arc<ClientConfig>,address:Ipv4Addr)->Result<ClientConnection>{
    // The name is constructed from the same literal IP as Host, Origin, and TCP.
    // Standard Rustls verifier checks chain, validity and IP SAN. Never bypass verification.
    let error=if address.is_loopback(){TLS_ERROR}else{PRIVATE_TLS_ERROR};
    negotiate_name(io,config,ServerName::from(address),error)
}
fn negotiate_name(io:&mut (impl Read+Write),config:Arc<ClientConfig>,name:ServerName<'static>,error:&str)->Result<ClientConnection>{
    let mut client=ClientConnection::new(config,name).map_err(|_|error)?;
    while client.is_handshaking(){
        let(r,w)=client.complete_io(io).map_err(|_|error)?;
        if r==0&&w==0&&client.is_handshaking(){return Err(error.into());}
    }
    if client.alpn_protocol()!=Some(b"http/1.1"){return Err(error.into());}
    Ok(client)
}
fn remaining(deadline:Instant)->io::Result<Duration>{
    deadline.checked_duration_since(Instant::now()).filter(|d|!d.is_zero()).ok_or_else(||io::Error::new(io::ErrorKind::TimedOut,"Local request deadline"))
}
// Every TLS or HTTP socket operation shares one monotonic absolute deadline.
struct DeadlineTcp{socket:TcpStream,deadline:Instant}
impl Read for DeadlineTcp{
    fn read(&mut self,buf:&mut [u8])->io::Result<usize>{
        self.socket.set_read_timeout(Some(remaining(self.deadline)?.max(Duration::from_millis(1))))?;
        self.socket.read(buf)
    }
}
impl Write for DeadlineTcp{
    fn write(&mut self,buf:&[u8])->io::Result<usize>{
        self.socket.set_write_timeout(Some(remaining(self.deadline)?.min(Duration::from_secs(2)).max(Duration::from_millis(1))))?;
        self.socket.write(buf)
    }
    fn flush(&mut self)->io::Result<()>{
        self.socket.set_write_timeout(Some(remaining(self.deadline)?.min(Duration::from_secs(2)).max(Duration::from_millis(1))))?;
        self.socket.flush()
    }
}
pub(super) struct Connection(ConnectionKind);
enum ConnectionKind{Plain(DeadlineTcp),Secure(StreamOwned<ClientConnection,DeadlineTcp>)}
impl Read for Connection{
    fn read(&mut self,buf:&mut [u8])->io::Result<usize>{match &mut self.0{ConnectionKind::Plain(s)=>s.read(buf),ConnectionKind::Secure(s)=>s.read(buf)}}
}
impl Write for Connection{
    fn write(&mut self,buf:&[u8])->io::Result<usize>{match &mut self.0{ConnectionKind::Plain(s)=>s.write(buf),ConnectionKind::Secure(s)=>s.write(buf)}}
    fn flush(&mut self)->io::Result<()>{match &mut self.0{ConnectionKind::Plain(s)=>s.flush(),ConnectionKind::Secure(s)=>s.flush()}}
}
pub(super) fn connect(endpoint:&Endpoint,deadline:Instant)->Result<Connection>{
    if let Endpoint::HostedHttps{host,port}=endpoint{return public_https::connect(host,*port,deadline);}
    let address=SocketAddrV4::new(endpoint.address(),endpoint.port());
    let timeout=remaining(deadline).map_err(|_|"Local request deadline")?.min(Duration::from_secs(2));
    let socket=TcpStream::connect_timeout(&address.into(),timeout).map_err(|_|if endpoint.private_mode(){"Private church server unavailable. Check your approved private network and matching service; no credentials were sent."}else{"Church server unavailable. Start your matching local review service and try again."})?;
    let mut io=DeadlineTcp{socket,deadline};
    match endpoint{
        Endpoint::HostedHttps{..}=>unreachable!("handled before local TCP"),
        Endpoint::LocalHttp(_)=>Ok(Connection(ConnectionKind::Plain(io))),
        Endpoint::LoopbackHttps{config,..}|Endpoint::PrivateHttps{config,..}=>{
            // No HTTP bytes are written by this function. Caller writes only
            // after negotiate returns a fully verified, established TLS stream.
            let tls=negotiate(&mut io,Arc::clone(config),endpoint.address())?;
            Ok(Connection(ConnectionKind::Secure(StreamOwned::new(tls,io))))
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::io::Cursor;
    use rustls::{ServerConfig,ServerConnection};

    #[test]
    fn endpoint_and_ca_policy_are_local_and_fail_closed(){
        let endpoint=Endpoint::local("45819").unwrap();
        assert_eq!(endpoint.authority(),"127.0.0.1:45819");assert_eq!(endpoint.origin(),"http://127.0.0.1:45819");
        for input in ["","0","65536","+443","-1"," 443","http://127.0.0.1","https://example.org","127.0.0.1:45819","45819/path","[::1]"]{assert!(Endpoint::local(input).is_err(),"{input}");}
        for input in ["0","1023","65536","https://example.org","[::1]"]{assert!(port(input,1024).is_err(),"{input}");}
        assert!(Endpoint::secure("45819","relative.pem").is_err());
        assert!(config_from_ca(b"-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----").is_err());
        assert!(config_from_ca(b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----").is_err());
        assert!(config_from_ca(&vec![b'x';CA_LIMIT+1]).is_err());
    }


    #[cfg(windows)]
    #[test]
    fn windows_ca_local_drive_and_handle_identity(){
        assert!(local_drive_type(2)&&local_drive_type(3)&&local_drive_type(6));
        for kind in [0,1,4,5,7]{assert!(!local_drive_type(kind));}
        let a=Path::new(r"C:\Users\Example\ca.pem");
        let actual=Path::new(r"\\?\C:\users\example\CA.PEM");
        assert_eq!(path_identity(a,false),path_identity(actual,true));
        assert!(path_identity(Path::new(r"\\server\share\ca.pem"),false).is_none());
        assert!(path_identity(Path::new(r"\\?\UNC\server\share\ca.pem"),true).is_none());
        assert!(path_identity(Path::new(r"C:\Users\Example\ca.pem:stream"),false).is_none());
        assert!(path_identity(Path::new(r"C:\Users\Example\NUL.pem"),false).is_none());
        assert!(path_identity(Path::new(r"C:\Users\Example\COM1.pem"),false).is_none());
        assert_ne!(path_identity(a,false),path_identity(Path::new(r"\\?\D:\Users\Example\ca.pem"),true));
        assert!(read_ca(Path::new(r"\\server\share\ca.pem")).is_err()); // rejected before OS file access
        let root=std::env::temp_dir().join(format!("bd-ca-path-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let file=root.join("fixture.pem");fs::write(&file,b"fictional bytes").unwrap();
        assert_eq!(read_ca(&file).unwrap(),b"fictional bytes");
        let link=root.join("linked.pem");
        match std::os::windows::fs::symlink_file(&file,&link){
            Ok(())=>{assert!(read_ca(&link).is_err());fs::remove_file(&link).unwrap();}
            Err(e) if matches!(e.raw_os_error(),Some(5|1314))=>eprintln!("Conditional reparse fixture unavailable: Windows symlink permission denied; pure rejection policy still checked."),
            Err(e)=>panic!("Unexpected symlink fixture error: {e}"),
        }
        fs::remove_file(&file).unwrap();fs::remove_dir(&root).unwrap();
    }
    #[cfg(not(windows))]
    #[test]
    fn secure_ca_file_unavailable_on_non_windows(){assert!(Endpoint::secure("45819","/tmp/fictional.pem").is_err());assert!(Endpoint::local("45819").is_ok());}
    // In-memory TLS peer: no listener, sockets, real accounts, or external network.
    struct Peer{server:ServerConnection,output:Cursor<Vec<u8>>}
    impl Write for Peer{
        fn write(&mut self,bytes:&[u8])->io::Result<usize>{
            let count=self.server.read_tls(&mut Cursor::new(bytes))?;
            self.server.process_new_packets().map_err(io::Error::other)?;Ok(count)
        }
        fn flush(&mut self)->io::Result<()>{Ok(())}
    }
    impl Read for Peer{
        fn read(&mut self,buf:&mut [u8])->io::Result<usize>{
            if self.output.position()>=self.output.get_ref().len() as u64{
                let mut out=Vec::new();while self.server.wants_write(){self.server.write_tls(&mut out)?;}
                self.output=Cursor::new(out);
            }
            self.output.read(buf)
        }
    }
    #[test]
    fn hosted_tls_requires_correct_dns_sni_chain_and_time_before_auth(){
        let root=std::path::PathBuf::from(std::env::var_os("BIBLEDESK_HOSTED_TEST_CA").expect("Run the synthetic hosted test runner"));
        let trusted=config_from_ca(&fs::read(root.join("trusted.ca.pem")).unwrap()).unwrap();
        let untrusted=config_from_ca(&fs::read(root.join("other.ca.pem")).unwrap()).unwrap();
        let name=ServerName::try_from("reader.example").unwrap();
        let mut server=peer(&root,"good");
        let mut client=negotiate_name(&mut server,trusted.clone(),name.clone(),"TLS").unwrap();
        assert_eq!(server.server.server_name(),Some("reader.example"));
        let endpoint=Endpoint::hosted("https://reader.example").unwrap();
        let login=super::super::hosted::Action::Login{email:"reader@example.invalid".into(),password:"synthetic-only".into()};
        let request=login.frame(&endpoint).unwrap();
        client.writer().write_all(&request).unwrap();
        while client.wants_write(){client.write_tls(&mut server).unwrap();}
        let mut got=vec![0;request.len()];
        server.server.reader().read_exact(&mut got).unwrap();
        assert!(got.starts_with(b"POST /api/auth/login HTTP/1.1\r\nHost: reader.example\r\nOrigin: https://reader.example\r\n"));
        assert_eq!(got,request);
        for (leaf,config) in [("good",untrusted),("wrong",trusted.clone()),("expired",trusted.clone()),("future",trusted)]{
            let mut bad=peer(&root,leaf);
            assert!(negotiate_name(&mut bad,config,name.clone(),"TLS").is_err());
            let mut app=[0;64];
            assert!(!matches!(bad.server.reader().read(&mut app),Ok(n) if n>0));
        }
    }

    fn peer(root:&Path,leaf:&str)->Peer{
        let certs=rustls_pemfile::certs(&mut &fs::read(root.join(format!("{leaf}.cert.pem"))).unwrap()[..]).collect::<io::Result<Vec<_>>>().unwrap();
        let key=rustls_pemfile::private_key(&mut &fs::read(root.join(format!("{leaf}.key.pem"))).unwrap()[..]).unwrap().unwrap();
        let mut config=ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13,&rustls::version::TLS12]).unwrap()
            .with_no_client_auth().with_single_cert(certs,key).unwrap();
        config.alpn_protocols=vec![b"http/1.1".to_vec()];config.max_early_data_size=0;
        Peer{server:ServerConnection::new(Arc::new(config)).unwrap(),output:Cursor::new(Vec::new())}
    }
    #[test]
    fn private_endpoint_literal_policy_rejects_ambiguous_or_public_input(){
        for ip in ["10.1.2.3","172.16.0.2","172.31.2.3","192.168.1.2","100.64.1.7","100.127.255.254"]{
            assert_eq!(private_address(ip).unwrap().to_string(),ip);
        }
        for ip in ["0.0.0.0","255.255.255.255","127.0.0.1","169.254.1.2","8.8.8.8","172.15.1.2","172.32.1.2","100.63.1.2","100.128.1.2","192.0.2.1","224.0.0.1","localhost","https://100.64.1.7","100.64.1.7:8443","100.64.1.7/path","100.64.1.7@host","100.64.1.7#tag","100.64.1.7?x","100.064.1.7"," 100.64.1.7","::ffff:100.64.1.7"]{
            assert!(private_address(ip).is_err(),"{ip}");
            // Invalid literal rejected before any trust-file access.
            assert!(Endpoint::private(ip,"8443","not-a-local-file").is_err());
        }
        for p in ["0","443","1023","65536","08443","+8443"," 8443","8443x"]{
            assert!(private_port(p).is_err(),"{p}");
            assert!(Endpoint::private("100.64.1.7",p,"not-a-local-file").is_err(),"{p}");
        }
        assert_eq!(private_port("1024").unwrap(),1024);assert_eq!(private_port("65535").unwrap(),65535);
        assert!(Endpoint::private("100.64.1.7","8443","not-a-local-file").is_err());
        assert_eq!(Endpoint::local("45819").unwrap().origin(),"http://127.0.0.1:45819");
    }

    #[cfg(windows)]
    #[test]
    fn private_tls_exact_address_and_real_request_frame_before_application_bytes(){
        let root=std::path::PathBuf::from(std::env::var_os("BIBLEDESK_PRIVATE_TLS_FIXTURE_ROOT").expect("Generate fresh synthetic private TLS fixtures first."));
        let trusted=root.join("trusted.ca.pem");let untrusted=root.join("untrusted.ca.pem");
        let endpoint=Endpoint::private("100.64.1.7","8443",trusted.to_str().unwrap()).unwrap();
        assert!(endpoint.private_mode()&&endpoint.secure_mode());
        assert_eq!(endpoint.authority(),"100.64.1.7:8443");assert_eq!(endpoint.origin(),"https://100.64.1.7:8443");
        assert_eq!(SocketAddrV4::new(endpoint.address(),endpoint.port()).to_string(),endpoint.authority());
        let config=match &endpoint{Endpoint::PrivateHttps{config,..}=>config.clone(),_=>panic!("wrong endpoint mode")};
        let token="a".repeat(64);let body=serde_json::json!({"action":"fictional-test","password":"fictional-only marker"});
        let (headers,payload)=super::super::request_frame(&endpoint,&token,&body).unwrap();
        assert!(headers.starts_with("POST /api HTTP/1.1\r\nHost: 100.64.1.7:8443\r\nOrigin: https://100.64.1.7:8443\r\n"));
        assert!(headers.contains(&format!("Authorization: Bearer {token}\r\n")));
        assert!(!headers.contains("127.0.0.1")&&!headers.contains("http://"));
        let mut expected=headers.into_bytes();expected.extend_from_slice(&payload);
        let mut good=peer(&root,"good");let mut client=negotiate(&mut good,config.clone(),endpoint.address()).expect("exact private IPv4 SAN verifies");
        client.writer().write_all(&expected).unwrap();while client.wants_write(){client.write_tls(&mut good).unwrap();}
        let mut received=vec![0;expected.len()];good.server.reader().read_exact(&mut received).unwrap();assert_eq!(received,expected);
        // In-memory peer, no sockets, listeners or real credentials. Actual request frame is only
        // released after the same production handshake gate; invalid identities never receive it.
        let wrong_config=config_from_ca(&read_ca(&untrusted).unwrap()).unwrap();
        for (leaf,trust,address) in [("good",wrong_config,endpoint.address()),("wrong-ip",config.clone(),endpoint.address()),("expired",config.clone(),endpoint.address()),("not-yet-valid",config.clone(),endpoint.address()),("good",config,Ipv4Addr::new(100,64,1,8))]{
            let mut bad=peer(&root,leaf);assert!(negotiate(&mut bad,trust,address).is_err(),"unverified identity {leaf} was accepted");
            let mut app=[0;64];let n=bad.server.reader().read(&mut app);assert!(matches!(&n,Ok(0))||n.is_err(),"application bytes reached unverified private server");
        }
    }

    #[cfg(windows)]
    #[test]
    fn verified_loopback_tls_chain_san_expiry_before_application_bytes(){
        let root=std::path::PathBuf::from(std::env::var_os("BIBLEDESK_TLS_CLIENT_FIXTURE_ROOT").expect("Generate the exact disposable TLS fixtures first."));
        let ca=read_ca(&root.join("trusted.ca.pem")).unwrap();let wrong=read_ca(&root.join("untrusted.ca.pem")).unwrap();
        let config=config_from_ca(&ca).unwrap();let wrong_config=config_from_ca(&wrong).unwrap();
        let endpoint=Endpoint::secure("45819",root.join("trusted.ca.pem").to_str().unwrap()).unwrap();
        assert_eq!(endpoint.origin(),"https://127.0.0.1:45819");
        let mut good=peer(&root,"good");let mut client=negotiate(&mut good,config.clone(),Ipv4Addr::LOCALHOST).expect("trusted IP-SAN leaf must verify");
        client.writer().write_all(b"fictional-only application marker").unwrap();
        while client.wants_write(){client.write_tls(&mut good).unwrap();}
        let mut app=vec![0;b"fictional-only application marker".len()];good.server.reader().read_exact(&mut app).unwrap();
        assert_eq!(&app[..],b"fictional-only application marker");
        for (leaf,trust) in [("good",wrong_config),("wrong-ip",config.clone()),("expired",config)]{
            let mut bad=peer(&root,leaf);assert!(negotiate(&mut bad,trust,Ipv4Addr::LOCALHOST).is_err(),"bad identity {leaf} accepted");
            let mut app=[0;64];let n=bad.server.reader().read(&mut app);
            assert!(matches!(&n,Ok(0))||n.is_err(),"application bytes reached unverified server");
        }
    }
}
