"""Focused changed-route review. Uses only an isolated synthetic profile."""
import json, pathlib, subprocess, time, urllib.request, urllib.error, tempfile, socket, secrets
root=pathlib.Path(__file__).resolve().parent
exe=root/'target'/'release'/'bibledesk-church-server.exe'
rows=[]
def check(name,yes):
    if not yes: raise AssertionError(name)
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
    return json.loads(body)
def start(db):
    p=subprocess.Popen([str(exe),'serve',str(db),str(port)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,creationflags=subprocess.CREATE_NO_WINDOW)
    for _ in range(100):
        try:
            with urllib.request.urlopen(origin,timeout=.3) as r:
                if r.status==200:return p
        except OSError:time.sleep(.12)
    p.terminate();p.wait(timeout=10);raise RuntimeError('service did not start')
def stop(p):p.terminate();p.wait(timeout=10)
def provision(db,user,name):
    r=subprocess.run([str(exe),'bootstrap',str(db),user,name],capture_output=True,text=True,check=True,creationflags=subprocess.CREATE_NO_WINDOW)
    return r.stdout.strip().split()[-1]
def join(church,owner,recipient,role,token):
    i=req('issue',dict(church=church,recipient=recipient,role=role,ttl=3600),owner)['token']
    req('redeem',dict(church=church,token=i,accepted=True),token)
def list_church(token,after=None):return req('my_churches',dict(after=after),token)
def list_draft(church,token,after=None,want=200):return req('drafts',dict(church=church,after=after),token,want)
with tempfile.TemporaryDirectory(prefix='church-qa-',dir=root) as temp:
    db=pathlib.Path(temp)/'fixture.sqlite';p=start(db)
    try:
        pw='Fixture-'+secrets.token_hex(16);accounts={}
        for u in ('owner-a','owner-b','publisher','member','admin','unjoined'):
            req('register',dict(username=u,password=pw));accounts[u]=req('login',dict(username=u,password=pw))['token']
        oa,ob,pub,member,admin,none=(accounts[x] for x in ('owner-a','owner-b','publisher','member','admin','unjoined'))
        stop(p);p=None
        a=provision(db,'owner-a','Fixture Alpha')
        b=provision(db,'owner-b','Fixture Beta')
        p=start(db)
        req('my_churches',want=404);check('unauthenticated membership discovery denied',True)
        check('unjoined account sees no other churches',list_church(none)=={'entries':[],'next_after':None})
        check('owner sees only own membership',list_church(oa)['entries']==[{'id':a,'name':'Fixture Alpha','role':'Owner'}])
        join(a,oa,'publisher','Publisher',pub);join(b,ob,'publisher','Member',pub)
        join(a,oa,'member','Member',member);join(a,oa,'admin','Admin',admin)
        actual=list_church(pub)['entries'];check('current memberships and precise per-church roles only',{(i['id'],i['role']) for i in actual}=={(a,'Publisher'),(b,'Member')})
        check('no extra account, invite or publication attributes',all(set(i)=={'id','name','role'} for i in actual))
        check('membership cursor skips earlier membership',list_church(pub,actual[0]['id'])['entries']==[actual[1]])
        req('my_churches',dict(after='not-a-church-id'),pub,want=400);check('invalid membership cursor rejected',True)
        req('church',dict(church=b),member,want=404);check('guessed tenant still denied',True)
        one=req('draft',dict(church=a,kind='Sermon',title='Draft one',body='Synthetic',edition='ASV',verse='John 3:16'),pub)
        two=req('draft',dict(church=a,kind='Devotional',title='Draft two',body='Synthetic'),oa)
        foreign=req('draft',dict(church=b,kind='Announcement',title='Foreign draft',body='Synthetic'),ob)
        req('drafts',dict(church=a),want=404);check('guest draft discovery denied',True)
        list_draft(a,member,want=404);list_draft(a,admin,want=404);check('member and admin cannot discover drafts',True)
        list_draft(b,pub,want=404);check('publisher role does not cross tenant into member role',True)
        listing=list_draft(a,pub)['entries'];check('publisher discovers only authorized church drafts',{x['id'] for x in listing}=={one['id'],two['id']} and all(set(x)=={'id','kind','title','revision'} for x in listing))
        check('owner and publisher list share same authorized draft scope',list_draft(a,oa)['entries']==listing)
        check('draft cursor does not duplicate preceding row',list_draft(a,pub,listing[0]['id'])['entries']==[listing[1]])
        req('edit',dict(church=a,id=one['id'],revision=1,title='Edited title',body='Edited body'),pub)
        check('edited draft title and revision refresh immediately',any(x['id']==one['id'] and x['title']=='Edited title' and x['revision']==2 for x in list_draft(a,pub)['entries']))
        published=req('publish',dict(church=a,id=one['id'],revision=2,published=True),pub)
        check('published item removed from draft list and visible in member feed',{x['id'] for x in list_draft(a,pub)['entries']}=={two['id']} and {x['id'] for x in req('feed',dict(church=a),member)['entries']}=={one['id']})
        req('publish',dict(church=a,id=one['id'],revision=published['revision'],published=False),pub)
        check('unpublished item returns to drafts and disappears from feed',{x['id'] for x in list_draft(a,pub)['entries']}=={one['id'],two['id']} and not req('feed',dict(church=a),member)['entries'])
        req('revoke_member',dict(church=a,recipient='publisher'),oa)
        check('revoked membership removed immediately while unrelated valid role remains',list_church(pub)['entries']==[{'id':b,'name':'Fixture Beta','role':'Member'}])
        list_draft(a,pub,want=404);check('revoked publisher discovery denied',True)
        req('revoke_member',dict(church=a,recipient='member'),oa);check('revoked final membership becomes empty',list_church(member)['entries']==[])
        with urllib.request.urlopen(origin) as r:html=r.read().decode('utf-8-sig')
        check('feed section precedes optional connect panel in shipped HTML',html.index('id="churchhome"')<html.index('id="connectpanel"') and 'aria-expanded="false"' in html and 'id="draftlist"' in html)
    finally:
        if p is not None:stop(p)
(root/'QA-WEB-UX-RESULT.json').write_text(json.dumps({'count':len(rows),'passed':rows,'scope':'focused changed-route process tests only; no visual browser claims'},indent=2))
print(len(rows),'focused checks passed')
