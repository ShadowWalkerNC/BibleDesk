"""Independent C1 loopback TLS review process acceptance.
No global trust change, no real identities or credentials, no external network.
Exact candidate SHA required. Fresh local CA and disposable certs/database/ports only.
"""
import argparse,datetime,hashlib,http.client,json,pathlib,secrets,socket,ssl,subprocess,tempfile,time,warnings
from cryptography import x509
from cryptography.hazmat.primitives import hashes,serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID,ExtendedKeyUsageOID
import ipaddress

def digest(p):return hashlib.sha256(p.read_bytes()).hexdigest().upper()
def check(ok,label):
    if not ok:raise AssertionError(label)
    passed.append(label);print("PASS",label,flush=True)
def keep(v):
    raw_secrets.add(v.encode() if isinstance(v,str) else v);return v
def port_allocate():
    with socket.socket() as s:s.bind(("127.0.0.1",0));return s.getsockname()[1]
def ca_create(label):
    key=ec.generate_private_key(ec.SECP256R1())
    name=x509.Name([x509.NameAttribute(NameOID.COMMON_NAME,label)])
    now=datetime.datetime.now(datetime.timezone.utc)
    cert=(x509.CertificateBuilder().subject_name(name).issuer_name(name).public_key(key.public_key()).serial_number(x509.random_serial_number()).not_valid_before(now-datetime.timedelta(days=1)).not_valid_after(now+datetime.timedelta(days=2)).add_extension(x509.BasicConstraints(ca=True,path_length=0),critical=True).add_extension(x509.KeyUsage(digital_signature=True,content_commitment=False,key_encipherment=False,data_encipherment=False,key_agreement=False,key_cert_sign=True,crl_sign=True,encipher_only=False,decipher_only=False),critical=True).sign(key,hashes.SHA256()))
    path=fixture/(label+".ca.pem");path.write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    return key,cert,path
def leaf_create(label,ca_key,ca_cert,san,expired=False):
    key=ec.generate_private_key(ec.SECP256R1())
    now=datetime.datetime.now(datetime.timezone.utc)
    start=now-datetime.timedelta(days=2 if expired else 1)
    end=now-datetime.timedelta(days=1) if expired else now+datetime.timedelta(days=1)
    cert=(x509.CertificateBuilder().subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME,label)])).issuer_name(ca_cert.subject).public_key(key.public_key()).serial_number(x509.random_serial_number()).not_valid_before(start).not_valid_after(end).add_extension(x509.BasicConstraints(ca=False,path_length=None),critical=True).add_extension(x509.SubjectAlternativeName([x509.IPAddress(ipaddress.ip_address(san))]),critical=False).add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]),critical=False).sign(ca_key,hashes.SHA256()))
    cert_path=fixture/(label+".cert.pem");cert_path.write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    key_path=fixture/(label+".key.pem");raw_key=key.private_bytes(serialization.Encoding.PEM,serialization.PrivateFormat.PKCS8,serialization.NoEncryption());key_path.write_bytes(raw_key);keep(raw_key)
    return cert_path,key_path
def ssl_context(ca):
    ctx=ssl.create_default_context(ssl.Purpose.SERVER_AUTH,cafile=str(ca))
    assert ctx.check_hostname and ctx.verify_mode==ssl.CERT_REQUIRED
    ctx.set_alpn_protocols(["http/1.1"])
    return ctx
def request_raw(method,path,headers,body=b"",ctx=None,hostname="127.0.0.1"):
    header_list=[(str(k),str(v)) for k,v in headers]
    raw=(f"{method} {path} HTTP/1.1\r\n"+"".join(f"{k}: {v}\r\n" for k,v in header_list)+f"Content-Length: {len(body)}\r\nConnection: close\r\n\r\n").encode("ascii")+body
    with socket.create_connection(("127.0.0.1",port),timeout=8) as sock:
        sock.settimeout(20)
        if ctx is not None:
            with ctx.wrap_socket(sock,server_hostname=hostname) as tls:
                assert tls.version() in ("TLSv1.2","TLSv1.3")
                tls.sendall(raw)
                r=http.client.HTTPResponse(tls);r.begin();data=r.read(2000000);return r.status,dict(r.getheaders()),data
        sock.sendall(raw)
        r=http.client.HTTPResponse(sock);r.begin();data=r.read(2000000);return r.status,dict(r.getheaders()),data
def canonical(tls=True):
    authority=f"127.0.0.1:{port}"
    return [("Host",authority),("Origin",("https" if tls else "http")+"://"+authority),("Content-Type","application/json")]
def api(action,fields=None,token=None,want=200,ctx=None,tls=True):
    h=canonical(tls)
    if token:h.append(("Authorization","Bearer "+token))
    status,_,body=request_raw("POST","/api",h,json.dumps({"action":action,**(fields or {})}).encode(),ctx)
    if status!=want:raise AssertionError(f"{action} expected {want}, got {status}")
    try:return json.loads(body)
    except (ValueError,UnicodeDecodeError):return {}
def start(db,cert=None,key=None,require_ready=True):
    global proc,port
    if proc is not None:raise AssertionError("Owned process already running")
    port=port_allocate()
    cmd=[str(exe),"serve",str(db),str(port)] if cert is None else [str(exe),"serve-tls-loopback",str(db),str(port),str(cert),str(key)]
    log=fixture/f"service-{len(logs):03d}.log";logs.append(log)
    with log.open("wb") as out:proc=subprocess.Popen(cmd,stdout=out,stderr=subprocess.STDOUT,creationflags=flags)
    deadline=time.monotonic()+20
    while time.monotonic()<deadline:
        if proc.poll() is not None:
            if not require_ready:return False
            raise AssertionError("Owned service exited before readiness")
        # Exact command-specific expected owned process readiness marker. A socket is polled only after this.
        ready=ready_plain if cert is None else ready_tls
        if ready.format(port=port) in log.read_text("utf-8",errors="replace"):return True
        time.sleep(.08)
    raise AssertionError("Owned service readiness timeout")
def stop():
    global proc
    if proc is None:return
    p=proc;proc=None
    if p.poll() is None:
        p.terminate()
        try:p.wait(timeout=10)
        except subprocess.TimeoutExpired:p.kill();p.wait(timeout=5)
def refused_start(db,cert,key,label):
    global proc,port
    if proc is not None:raise AssertionError("Stop owned process first")
    port=port_allocate();local_port=port
    log=fixture/f"refuse-{len(logs):03d}.log";logs.append(log)
    with log.open("wb") as out:proc=subprocess.Popen([str(exe),"serve-tls-loopback",str(db),str(port),str(cert),str(key)],stdout=out,stderr=subprocess.STDOUT,creationflags=flags)
    opened=False;deadline=time.monotonic()+10
    try:
        while time.monotonic()<deadline and proc.poll() is None:
            try:
                with socket.create_connection(("127.0.0.1",port),timeout=.1):opened=True
            except OSError:pass
            if opened:break
            time.sleep(.03)
        assert proc.poll() is not None and proc.returncode!=0 and not opened,label+" or listener present"
        out=log.read_text("utf-8",errors="replace")
        assert ready_tls.format(port=port) not in out
        assert "TLS configuration is unavailable." in out,"missing safe configuration error"
        check(not db.exists(),label+" before listen and DB creation")
    finally:stop()
    with socket.socket() as s:s.bind(("127.0.0.1",local_port))
def tls_reject(ctx,name,hostname="127.0.0.1"):
    try:
        with socket.create_connection(("127.0.0.1",port),timeout=5) as s:
            with ctx.wrap_socket(s,server_hostname=hostname):raise AssertionError("Unexpected verified TLS handshake: "+name)
    except ssl.SSLCertVerificationError:check(True,name)
def expired_or_wrong_san(cert,key,name):
    path=fixture/(name.replace(" ","-")+".sqlite")
    if start(path,cert,key,require_ready=False):
        tls_reject(ctx,name)
    else:
        check(not path.exists(),name+" startup rejected before DB creation")
    stop()
def wrong_header(headers,expected=(404,),label="wrong header"):
    # Deliberately malformed body; valid request authority/origin would reach JSON rejection,
    # whereas this request must hit transport guard first (or parser-level rejection for malformed headers).
    try:status,_,_=request_raw("POST","/api",headers,b"{",ctx)
    except (http.client.RemoteDisconnected,ConnectionResetError,ssl.SSLEOFError):
        if 400 not in expected:raise
        check(True,label+" (parser closed)")
        return
    check(status in expected,label)
def owned_loopback_only():
    # Windows read-only process socket listing. Keep unrelated rows private.
    found=subprocess.run(["netstat.exe","-ano","-p","tcp"],capture_output=True,text=True,timeout=15,creationflags=flags)
    assert found.returncode==0,"Cannot inspect owned listener"
    rows=[]
    for line in found.stdout.splitlines():
        columns=line.split()
        if len(columns)>=5 and columns[0].upper()=="TCP" and columns[-1]==str(proc.pid) and columns[-2].upper()=="LISTENING":
            rows.append(columns[1])
    return rows==[f"127.0.0.1:{port}"]
def bootstrap(db,user):
    p=subprocess.run([str(exe),"bootstrap",str(db),user,"Synthetic TLS church"],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=30,creationflags=flags)
    outputs.append(p.stdout)
    assert p.returncode==0,"synthetic bootstrap failed"
    return p.stdout.decode("utf-8").strip().split()[-1]

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("--exe",required=True,type=pathlib.Path)
parser.add_argument("--sha256",required=True)
parser.add_argument("--tls-ready",default="Local church TLS review: https://127.0.0.1:{port}",help="Set to exact implemented readiness message")
parser.add_argument("--plain-ready",default="Local church review: http://127.0.0.1:{port}")
args=parser.parse_args()
exe=args.exe.resolve(strict=True)
if digest(exe)!=args.sha256.upper():raise SystemExit("Exact candidate hash mismatch")
ready_tls,ready_plain=args.tls_ready,args.plain_ready
flags=getattr(subprocess,"CREATE_NO_WINDOW",0)
root=pathlib.Path(__file__).resolve().parent
passed=[];raw_secrets=set();outputs=[];logs=[];proc=None;skips=[]
with tempfile.TemporaryDirectory(prefix="c1-fictional-",dir=root) as scratch:
    fixture=pathlib.Path(scratch).resolve()
    ca_key,ca_cert,ca_path=ca_create("Synthetic-CA")
    _,_,wrong_ca_path=ca_create("Wrong-synthetic-CA")
    cert,key=leaf_create("synthetic-loopback",ca_key,ca_cert,"127.0.0.1")
    other_cert,other_key=leaf_create("wrong-SAN",ca_key,ca_cert,"127.0.0.2")
    expired_cert,expired_key=leaf_create("expired",ca_key,ca_cert,"127.0.0.1",True)
    ctx=ssl_context(ca_path)
    owner="qa-owner-"+secrets.token_hex(5);member="qa-member-"+secrets.token_hex(5)
    pw=keep("SyntheticPassword-"+secrets.token_hex(18))
    bad=fixture/"malformed.pem";bad.write_text("fixture not a certificate",encoding="utf-8")
    try:
        refused_start(fixture/"bad-cert-db.sqlite",bad,key,"malformed certificate refused")
        refused_start(fixture/"missing-cert-db.sqlite",fixture/"missing.pem",key,"missing certificate refused")
        refused_start(fixture/"wrong-key-db.sqlite",cert,other_key,"mismatched private key refused")
        refused_start(fixture/"bad-key-db.sqlite",cert,bad,"malformed private key refused")
        expired_or_wrong_san(other_cert,other_key,"wrong SAN certificate")
        expired_or_wrong_san(expired_cert,expired_key,"expired certificate")
        db=fixture/"tls-v3.sqlite"
        start(db,cert,key)
        check(owned_loopback_only(),"actual owned TLS process listens only on 127.0.0.1")
        status,h,body=request_raw("GET","/",[("Host",f"127.0.0.1:{port}")],ctx=ctx)
        check(status==200 and {k.lower():v for k,v in h.items()}.get("cache-control","").lower()=="no-store" and b"BibleDesk" in body and "content-security-policy" in {k.lower() for k in h},"verified HTTPS handshake with custom CA, Church HTML and security headers")
        tls_reject(ssl_context(wrong_ca_path),"wrong CA rejected by isolated client")
        tls_reject(ctx,"wrong hostname rejected without global trust or DNS lookup","wrong.invalid")
        with socket.create_connection(("127.0.0.1",port),timeout=5) as sock:
            sock.settimeout(3);sock.sendall(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            try:data=sock.recv(1024)
            except (OSError,TimeoutError):data=b""
            check(not data.startswith(b"HTTP/1.1 200") and b"Your church, together" not in data,"plain HTTP to TLS port never returns application success")
        # Test-only per-process legacy client settings, not server/system policy.
        if hasattr(ssl.TLSVersion,"TLSv1_1"):
            try:
                with warnings.catch_warnings():
                    warnings.simplefilter("ignore",DeprecationWarning)
                    old=ssl_context(ca_path);old.minimum_version=old.maximum_version=ssl.TLSVersion.TLSv1_1
                    old.set_ciphers("DEFAULT:@SECLEVEL=0")
                with socket.create_connection(("127.0.0.1",port),timeout=5) as s:
                    with old.wrap_socket(s,server_hostname="127.0.0.1"):raise AssertionError("TLS1.1 was accepted")
            except ssl.SSLError as e:
                if getattr(e,"reason",None) in {"NO_CIPHERS_AVAILABLE","NO_PROTOCOLS_AVAILABLE"}:
                    skips.append("TLS1.1 client unsupported locally; no server rejection claim");print("SKIP",skips[-1],flush=True)
                else:check(True,"legacy TLS1.1 handshake rejected")
        else:skips.append("Python TLS1.1 client unavailable")
        # Transport guard must reject a malformed JSON body before parsing when Host/Origin/forwarding wrong.
        good=canonical()
        valid_bad_status,_,_=request_raw("POST","/api",good,b"{",ctx)
        check(valid_bad_status in (400,422),"correct transport malformed JSON reaches ordinary JSON rejection")
        authority=f"127.0.0.1:{port}";origin=f"https://{authority}"
        for label,host in [("alias",f"localhost:{port}"),("suffix",authority+".invalid"),("wrong port","127.0.0.1:1"),("wrong authority","wrong.invalid"),("comma list",authority+",wrong.invalid")]:
            wrong_header([("Host",host),("Origin",origin),("Content-Type","application/json")],(400,404) if label in {"suffix","comma list"} else (404,),label="Host "+label+" denied before body")
        wrong_header(good+[("Host",authority)],(400,404),"duplicate Host denied (HTTP parser or guard)")
        wrong_header([x for x in good if x[0]!="Host"],(400,404),"missing Host denied (HTTP parser or guard)")
        wrong_header([x for x in good if x[0]!="Origin"],label="missing Origin denied before body")
        for label,origin_bad in [("null","null"),("http","http://"+authority),("wrong host",f"https://localhost:{port}"),("wrong port","https://127.0.0.1:1"),("trailing slash",origin+"/")]:
            wrong_header([("Host",authority),("Origin",origin_bad),("Content-Type","application/json")],label="Origin "+label+" denied before body")
        wrong_header(good+[("Origin",origin)],(400,404),"duplicate Origin denied (HTTP parser or guard)")
        for name,value in [("Forwarded",f"for=127.0.0.1;proto=https;host={authority}"),("X-Forwarded-For","127.0.0.1"),("X-Forwarded-Proto","https"),("X-Forwarded-Host",authority),("X-Forwarded-Port",str(port)),("X-Real-IP","127.0.0.1")]:
            wrong_header(good+[(name,value)],label=name+" spoof refused before JSON")
        status,_,_=request_raw("GET","/",[("Host","wrong.invalid")],ctx=ctx)
        check(status==404,"wrong Host denied on static route")
        status,_,_=request_raw("GET","/",[("Host",authority),("Origin","https://wrong.invalid")],ctx=ctx)
        check(status==404,"wrong explicit GET Origin denied on static route")
        status,_,_=request_raw("POST",origin+"/api",good,b"{",ctx)
        check(status in (400,404),"absolute-form URI denied before application body")
        api("register",dict(username=owner,password=pw),ctx=ctx)
        api("register",dict(username=member,password=pw),ctx=ctx)
        o=keep(api("login",dict(username=owner,password=pw),ctx=ctx)["token"])
        m=keep(api("login",dict(username=member,password=pw),ctx=ctx)["token"])
        # No credentials ever sent to an unauthentic TLS connection (all remaining checks ctx verifies).
        stop();church=bootstrap(db,owner);start(db,cert,key)
        check(api("church",dict(church=church),o,ctx=ctx)["role"]=="Owner","actual synthetic authenticated owner API over verified TLS")
        api("church",dict(church=church),m,want=404,ctx=ctx)
        check(True,"actual outsider denied over same verified TLS")
        duplicate_auth=canonical()+[("Authorization","Bearer "+o),("Authorization","Bearer "+m)]
        status,_,_=request_raw("POST","/api",duplicate_auth,json.dumps({"action":"my_churches"}).encode(),ctx)
        check(status in (400,404),"ambiguous duplicate bearer denied")
        api("logout",token=o,ctx=ctx);api("my_churches",token=o,want=404,ctx=ctx)
        check(True,"verified TLS current logout invalidates token")
        port_tls=port;stop()
        with socket.socket() as s:s.bind(("127.0.0.1",port_tls))
        check(True,"owned TLS service stopped and port released")
        plain=fixture/"plain-v3.sqlite";start(plain)
        check(owned_loopback_only(),"actual unchanged HTTP process listens only on 127.0.0.1")
        status,_,body=request_raw("GET","/",[("Host",f"127.0.0.1:{port}")])
        check(status==200 and b"BibleDesk" in body,"existing explicit loopback HTTP serve still works")
        api("my_churches",want=404,tls=False)
        port_plain=port;stop()
        with socket.socket() as s:s.bind(("127.0.0.1",port_plain))
        check(True,"owned legacy HTTP service stopped and port released")
        all_output=b"\n".join(outputs+[p.read_bytes() for p in logs])
        check(all(x not in all_output for x in raw_secrets) and b"BEGIN PRIVATE KEY" not in all_output,"no raw synthetic passwords/bearers/private PEM in service output")
    finally:stop()
result=root/("C1-RESULT-"+args.sha256.lower()[:12]+".json")
if result.exists():raise SystemExit("Earlier result exists; preserve exact evidence")
result.write_text(json.dumps({"candidate_sha256":digest(exe),"scope":"synthetic local verified TLS and transport header checks, no browser/global CA/hosting","passed":passed,"count":len(passed),"skipped":skips},indent=2)+"\n",encoding="utf-8")
print(f"{len(passed)} independent checks passed; {len(skips)} skipped")
