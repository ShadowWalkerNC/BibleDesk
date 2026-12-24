"""Focused real-process local auth resilience QA; synthetic account/database only."""
import argparse, concurrent.futures, json, pathlib, secrets, socket, sqlite3, subprocess, tempfile, time, urllib.request, urllib.error
root=pathlib.Path(__file__).resolve().parent
exe=root/'target'/'release'/'bibledesk-church-server.exe'
parser=argparse.ArgumentParser();parser.add_argument('--previous-exe',type=pathlib.Path,required=True);old=parser.parse_args().previous_exe.resolve()
checks=[]
def check(name, ok):
    if not ok: raise AssertionError(name)
    checks.append(name); print('PASS',name,flush=True)
with socket.socket() as s:
    s.bind(('127.0.0.1',0));port=s.getsockname()[1]
origin=f'http://127.0.0.1:{port}'
def req(action, fields=None, token=None):
    h={'Content-Type':'application/json','Origin':origin}
    if token: h['Authorization']='Bearer '+token
    q=urllib.request.Request(origin+'/api',json.dumps({'action':action,**(fields or {})}).encode(),h)
    try:
        with urllib.request.urlopen(q,timeout=30) as r: return r.status,json.loads(r.read()),{k.lower():v for k,v in r.headers.items()}
    except urllib.error.HTTPError as e:return e.code,json.loads(e.read()),{k.lower():v for k,v in e.headers.items()}
def start(db,binary):
    p=subprocess.Popen([str(binary),'serve',str(db),str(port)],stdout=subprocess.PIPE,stderr=subprocess.PIPE,creationflags=subprocess.CREATE_NO_WINDOW)
    for _ in range(200):
        try:
            with urllib.request.urlopen(origin,timeout=.2) as r:
                if r.status==200:return p
        except OSError:time.sleep(.08)
    stop(p);raise RuntimeError('start failed')
def stop(p):
    p.terminate();out,err=p.communicate(timeout=10);return out+err
def creds(user,pw):return dict(username=user,password=pw)
with tempfile.TemporaryDirectory(prefix='auth-qa-',dir=root) as d:
    db=pathlib.Path(d)/'fixture.sqlite'
    pw='Synthetic-'+secrets.token_hex(16);wrong='Wrong-'+secrets.token_hex(16)
    p=start(db,old); logs=b''
    try:
        check('old exact v33 registration',req('register',creds('owner',pw))[0]==200)
        old_login=req('login',creds('owner',pw))
        check('old session created',old_login[0]==200)
        token=old_login[1]['token']
        logs+=stop(p);p=None
        p=start(db,exe)
        check('old session still usable after update',req('my_churches',token=token)[0]==200)
        a=req('login',creds('owner',wrong));b=req('login',creds('absent',wrong))
        check('known bad and unknown account identical denial',a[:2]==b[:2] and a[0]==404 and a[2]['cache-control']==b[2]['cache-control']=='no-store')
        check('valid account logs in after invalid attempt',req('login',creds('OWNER',pw))[0]==200)
        for i in range(6): assert req('login',creds('OwNeR',wrong))[0]==404
        limited=req('login',creds('owner',pw));check('case-normalized account limited even with valid password',limited[0]==429 and limited[2].get('retry-after')=='60')
        for i in range(12): assert req('register',creds(f'fixture-r{i}',pw))[0]==200
        check('registration globally bounded',req('register',creds('fixture-over',pw))[0]==429)
        for i in range(11):assert req('login',creds('missing-'+str(i),wrong))[0]==404
        check('distinct username flood globally bounded',req('login',creds('new-username',wrong))[0]==429)
        check('authenticated reads unaffected by auth throttling',req('my_churches',token=token)[0]==200)
        # Hold an independent synthetic write transaction, so admitted workers cannot finish.
        con=sqlite3.connect(db,isolation_level=None);con.execute('BEGIN IMMEDIATE')
        try:
            with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
                fs=[pool.submit(req,'my_churches',None,token) for _ in range(12)]
                done,_=concurrent.futures.wait(fs,timeout=2)
                check('overload rejected immediately while DB blocked',len(done)>=8 and all(f.result()[0]==503 and f.result()[2].get('retry-after')=='1' for f in done))
                con.execute('ROLLBACK')
                check('at most four admitted calls complete after release',sorted(f.result()[0] for f in fs)==[200]*4+[503]*8)
        finally:con.close()
        check('worker permits recover after saturation',req('my_churches',token=token)[0]==200)
        logs+=stop(p);p=None
        p=start(db,exe)
        check('restart resets local throttle and preserves user',req('login',creds('owner',pw))[0]==200)
        check('legacy logout works',req('logout',token=token)[0]==200 and req('my_churches',token=token)[0]==404)
    finally:
        if p:logs+=stop(p)
    check('no password, username or bearer token in process logs',all(x.encode() not in logs for x in (pw,wrong,token,'owner','absent')))
print('TOTAL',len(checks),flush=True)

