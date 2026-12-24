"""Independent B2b legacy encrypted backup process acceptance.
Explicit verified candidate, prior v37b legacy and v39 typed service hashes.
Fictional disposable local databases only; no user profile/migration or external network.
"""
import argparse, copy, hashlib, json, pathlib, secrets, socket, sqlite3, subprocess, tempfile, time
from contextlib import closing
import urllib.request, urllib.error

def digest(p):return hashlib.sha256(p.read_bytes()).hexdigest().upper()
def assert_candidate(p,h):
    p=p.resolve(strict=True)
    if not p.is_file() or digest(p)!=h.upper():raise SystemExit("Exact executable hash mismatch")
    return p
def check(ok,label):
    if not ok:raise AssertionError(label)
    passed.append(label); print("PASS",label,flush=True)
def keep(x):
    raw_secrets.add(x.encode() if isinstance(x,str) else x);return x
def req(action,fields=None,token=None,want=200):
    headers={"Content-Type":"application/json","Origin":origin}
    if token:headers["Authorization"]="Bearer "+token
    q=urllib.request.Request(origin+"/api",json.dumps({"action":action,**(fields or {})}).encode(),headers)
    try:
        with http.open(q,timeout=30) as r:status,body=r.status,r.read()
    except urllib.error.HTTPError as e:status,body=e.code,e.read()
    if status!=want:raise AssertionError(f"{action}: expected {want}, got {status}")
    try:return json.loads(body)
    except (UnicodeDecodeError,json.JSONDecodeError):return {}
def start(db,binary=None):
    global proc,origin
    if proc is not None:raise AssertionError("Owned service already started")
    with socket.socket() as s:s.bind(("127.0.0.1",0));port=s.getsockname()[1]
    origin=f"http://127.0.0.1:{port}"
    log=fixture/f"service-{len(logs):03d}.log";logs.append(log)
    with log.open("wb") as f:proc=subprocess.Popen([str(binary or exe),"serve",str(db),str(port)],stdout=f,stderr=subprocess.STDOUT,creationflags=flags)
    deadline=time.monotonic()+20
    while time.monotonic()<deadline:
        if proc.poll() is not None:raise AssertionError("Owned service exited")
        if f"Local church review: {origin}" in log.read_text("utf-8",errors="replace"):
            try:
                with http.open(origin,timeout=.5) as r:
                    if r.status==200:return
            except OSError:pass
        time.sleep(.1)
    raise AssertionError("Owned service not ready")
def stop():
    global proc
    if proc is None:return
    p=proc;proc=None
    if p.poll() is None:
        p.terminate()
        try:p.wait(timeout=15)
        except subprocess.TimeoutExpired:p.kill();p.wait(timeout=5)
def operator(arguments,password=None,want=True,binary=None):
    if proc is not None:raise AssertionError("Operator requires stopped synthetic service")
    p=subprocess.run([str(binary or exe),*map(str,arguments)],input=password,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=90,creationflags=flags)
    outputs.append(p.stdout)
    if (p.returncode==0)!=want:
        raise AssertionError(f"Operator {arguments[0]}: expected {'success' if want else 'failure'}, got {p.returncode}")
    return p.stdout
def bootstrap(user,label):
    out=operator(["bootstrap",source,user,label],binary=legacy).decode("utf-8").strip().split()[-1]
    if len(out)!=32 or any(c not in "0123456789abcdef" for c in out):raise AssertionError("Invalid fixture church ID")
    return out
def login(user):
    return keep(req("login",dict(username=user,password=account_password))["token"])
def invitation(church,recipient,issuer):
    return keep(req("issue",dict(church=church,recipient=recipient,role="Member",ttl=3600),issuer)["token"])
def legacy_state(p):
    if proc is not None:raise AssertionError("Inspect stopped synthetic DB only")
    with closing(sqlite3.connect(p)) as c:
        version=c.execute("PRAGMA user_version").fetchone()[0]
        schema=c.execute("SELECT name,sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY name").fetchall()
        singleton,marker,body=c.execute("SELECT singleton,version,state FROM church_state").fetchone()
        integrity=c.execute("PRAGMA integrity_check").fetchone()[0]
    return dict(version=version,schema=schema,singleton=singleton,marker=marker,body=json.loads(body),integrity=integrity)
def v2_state(p):
    if proc is not None:raise AssertionError("Inspect stopped synthetic DB only")
    with closing(sqlite3.connect(p)) as c:
        return (c.execute("PRAGMA user_version").fetchone()[0],c.execute("SELECT username,account_id,password_hash,disabled FROM accounts ORDER BY username").fetchall(),c.execute("SELECT count(*) FROM sessions").fetchone()[0],json.loads(c.execute("SELECT state FROM church_state WHERE singleton=1 AND version=2").fetchone()[0]))
def invocations(action,inp,out,password,want=True,binary=None):
    return operator([action,inp,out,"--passphrase-stdin"],password,want,binary)
def unchanged_directory(before):
    # A failed command must not leave output or plaintext staging in the fixture.
    return {x.name for x in fixture.iterdir()}==before
def reject_restore(name,blob,password,action="restore-legacy"):
    malformed=fixture/f"{name}.bk"
    malformed.write_bytes(blob)
    destination=fixture/f"{name}.sqlite"
    before={x.name for x in fixture.iterdir()}
    invocations(action,malformed,destination,password,False)
    check(not destination.exists() and unchanged_directory(before),name+" rejected without destination or staging")
def read_header(data):
    assert len(data)>=77
    size=int.from_bytes(data[53:61],"big")
    return data[:8],data[8],data[9:41],data[41:53],size
def flip(data,offset):
    b=bytearray(data);b[offset]^=1;return bytes(b)

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("--exe",required=True,type=pathlib.Path)
parser.add_argument("--sha256",required=True)
parser.add_argument("--legacy-exe",required=True,type=pathlib.Path)
parser.add_argument("--legacy-sha256",required=True)
parser.add_argument("--v39-exe",required=True,type=pathlib.Path)
parser.add_argument("--v39-sha256",required=True)
args=parser.parse_args()
exe=assert_candidate(args.exe,args.sha256)
legacy=assert_candidate(args.legacy_exe,args.legacy_sha256)
v39=assert_candidate(args.v39_exe,args.v39_sha256)
flags=getattr(subprocess,"CREATE_NO_WINDOW",0)
http=urllib.request.build_opener(urllib.request.ProxyHandler({}))
root=pathlib.Path(__file__).resolve().parent
raw_secrets=set();outputs=[];logs=[];passed=[];proc=None
with tempfile.TemporaryDirectory(prefix="b2b-fictional-",dir=root) as scratch:
    fixture=pathlib.Path(scratch).resolve()
    source=fixture/"source-v1.sqlite"; b1=fixture/"legacy-one.bdcb";b2=fixture/"legacy-two.bdcb"; restored=fixture/"restored-v1.sqlite"
    account_password=keep("FixturePassword-"+secrets.token_hex(20))
    passphrase=keep(("FixtureRecovery-"+secrets.token_hex(24)).encode())
    wrong=keep(("WrongRecovery-"+secrets.token_hex(24)).encode())
    users={k:"qa-"+k+"-"+secrets.token_hex(5) for k in ("owner","member","other","disabled")}
    public_title="Fictional-sermon-"+secrets.token_hex(10)
    prayer_title="Fictional-prayer-"+secrets.token_hex(10)
    prayer_body="Fictional-prayer-body-"+secrets.token_hex(10)
    try:
        start(source,legacy)
        tokens={}
        for label,user in users.items():
            req("register",dict(username=user,password=account_password));tokens[label]=login(user)
        stop()
        church=bootstrap(users["owner"],"Fictional church north")
        other_church=bootstrap(users["other"],"Fictional church south")
        operator(["account-disable",source,users["disabled"]],binary=legacy)
        start(source,legacy)
        terminal=invitation(church,users["member"],tokens["owner"])
        req("redeem",dict(church=church,token=terminal,accepted=True),tokens["member"])
        pending=invitation(church,users["other"],tokens["owner"])
        group=req("group_create",dict(church=church,name="Fictional small group"),tokens["owner"])["id"]
        req("group_member",dict(church=church,group=group,recipient=users["member"],add=True),tokens["owner"])
        prayer=req("create_shared_prayer",dict(church=church,visibility="Group",group=group,consent=True,title=prayer_title,body=prayer_body,country="US"),tokens["member"])
        pub=req("draft",dict(church=church,kind="Sermon",title=public_title,body="Fictional sermon body.",edition="ASV",verse="John 3:16",scheduled_at=1800000000),tokens["owner"])
        req("publish",dict(church=church,id=pub["id"],revision=pub["revision"],published=True),tokens["owner"])
        before_prayer=req("shared_prayer",dict(church=church,id=prayer["id"]),tokens["member"])
        before_read=req("read",dict(church=church,id=pub["id"],include_schedule=True),tokens["member"])
        req("preview_invite",dict(church=church,token=pending),tokens["other"])
        check(True,"actual accepted prior v37b created two fictional churches, roles, group prayer, dated sermon, pending invite")
        stop()
        source_hash=digest(source);original=legacy_state(source)
        check(original["version"]==0 and original["singleton"]==original["marker"]==1 and len(original["schema"])==1 and len(original["body"]["sessions"])>=3 and original["integrity"]=="ok","actual v1 exact singleton schema and active sessions")
        invocations("backup-legacy",source,b1,passphrase+b"\n")
        invocations("backup-legacy",source,b2,passphrase+b"\r\n")
        a,b=b1.read_bytes(),b2.read_bytes()
        m1,k1,s1,n1,l1=read_header(a);m2,k2,s2,n2,l2=read_header(b)
        check(m1==m2==b"BDCHBK01" and k1==k2==1 and l1==len(a)-61 and l2==len(b)-61,"legacy-only kind1 fixed authenticated envelopes")
        check(a!=b and s1!=s2 and n1!=n2,"same v1 source and passphrase randomized backup")
        markers=[*raw_secrets,users["owner"].encode(),prayer_title.encode(),prayer_body.encode(),public_title.encode()]
        check(all(x not in a and x not in b for x in markers),"legacy ciphertext does not expose recognizable account/prayer/sermon or raw credentials")
        check(digest(source)==source_hash,"legacy source byte unchanged after backup")
        refused=fixture/"ordinary-v1-denied.bdcb";before={x.name for x in fixture.iterdir()}
        invocations("backup",source,refused,passphrase,False)
        check(not refused.exists() and unchanged_directory(before) and digest(source)==source_hash,"ordinary typed-v2 backup refuses v1 and does not migrate")
        saved=digest(b1);invocations("backup-legacy",source,b1,passphrase,False)
        check(digest(b1)==saved,"legacy backup refuses existing output")
        occupied=fixture/"occupied.sqlite";occupied.write_bytes(b"fixture-preserve-destination")
        invocations("restore-legacy",b1,occupied,passphrase,False)
        check(occupied.read_bytes()==b"fixture-preserve-destination","legacy restore refuses existing output")
        reject_restore("legacy-wrong-passphrase",a,wrong)
        reject_restore("legacy-kind-tamper",flip(a,8),passphrase)
        reject_restore("legacy-kind-cross-command",a,passphrase,"restore")
        changed_kind=a[:8]+b"\x02"+a[9:]
        reject_restore("legacy-forged-v2-kind",changed_kind,passphrase,"restore")
        reject_restore("legacy-ciphertext-tamper",flip(a,61),passphrase)
        reject_restore("legacy-tag-tamper",flip(a,len(a)-1),passphrase)
        reject_restore("legacy-truncated",a[:-1],passphrase)
        reject_restore("legacy-trailing",a+b"x",passphrase)
        reject_restore("legacy-oversized-length",a[:53]+(2**64-1).to_bytes(8,"big")+a[61:],passphrase)
        # Malformed legacy source schema and typed auth rejected, not repaired.
        malformed=fixture/"legacy-extra-table.sqlite";malformed.write_bytes(source.read_bytes())
        with closing(sqlite3.connect(malformed)) as c:c.execute("CREATE TABLE unexpected(x TEXT)");c.commit()
        malformed_hash=digest(malformed);dest=fixture/"malformed.bdcb";before={x.name for x in fixture.iterdir()}
        invocations("backup-legacy",malformed,dest,passphrase,False)
        check(not dest.exists() and digest(malformed)==malformed_hash and unchanged_directory(before),"legacy unknown extra schema rejected unchanged")
        damaged=fixture/"legacy-invalid-auth.sqlite";damaged.write_bytes(source.read_bytes())
        with closing(sqlite3.connect(damaged)) as c:
            body=json.loads(c.execute("SELECT state FROM church_state WHERE singleton=1").fetchone()[0])
            body["accounts"][users["owner"]]["hash"]="invalid-phc"
            c.execute("UPDATE church_state SET state=? WHERE singleton=1",(json.dumps(body),));c.commit()
        damaged_hash=digest(damaged);dest=fixture/"invalid-auth.bdcb";before={x.name for x in fixture.iterdir()}
        invocations("backup-legacy",damaged,dest,passphrase,False)
        check(not dest.exists() and digest(damaged)==damaged_hash and unchanged_directory(before),"legacy corrupt auth refused without mutation")
        invocations("restore-legacy",b1,restored,passphrase)
        new=legacy_state(restored)
        check(new["version"]==0 and new["schema"]==original["schema"] and new["singleton"]==new["marker"]==1 and new["integrity"]=="ok","fresh decrypted legacy DB exact prior schema and integrity")
        expected=copy.deepcopy(original["body"]);expected["sessions"]={}
        n=0
        for pair in expected["directory"]["invites"]:
            if pair[1]["status"]=="Pending":pair[1]["status"]="Revoked";n+=1
        check(n>=1 and new["body"]==expected,"legacy typed data exactly preserved except empty sessions and revoked pending invites")
        check(digest(source)==source_hash,"all restore and rejection operations leave original v1 unchanged")
        start(restored,legacy)
        for t in tokens.values():req("my_churches",token=t,want=404)
        req("login",dict(username=users["disabled"],password=account_password),want=404)
        owner=login(users["owner"]);member=login(users["member"]);other=login(users["other"])
        check(req("church",dict(church=church),owner)["role"]=="Owner" and req("church",dict(church=church),member)["role"]=="Member" and req("church",dict(church=other_church),other)["role"]=="Owner","exact prior v37b opens restored legacy, fresh login and roles intact")
        req("church",dict(church=church),other,want=404)
        req("shared_prayer",dict(church=church,id=prayer["id"]),other,want=404)
        check(req("shared_prayer",dict(church=church,id=prayer["id"]),member)==before_prayer,"old service group-scoped prayer exact view, other tenant denied")
        check(req("read",dict(church=church,id=pub["id"],include_schedule=True),member)==before_read,"old service dated sermon exact Scripture preserved")
        for action in ("preview_invite","redeem"):
            fields=dict(church=church,token=pending)
            if action=="redeem":fields["accepted"]=True
            req(action,fields,other,want=404)
        req("preview_invite",dict(church=church,token=terminal),member,want=404)
        check(True,"old sessions, disabled login and old pending/redeemed invite replay denied by prior service")
        stop()
        check(digest(source)==source_hash,"original legacy v1 byte unchanged after old service restored workflows")
        # Only changed kind-parser seam for already-verified typed-v2 wire format.
        v2=fixture/"existing-v39.sqlite"
        start(v2,v39)
        req("register",dict(username="qa-v2-"+secrets.token_hex(6),password=account_password))
        stop()
        v2hash=digest(v2);v2orig=v2_state(v2)
        old_envelope=fixture/"previous-v39-kind2.bdcb"
        invocations("backup",v2,old_envelope,passphrase,binary=v39)
        old_bytes=old_envelope.read_bytes()
        check(read_header(old_bytes)[1]==2,"exact previous v39 produces ordinary kind2 backup")
        dest=fixture/"cannot-legacy-backup-v2.bdcb";before={x.name for x in fixture.iterdir()}
        invocations("backup-legacy",v2,dest,passphrase,False)
        check(not dest.exists() and digest(v2)==v2hash and unchanged_directory(before),"legacy backup refuses v2; no downgrade")
        reject_restore("typed-v2-cross-command",old_bytes,passphrase)
        typed_restored=fixture/"v39-ordinary-restored-by-candidate.sqlite"
        invocations("restore",old_envelope,typed_restored,passphrase)
        check(v2_state(typed_restored)==v2orig,"candidate ordinary restore reads exact prior v39 kind2 wire format")
        new_envelope=fixture/"candidate-kind2.bdcb"
        invocations("backup",v2,new_envelope,passphrase)
        check(read_header(new_envelope.read_bytes())[1]==2,"candidate ordinary backup still kind2")
        typed_old_restore=fixture/"candidate-ordinary-restored-by-v39.sqlite"
        invocations("restore",new_envelope,typed_old_restore,passphrase,binary=v39)
        check(v2_state(typed_old_restore)==v2orig and digest(v2)==v2hash,"exact prior v39 reads candidate kind2; original v2 unchanged")
        all_output=b"\n".join(outputs+[p.read_bytes() for p in logs])
        check(all(x not in all_output for x in raw_secrets),"no raw recovery passphrases/passwords/bearers/invites in process outputs")
    finally:stop()
result=root/("B2B-RESULT-"+args.sha256.lower()[:12]+".json")
if result.exists():raise SystemExit("Earlier result exists; preserve exact evidence")
result.write_text(json.dumps({"candidate_sha256":digest(exe),"legacy_sha256":digest(legacy),"v39_sha256":digest(v39),"scope":"fictional explicit encrypted v1 backup and fresh v1 rollback, exact old service actual use, changed v2 wire compatibility smoke only","passed":passed,"count":len(passed)},indent=2)+"\n",encoding="utf-8")
print(f"{len(passed)} independent checks passed")
