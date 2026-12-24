"""Independent B3 explicit migrate-copy process acceptance.
Exact candidate and prior v37b legacy service SHA required. All synthetic local data.
Candidate default serve/bootstrap must not migrate an existing v1 source.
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
def refuse_serve(binary,db,expected_message=None):
    if proc is not None:raise AssertionError("Owned service already started")
    with socket.socket() as s:s.bind(("127.0.0.1",0));port=s.getsockname()[1]
    log=fixture/f"refused-{len(logs):03d}.log";logs.append(log)
    with log.open("wb") as f:
        child=subprocess.Popen([str(binary),"serve",str(db),str(port)],stdout=f,stderr=subprocess.STDOUT,creationflags=flags)
    observed_listener=False
    try:
        deadline=time.monotonic()+10
        while time.monotonic()<deadline and child.poll() is None:
            try:
                with socket.create_connection(("127.0.0.1",port),timeout=.1):observed_listener=True
            except OSError:pass
            if observed_listener:break
            time.sleep(.03)
        if child.poll() is None:raise AssertionError("Incompatible serve did not refuse before listen")
        if child.returncode==0 or observed_listener:raise AssertionError("Incompatible serve accepted or listened")
        out=log.read_text("utf-8",errors="replace")
        if "Local church review:" in out:raise AssertionError("Incompatible serve advertised readiness")
        if expected_message is not None and expected_message not in out:raise AssertionError("Missing explicit legacy migration instruction")
    finally:
        if child.poll() is None:
            child.terminate()
            try:child.wait(timeout=10)
            except subprocess.TimeoutExpired:child.kill();child.wait(timeout=5)
    with socket.socket() as s:s.bind(("127.0.0.1",port))
def migration(inp,dest,want=True):
    return operator(["migrate-copy",inp,dest],want=want)
def assert_rejected(inp,dst,label):
    old_hash=digest(inp) if inp.is_file() else None
    old_dest=digest(dst) if dst.is_file() else None
    before={x.name for x in fixture.iterdir()}
    migration(inp,dst,False)
    same_source=(old_hash==digest(inp)) if old_hash is not None else not inp.exists()
    same_dest=(old_dest==digest(dst)) if old_dest is not None else not dst.exists()
    check(same_source and same_dest and {x.name for x in fixture.iterdir()}==before,label)
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("--exe",required=True,type=pathlib.Path)
parser.add_argument("--sha256",required=True)
parser.add_argument("--legacy-exe",required=True,type=pathlib.Path)
parser.add_argument("--legacy-sha256",required=True)
args=parser.parse_args()
exe=assert_candidate(args.exe,args.sha256)
legacy=assert_candidate(args.legacy_exe,args.legacy_sha256)
flags=getattr(subprocess,"CREATE_NO_WINDOW",0)
http=urllib.request.build_opener(urllib.request.ProxyHandler({}))
root=pathlib.Path(__file__).resolve().parent
raw_secrets=set();outputs=[];logs=[];passed=[];proc=None
with tempfile.TemporaryDirectory(prefix="b3-fictional-",dir=root) as scratch:
    fixture=pathlib.Path(scratch).resolve()
    source=fixture/"source-v1.sqlite"; migrated=fixture/"migrated-v2.sqlite"
    account_password=keep("FixturePassword-"+secrets.token_hex(20))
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
        stop()
        source_hash=digest(source);original=legacy_state(source)
        check(original["version"]==0 and original["marker"]==1 and len(original["body"]["sessions"])>=3,"prior v37b actual two-tenant source v1 with active credentials and Church content")
        refuse_serve(exe,source,"Legacy Church database requires migrate-copy to a fresh destination.")
        check(digest(source)==source_hash and legacy_state(source)==original,"candidate default serve refuses existing v1 before any listener or mutation")
        message=operator(["bootstrap",source,users["owner"],"Must not migrate"],want=False)
        check(b"Legacy Church database requires migrate-copy to a fresh destination." in message,"bootstrap refusal explicitly explains fresh copy")
        check(digest(source)==source_hash and legacy_state(source)==original,"candidate default bootstrap refuses existing v1 without migration")
        # Old source remains readable by exact old service, with live old session.
        # This normal operation is deliberately outside candidate hash assertions.
        start(source,legacy)
        check(req("shared_prayer",dict(church=church,id=prayer["id"]),tokens["member"])==before_prayer,"prior v37b still serves original after candidate fail-closed checks")
        stop();source_hash=digest(source);original=legacy_state(source)
        occupied=fixture/"occupied.sqlite";occupied.write_bytes(b"fixture-preserve-destination")
        assert_rejected(source,occupied,"migrate-copy refuses existing output without overwrite")
        assert_rejected(source,source,"migrate-copy rejects in-place source/output alias")
        missing=fixture/"missing-source.sqlite";no_dest=fixture/"no-dest.sqlite"
        assert_rejected(missing,no_dest,"migrate-copy refuses missing source, creates neither")
        missing_parent=fixture/"missing-parent"/"fresh.sqlite"
        assert_rejected(source,missing_parent,"migrate-copy refuses absent target parent, creates no path")
        # Input needs exact v1 schema, never unknown/additional table.
        malformed=fixture/"legacy-extra-table.sqlite";malformed.write_bytes(source.read_bytes())
        with closing(sqlite3.connect(malformed)) as c:c.execute("CREATE TABLE unexpected(x TEXT)");c.commit()
        assert_rejected(malformed,fixture/"malformed-dest.sqlite","unsupported extra table rejected without source mutation or destination")
        future=fixture/"future.sqlite";future.write_bytes(source.read_bytes())
        with closing(sqlite3.connect(future)) as c:c.execute("PRAGMA user_version=99");c.commit()
        assert_rejected(future,fixture/"future-dest.sqlite","unknown future version rejected unchanged")
        damaged=fixture/"legacy-invalid-auth.sqlite";damaged.write_bytes(source.read_bytes())
        with closing(sqlite3.connect(damaged)) as c:
            body=json.loads(c.execute("SELECT state FROM church_state WHERE singleton=1").fetchone()[0])
            body["accounts"][users["owner"]]["hash"]="invalid-phc"
            c.execute("UPDATE church_state SET state=? WHERE singleton=1",(json.dumps(body),));c.commit()
        assert_rejected(damaged,fixture/"invalid-auth-dest.sqlite","malformed legacy auth rejected unchanged")
        # New absent path default serve may initialize v2, not migrate arbitrary older DBs.
        fresh=fixture/"fresh-v2.sqlite"
        start(fresh)
        stop()
        fresh_state=v2_state(fresh)
        check(fresh_state[0]==2 and not fresh_state[1] and fresh_state[2]==0,"new absent database initialized directly as empty v2")
        existing_empty=fixture/"existing-empty.sqlite"
        with closing(sqlite3.connect(existing_empty)) as c:c.execute("PRAGMA user_version=0")
        start(existing_empty);stop()
        existing_state=v2_state(existing_empty)
        check(existing_state[0]==2 and not existing_state[1] and existing_state[2]==0,"existing empty database initialized directly as v2")
        assert_rejected(fresh,fixture/"v2-no-downgrade.sqlite","migrate-copy refuses existing v2 source")
        migration(source,migrated)
        new=v2_state(migrated)
        old_body=original["body"]; expected_accounts=[(name,f"{a['id']:032x}",a["hash"],int(a.get("disabled",False))) for name,a in sorted(old_body["accounts"].items())]
        check(new[0]==2 and new[1]==expected_accounts and new[2]==0,"explicit copy normalized exact accounts/disabled/password hash and dropped all sessions")
        expected={k:copy.deepcopy(v) for k,v in old_body.items() if k not in {"accounts","sessions"}}
        count=0
        for pair in expected["directory"]["invites"]:
            if pair[1]["status"]=="Pending":pair[1]["status"]="Revoked";count+=1
        check(count>=1 and new[3]==expected,"exact Church content and terminal invite history preserved, pending revoked")
        with closing(sqlite3.connect(migrated)) as c:
            integrity=c.execute("PRAGMA integrity_check").fetchone()[0]
            fk=c.execute("PRAGMA foreign_key_check").fetchall()
        check(integrity=="ok" and not fk and digest(source)==source_hash and legacy_state(source)==original,"migrated v2 integrity and FK, original source exact bytes/schema unchanged")
        # Old service must reject v2 before listener and not mutate fresh recovered DB.
        dest_hash=digest(migrated)
        refuse_serve(legacy,migrated)
        check(digest(migrated)==dest_hash and v2_state(migrated)==new,"exact old v37b refuses migrated v2 without mutation")
        start(migrated)
        for t in tokens.values():req("my_churches",token=t,want=404)
        req("login",dict(username=users["disabled"],password=account_password),want=404)
        owner=login(users["owner"]);member=login(users["member"]);other=login(users["other"])
        check(req("church",dict(church=church),owner)["role"]=="Owner" and req("church",dict(church=church),member)["role"]=="Member" and req("church",dict(church=other_church),other)["role"]=="Owner","new candidate fresh sign-in and exact owner/member/separate tenant roles")
        req("church",dict(church=church),other,want=404)
        req("shared_prayer",dict(church=church,id=prayer["id"]),other,want=404)
        check(req("shared_prayer",dict(church=church,id=prayer["id"]),member)==before_prayer,"migrated group prayer authorized exact view; other tenant denied")
        check(req("read",dict(church=church,id=pub["id"],include_schedule=True),member)==before_read,"migrated dated sermon and exact Scripture retained")
        for action in ("preview_invite","redeem"):
            fields=dict(church=church,token=pending)
            if action=="redeem":fields["accepted"]=True
            req(action,fields,other,want=404)
        req("preview_invite",dict(church=church,token=terminal),member,want=404)
        check(True,"prior sessions, disabled account and pending/redeemed invitation replay rejected on new v2")
        stop()
        check(digest(source)==source_hash and legacy_state(source)==original,"new service workflows on migrated copy leave original completely unchanged")
        # Old source remains independent and valid after successful migration.
        start(source,legacy)
        check(req("read",dict(church=church,id=pub["id"],include_schedule=True),tokens["member"])==before_read,"prior v37b still serves original legacy on its own profile after migration")
        stop()
        all_output=b"\n".join(outputs+[p.read_bytes() for p in logs])
        check(all(x not in all_output for x in raw_secrets),"no raw account passwords/bearers/invites in process outputs")
    finally:stop()
result=root/("B3-RESULT-"+args.sha256.lower()[:12]+".json")
if result.exists():raise SystemExit("Earlier result exists; preserve exact evidence")
result.write_text(json.dumps({"candidate_sha256":digest(exe),"legacy_sha256":digest(legacy),"scope":"fictional explicit read-only v1 migration copy to fresh v2, old/new binaries and default no-migration boundary","passed":passed,"count":len(passed)},indent=2)+"\n",encoding="utf-8")
print(f"{len(passed)} independent checks passed")
