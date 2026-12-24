"""Focused group/shared-prayer process QA using fictional local data only."""
import json, pathlib, subprocess, time, urllib.request, urllib.error, tempfile, socket, secrets, argparse, sqlite3
from contextlib import closing
root=pathlib.Path(__file__).resolve().parent
exe=root/'target'/'release'/'bibledesk-church-server.exe';rows=[]
parser=argparse.ArgumentParser();parser.add_argument('--previous-exe',type=pathlib.Path,help='Optional exact previous local-review executable for actual snapshot upgrade test');args=parser.parse_args();previous=args.previous_exe.resolve() if args.previous_exe else exe
def check(name,yes):
    if not yes:raise AssertionError(name)
    rows.append(name);print('PASS',name,flush=True)
with socket.socket() as s:s.bind(('127.0.0.1',0));port=s.getsockname()[1]
origin=f'http://127.0.0.1:{port}'
def req(action,fields=None,token=None,want=200):
    h={'Content-Type':'application/json','Origin':origin}
    if token:h['Authorization']='Bearer '+token
    q=urllib.request.Request(origin+'/api',json.dumps({'action':action,**(fields or {})}).encode(),h)
    try:
        with urllib.request.urlopen(q,timeout=30) as r:status=r.status;body=r.read()
    except urllib.error.HTTPError as e:status=e.code;body=e.read()
    if status!=want:raise AssertionError(f'{action}: expected {want}, got {status}')
    try:return json.loads(body)
    except json.JSONDecodeError:
        if status==422:return {'rejected':True}
        raise
def start(db,binary=exe):
    p=subprocess.Popen([str(binary),'serve',str(db),str(port)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,creationflags=subprocess.CREATE_NO_WINDOW)
    for _ in range(100):
        try:
            with urllib.request.urlopen(origin,timeout=.3) as r:
                if r.status==200:return p
        except OSError:time.sleep(.12)
    p.terminate();p.wait(timeout=10);raise RuntimeError('server did not start')
def stop(p):p.terminate();p.wait(timeout=10)
def provision(db,user,name,binary=exe):return subprocess.run([str(binary),'bootstrap',str(db),user,name],capture_output=True,text=True,check=True,creationflags=subprocess.CREATE_NO_WINDOW).stdout.strip().split()[-1]
def join(c,issuer,user,role,token):
    raw=req('issue',dict(church=c,recipient=user,role=role,ttl=3600),issuer)['token'];req('redeem',dict(church=c,token=raw,accepted=True),token)
def groups(c,t,want=200):return req('groups',dict(church=c),t,want)
def group_member(c,g,user,add,t,want=200):return req('group_member',dict(church=c,group=g,recipient=user,add=add),t,want)
def prayers(c,t,arch=False,want=200):return req('shared_prayers',dict(church=c,include_archived=arch),t,want)
def get(c,p,t,want=200):return req('shared_prayer',dict(church=c,id=p),t,want)
def create(c,t,visibility='Church',group=None,consent=True,country='US',want=200):
    return req('create_shared_prayer',dict(church=c,visibility=visibility,group=group,consent=consent,title='Fictional request',body='Synthetic content only',country=country),t,want)
def edit(c,p,rev,t,want=200,**extra):
    return req('edit_shared_prayer',dict(church=c,id=p,revision=rev,title='Updated fictional request',body='Synthetic updated text',country='CA',status='Answered',**extra),t,want)
def archive(c,p,rev,arch,t,want=200):return req('archive_shared_prayer',dict(church=c,id=p,revision=rev,archived=arch),t,want)
with tempfile.TemporaryDirectory(prefix='church-qa-',dir=root) as temp:
    db=pathlib.Path(temp)/'fixture.sqlite';p=start(db,previous)
    try:
        pw='Synthetic-'+secrets.token_hex(16);u={}
        for n in ('owner-a','owner-b','admin-a','member-a','other-a','outsider'):
            req('register',dict(username=n,password=pw));u[n]=req('login',dict(username=n,password=pw))['token']
        oa,ob,admin,m,other,outsider=(u[x] for x in ('owner-a','owner-b','admin-a','member-a','other-a','outsider'))
        stop(p);p=None;a=provision(db,'owner-a','Fixture North',previous);b=provision(db,'owner-b','Fixture South',previous);p=start(db,previous)
        join(a,oa,'admin-a','Admin',admin);join(a,oa,'member-a','Member',m);join(a,oa,'other-a','Member',other);join(b,ob,'outsider','Member',outsider)
        stop(p);p=None
        with closing(sqlite3.connect(db)) as con:
            snapshot=json.loads(con.execute('SELECT state FROM church_state').fetchone()[0])
            if args.previous_exe:
                check('actual previous server snapshot has no community field','community' not in snapshot)
            else:
                snapshot.pop('community',None)
                con.execute('UPDATE church_state SET state=?',(json.dumps(snapshot),));con.commit()
        p=start(db)
        check('pre-community snapshot opens with empty groups and prayers, prior memberships retained',not groups(a,m)['entries'] and not prayers(a,m)['entries'] and req('church',dict(church=a),m)['role']=='Member')
        req('groups',dict(church=a),want=404);check('guest group discovery denied',True)
        req('group_create',dict(church=a,name='Unauthorized'),m,want=404);check('ordinary member cannot create groups',True)
        g=req('group_create',dict(church=a,name='Fixture group'),oa)['id'];gadmin=req('group_create',dict(church=a,name='Admin group'),admin)['id'];foreign=req('group_create',dict(church=b,name='Other tenant group'),ob)['id']
        check('owner/admin creation and creator membership',[x for x in groups(a,oa)['entries'] if x['id']==g]==[{'id':g,'name':'Fixture group','is_member':True,'can_manage':True}])
        group_member(a,g,'outsider',True,oa,want=404);group_member(a,foreign,'member-a',True,oa,want=404);group_member(a,g,'member-a',True,m,want=404);check('only manager can add active same-church members',True)
        group_member(a,g,'member-a',True,admin);check('active member added by admin',groups(a,m)['entries']==[{'id':g,'name':'Fixture group','is_member':True,'can_manage':False}])
        check('nonmember cannot discover private group metadata',groups(a,other)['entries']==[])
        check('manager view is separate from prayer membership',any(x['id']==g and x['can_manage'] and not x['is_member'] for x in groups(a,admin)['entries']))
        req('group_roster',dict(church=a,group=g),m,want=404);check('normal members cannot enumerate other group usernames',True)
        check('manager sees only actual group roster',req('group_roster',dict(church=a,group=g),admin)['entries']==['member-a','owner-a'])
        req('group_roster',dict(church=a,group=foreign),oa,want=404);req('group_roster',dict(church=a,group=g),ob,want=404);check('cross-tenant roster and guessed group identifier denied',True)
        groups(a,ob,want=404);check('cross-tenant group discovery denied',True)
        create(a,m,'Group',g,consent=False,want=400);create(a,m,country='Bangor',want=400);create(a,m,'Global',want=422);req('import_private_prayer',dict(church=a),m,want=422);check('explicit consent, country-only field and no global/private-journal route',True)
        create(a,other,'Group',g,want=404);create(a,m,'Group',foreign,want=404);create(a,m,'Church',g,want=400);check('scope cannot be forged or mixed',True)
        c=create(a,other,country=None)['id'];pr=create(a,m,'Group',g,country='us')['id']
        check('church request visible to all active church members',get(a,c,m)['visibility']=='Church' and get(a,c,admin)['country'] is None)
        check('group request visible only to current group participants',get(a,pr,oa)['group']==g and get(a,pr,m)['country']=='US')
        get(a,pr,other,want=404);get(a,pr,admin,want=404);get(a,pr,ob,want=404);get(b,pr,ob,want=404);check('guessed ID, nonparticipant admin, and cross-tenant prayer denied',True)
        check('list filters unauthorized scope and no author account identifiers',{x['id'] for x in prayers(a,other)['entries']}=={c} and all('author' not in x and 'account' not in x for x in prayers(a,m)['entries']))
        req('shared_prayers',dict(church=a),want=404);check('guest shared-prayer list denied',True)
        edit(a,pr,1,oa,want=404);archive(a,pr,1,True,admin,want=404);check('even church manager cannot edit or archive someone else request',True)
        rev=edit(a,pr,1,m)['revision'];check('author status/text/country update',get(a,pr,m)['status']=='Answered' and get(a,pr,m)['country']=='CA' and rev==2)
        edit(a,pr,1,m,want=409);edit(a,pr,rev,m,want=422,visibility='Church');check('stale revision and post-share visibility changes denied',True)
        rev=archive(a,pr,rev,True,m)['revision'];get(a,pr,oa,want=404)
        check('archive hidden from others and own archive opt-in only',pr not in {x['id'] for x in prayers(a,m)['entries']} and any(x['id']==pr and x['archived'] for x in prayers(a,m,True)['entries']) and pr not in {x['id'] for x in prayers(a,oa,True)['entries']})
        rev=archive(a,pr,rev,False,m)['revision'];check('restore preserves answered status and audience',get(a,pr,oa)['status']=='Answered' and not get(a,pr,m)['archived'])
        stop(p);p=None;p=start(db)
        check('group roster, shared request, revision survive restart',groups(a,m)['entries'][0]['id']==g and get(a,pr,m)['revision']==rev)
        rev=archive(a,pr,rev,True,m)['revision']
        group_member(a,g,'member-a',False,admin);get(a,pr,m,want=404);edit(a,pr,rev,m,want=404);archive(a,pr,rev,False,m,want=404)
        check('group removal denies archived author direct read/edit/restore and own archive list',groups(a,m)['entries']==[] and pr not in {x['id'] for x in prayers(a,m,True)['entries']})
        group_member(a,g,'member-a',True,oa);check('explicit group add restores author-only archived membership',get(a,pr,m)['id']==pr and get(a,pr,m)['archived'])
        get(a,pr,oa,want=404);rev=archive(a,pr,rev,False,m)['revision']
        req('revoke_member',dict(church=a,recipient='member-a'),oa)
        prayers(a,m,want=404);groups(a,m,want=404);get(a,c,m,want=404);get(a,pr,m,want=404);check('church revocation blocks group and whole-church scopes immediately',True)
        join(a,oa,'member-a','Member',m)
        check('church rejoin does not silently restore old group membership',groups(a,m)['entries']==[] and {x['id'] for x in prayers(a,m)['entries']}=={c})
        get(a,pr,m,want=404);check('rejoined church member still denied group guessed ID',True)
        with urllib.request.urlopen(origin) as r:html=r.read().decode('utf-8-sig')
        check('shipped web community panel separates opt-in and private journal','id="communitypanel"' in html and 'name="consent"' in html and 'Nothing is copied from your private notes' in html)
    finally:
        if p is not None:stop(p)
(root/'QA-COMMUNITY-RESULT.json').write_text(json.dumps({'count':len(rows),'passed':rows,'scope':'focused new group and shared prayer synthetic HTTP checks, not visual or production'},indent=2))
print(len(rows),'focused checks passed')
