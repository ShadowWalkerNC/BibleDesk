"""B1a exact legacy v36 -> candidate process tests. Fictional files only; no live or real database."""
import argparse, hashlib, json, pathlib, secrets, shutil, socket, sqlite3, subprocess, tempfile, time
from contextlib import closing
import urllib.request, urllib.error
p=argparse.ArgumentParser()
p.add_argument('--exe',required=True,type=pathlib.Path);p.add_argument('--sha256',required=True)
p.add_argument('--previous-exe',required=True,type=pathlib.Path);p.add_argument('--previous-sha256',required=True)
a=p.parse_args();a.exe=a.exe.resolve(strict=True);a.previous_exe=a.previous_exe.resolve(strict=True)
for binary,sha in [(a.exe,a.sha256),(a.previous_exe,a.previous_sha256)]:
    assert hashlib.sha256(binary.read_bytes()).hexdigest()==sha.lower(),'candidate hash mismatch'
root=pathlib.Path(__file__).resolve().parent
opener=urllib.request.build_opener(urllib.request.ProxyHandler({}));flags=getattr(subprocess,'CREATE_NO_WINDOW',0)
cases=[];logs=[];credential_values=[]
def check(label,cond):
    assert cond,label
    cases.append(label);print('PASS',label,flush=True)
def port():
    with socket.socket() as s:s.bind(('127.0.0.1',0));return s.getsockname()[1]
def start(binary,db):
    global origin
    n=port();origin=f'http://127.0.0.1:{n}'
    log=db.parent/f'host-{secrets.token_hex(5)}.log';logs.append(log)
    with log.open('wb') as f:
        proc=subprocess.Popen([str(binary),'serve',str(db),str(n)],stdout=f,stderr=subprocess.STDOUT,creationflags=flags)
    deadline=time.monotonic()+25
    while time.monotonic()<deadline:
        if proc.poll() is not None:raise AssertionError('owned host exited before readiness')
        if f'Local church review: {origin}' in log.read_text(encoding='utf-8',errors='replace'):
            try:
                with opener.open(origin,timeout=.3) as r:
                    if r.status==200:return proc
            except OSError:pass
        time.sleep(.1)
    stop(proc);raise AssertionError('owned host failed readiness')
def stop(proc):
    if proc and proc.poll() is None:
        proc.terminate()
        try:proc.wait(timeout=10)
        except subprocess.TimeoutExpired:proc.kill();proc.wait(timeout=5)
def req(action,fields=None,bearer=None,want=200):
    headers={'Content-Type':'application/json','Origin':origin}
    if bearer:headers['Authorization']='Bearer '+bearer
    q=urllib.request.Request(origin+'/api',json.dumps({'action':action,**(fields or {})}).encode(),headers)
    try:
        with opener.open(q,timeout=30) as r:status=r.status;body=r.read()
    except urllib.error.HTTPError as e:status=e.code;body=e.read()
    assert status==want,f'{action}: expected {want}, got {status}'
    try:return json.loads(body)
    except (UnicodeDecodeError,json.JSONDecodeError):return None
def run_cli(binary,action,db,*args,want=True):
    r=subprocess.run([str(binary),action,str(db),*args],capture_output=True,timeout=20,creationflags=flags)
    log=db.parent/f'cli-{secrets.token_hex(5)}.log';log.write_bytes(r.stdout+r.stderr);logs.append(log)
    assert (r.returncode==0)==want,f'{action}: unexpected exit'
    return r.stdout.decode('utf-8').strip()
def refuse_start(binary,db):
    n=port();log=db.parent/f'refused-{secrets.token_hex(5)}.log';logs.append(log)
    with log.open('wb') as f:
        proc=subprocess.Popen([str(binary),'serve',str(db),str(n)],stdout=f,stderr=subprocess.STDOUT,creationflags=flags)
    try:
        proc.wait(timeout=12)
    except subprocess.TimeoutExpired:
        stop(proc);raise AssertionError('incompatible host stayed running')
    return proc.returncode!=0 and 'Local church review:' not in log.read_text('utf-8',errors='replace')
def sql(db,query,args=()):
    with closing(sqlite3.connect(db)) as c:return c.execute(query,args).fetchall()
def dump(db):
    with closing(sqlite3.connect(db)) as c:return c.execute('PRAGMA user_version').fetchone(),list(c.iterdump())
def rewrite(db,body):
    with closing(sqlite3.connect(db)) as c:
        c.execute('UPDATE church_state SET state=? WHERE singleton=1',(body,));c.commit()
def login(user,pw):
    raw=req('login',dict(username=user,password=pw))['token'];credential_values.append(raw);return raw
def bad_sql(db,statement,args):
    with closing(sqlite3.connect(db)) as c:
        c.execute('PRAGMA foreign_keys=ON')
        try:c.execute(statement,args);c.commit()
        except sqlite3.IntegrityError:return True
        return False
def snapshot(db):return json.loads(sql(db,'SELECT state FROM church_state')[0][0])
with tempfile.TemporaryDirectory(prefix='b1a-disposable-',dir=root) as temp:
    fixture=pathlib.Path(temp);fresh=fixture/'fresh.sqlite';legacy=fixture/'legacy.sqlite';migrated=fixture/'migrated.sqlite';running=None
    pw='Synthetic-'+secrets.token_hex(16);credential_values.append(pw)
    try:
        running=start(a.exe,fresh)
        req('register',dict(username='fresh-user',password=pw));t=login('fresh-user',pw)
        req('my_churches',bearer=t);req('logout',bearer=t);req('my_churches',bearer=t,want=404)
        stop(running);running=None
        check('fresh v2 creates typed auth schema and works',sql(fresh,'PRAGMA user_version')==[(2,)] and sql(fresh,'SELECT count(*) FROM accounts')==[(1,)] and sql(fresh,'SELECT count(*) FROM sessions')==[(0,)] and set(snapshot(fresh))=={'directory','publications','community','references'})
        running=start(a.previous_exe,legacy)
        tokens={}
        for n in ('owner-a','owner-b','member-a','disabled-user'):
            req('register',dict(username=n,password=pw));tokens[n]=login(n,pw)
        stop(running);running=None
        ca=run_cli(a.previous_exe,'bootstrap',legacy,'owner-a','Synthetic North').split()[-1]
        cb=run_cli(a.previous_exe,'bootstrap',legacy,'owner-b','Synthetic South').split()[-1]
        run_cli(a.previous_exe,'account-disable',legacy,'disabled-user')
        running=start(a.previous_exe,legacy)
        oa,ob,member=tokens['owner-a'],tokens['owner-b'],tokens['member-a']
        invite=req('issue',dict(church=ca,recipient='member-a',role='Member',ttl=3600),oa)['token'];credential_values.append(invite)
        req('redeem',dict(church=ca,token=invite,accepted=True),member)
        group=req('group_create',dict(church=ca,name='Synthetic private group'),oa)['id']
        req('group_member',dict(church=ca,group=group,recipient='member-a',add=True),oa)
        prayer=req('create_shared_prayer',dict(church=ca,visibility='Group',group=group,consent=True,title='Synthetic prayer',body='Fictional only',country='US'),member)['id']
        future=int(time.time())+86400
        sermon=req('draft',dict(church=ca,kind='Sermon',title='Synthetic sermon',body='Fictional text',edition='ASV',verse='John 3:16',scheduled_at=future),oa)['id']
        req('publish',dict(church=ca,id=sermon,revision=1,published=True),oa)
        foreign=req('draft',dict(church=cb,kind='Devotional',title='Foreign synthetic',body='Fictional text'),ob)['id']
        req('publish',dict(church=cb,id=foreign,revision=1,published=True),ob)
        expired=login('owner-a',pw)
        stop(running);running=None
        old=snapshot(legacy);old['sessions'][hashlib.sha256(expired.encode()).hexdigest()]['expiry']=0
        rewrite(legacy,json.dumps(old,separators=(',',':')))
        before=dump(legacy);shutil.copyfile(legacy,migrated)
        running=start(a.exe,migrated)
        check('legacy valid tokens and owner/member roles survive exact migration',req('church',dict(church=ca),oa)['role']=='Owner' and req('church',dict(church=ca),member)['role']=='Member' and req('church',dict(church=cb),ob)['role']=='Owner')
        req('my_churches',bearer=tokens['disabled-user'],want=404)
        req('my_churches',bearer=expired,want=404)
        req('login',dict(username='disabled-user',password=pw),want=404)
        check('migrated disabled and expired identities denied',True)
        item=req('read',dict(church=ca,id=sermon,include_schedule=True),member)
        check('migrated sermon exact schedule and ASV verse link retained',item['scheduled_at']==future and item['verse']['address']=='John 3:16' and item['verse']['edition']=='ASV')
        check('migrated group-scoped prayer accessible only to invited group',req('shared_prayer',dict(church=ca,id=prayer),member)['group']==group)
        req('shared_prayer',dict(church=ca,id=prayer),ob,want=404)
        req('read',dict(church=ca,id=sermon),ob,want=404)
        req('read',dict(church=ca,id=foreign),member,want=404)
        check('cross-tenant prayer and publication IDs remain denied',True)
        stop(running);running=None
        check('source exact legacy logical dump unchanged',dump(legacy)==before)
        expected_accounts=sorted((n,f'{v["id"]:032x}',v['hash'],int(v.get('disabled',False))) for n,v in old['accounts'].items())
        expected_sessions=sorted((d,f'{s["account"]:032x}',s['expiry']) for d,s in old['sessions'].items())
        check('all migrated account/digest/expiry/disabled values exact',sql(migrated,'SELECT username,account_id,password_hash,disabled FROM accounts ORDER BY username')==expected_accounts and sql(migrated,'SELECT digest,account_id,expires_at FROM sessions ORDER BY digest')==expected_sessions)
        content=snapshot(migrated)
        check('v2 content exactly preserved without duplicate auth maps',content=={k:v for k,v in old.items() if k not in ('accounts','sessions')} and sql(migrated,'PRAGMA user_version')==[(2,)])
        stable=dump(migrated)
        check('exact legacy executable fails before listener on migrated v2',refuse_start(a.previous_exe,migrated))
        run_cli(a.previous_exe,'account-disable',migrated,'owner-a',want=False)
        check('legacy startup and operator cannot alter normalized records',dump(migrated)==stable)
        running=start(a.exe,migrated);req('my_churches',bearer=oa);stop(running);running=None
        check('v2 reopen idempotent after blocked legacy executable',dump(migrated)==stable)
        known=expected_accounts[0][1];digest=expected_sessions[0][0]
        check('direct SQL orphan/duplicate/hash key/expiry/disabled constraints enforced',
              bad_sql(migrated,'INSERT INTO sessions VALUES(?,?,?)',('c'*64,'f'*32,1)) and
              bad_sql(migrated,'INSERT INTO sessions VALUES(?,?,?)',(digest,known,1)) and
              bad_sql(migrated,'INSERT INTO accounts VALUES(?,?,?,?)',('another',known,'hash',0)) and
              bad_sql(migrated,'INSERT INTO accounts VALUES(?,?,?,?)',('UPPER','e'*32,'hash',0)) and
              bad_sql(migrated,'UPDATE sessions SET expires_at=-1 WHERE digest=?',(digest,)) and
              bad_sql(migrated,'UPDATE accounts SET disabled=2 WHERE account_id=?',(known,)))
        check('SQLite logical and foreign-key integrity established',sql(migrated,'PRAGMA integrity_check')==[('ok',)] and sql(migrated,'PRAGMA foreign_key_check')==[])
        running=start(a.exe,migrated)
        new_member=login('member-a',pw);req('logout',bearer=new_member);req('my_churches',bearer=member)
        req('logout_all',bearer=oa);req('my_churches',bearer=oa,want=404);req('my_churches',bearer=ob)
        # Verify failed mutation after domain mutation (draft with invalid verse) rolls back.
        count=len(req('drafts',dict(church=cb),ob)['entries'])
        req('draft',dict(church=cb,kind='Sermon',title='Must not persist',body='Synthetic',edition='ASV',verse='invalid reference'),ob,want=400)
        check('normalized transaction preserves current/all logout and rolls back failed content mutation',len(req('drafts',dict(church=cb),ob)['entries'])==count)
        req('revoke_member',dict(church=ca,recipient='member-a'),login('owner-a',pw))
        req('shared_prayer',dict(church=ca,id=prayer),member,want=404)
        check('stale role token cannot read after member revocation',True)
        stop(running);running=None
        run_cli(a.exe,'account-disable',migrated,'member-a')
        run_cli(a.exe,'account-enable',migrated,'member-a')
        running=start(a.exe,migrated);req('my_churches',bearer=member,want=404);req('my_churches',bearer=login('member-a',pw))
        check('normalized trusted enable/disable revokes previous tokens, explicit login required',True)
        stop(running);running=None
        # Exact old synthetic snapshots cloned each time; no real db. Corruption must fail without replacing v1.
        valid=json.dumps(old,separators=(',',':'));name='owner-a';row=old['accounts'][name];dg=next(iter(old['sessions']))
        def changed(fn):
            cp=json.loads(valid);fn(cp);return json.dumps(cp,separators=(',',':'))
        malformed=[
            ('duplicate raw account',valid.replace('"accounts":{','"accounts":{'+json.dumps(name)+':'+json.dumps(row,separators=(',',':'))+',',1)),
            ('duplicate raw digest',valid.replace('"sessions":{','"sessions":{'+json.dumps(dg)+':'+json.dumps(old['sessions'][dg],separators=(',',':'))+',',1)),
            ('normalized alias',changed(lambda v:v['accounts'].update({'OWNER-A':row}))),
            ('duplicate account id',changed(lambda v:v['accounts'].update({'alias-user':row}))),
            ('orphan session',changed(lambda v:v['sessions'][dg].update({'account':0}))),
            ('overflow expiry',changed(lambda v:v['sessions'][dg].update({'expiry':2**63}))),
            ('bad password hash',changed(lambda v:v['accounts'][name].update({'hash':'invalid'}))),
            ('malformed JSON','{broken'),
        ]
        for i,(label,body) in enumerate(malformed):
            invalid=fixture/f'bad-{i}.sqlite';shutil.copyfile(legacy,invalid);rewrite(invalid,body);before_invalid=dump(invalid)
            check(label+' fails closed and preserves v1',refuse_start(a.exe,invalid) and dump(invalid)==before_invalid)
        unknown=fixture/'future.sqlite';shutil.copyfile(legacy,unknown)
        with closing(sqlite3.connect(unknown)) as c:c.execute('PRAGMA user_version=99');c.commit()
        before_unknown=dump(unknown)
        check('unsupported future version fails without mutation',refuse_start(a.exe,unknown) and dump(unknown)==before_unknown)
        persisted=str(dump(migrated))
        check('no raw tokens/passwords in v2 dump or actual process/operator logs',all(v not in persisted and all(v not in f.read_text('utf-8',errors='replace') for f in logs) for v in credential_values))
    finally:stop(running)
result={'candidate_sha256':a.sha256.lower(),'previous_sha256':a.previous_sha256.lower(),'passed':cases,'count':len(cases),'scope':'B1a local fictional exact migration and typed auth only'}
out=root/('B1A-RESULT-'+a.sha256.lower()[:12]+'.json')
assert not out.exists(),'preserve prior result'
out.write_text(json.dumps(result,indent=2)+'\n',encoding='utf-8')
print('TOTAL',len(cases),flush=True)
