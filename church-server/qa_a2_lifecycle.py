"""A2 proposed process acceptance harness. Fictional disposable records only.
Run only after A2 implementation and independent source review; baseline v33 fails.
No external network or actual profile access, no default executable.
"""
from contextlib import closing
import argparse, hashlib, json, pathlib, secrets, socket, sqlite3, subprocess, tempfile, time
import urllib.request, urllib.error

def sha256(p):
    h=hashlib.sha256()
    with p.open("rb") as f:
        for chunk in iter(lambda:f.read(1024*1024), b""):
            h.update(chunk)
    return h.hexdigest()

def check(condition, label):
    if not condition:
        raise AssertionError(label)
    cases.append(label)
    print("PASS",label,flush=True)

def unique_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1",0))
        return s.getsockname()[1]

def request(action, fields=None, bearer=None):
    payload=json.dumps({"action":action,**(fields or {})}).encode("utf-8")
    headers={"Content-Type":"application/json","Origin":origin}
    if bearer: headers["Authorization"]="Bearer "+bearer
    req=urllib.request.Request(origin+"/api",payload,headers)
    try:
        with opener.open(req,timeout=30) as res:
            status, body = res.status,res.read()
    except urllib.error.HTTPError as res:
        status, body = res.code,res.read()
    try: return status,json.loads(body)
    except (UnicodeDecodeError,json.JSONDecodeError):
        return status,None

def expect(action, fields=None, bearer=None, status=200):
    actual, body=request(action,fields,bearer)
    if actual!=status:
        raise AssertionError(f"{action}: expected {status}, got {actual}")
    return body

def secret(value):
    secrets_seen.add(value)
    return value

def token(user, password):
    response=expect("login",dict(username=user,password=password))
    value=response.get("token")
    if not isinstance(value,str) or len(value)!=64: raise AssertionError("Invalid session-token shape")
    return secret(value)

def assert_valid(t):
    expect("my_churches",bearer=t)

def assert_denied(t):
    expect("my_churches",bearer=t,status=404)

def start():
    global running,origin
    if running is not None: raise AssertionError("Already started")
    port=unique_port()
    origin=f"http://127.0.0.1:{port}"
    path=fixture/f"server-{len(logs):03d}.log"
    logs.append(path)
    with path.open("wb") as out:
        running=subprocess.Popen([str(exe),"serve",str(db),str(port)],stdout=out,stderr=subprocess.STDOUT,creationflags=flags)
    deadline=time.monotonic()+20
    expected=f"Local church review: {origin}"
    while time.monotonic()<deadline:
        if running.poll() is not None: raise AssertionError("Own service exited before readiness")
        # Only issue HTTP after the exact owned server reports its bound URL.
        if expected in path.read_text("utf-8",errors="replace"):
            try:
                with opener.open(origin,timeout=.5) as response:
                    if response.status==200: return
            except OSError: pass
        time.sleep(.1)
    raise AssertionError("Owned service did not report readiness")

def stop():
    global running
    if running is None: return
    p=running
    running=None
    if p.poll() is None:
        p.terminate()
        try: p.wait(timeout=10)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait(timeout=5)
    else: p.wait()

def restart():
    stop()
    start()

def operator(action,user):
    if running is not None: raise AssertionError("Stop fixture service before operator operation")
    path=fixture/f"operator-{len(logs):03d}.log"
    logs.append(path)
    with path.open("wb") as out:
        p=subprocess.run([str(exe),action,str(db),user],stdout=out,stderr=subprocess.STDOUT,timeout=30,creationflags=flags)
    if p.returncode!=0: raise AssertionError(f"{action}: failed")

def bootstrap(user):
    if running is not None: raise AssertionError("Stop fixture service before bootstrap")
    path=fixture/f"operator-{len(logs):03d}.log"
    logs.append(path)
    result=subprocess.run([str(exe),"bootstrap",str(db),user,"Synthetic lifecycle church"],capture_output=True,timeout=30,creationflags=flags)
    path.write_bytes(result.stdout+result.stderr)
    if result.returncode!=0: raise AssertionError("Bootstrap failed")
    church=result.stdout.decode("utf-8").strip().split()[-1]
    if len(church)!=32 or any(x not in "0123456789abcdef" for x in church): raise AssertionError("Unexpected bootstrap ID")
    return church

def get_state():
    if running is not None: raise AssertionError("Only inspect stopped synthetic fixture")
    with closing(sqlite3.connect(db)) as con:
        row=con.execute("SELECT state FROM church_state WHERE singleton=1 AND version=1").fetchone()
    if row is None: raise AssertionError("Missing v1 snapshot")
    return json.loads(row[0])

def state_sessions(user):
    state=get_state()
    aid=state["accounts"][user]["id"]
    return {digest: session for digest,session in state["sessions"].items() if session["account"]==aid}

def expire(t):
    state=get_state()
    digest=hashlib.sha256(t.encode()).hexdigest()
    if digest not in state["sessions"]: raise AssertionError("Expiry fixture token was not persisted")
    state["sessions"][digest]["expiry"]=0
    with closing(sqlite3.connect(db)) as con:
        con.execute("UPDATE church_state SET state=? WHERE singleton=1 AND version=1",(json.dumps(state),))
        con.commit()

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("--exe",required=True,type=pathlib.Path)
parser.add_argument("--sha256",required=True)
parser.add_argument("--session-cap",type=int,default=4)
parser.add_argument("--cap-status",type=int,default=429)
parser.add_argument("--disable-command",default="account-disable")
parser.add_argument("--enable-command",default="account-enable")
parser.add_argument("--revoke-action",default="logout_all")
args=parser.parse_args()
exe=args.exe.resolve(strict=True)
if not exe.is_file() or sha256(exe).lower()!=args.sha256.lower(): raise SystemExit("Exact candidate hash mismatch")
if not 2<=args.session_cap<=16: raise SystemExit("Session cap test bounds")
flags=getattr(subprocess,"CREATE_NO_WINDOW",0)
opener=urllib.request.build_opener(urllib.request.ProxyHandler({}))
cases=[]
secrets_seen=set()
running=None
logs=[]
root=pathlib.Path(__file__).resolve().parent
result=None
with tempfile.TemporaryDirectory(prefix="a2-fixture-",dir=root) as d:
    fixture=pathlib.Path(d).resolve()
    db=fixture/"synthetic.sqlite"
    a="qa-owner-"+secrets.token_hex(4)
    b="qa-member-"+secrets.token_hex(4)
    nonexistent="qa-missing-"+secrets.token_hex(4)
    pw=secret("QA-"+secrets.token_hex(16))
    wrong=secret("Wrong-"+secrets.token_hex(16))
    try:
        start()
        expect("register",dict(username=a,password=pw))
        expect("register",dict(username=b,password=pw))
        stop()
        church=bootstrap(a)
        start()
        # Separate restarts make the cap's persisted behavior explicit and avoid
        # conflating the previous A1 rate-limit budget with A2 session semantics.
        # Never manipulate the rate limiter or any real account.
        restart()
        at1=token(a,pw)
        bt1=token(b,pw)
        restart()
        at2=token(a,pw)
        invitation=secret(expect("issue",dict(church=church,recipient=b,role="Member",ttl=3600),at2)["token"])
        expect("preview_invite",dict(church=church,token=invitation),bt1)
        expect("redeem",dict(church=church,token=invitation,accepted=True),bt1)
        check(expect("church",dict(church=church),at2)["role"]=="Owner" and expect("church",dict(church=church),bt1)["role"]=="Member","actual synthetic owner/member roles established by authorized invite")
        assert_valid(at1); assert_valid(at2); assert_valid(bt1)
        check(True,"two simultaneous own sessions and other account valid")
        expect("logout",bearer=at1)
        assert_denied(at1); assert_valid(at2); assert_valid(bt1)
        check(True,"current logout revokes only current token")
        restart()
        at3=token(a,pw)
        # A forged target must not change either account.
        expect(args.revoke_action,dict(username=b),at2,status=422)
        assert_valid(at2); assert_valid(at3); assert_valid(bt1)
        check(True,"self revoke-all rejects target field and changes no session")
        expect(args.revoke_action,bearer=at2)
        assert_denied(at2); assert_denied(at3); assert_valid(bt1)
        check(True,"self revoke-all invalidates all own tokens but not another account")
        stop()
        check(len(state_sessions(a))==0 and len(state_sessions(b))==1,"revocation persisted without touching other account")
        start()
        active=[]
        for index in range(args.session_cap):
            if index: restart()
            active.append(token(a,pw))
        restart()
        expect("login",dict(username=a,password=pw),status=args.cap_status)
        expect("login",dict(username=a,password=wrong),status=404)
        for t in active: assert_valid(t)
        assert_valid(bt1)
        stop()
        check(len(state_sessions(a))==args.session_cap and len(state_sessions(b))==1,"session cap persisted; rejection did not evict valid sessions")
        expire(active[0])
        start()
        assert_denied(active[0])
        freed=token(a,pw)
        assert_valid(freed)
        for t in active[1:]: assert_valid(t)
        stop()
        check(len(state_sessions(a))==args.session_cap,"expired token cannot authorize; new login prunes expired before cap")
        start()
        # No HTTP endpoint or action for operator lifecycle; deny known variants.
        for action in {"account_disable","account_enable","disable_account","enable_account","unrecognized_lifecycle_action"}:
            expect(action,dict(username=a),bt1,status=422)
            expect(action,dict(username=b),freed,status=422)
        assert_valid(freed)
        check(True,"church member or owner cannot change another account lifecycle via HTTP")
        stop()
        operator(args.disable_command,a)
        check(len(state_sessions(a))==0 and len(state_sessions(b))==1,"local disable transaction revokes own sessions only")
        start()
        for t in active+[freed]: assert_denied(t)
        assert_valid(bt1)
        restart()
        disabled=request("login",dict(username=a,password=pw))
        missing=request("login",dict(username=nonexistent,password=pw))
        known_wrong=request("login",dict(username=b,password=wrong))
        check(disabled==missing==known_wrong and disabled[0]==404,"disabled login, unknown login and known-wrong login response equal and neutral")
        stop()
        check(len(state_sessions(a))==0,"disabled correct password minted no new session")
        operator(args.enable_command,a)
        check(len(state_sessions(a))==0,"enable alone creates no session")
        start()
        for t in active+[freed]: assert_denied(t)
        assert_valid(bt1)
        new=token(a,pw)
        assert_valid(new)
        check(expect("church",dict(church=church),new)["role"]=="Owner" and expect("church",dict(church=church),bt1)["role"]=="Member","reenabled owner authenticates explicitly; old bearer stays revoked; membership preserved")
        stop()
        persisted=json.dumps(get_state())
        check(all(v not in persisted for v in secrets_seen),"no raw password/token in persisted fixture")
        check(all(v not in path.read_text("utf-8",errors="replace") for path in logs for v in secrets_seen),"no raw password/token in actual process/operator logs")
        result={"candidate_sha256":sha256(exe),"passed":cases,"count":len(cases),"scope":"fictional disposable local process, A2 lifecycle only","result":"pass"}
    finally:
        stop()
if result:
    target=root/("A2-RESULT-"+args.sha256.lower()[:12]+".json")
    if target.exists(): raise SystemExit("Results already exist; preserve exact earlier evidence")
    target.write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8")
    print(f"{len(cases)} checks passed: {target.name}")
