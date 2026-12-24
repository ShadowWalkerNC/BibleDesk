"""Process-level QA: disposable DB only; no real credentials and no secret output."""
import json, pathlib, subprocess, sys, time, urllib.request, urllib.error, tempfile, socket, sqlite3, hashlib, secrets
from contextlib import closing
root=pathlib.Path(__file__).resolve().parent
exe=root/'target'/'release'/'bibledesk-church-server.exe'
with socket.socket() as s:
    s.bind(('127.0.0.1',0)); port=s.getsockname()[1]
origin=f'http://127.0.0.1:{port}'
rows=[]
raw_secrets=[]
def record(name, result):
    if not result: raise AssertionError(name)
    rows.append(name); print('PASS',name,flush=True)
def req(action,fields=None,token=None,want=200,origin_header=origin):
    headers={'Content-Type':'application/json','Origin':origin_header}
    if token: headers['Authorization']='Bearer '+token
    request=urllib.request.Request(origin+'/api',json.dumps({'action':action,**(fields or {})}).encode(),headers)
    try:
        with urllib.request.urlopen(request,timeout=30) as r: status=r.status; body=r.read()
    except urllib.error.HTTPError as e: status=e.code;body=e.read()
    if status!=want: raise AssertionError(f'{action}: wanted {want}, got {status}')
    try: return json.loads(body)
    except json.JSONDecodeError:
        if status==422: return {'rejected':True}
        raise
def start():
    with open(log_path,'ab') as out:
        p=subprocess.Popen([str(exe),'serve',str(db),str(port)],stdout=out,stderr=subprocess.STDOUT,creationflags=subprocess.CREATE_NO_WINDOW)
    for _ in range(50):
        try:
            with urllib.request.urlopen(origin,timeout=.3) as r:
                if r.status==200: return p
        except OSError: time.sleep(.12)
    p.terminate();raise RuntimeError('server did not start')
def stop(p):
    p.terminate();p.wait(timeout=10)
def bootstrap(username,name):
    a=subprocess.run([str(exe),'bootstrap',str(db),username,name],capture_output=True,text=True,creationflags=subprocess.CREATE_NO_WINDOW,check=True)
    return a.stdout.strip().split()[-1]
def invite(church,recipient,role,actor,ttl=3600):
    v=req('issue',dict(church=church,recipient=recipient,role=role,ttl=ttl),actor)['token'];raw_secrets.append(v);return v
def accept(church,raw,actor):
    req('preview_invite',dict(church=church,token=raw),actor)
    return req('redeem',dict(church=church,token=raw,accepted=True),actor)
with tempfile.TemporaryDirectory(prefix='church-qa-',dir=root) as scratch:
    db=pathlib.Path(scratch)/'fixture.sqlite'
    log_path=pathlib.Path(scratch)/'fixture.log'
    p=start()
    try:
        with socket.create_connection(('127.0.0.1',port),timeout=2) as sock:
            record('actual process responds over 127.0.0.1',sock.getpeername()==('127.0.0.1',port))
        try:
            urllib.request.urlopen(urllib.request.Request(origin,headers={'Host':f'localhost:{port}'}))
            raise AssertionError('unexpected alternate Host accepted')
        except urllib.error.HTTPError as e:
            record('alternate Host rejected',e.code==404)
        with urllib.request.urlopen(origin) as r: record('local Church HTML and no-store/CSP',b'Your church, together.' in r.read() and r.headers['Cache-Control']=='no-store' and "frame-ancestors 'none'" in r.headers['Content-Security-Policy'])
        req('feed',dict(church='0'*31+'1'),want=404)
        record('guest feed denied',True)
        password='QA-'+secrets.token_hex(16)
        raw_secrets.append(password)
        for u in ('owner-fixture','publisher-fixture','admin-fixture','member-fixture'):
            req('register',dict(username=u,password=password))
        record('four fictional accounts registered',True)
        req('register',dict(username='cross-origin-fixture',password=password),want=404,origin_header='https://example.invalid')
        record('cross-origin registration denied',True)
        sessions={}
        for u in ('owner','publisher','admin','member'):
            sessions[u]=req('login',dict(username=u+'-fixture',password=password))['token'];raw_secrets.append(sessions[u])
        owner,pub,admin,member=(sessions[x] for x in ('owner','publisher','admin','member'))
        record('four accounts authenticate',True)
        req('login',dict(username='owner-fixture',password='incorrect-password'),want=404)
        record('invalid password denied',True)
        req('church',dict(church='0'*31+'1'),owner,want=404)
        req('create_church',dict(name='Unauthorized'),owner,want=422)
        record('registered account cannot self-claim ownership',True)
        stop(p);p=None
        a=bootstrap('owner-fixture','Fixture North')
        b=bootstrap('member-fixture','Fixture South')
        record('explicit local bootstrap creates two independent churches',a!=b)
        p=start()
        record('persisted owner session recognized',req('church',dict(church=a),owner)['role']=='Owner')
        req('church',dict(church=b),owner,want=404)
        record('cross-church owner denied',True)
        t=invite(a,'publisher-fixture','Publisher',owner)
        req('preview_invite',dict(church=a,token=t),admin,want=404)
        req('preview_invite',dict(church=b,token=t),pub,want=404)
        record('invitation wrong recipient and tenant denied',True)
        record('publisher preview and accept',accept(a,t,pub)['role']=='Publisher')
        req('redeem',dict(church=a,token=t,accepted=True),pub,want=404)
        record('one-use invitation replay denied',True)
        t=invite(a,'admin-fixture','Admin',owner)
        accept(a,t,admin)
        req('issue',dict(church=a,recipient='member-fixture',role='Publisher',ttl=3600),admin,want=404)
        record('admin cannot grant publisher',True)
        t=invite(a,'member-fixture','Member',admin,ttl=1)
        time.sleep(1.2)
        req('preview_invite',dict(church=a,token=t),member,want=404)
        record('expired invitation denied',True)
        t=invite(a,'member-fixture','Member',admin)
        record('admin-issued member invitation accepted',accept(a,t,member)['role']=='Member')
        req('draft',dict(church=a,kind='Sermon',title='Unauthorized',body='Fixture'),admin,want=404)
        record('admin is not publisher',True)
        draft=req('draft',dict(church=a,kind='Sermon',title='A fictional sermon',body='Synthetic study text.',edition='ASV',verse='Jn 3:16'),pub)
        fields=dict(church=a,id=draft['id'])
        record('publisher draft persisted with revision',draft['revision']==1)
        record('shared v26 resolver validates exact linked verse',req('preview_draft',fields,pub)['verse']['address']=='John 3:16')
        req('draft',dict(church=a,kind='Devotional',title='Invalid',body='Invalid',edition='ASV',verse='John 100:100'),pub,want=400)
        record('invalid reference denied atomically',True)
        req('read',fields,member,want=404)
        record('member cannot read drafts',not req('feed',dict(church=a),member)['entries'])
        edit=req('edit',dict(**fields,revision=1,title='Revised fictional sermon',body='Revised synthetic text.'),pub)
        req('publish',dict(**fields,revision=1,published=True),pub,want=409)
        record('stale publisher mutation denied',edit['revision']==2)
        pubrev=req('publish',dict(**fields,revision=2,published=True),pub)['revision']
        record('member reads publication',req('read',fields,member)['body']=='Revised synthetic text.' and len(req('feed',dict(church=a),member)['entries'])==1)
        record('linked verse from pinned ASV catalog visible to member',len(req('read',fields,member)['verse']['text'])>10)
        req('read',dict(church=b,id=draft['id']),member,want=404)
        record('cross-church content denied even to another church owner',True)
        rev=req('publish',dict(**fields,revision=pubrev,published=False),pub)['revision']
        req('read',fields,member,want=404)
        record('unpublished content disappears',not req('feed',dict(church=a),member)['entries'])
        req('publish',dict(**fields,revision=rev,published=True),pub)
        stop(p);p=None;p=start()
        record('publication survives server restart',req('read',fields,member)['title']=='Revised fictional sermon')
        for kind in ('Devotional','Announcement'):
            other=req('draft',dict(church=a,kind=kind,title='Fictional '+kind,body='Synthetic content',edition='WEB',verse='Genesis 1:1'),pub)
            req('publish',dict(church=a,id=other['id'],revision=other['revision'],published=True),pub)
            record(kind+' published with verified WEB verse',req('read',dict(church=a,id=other['id']),member)['verse']['address']=='Genesis 1:1')
        req('revoke_member',dict(church=a,recipient='member-fixture'),admin)
        req('read',fields,member,want=404);req('feed',dict(church=a),member,want=404)
        record('revoked member session rechecked for access',True)
        pending=invite(a,'member-fixture','Member',admin)
        req('revoke_invite',dict(church=a,token=pending),admin)
        req('preview_invite',dict(church=a,token=pending),member,want=404)
        record('explicit invitation revocation denies pending token',True)
        pending=invite(a,'member-fixture','Member',admin)
        req('revoke_member',dict(church=a,recipient='admin-fixture'),owner)
        req('preview_invite',dict(church=a,token=pending),member,want=404)
        record('revoking issuer disables pending invitations',True)
        req('logout',token=pub)
        req('feed',dict(church=a),pub,want=404)
        record('logout token invalidated',True)
        stop(p);p=None
        with closing(sqlite3.connect(db)) as con:
            persisted=con.execute('SELECT state FROM church_state').fetchone()[0]
            record('no raw passwords, invite or session tokens persisted',all(v not in persisted for v in raw_secrets))
            state=json.loads(persisted);state['sessions'][hashlib.sha256(owner.encode()).hexdigest()]['expiry']=0
            con.execute('UPDATE church_state SET state=?',(json.dumps(state),));con.commit()
        p=start();req('feed',dict(church=a),owner,want=404)
        record('expired session denied after restart',True)
        print(f'{len(rows)} checks passed',flush=True)
    finally:
        if p is not None:stop(p)
    logs=log_path.read_text(errors='replace')
    record('no raw credentials or tokens in actual server stdout/stderr',all(v not in logs for v in raw_secrets))
(root/'QA-RESULT.json').write_text(json.dumps({'passed':rows,'count':len(rows),'scope':'disposable loopback HTTP process and SQLite restart; no real accounts, TLS or remote traffic'},indent=2))
