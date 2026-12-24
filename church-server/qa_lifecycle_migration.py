"""A2 migration-only process check against exact A1 executable; synthetic DB."""
from contextlib import closing
import argparse, hashlib, json, pathlib, secrets, socket, sqlite3, subprocess, tempfile, time, urllib.request, urllib.error
p=argparse.ArgumentParser();p.add_argument('--exe',type=pathlib.Path,required=True);p.add_argument('--previous-exe',type=pathlib.Path,required=True);p.add_argument('--sha256',required=True);p.add_argument('--previous-sha256',required=True);a=p.parse_args()
for exe,sha in [(a.exe,a.sha256),(a.previous_exe,a.previous_sha256)]:
    assert hashlib.sha256(exe.read_bytes()).hexdigest()==sha.lower()
flags=getattr(subprocess,'CREATE_NO_WINDOW',0); opener=urllib.request.build_opener(urllib.request.ProxyHandler({}))
checks=[]
def check(s,ok):
    assert ok,s
    checks.append(s);print('PASS',s,flush=True)
with tempfile.TemporaryDirectory(prefix='a2-migration-',dir=pathlib.Path(__file__).resolve().parent) as d:
    db=pathlib.Path(d)/'fixture.sqlite';pw='Synthetic-'+secrets.token_hex(16)
    def launch(exe):
        global origin
        with socket.socket() as s:s.bind(('127.0.0.1',0));port=s.getsockname()[1]
        origin=f'http://127.0.0.1:{port}'
        log=db.parent/f'server-{secrets.token_hex(4)}.log'
        with log.open('wb') as out:
            proc=subprocess.Popen([str(exe),'serve',str(db),str(port)],stdout=out,stderr=subprocess.STDOUT,creationflags=flags)
        proc.fixture_log=log
        for i in range(200):
            if proc.poll() is not None:raise RuntimeError('service exited')
            if f'Local church review: {origin}' not in log.read_text(encoding='utf-8',errors='replace'):
                time.sleep(.1);continue
            try:
                with opener.open(origin,timeout=.3) as r:
                    if r.status==200:return proc
            except OSError:time.sleep(.1)
        proc.terminate();proc.communicate(timeout=10);raise RuntimeError('service readiness')
    def call(action,fields=None,bearer=None):
        h={'Content-Type':'application/json','Origin':origin}
        if bearer:h['Authorization']='Bearer '+bearer
        req=urllib.request.Request(origin+'/api',json.dumps({'action':action,**(fields or {})}).encode(),h)
        try:
            with opener.open(req,timeout=30) as r:return r.status,json.loads(r.read())
        except urllib.error.HTTPError as e:return e.code,json.loads(e.read())
    def stop(proc):proc.terminate();proc.wait(timeout=10);return proc.fixture_log.read_bytes()
    logs=b'';proc=launch(a.previous_exe)
    try:
        check('A1 legacy account register',call('register',dict(username='fixture',password=pw))[0]==200)
        token=call('login',dict(username='fixture',password=pw))[1]['token']
        logs+=stop(proc);proc=None
        with closing(sqlite3.connect(db)) as c:
            old=json.loads(c.execute('SELECT state FROM church_state').fetchone()[0])
            check('A1 source snapshot has no disabled field','disabled' not in old['accounts']['fixture'])
        proc=launch(a.exe)
        check('A1 existing token remains valid in A2',call('my_churches',bearer=token)[0]==200)
        status,body=call('login',dict(username='fixture',password='short'))
        check('auth validation UTF-8 text repaired',status==400 and body['error']=='Use 12 to 128 characters for the password.')
        logs+=stop(proc);proc=None
        missing=db.parent/'nonexistent.sqlite'
        cmd=subprocess.run([str(a.exe),'account-disable',str(missing),'fixture'],capture_output=True,creationflags=flags)
        check('operator never creates missing database',cmd.returncode!=0 and not missing.exists())
        cmd=subprocess.run([str(a.exe),'account-disable',str(db),'fixture'],capture_output=True,creationflags=flags)
        check('operator disables migrated account',cmd.returncode==0)
        cmd=subprocess.run([str(a.exe),'bootstrap',str(db),'fixture','Synthetic prohibited church'],capture_output=True,creationflags=flags)
        check('disabled account cannot bootstrap',cmd.returncode!=0)
        with closing(sqlite3.connect(db)) as c:
            latest=json.loads(c.execute('SELECT state FROM church_state').fetchone()[0])
            check('migrated disabled flag persisted and old token purged',latest['accounts']['fixture']['disabled'] and not latest['sessions'])
        proc=launch(a.exe)
        check('migrated old bearer denied after disable',call('my_churches',bearer=token)[0]==404)
    finally:
        if proc:logs+=stop(proc)
    check('migration logs contain no raw credential or token',all(x.encode() not in logs for x in [pw,token]))
print('TOTAL',len(checks),flush=True)

