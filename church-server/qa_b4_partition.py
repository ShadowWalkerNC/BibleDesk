"""Independent B4a Church partition process tests.
Exact approved v42-candidate, prior v41/v37b SHA required.
Fictional loopback-only databases and controlled scoped corruption; no actual profile.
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
    out=operator(["bootstrap",source,user,label],binary=old_v2).decode("utf-8").strip().split()[-1]
    if len(out)!=32 or any(c not in "0123456789abcdef" for c in out):raise AssertionError("Invalid fixture church ID")
    return out
def login(user):
    return keep(req("login",dict(username=user,password=account_password))["token"])
def invitation(church,recipient,issuer,role="Member"):
    return keep(req("issue",dict(church=church,recipient=recipient,role=role,ttl=3600),issuer)["token"])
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
    return operator(["migrate-community-copy",inp,dest],want=want)
def assert_rejected(inp,dst,label):
    old_hash=digest(inp) if inp.is_file() else None
    old_dest=digest(dst) if dst.is_file() else None
    before={x.name for x in fixture.iterdir()}
    migration(inp,dst,False)
    same_source=(old_hash==digest(inp)) if old_hash is not None else not inp.exists()
    same_dest=(old_dest==digest(dst)) if old_dest is not None else not dst.exists()
    check(same_source and same_dest and {x.name for x in fixture.iterdir()}==before,label)
def v3_state(p):
    if proc is not None:raise AssertionError("Inspect stopped complete synthetic database only")
    with closing(sqlite3.connect(p)) as c:
        version=c.execute("PRAGMA user_version").fetchone()[0]
        schema=c.execute("SELECT name,sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY name").fetchall()
        accounts=c.execute("SELECT username,account_id,password_hash,disabled FROM accounts ORDER BY username").fetchall()
        sessions=c.execute("SELECT count(*) FROM sessions").fetchone()[0]
        global_state=json.loads(c.execute("SELECT state FROM church_state WHERE singleton=1 AND version=3").fetchone()[0])
        partitions=dict(c.execute("SELECT church_id,CAST(state AS BLOB) FROM church_community ORDER BY church_id").fetchall())
        integrity=c.execute("PRAGMA integrity_check").fetchone()[0]
        fk=c.execute("PRAGMA foreign_key_check").fetchall()
    return dict(version=version,schema=schema,accounts=accounts,sessions=sessions,global_state=global_state,partitions=partitions,integrity=integrity,fk=fk)
def partition_bytes(p):
    # Own synthetic DB only; separate read-only SQLite connection, even during owned service.
    with closing(sqlite3.connect(p.as_uri()+"?mode=ro",uri=True,timeout=5)) as c:
        return dict(c.execute("SELECT church_id,CAST(state AS BLOB) FROM church_community ORDER BY church_id").fetchall())
def joined_community(rows):
    out={"groups":[],"prayers":[]}
    for church,raw in rows.items():
        part=json.loads(raw)
        assert set(part)==set(out),"unexpected community shape"
        for name in out:
            for pair in part[name]:
                assert f"{pair[0][0]:032x}"==church,"foreign partition content"
                out[name].append(pair)
    for name in out:out[name].sort(key=lambda pair:tuple(pair[0]))
    return out
def join(church,user,issuer,recipient,role="Member"):
    raw=invitation(church,user,issuer,role)
    req("redeem",dict(church=church,token=raw,accepted=True),recipient)
    return raw
def group_member(church,group,user,add,actor):
    req("group_member",dict(church=church,group=group,recipient=user,add=add),actor)
def prayer_make(church,group,actor,title):
    return req("create_shared_prayer",dict(church=church,visibility="Group",group=group,consent=True,title=title,body="Synthetic prayer body",country="US"),actor)
def prayer_get(church,p,actor,want=200):
    return req("shared_prayer",dict(church=church,id=p),actor,want)
def change_prayer(church,p,rev,actor,want=200):
    return req("edit_shared_prayer",dict(church=church,id=p,revision=rev,title="Updated fictional request",body="Updated synthetic prayer",country="CA",status="Answered"),actor,want)
def archive(church,p,rev,flag,actor):
    return req("archive_shared_prayer",dict(church=church,id=p,revision=rev,archived=flag),actor)
def backup_op(action,inp,out,password,want=True,binary=None):
    return operator([action,inp,out,"--passphrase-stdin"],password,want,binary)
def reject_backup_op(action,inp,out,password,label,binary=None):
    before={x.name for x in fixture.iterdir()}
    backup_op(action,inp,out,password,False,binary)
    check(not out.exists() and {x.name for x in fixture.iterdir()}==before,label)
def kind(p):
    head=p.read_bytes()
    assert head[:8]==b"BDCHBK01"
    return head[8]
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("--exe",required=True,type=pathlib.Path)
parser.add_argument("--sha256",required=True)
parser.add_argument("--v41-exe",required=True,type=pathlib.Path)
parser.add_argument("--v41-sha256",required=True)
parser.add_argument("--legacy-exe",required=True,type=pathlib.Path)
parser.add_argument("--legacy-sha256",required=True)
args=parser.parse_args()
exe=assert_candidate(args.exe,args.sha256);old_v2=assert_candidate(args.v41_exe,args.v41_sha256);legacy=assert_candidate(args.legacy_exe,args.legacy_sha256)
flags=getattr(subprocess,"CREATE_NO_WINDOW",0)
http=urllib.request.build_opener(urllib.request.ProxyHandler({}))
root=pathlib.Path(__file__).resolve().parent
raw_secrets=set();outputs=[];logs=[];passed=[];proc=None
with tempfile.TemporaryDirectory(prefix="b4-fictional-",dir=root) as scratch:
    fixture=pathlib.Path(scratch).resolve()
    source=fixture/"source-v2.sqlite";migrated=fixture/"migrated-v3.sqlite";restored=fixture/"restored-v3.sqlite"
    account_password=keep("FixturePassword-"+secrets.token_hex(20))
    secret_pass=keep(("FixtureRecovery-"+secrets.token_hex(24)).encode())
    users={k:"qa-"+k+"-"+secrets.token_hex(5) for k in ("owner-a","owner-b","dual","admin-a","a-only","disabled")}
    unique="Fictional-"+secrets.token_hex(10)
    try:
        start(source,old_v2)
        tokens={}
        for label,user in users.items():
            req("register",dict(username=user,password=account_password));tokens[label]=login(user)
        stop()
        ca=bootstrap(users["owner-a"],"Fictional church A")
        cb=bootstrap(users["owner-b"],"Fictional church B")
        operator(["account-disable",source,users["disabled"]],binary=old_v2)
        start(source,old_v2)
        oa,ob,d,aa,only=(tokens[k] for k in ("owner-a","owner-b","dual","admin-a","a-only"))
        terminal=join(ca,users["dual"],oa,d)
        join(cb,users["dual"],ob,d)
        join(ca,users["admin-a"],oa,aa,"Admin")
        join(ca,users["a-only"],oa,only)
        pending=invitation(ca,users["owner-b"],oa)
        ga=req("group_create",dict(church=ca,name="Fictional A group"),oa)["id"]
        gb=req("group_create",dict(church=cb,name="Fictional B group"),ob)["id"]
        group_member(ca,ga,users["dual"],True,oa)
        group_member(ca,ga,users["a-only"],True,oa)
        group_member(ca,ga,users["owner-a"],False,oa)
        group_member(cb,gb,users["dual"],True,ob)
        pa=prayer_make(ca,ga,d,unique+" A")["id"]
        pb=prayer_make(cb,gb,d,unique+" B")["id"]
        before_a=prayer_get(ca,pa,d);before_b=prayer_get(cb,pb,d)
        sermon=req("draft",dict(church=ca,kind="Sermon",title=unique+" sermon",body="Synthetic sermon",edition="ASV",verse="John 3:16",scheduled_at=1800000000),oa)
        req("publish",dict(church=ca,id=sermon["id"],revision=sermon["revision"],published=True),oa)
        before_read=req("read",dict(church=ca,id=sermon["id"],include_schedule=True),d)
        stop()
        old=v2_state(source);source_hash=digest(source)
        check(old[0]==2 and old[2]>=5,"actual exact v41 source v2 has two churches, dual membership, managers, group prayers, disabled account, active sessions")
        refuse_serve(exe,source,"Normalized Church database requires migrate-community-copy to a fresh destination.")
        msg=operator(["bootstrap",source,users["owner-a"],"Must not migrate"],want=False)
        check(b"Normalized Church database requires migrate-community-copy to a fresh destination." in msg and digest(source)==source_hash and v2_state(source)==old,"v42 serve/bootstrap refuse v2 before listener or mutation with explicit copy instruction")
        occupied=fixture/"occupied.sqlite";occupied.write_bytes(b"fixture-preserve-destination")
        assert_rejected(source,occupied,"migrate-community-copy rejects existing destination without overwrite")
        assert_rejected(source,source,"migrate-community-copy refuses in-place alias")
        migration(source,migrated)
        new=v3_state(migrated)
        expected=copy.deepcopy(old[3]);community=expected.pop("community")
        changed=0
        for pair in expected["directory"]["invites"]:
            if pair[1]["status"]=="Pending":pair[1]["status"]="Revoked";changed+=1
        check(new["version"]==3 and new["accounts"]==old[1] and new["sessions"]==0 and changed>=1,"v2 to fresh v3 exact account/disabled records, sessions discarded")
        check(new["global_state"]==expected and "community" not in new["global_state"] and set(new["partitions"])=={ca,cb} and joined_community(new["partitions"])==community and new["integrity"]=="ok" and not new["fk"] and digest(source)==source_hash,"v3 exact global content, separate per-church rows, pending revoked, FK/integrity and unchanged source")
        assert_rejected(migrated,fixture/"v3-repeat-denied.sqlite","migrate-community-copy rejects v3 source")
        new_hash=digest(migrated)
        refuse_serve(old_v2,migrated);refuse_serve(legacy,migrated)
        check(digest(migrated)==new_hash,"exact v41 and v37b reject v3 before listener without mutation")
        start(migrated)
        for t in tokens.values():req("my_churches",token=t,want=404)
        req("login",dict(username=users["disabled"],password=account_password),want=404)
        nt={label:login(users[label]) for label in ("owner-a","owner-b","dual","admin-a","a-only")}
        oa,ob,d,aa,only=(nt[k] for k in ("owner-a","owner-b","dual","admin-a","a-only"))
        req("preview_invite",dict(church=ca,token=pending),ob,want=404)
        req("preview_invite",dict(church=ca,token=terminal),d,want=404)
        check(req("church",dict(church=ca),d)["role"]=="Member" and req("church",dict(church=cb),d)["role"]=="Member" and req("church",dict(church=ca),aa)["role"]=="Admin","fresh v3 dual membership and admin role; pre-copy sessions and invites denied")
        check(prayer_get(ca,pa,d)==before_a and prayer_get(cb,pb,d)==before_b and req("read",dict(church=ca,id=sermon["id"],include_schedule=True),d)==before_read,"exact migrated group prayers both tenants and scheduled sermon/verse")
        for actor in (oa,aa):
            # Managers may manage roster; no private prayer access without actual group membership.
            visible=req("groups",dict(church=ca),actor)["entries"]
            check(any(g["id"]==ga and g["can_manage"] and not g["is_member"] for g in visible),"manager has management metadata without prayer membership")
            prayer_get(ca,pa,actor,want=404)
            assert pa not in {x["id"] for x in req("shared_prayers",dict(church=ca),actor)["entries"]}
        check(True,"owner and admin lacking roster cannot read/list group prayer")
        # Dual-member can access both partitions, but cannot swap object IDs or scopes.
        prayer_get(ca,pb,d,want=404);prayer_get(cb,pa,d,want=404)
        req("group_roster",dict(church=ca,group=gb),oa,want=404)
        req("group_member",dict(church=ca,group=gb,recipient=users["a-only"],add=True),oa,want=404)
        req("create_shared_prayer",dict(church=ca,visibility="Group",group=gb,consent=True,title="Swapped",body="Synthetic",country="US"),d,want=404)
        req("groups",dict(church=cb),only,want=404)
        check(True,"swapped prayer/group IDs and nonmember cross-tenant reads denied")
        rows0=partition_bytes(migrated)
        change_prayer(ca,pa,before_a["revision"],only,want=404)
        change_prayer(ca,pa,before_a["revision"],d)
        edited=prayer_get(ca,pa,d)
        change_prayer(ca,pa,before_a["revision"],d,want=409)
        rev=archive(ca,pa,edited["revision"],True,d)["revision"]
        prayer_get(ca,pa,only,want=404)
        archive(ca,pa,rev,False,d)
        rows1=partition_bytes(migrated)
        check(rows1[ca]!=rows0[ca] and rows1[cb]==rows0[cb] and prayer_get(cb,pb,d)==before_b,"author-only edit/archive and stale revision, B row byte-identical")
        req("revoke_member",dict(church=ca,recipient=users["dual"]),oa)
        rows2=partition_bytes(migrated)
        req("church",dict(church=ca),d,want=404);prayer_get(ca,pa,d,want=404)
        check(rows2[ca]!=rows1[ca] and rows2[cb]==rows0[cb] and req("church",dict(church=cb),d)["role"]=="Member" and prayer_get(cb,pb,d)==before_b,"revoke A changes only A roster, not B role or partition bytes")
        check(prayer_get(ca,pa,only)["status"]=="Answered","historical removed author shared prayer remains available to permitted A participant")
        pending2=invitation(ca,users["owner-b"],oa)
        req("preview_invite",dict(church=ca,token=pending2),ob)
        stop()
        checkpoint=v3_state(migrated);checkpoint_hash=digest(migrated)
        envelope=fixture/"partitioned-kind3.bdcb"
        backup_op("backup-v3",migrated,envelope,secret_pass)
        check(kind(envelope)==3 and digest(migrated)==checkpoint_hash,"kind3 backup preserves original partitioned source unchanged")
        reject_backup_op("restore",envelope,fixture/"ordinary-kind3-denied.sqlite",secret_pass,"ordinary kind2 restore refuses kind3")
        backup_op("restore-v3",envelope,restored,secret_pass)
        recovered=v3_state(restored)
        expected3=copy.deepcopy(checkpoint["global_state"])
        for pair in expected3["directory"]["invites"]:
            if pair[1]["status"]=="Pending":pair[1]["status"]="Revoked"
        check(recovered["version"]==3 and recovered["accounts"]==checkpoint["accounts"] and recovered["sessions"]==0 and recovered["partitions"]==checkpoint["partitions"] and recovered["global_state"]==expected3 and recovered["integrity"]=="ok" and not recovered["fk"],"fresh v3 recovery exact partition bytes, scoped content, account roles, pending revoke and empty sessions")
        start(restored)
        for t in nt.values():req("my_churches",token=t,want=404)
        ob2=login(users["owner-b"]);dual2=login(users["dual"]);a2=login(users["a-only"])
        req("preview_invite",dict(church=ca,token=pending2),ob2,want=404)
        req("church",dict(church=ca),dual2,want=404)
        check(prayer_get(cb,pb,dual2)==before_b and prayer_get(ca,pa,a2)["status"]=="Answered","restored permitted A/B prayers available; prior sessions and pending invite denied, revoked A stays denied")
        stop()
        # Isolate malformed B only after successful startup; no actual data; deliberate fault.
        start(migrated)
        original_rows=partition_bytes(migrated)
        corrupt=b"{invalid synthetic partition"
        with closing(sqlite3.connect(migrated,timeout=5)) as c:
            c.execute("UPDATE church_community SET state=? WHERE church_id=?",(corrupt.decode(),cb));c.commit()
        check(partition_bytes(migrated)[cb]==corrupt,"synthetic B partition fault installed after startup")
        req("groups",dict(church=cb),token=None,want=404)
        wrong_token=keep(secrets.token_hex(32))
        req("groups",dict(church=cb),wrong_token,want=404)
        req("groups",dict(church=cb),only,want=404)
        req("group_create",dict(church=cb,name="Denied before load"),d,want=404)
        check(True,"guest/invalid/nonmember/ordinary manager-precheck denied before corrupt B row decode")
        req("groups",dict(church=cb),ob,want=500)
        check(True,"authorized B scoped operation fails closed on corrupt B row")
        reauth=login(users["a-only"])
        req("my_churches",token=reauth)
        req("feed",dict(church=cb),ob)
        req("read",dict(church=ca,id=sermon["id"],include_schedule=True),reauth)
        req("groups",dict(church=ca),reauth)
        check(prayer_get(ca,pa,reauth)["status"]=="Answered" and partition_bytes(migrated)[ca]==original_rows[ca] and partition_bytes(migrated)[cb]==corrupt,"normal auth/feed/publication/A scoped read avoid decoding or mutating corrupt unrelated B")
        new_a=prayer_make(ca,ga,reauth,"Additional synthetic A prayer")["id"]
        check(prayer_get(ca,new_a,reauth)["id"]==new_a and partition_bytes(migrated)[ca]!=original_rows[ca] and partition_bytes(migrated)[cb]==corrupt,"authorized A scoped mutation succeeds while unrelated B corrupt remains unchanged")
        stop()
        corrupt_hash=digest(migrated)
        reject_backup_op("backup-v3",migrated,fixture/"corrupt-v3-denied.bdcb",secret_pass,"full operator backup rejects corrupt unrelated B")
        refuse_serve(exe,migrated)
        check(digest(migrated)==corrupt_hash,"full startup fails closed on corrupt B before listening and leaves store unchanged")
        # New absent/empty service bootstrap initializes explicit v3 empty partition.
        fresh=fixture/"fresh-v3.sqlite";fresh_user="qa-fresh-"+secrets.token_hex(6)
        start(fresh);req("register",dict(username=fresh_user,password=account_password));stop()
        new_id=operator(["bootstrap",fresh,fresh_user,"Fresh synthetic church"]).decode("utf-8").strip().split()[-1]
        fresh_state=v3_state(fresh)
        check(fresh_state["version"]==3 and set(fresh_state["partitions"])=={new_id} and joined_community(fresh_state["partitions"])=={"groups":[],"prayers":[]},"fresh v3 bootstrap inserts explicit empty partition")
        # Focus interoperability of old envelope dispatch only, avoid redo existing cryptography tests.
        legacy_db=fixture/"old-v1.sqlite";start(legacy_db,legacy);stop()
        legacy_hash=digest(legacy_db);old1=legacy_state(legacy_db)
        refuse_serve(exe,legacy_db,"Legacy Church database requires migrate-copy to a fresh destination.")
        check(digest(legacy_db)==legacy_hash,"v42 normal serve refuses actual v1 unchanged before listener")
        assert_rejected(legacy_db,fixture/"legacy-direct-v3-denied.sqlite","migrate-community-copy refuses direct v1 to v3 leap")

        old1env=fixture/"old-kind1.bdcb";backup_op("backup-legacy",legacy_db,old1env,secret_pass,binary=old_v2)
        legacy_new=fixture/"v42-restored-v1.sqlite";backup_op("restore-legacy",old1env,legacy_new,secret_pass)
        check(kind(old1env)==1 and legacy_state(legacy_new)==old1,"v42 legacy restore reads exact v41 kind1 envelope")
        legacy_env=fixture/"v42-kind1.bdcb";backup_op("backup-legacy",legacy_db,legacy_env,secret_pass)
        old1restore=fixture/"v41-restored-v1.sqlite";backup_op("restore-legacy",legacy_env,old1restore,secret_pass,binary=old_v2)
        check(kind(legacy_env)==1 and legacy_state(old1restore)==old1 and digest(legacy_db)==legacy_hash,"v41 reads v42 kind1 envelope; v1 source unchanged")
        old2env=fixture/"old-kind2.bdcb";backup_op("backup",source,old2env,secret_pass,binary=old_v2)
        new2restore=fixture/"v42-restored-v2.sqlite";backup_op("restore",old2env,new2restore,secret_pass)
        candidate2env=fixture/"new-kind2.bdcb";backup_op("backup",source,candidate2env,secret_pass)
        old2restore=fixture/"v41-restored-v2.sqlite";backup_op("restore",candidate2env,old2restore,secret_pass,binary=old_v2)
        old2new=v2_state(new2restore);new2old=v2_state(old2restore)
        expected2=copy.deepcopy(old[3])
        for pair in expected2["directory"]["invites"]:
            if pair[1]["status"]=="Pending":pair[1]["status"]="Revoked"
        check(kind(old2env)==kind(candidate2env)==2 and old2new==new2old and old2new==(2,old[1],0,expected2) and digest(source)==source_hash,"v41/v42 bidirectional kind2 envelope compatibility, isolated fresh v2 and unchanged original")
        reject_backup_op("restore-v3",old2env,fixture/"kind2-to-v3-denied.sqlite",secret_pass,"kind3 restore refuses historical kind2")
        all_output=b"\n".join(outputs+[p.read_bytes() for p in logs])
        check(all(x not in all_output for x in raw_secrets) and unique.encode() not in all_output,"no raw credentials, tokens, passphrase or fixture content in process outputs")
    finally:stop()
result=root/("B4-RESULT-"+args.sha256.lower()[:12]+".json")
if result.exists():raise SystemExit("Earlier result exists; preserve exact evidence")
result.write_text(json.dumps({"candidate_sha256":digest(exe),"v41_sha256":digest(old_v2),"legacy_sha256":digest(legacy),"scope":"fictional explicit v2-v3 copy, per-church live partition isolation, selective corruption and recovery; old envelope interoperability","passed":passed,"count":len(passed)},indent=2)+"\n",encoding="utf-8")
print(f"{len(passed)} independent checks passed")
