"""Independent B2 typed-v2-only encrypted backup/restore process acceptance.
Fictional local DB and explicit candidate/legacy hashes only. No user data, external network,
or overwrite. CLI contract: backup DB DEST --passphrase-stdin, restore BACKUP FRESH_DB
--passphrase-stdin. Run after candidate approved for synthetic engineering QA.
"""
import argparse, hashlib, json, pathlib, secrets, socket, sqlite3, subprocess, tempfile, time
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
    out=operator(["bootstrap",source,user,label]).decode("utf-8").strip().split()[-1]
    if len(out)!=32 or any(c not in "0123456789abcdef" for c in out):raise AssertionError("Invalid fixture church ID")
    return out
def login(user):
    return keep(req("login",dict(username=user,password=account_password))["token"])
def invitation(church,recipient,issuer):
    return keep(req("issue",dict(church=church,recipient=recipient,role="Member",ttl=3600),issuer)["token"])
def state(p):
    if proc is not None:raise AssertionError("Inspect stopped synthetic DB only")
    with closing(sqlite3.connect(p)) as c:
        version=c.execute("PRAGMA user_version").fetchone()[0]
        schema=c.execute("SELECT name,sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY name").fetchall()
        accounts=c.execute("SELECT username,account_id,password_hash,disabled FROM accounts ORDER BY username").fetchall()
        sessions=c.execute("SELECT digest,account_id,expires_at FROM sessions ORDER BY digest").fetchall()
        body=json.loads(c.execute("SELECT state FROM church_state WHERE singleton=1 AND version=2").fetchone()[0])
        integrity=c.execute("PRAGMA integrity_check").fetchone()[0]
        fk=c.execute("PRAGMA foreign_key_check").fetchall()
    return dict(version=version,schema=schema,accounts=accounts,sessions=sessions,body=body,integrity=integrity,fk=fk)
def invocations(action,inp,out,password,want=True):
    return operator([action,inp,out,"--passphrase-stdin"],password,want)
def unchanged_directory(before):
    # A failed command must not leave output or plaintext staging in the fixture.
    return {x.name for x in fixture.iterdir()}==before
def reject_restore(name,blob,password):
    malformed=fixture/f"{name}.bk"
    malformed.write_bytes(blob)
    destination=fixture/f"{name}.sqlite"
    before={x.name for x in fixture.iterdir()}
    invocations("restore",malformed,destination,password,False)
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
parser.add_argument("--legacy-exe",type=pathlib.Path,required=True,help="Exact accepted v37b local-only service for actual v1 rejection fixture")
parser.add_argument("--legacy-sha256",required=True)
args=parser.parse_args()
exe=assert_candidate(args.exe,args.sha256)
legacy=assert_candidate(args.legacy_exe,args.legacy_sha256)
flags=getattr(subprocess,"CREATE_NO_WINDOW",0)
http=urllib.request.build_opener(urllib.request.ProxyHandler({}))
root=pathlib.Path(__file__).resolve().parent
raw_secrets=set();outputs=[];logs=[];passed=[];proc=None
with tempfile.TemporaryDirectory(prefix="b2-fictional-",dir=root) as scratch:
    fixture=pathlib.Path(scratch).resolve()
    source=fixture/"source-v2.sqlite"; b1=fixture/"backup-one.bdcb";b2=fixture/"backup-two.bdcb"; restored=fixture/"restored-v2.sqlite"
    account_password=keep("FixturePassword-"+secrets.token_hex(20))
    passphrase=keep(("FixtureRecovery-"+secrets.token_hex(24)).encode())
    wrong=keep(("WrongRecovery-"+secrets.token_hex(24)).encode())
    users={k:"qa-"+k+"-"+secrets.token_hex(5) for k in ("owner","member","other","disabled")}
    public_title="Fictional-title-"+secrets.token_hex(10)
    prayer_title="Fictional-prayer-"+secrets.token_hex(10)
    prayer_body="Fictional-prayer-body-"+secrets.token_hex(10)
    try:
        start(source)
        tokens={}
        for label,user in users.items():
            req("register",dict(username=user,password=account_password));tokens[label]=login(user)
        stop()
        church=bootstrap(users["owner"],"Fictional church north")
        other_church=bootstrap(users["other"],"Fictional church south")
        operator(["account-disable",source,users["disabled"]])
        start(source)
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
        check(True,"fictional v2 actual source has owner/member, separate tenant, disabled account, group prayer, scheduled sermon and pending invitation")
        stop()
        source_hash=digest(source);original=state(source)
        check(original["version"]==2 and len(original["sessions"])>=3 and original["integrity"]=="ok" and not original["fk"],"typed source schema, active sessions and integrity")
        invocations("backup",source,b1,passphrase+b"\n")
        invocations("backup",source,b2,passphrase+b"\r\n")
        a,b=b1.read_bytes(),b2.read_bytes()
        m1,k1,s1,n1,l1=read_header(a);m2,k2,s2,n2,l2=read_header(b)
        check(m1==m2==b"BDCHBK01" and k1==k2==2 and l1==len(a)-61 and l2==len(b)-61,"fixed bounded typed-v2 envelope header")
        check(a!=b and s1!=s2 and n1!=n2,"same source and passphrase yields independent randomized envelopes")
        markers=[*raw_secrets,users["owner"].encode(),prayer_title.encode(),prayer_body.encode(),public_title.encode()]
        check(all(x not in a and x not in b for x in markers),"no recognizable fixture plaintext or raw credentials in encrypted envelopes")
        check(digest(source)==source_hash,"backup leaves original stopped database byte unchanged")
        old=digest(b1);invocations("backup",source,b1,passphrase,False)
        check(digest(b1)==old,"backup refuses existing destination without overwrite")
        occupied=fixture/"occupied.sqlite";occupied.write_bytes(b"fixture-preserve-destination")
        invocations("restore",b1,occupied,passphrase,False)
        check(occupied.read_bytes()==b"fixture-preserve-destination","restore refuses existing destination without overwrite")
        reject_restore("wrong-passphrase",a,wrong)
        reject_restore("bad-header-magic",flip(a,0),passphrase)
        reject_restore("bad-header-kind",flip(a,8),passphrase)
        reject_restore("authenticated-salt-tamper",flip(a,12),passphrase)
        reject_restore("authenticated-nonce-tamper",flip(a,45),passphrase)
        reject_restore("ciphertext-tamper",flip(a,61),passphrase)
        reject_restore("tag-tamper",flip(a,len(a)-1),passphrase)
        reject_restore("truncated",a[:-1],passphrase)
        reject_restore("trailing",a+b"x",passphrase)
        reject_restore("oversized-length",a[:53]+(2**64-1).to_bytes(8,"big")+a[61:],passphrase)
        reject_restore("extra-passphrase-line",a,passphrase+b"\nextra\n")
        short=keep(b"short-fixture");reject_restore("short-passphrase",a,short)
        # Unsupported schema tests use stopped, owned and explicitly synthetic copies only.
        future=fixture/"future.sqlite";future.write_bytes(source.read_bytes())
        with closing(sqlite3.connect(future)) as c:c.execute("PRAGMA user_version=99");c.commit()
        future_hash=digest(future);future_dest=fixture/"future.bdcb";before={x.name for x in fixture.iterdir()}
        invocations("backup",future,future_dest,passphrase,False)
        check(not future_dest.exists() and digest(future)==future_hash and unchanged_directory(before),"unknown future schema refused without mutation")
        old_schema=fixture/"legacy-v1.sqlite"
        start(old_schema,legacy);stop()
        with closing(sqlite3.connect(old_schema)) as c:
            check(c.execute("PRAGMA user_version").fetchone()[0]==0 and c.execute("SELECT version FROM church_state").fetchone()[0]==1,"actual prior service created valid v1 fixture")
        legacy_hash=digest(old_schema);legacy_dest=fixture/"legacy.bdcb";before={x.name for x in fixture.iterdir()}
        invocations("backup",old_schema,legacy_dest,passphrase,False)
        check(not legacy_dest.exists() and digest(old_schema)==legacy_hash and unchanged_directory(before),"v1 is explicitly unsupported in first B2 and unchanged")
        invocations("restore",b1,restored,passphrase)
        new=state(restored)
        check(new["version"]==2 and new["schema"]==original["schema"] and new["integrity"]=="ok" and not new["fk"],"authenticated restore materialized fresh exact v2 schema with integrity and FK checks")
        check(new["accounts"]==original["accounts"] and not new["sessions"],"typed accounts/hash/disabled state preserved and all old session digests revoked")
        # Only invitation state may change in exact copied content.
        old_body=original["body"];new_body=new["body"]
        old_directory=old_body["directory"];new_directory=new_body["directory"]
        old_inv=old_directory["invites"];new_inv=new_directory["invites"]
        assert isinstance(old_inv,list) and isinstance(new_inv,list),"Expected typed map-pairs invite codec"
        import copy
        expected=copy.deepcopy(old_body)
        n=0
        for pair in expected["directory"]["invites"]:
            if pair[1]["status"]=="Pending":pair[1]["status"]="Revoked";n+=1
        check(n>=1 and new_body==expected,"all typed content and terminal invite history preserved; only pending invites revoked")
        check(digest(source)==source_hash,"restore and all failed attempts preserve original source exactly")
        start(restored)
        for t in tokens.values():req("my_churches",token=t,want=404)
        req("login",dict(username=users["disabled"],password=account_password),want=404)
        owner=login(users["owner"]);member=login(users["member"]);other=login(users["other"])
        check(req("church",dict(church=church),owner)["role"]=="Owner" and req("church",dict(church=church),member)["role"]=="Member" and req("church",dict(church=other_church),other)["role"]=="Owner","fresh login and same owner/member/tenant roles")
        req("church",dict(church=church),other,want=404)
        req("shared_prayer",dict(church=church,id=prayer["id"]),other,want=404)
        check(req("shared_prayer",dict(church=church,id=prayer["id"]),member)==before_prayer,"group-scoped restored prayer exact authorized view; other tenant denied")
        check(req("read",dict(church=church,id=pub["id"],include_schedule=True),member)==before_read,"published dated sermon and exact verse read-along preserved")
        for action in ("preview_invite","redeem"):
            fields=dict(church=church,token=pending)
            if action=="redeem":fields["accepted"]=True
            req(action,fields,other,want=404)
        req("preview_invite",dict(church=church,token=terminal),member,want=404)
        check(True,"old pending and already redeemed invites cannot be replayed after restore")
        stop()
        all_output=b"\n".join(outputs+[p.read_bytes() for p in logs])
        check(all(x not in all_output for x in raw_secrets),"no raw passphrases/passwords/bearers/invites in process outputs")
        check(digest(source)==source_hash,"original v2 source unchanged after restored service workflows")
    finally:stop()
result=root/("B2-RESULT-"+args.sha256.lower()[:12]+".json")
if result.exists():raise SystemExit("Earlier result exists; preserve exact evidence")
result.write_text(json.dumps({"candidate_sha256":digest(exe),"legacy_sha256":digest(legacy),"scope":"typed-v2 only, fictional source/restore + real prior v1 refusal; local headless process","passed":passed,"count":len(passed)},indent=2)+"\n",encoding="utf-8")
print(f"{len(passed)} independent checks passed")
