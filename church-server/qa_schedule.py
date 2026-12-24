"""Focused sermon-event scheduling QA; no personal profile or existing database."""
import argparse, datetime, hashlib, json, os, pathlib, secrets, socket, sqlite3, subprocess, tempfile, time, urllib.request, urllib.error
from contextlib import closing
root=pathlib.Path(__file__).resolve().parent
exe=root/'target'/'release'/'bibledesk-church-server.exe';rows=[]
parser=argparse.ArgumentParser();parser.add_argument('--previous-exe',type=pathlib.Path,help='Exact previous local-review executable for actual migration fixture');args=parser.parse_args();previous=args.previous_exe.resolve() if args.previous_exe else exe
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
def draft(c,t,title,kind='Sermon',at=None,want=200,legacy=False):
    f=dict(church=c,kind=kind,title=title,body='Synthetic sermon content')
    if not legacy:f['scheduled_at']=at
    return req('draft',f,t,want)
def pub(c,d,t,rev=1,on=True,want=200):return req('publish',dict(church=c,id=d,revision=rev,published=on),t,want)
def feed(c,t,category=None,want=200,**kw):return req('scheduled_feed',dict(church=c,category=category,**kw),t,want)
def preview(c,d,t,want=200):return req('preview_draft',dict(church=c,id=d,include_schedule=True),t,want)
def read(c,d,t,want=200):return req('read',dict(church=c,id=d,include_schedule=True),t,want)
def edit(c,d,rev,t,schedule=None,want=200,legacy=False):
    f=dict(church=c,id=d,revision=rev,title='Edited sermon',body='Edited synthetic text')
    if not legacy:f['schedule']=schedule
    return req('edit',f,t,want)
def ids(rows):return [x['id'] for x in rows]
with tempfile.TemporaryDirectory(prefix='church-qa-',dir=root) as temp:
    db=pathlib.Path(temp)/'fixture.sqlite';p=start(db,previous)
    try:
        pw='Synthetic-'+secrets.token_hex(16);u={}
        for n in ('owner','publisher','member','admin','foreign-owner'):
            req('register',dict(username=n,password=pw));u[n]=req('login',dict(username=n,password=pw))['token']
        owner,publisher,member,admin,foreign=(u[x] for x in ('owner','publisher','member','admin','foreign-owner'))
        stop(p);p=None;a=provision(db,'owner','Fixture North',previous);b=provision(db,'foreign-owner','Fixture South',previous);p=start(db,previous)
        join(a,owner,'publisher','Publisher',publisher);join(a,owner,'member','Member',member);join(a,owner,'admin','Admin',admin)
        legacy=draft(a,owner,'Legacy undated sermon',legacy=True)['id'];pub(a,legacy,owner)
        legacy_d=draft(a,owner,'Legacy private draft',legacy=True)['id']
        dev=draft(a,owner,'Legacy devotional','Devotional',legacy=True)['id'];pub(a,dev,owner)
        ann=draft(a,owner,'Legacy announcement','Announcement',legacy=True)['id'];pub(a,ann,owner)
        foreign_entry=draft(b,foreign,'Different church legacy',legacy=True)['id'];pub(b,foreign_entry,foreign)
        stop(p);p=None
        with closing(sqlite3.connect(db)) as con:
            snapshot=json.loads(con.execute('SELECT state FROM church_state').fetchone()[0])
            entries=[pair[1] for pair in snapshot['publications']['entries']]
            if args.previous_exe:check('actual previous service snapshot has no event timestamp',entries and all('scheduled_at' not in x for x in entries))
            else:
                for x in entries:x.pop('scheduled_at',None)
                con.execute('UPDATE church_state SET state=?',(json.dumps(snapshot),));con.commit()
        p=start(db)
        initial=feed(a,member);sections=initial['sections'];now=initial['as_of_utc']
        check('legacy sermons undated, legacy other updates retained, draft/foreign excluded',ids(sections['Unscheduled']['entries'])==[legacy] and set(ids(sections['Other']['entries']))=={dev,ann} and not sections['Upcoming']['entries'] and not sections['Past']['entries'])
        check('legacy preview defaults timestamp null without changing draft status',preview(a,legacy_d,owner)['scheduled_at'] is None and preview(a,legacy_d,owner)['status']=='Draft')
        old_feed=req('feed',dict(church=a),member)
        old_read=req('read',dict(church=a,id=legacy),member)
        old_drafts=req('drafts',dict(church=a),owner)
        old_preview=req('preview_draft',dict(church=a,id=legacy_d),owner)
        check('existing native-compatible feed/read/draft response shapes unchanged',all(set(x)=={'id','kind','title','revision'} for x in old_feed['entries']+old_drafts['entries']) and 'scheduled_at' not in old_read and 'scheduled_at' not in old_preview)
        req('scheduled_feed',dict(church=a),want=404);feed(a,foreign,want=404);check('guest and unrelated church cannot access scheduled feed',True)
        draft(a,member,'Unauthorized at',at=now+100,want=404);draft(a,admin,'Unauthorized at',at=now+100,want=404);check('only owner/publisher schedule drafts',True)
        draft(a,publisher,'Invalid announcement','Announcement',now+100,want=400);draft(a,publisher,'Invalid devotion','Devotional',now+100,want=400);check('non-sermons cannot receive event dates',True)
        otherdraft=draft(a,publisher,'Undated announcement draft','Announcement')['id'];edit(a,otherdraft,1,publisher,dict(mode='set',at=now+100),want=400);check('non-sermon edit cannot attach an event date',preview(a,otherdraft,publisher)['scheduled_at'] is None and preview(a,otherdraft,publisher)['revision']==1)
        draft(a,publisher,'Too early',at=-2208988801,want=400);draft(a,publisher,'Too late',at=4133980800,want=400);draft(a,publisher,'Noninteger',at=1.5,want=422);draft(a,publisher,'String time',at='2027-01-01T00:30:00Z',want=422)
        low=draft(a,publisher,'Bound start',at=-2208988800)['id'];high=draft(a,publisher,'Bound end',at=4133980799)['id'];check('signed UTC seconds exact bounds and invalid timestamp forms',preview(a,low,publisher)['scheduled_at']==-2208988800 and preview(a,high,publisher)['scheduled_at']==4133980799)
        future_d=draft(a,publisher,'Future draft invisible',at=now+86400)['id'];past_d=draft(a,publisher,'Past draft invisible',at=now-86400)['id']
        req('read',dict(church=a,id=future_d),member,want=404);req('read',dict(church=a,id=past_d),member,want=404)
        check('date alone cannot publish future or already-past draft',all(future_d not in ids(s['entries']) and past_d not in ids(s['entries']) for s in feed(a,member)['sections'].values()))
        dates=[('Upcoming near',now+3600),('Upcoming later',now+7200),('Upcoming tie',now+3600),('Past near',now-3600),('Past older',now-7200)]
        made={}
        for name,at in dates:
            d=draft(a,publisher,name,at=at)['id'];pub(a,d,publisher);made[d]=at
        fixed=now-10;boundary=draft(a,owner,'Exact boundary',at=fixed)['id'];pub(a,boundary,owner)
        undated=draft(a,publisher,'New undated')['id'];pub(a,undated,publisher)
        grouped=feed(a,member);groups=grouped['sections'];asof=grouped['as_of_utc'];up=groups['Upcoming']['entries'];past=groups['Past']['entries']
        expected_up=sorted((d for d,t in made.items() if t>=asof),key=lambda d:(made[d],d));expected_past=sorted([d for d,t in made.items() if t<asof]+[boundary],key=lambda d:(-(fixed if d==boundary else made[d]),d))
        check('upcoming earliest-first / past latest-first with stable ID ties',ids(up)==expected_up and ids(past)==expected_past)
        check('single grouped response classifies exactly once',len({x['id'] for g in groups.values() for x in g['entries']})==sum(len(g['entries']) for g in groups.values()) and set(ids(groups['Unscheduled']['entries']))=={legacy,undated})
        check('exact UTC boundary included upcoming, next second classified past',boundary in ids(feed(a,member,'Upcoming',as_of_utc=fixed)['entries']) and boundary not in ids(feed(a,member,'Past',as_of_utc=fixed)['entries']) and boundary in ids(feed(a,member,'Past',as_of_utc=fixed+1)['entries']))
        page1=feed(a,member,'Upcoming',limit=1,as_of_utc=asof);page2=feed(a,member,'Upcoming',limit=1,offset=page1['next_offset'],as_of_utc=asof)
        check('same UTC snapshot paginates without duplicate',ids(page1['entries'])==expected_up[:1] and ids(page2['entries'])==expected_up[1:2] and page2['as_of_utc']==asof)
        feed(a,member,'Upcoming',as_of_utc=asof+3600,want=400);feed(a,member,'Past',as_of_utc=asof-7200,want=400);feed(a,member,offset=1,want=400);check('future/stale snapshot and ambiguous grouped offset rejected',True)
        utc=int(datetime.datetime.fromisoformat('2027-01-01T00:30:00+00:00').timestamp());z=draft(a,publisher,'UTC midnight boundary',at=utc)['id'];check('exact ISO UTC instant persisted as signed epoch seconds',preview(a,z,publisher)['scheduled_at']==utc)
        rev=edit(a,z,1,publisher,legacy=True)['revision'];check('legacy edit preserves scheduling metadata',preview(a,z,publisher)['scheduled_at']==utc and rev==2)
        edit(a,z,1,publisher,dict(mode='set',at=now),want=409);edit(a,z,rev,member,dict(mode='clear'),want=404);edit(a,z,rev,admin,dict(mode='clear'),want=404);edit(a,z,rev,foreign,dict(mode='clear'),want=404);check('stale, unauthorized and cross-tenant schedule change denied',True)
        rev=edit(a,z,rev,publisher,dict(mode='set',at=now+1200))['revision'];check('explicit reschedule persisted on draft revision',preview(a,z,publisher)['scheduled_at']==now+1200 and rev==3)
        published=pub(a,z,publisher,rev)['revision'];check('explicit publish exposes scheduled sermon to member',read(a,z,member)['scheduled_at']==now+1200 and z in ids(feed(a,member,'Upcoming')['entries']))
        edit(a,z,published,publisher,dict(mode='clear'),want=409);check('published date cannot be silently edited',True)
        rev=pub(a,z,publisher,published,False)['revision'];rev=edit(a,z,rev,publisher,dict(mode='clear'))['revision'];pub(a,z,publisher,rev)
        check('unpublish-edit clear-republish deliberately moves to undated',read(a,z,member)['scheduled_at'] is None and z in ids(feed(a,member,'Unscheduled')['entries']))
        stop(p);p=None;p=start(db)
        check('restart retains scheduled/published and unscheduled/legacy states',read(a,boundary,member)['scheduled_at']==fixed and read(a,z,member)['scheduled_at'] is None and preview(a,past_d,publisher)['status']=='Draft')
        with urllib.request.urlopen(origin) as r:html=r.read().decode('utf-8-sig')
        check('shipped web categories and UTC explicit draft/publish explanation',all(x in html for x in ('Upcoming sermons','Past sermons','Undated sermons','Announcements &amp; devotionals','Sermon date and time (UTC','Saving a date does not publish')))
    finally:
        if p is not None:stop(p)
# Test the actual two browser conversion functions under different process timezones.
script=(root/'src'/'church.js').read_text(encoding='utf-8-sig')
snippet=script[script.index('function utcDate(seconds)'):script.index('function clearFeed()')]
code=snippet+"\nconst s=eventSeconds('2027-01-01T00:30'); console.log(JSON.stringify([s,utcDate(s)]));"
for zone in ('UTC','America/New_York','Asia/Tokyo'):
    r=subprocess.run(['node','-e',code],capture_output=True,text=True,check=True,env={**os.environ,'TZ':zone})
    actual=json.loads(r.stdout)
    check('browser UTC conversion independent of '+zone,actual==[utc,'2027-01-01 00:30:00 UTC'])
(root/'QA-SCHEDULE-RESULT.json').write_text(json.dumps({'count':len(rows),'passed':rows,'scope':'focused sermon scheduling and legacy migration HTTP plus actual JS conversion functions; no visual/production claims'},indent=2))
print(len(rows),'focused checks passed')
