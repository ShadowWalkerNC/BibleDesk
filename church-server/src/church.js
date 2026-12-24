'use strict';
const el=id=>document.getElementById(id);
const data=form=>Object.fromEntries(new FormData(form));
const notice=(msg,error=false)=>{el('notice').textContent=msg;el('notice').classList.toggle('error',error);if(error)el('notice').focus()};
let session='',church='',role='',draft=null,preview=null,article=null,dirty=false,epoch=0,churchCursor=null,draftCursor=null;
const canPublish=()=>['Owner','Publisher'].includes(role);
const canManage=()=>['Owner','Admin'].includes(role);
class ApiError extends Error{constructor(message,status){super(message);this.status=status}}
class StaleRequest extends Error{}
class SessionEnded extends Error{}
async function call(action,fields={}){
    const current=epoch,token=session;
    const res=await fetch('/api',{method:'POST',headers:{'Content-Type':'application/json',...(token?{'Authorization':'Bearer '+token}:{})},body:JSON.stringify({action,...fields})});
    if(current!==epoch||token!==session)throw new StaleRequest();
    let out;try{out=await res.json()}catch{if(current!==epoch||token!==session)throw new StaleRequest();throw new ApiError('Check your request and try again.',res.status)}
    if(current!==epoch||token!==session)throw new StaleRequest();
    if(!res.ok)throw new ApiError(out.error||'Request not available.',res.status);
    return out;
}
function run(fn){return async e=>{e.preventDefault();notice('');try{await fn(e)}catch(err){if(!(err instanceof StaleRequest))notice(err.message,true)}}}
function wipeArticle(){article=null;el('article').hidden=true;for(const id of ['kind','title','body','verse','article_schedule'])el(id).textContent='';el('verse').hidden=true;el('unpublish').hidden=true;el('article_schedule').hidden=true}
function updateScheduleVisibility(){const f=el('draft'),sermon=f.elements.kind.value==='Sermon';el('schedulefield').hidden=!sermon;f.elements.scheduled_at.disabled=!sermon}
function editMode(existing){const f=el('draft');f.elements.kind.disabled=existing;f.elements.edition.disabled=existing;f.elements.verse.disabled=existing;el('savedraft').textContent=existing?'Save draft changes':'Save new draft';el('editheading').textContent=existing?'Edit publication':'New publication';updateScheduleVisibility()}
function resetDraft(){draft=null;dirty=false;el('draft').reset();el('publish').disabled=true;el('draftstate').textContent='';editMode(false)}
function resetInvite(){preview=null;el('invite').reset();el('accept').disabled=true;el('preview').textContent=''}
function clearChurch(){
    epoch++;church='';role='';draftCursor=null;el('churchhome').hidden=true;el('heading').textContent='Your church, together.';el('role').textContent='';clearFeed();wipeArticle();resetDraft();el('draftlist').replaceChildren();el('draftempty').textContent='';el('moredrafts').hidden=true;el('publisher').hidden=true;el('manager').hidden=true;el('issued').textContent='';el('issue').reset();resetInvite();resetCommunity();
}
function signOut(){clearChurch();session='';churchCursor=null;el('login').reset();el('auth').hidden=false;el('workspace').hidden=true;el('logout').hidden=true;el('logout_all').hidden=true;el('connectpanel').hidden=true;el('changechurch').setAttribute('aria-expanded','false');el('memberships').replaceChildren();el('membershipstatus').textContent='';el('morechurches').hidden=true;el('connect').reset()}
function showConnect(show){el('connectpanel').hidden=!show;el('changechurch').setAttribute('aria-expanded',String(show))}
function button(label,fn){const b=document.createElement('button');b.type='button';b.className='secondary';b.textContent=label;b.onclick=run(fn);return b}
function membershipCard(m){const box=document.createElement('article');box.className='membership';const h=document.createElement('h3');h.textContent=m.name;const p=document.createElement('p');p.textContent=m.role;box.append(h,p,button(m.id===church?'Current church':'Open church',()=>openChurch(m.id)));return box}
async function listChurches(append=false,auto=false){
    let r;try{r=await call('my_churches',{after:append?churchCursor:null})}catch(err){if(err instanceof StaleRequest)throw err;if(err instanceof ApiError&&err.status===404){signOut();throw new SessionEnded('Your session ended. Sign in again.')}throw err}
    if(!append)el('memberships').replaceChildren();
    for(const m of r.entries)el('memberships').append(membershipCard(m));
    churchCursor=r.next_after;el('morechurches').hidden=!churchCursor;
    el('membershipstatus').textContent=el('memberships').children.length?'Choose a church you belong to.':'No current church memberships. Use a private invitation to join.';
    if(auto&&r.entries.length===1&&!r.next_after){await openChurch(r.entries[0].id);return}
    if(!church)showConnect(true);
}
function clearStaleMemberships(){churchCursor=null;el('memberships').replaceChildren();el('membershipstatus').textContent='';el('morechurches').hidden=true;el('connect').reset()}
async function unavailable(){clearChurch();clearStaleMemberships();showConnect(true);try{await listChurches()}catch(err){if(err instanceof StaleRequest)throw err;if(err instanceof SessionEnded)throw err;throw new Error('Your church list could not be checked. You are still signed in locally. Use Change / join church or Refresh to retry.')}throw new Error('This church or item is unavailable. Check your membership or choose another church. Use Refresh or Change / join church to retry.')}
async function scoped(action,fields={}){try{return await call(action,{church,...fields})}catch(err){if(err instanceof ApiError&&err.status===404)return unavailable();throw err}}
el('login').onsubmit=run(async()=>{let r;try{r=await call('login',data(el('login')))}catch(err){if(err instanceof ApiError&&err.status===404)throw Error('Check your username and password.');throw err}session=r.token;epoch++;el('login').reset();el('auth').hidden=true;el('workspace').hidden=false;el('logout').hidden=false;el('logout_all').hidden=false;showConnect(true);await listChurches(false,true);notice('Signed in.')});
el('register').onclick=run(async()=>{if(!el('login').reportValidity())return;await call('register',data(el('login')));notice('Local account created. Sign in to continue.')});
let signOutBusy=false;
async function requestSignOut(all){
    if(signOutBusy||!session)return;
    if(all&&!window.confirm('Sign out all devices? This includes this device and all other sessions. Unsaved edits will be lost. Continue?'))return;
    signOutBusy=true;el('logout').disabled=true;el('logout_all').disabled=true;
    const token=session;
    try{
        const r=await call(all?'logout_all':'logout');
        if(token!==session)return;
        if(!r||r.signed_out!==true)throw new Error('Sign-out response was not confirmed.');
        signOut();notice(all?'Signed out of all devices.':'Signed out.');
    }catch(err){
        // A church change can invalidate the request epoch without changing the bearer.
        // Keep no private UI for that bearer even when the result is uncertain.
        if(token!==session)return;
        signOut();notice(all?'Other devices may still be signed in. This device is signed out locally. Sign in again and retry if needed.':'This device is signed out locally. Server sign-out was not confirmed.',true);
    }finally{signOutBusy=false;el('logout').disabled=false;el('logout_all').disabled=false}
}
el('logout').onclick=run(()=>requestSignOut(false));
el('logout_all').onclick=run(()=>requestSignOut(true));
async function openChurch(c){
    let v;try{v=await call('church',{church:c})}catch(err){if(err instanceof ApiError&&err.status===404)return unavailable();if(err instanceof ApiError&&err.status===400)throw Error('Check the church ID and your membership or invitation.');throw err}
    if(dirty&&!window.confirm('Discard the unsaved draft changes and open this church?'))return;
    clearChurch();church=v.id;role=v.role;el('churchhome').hidden=false;el('heading').textContent=v.name;el('role').textContent=role;el('publisher').hidden=!canPublish();el('manager').hidden=!canManage();
    el('inviterole').replaceChildren(...(role==='Owner'?['Member','Publisher','Admin']:['Member']).map(r=>new Option(r,r)));showConnect(false);await refresh();
}
el('connect').onsubmit=run(async()=>{await openChurch(data(el('connect')).church);el('connect').reset()});
el('changechurch').onclick=run(async()=>{const next=el('connectpanel').hidden;showConnect(next);if(next){await listChurches();el('connectheading').focus();el('connectpanel').scrollIntoView({block:'nearest'})}});
el('morechurches').onclick=run(()=>listChurches(true));
const categories=['Upcoming','Past','Unscheduled','Other'];
const feedOffsets=new Map();let feedAsOf=null;
function utcDate(seconds){
    if(seconds==null)return '';
    return new Date(seconds*1000).toISOString().replace('T',' ').replace('.000Z',' UTC');
}
function eventSeconds(value){
    if(!value)return null;
    const milliseconds=Date.parse((value.length===16?value+':00':value)+'Z');
    if(!Number.isFinite(milliseconds)||!Number.isInteger(milliseconds/1000))throw Error('Enter an exact UTC date and time.');
    return milliseconds/1000;
}
function clearFeed(){feedOffsets.clear();feedAsOf=null;el('empty').textContent='';el('feed_time').textContent='';for(const category of categories){el('grid-'+category).replaceChildren();el('empty-'+category).textContent='';el('more-'+category).hidden=true}}
function feedCard(item){
    const card=document.createElement('article');card.className='card';card.dataset.id=item.id;
    const kind=document.createElement('p');kind.className='eyebrow';kind.textContent=item.kind;
    const title=document.createElement('h3');title.textContent=item.title;
    card.append(kind,title);
    if(item.scheduled_at!=null){const when=document.createElement('p');when.className='muted';when.textContent=utcDate(item.scheduled_at);card.append(when)}
    card.append(button('Read',async()=>{
        const entry=await scoped('read',{id:item.id,include_schedule:true});article=entry;el('article').hidden=false;el('kind').textContent=entry.kind;el('title').textContent=entry.title;el('body').textContent=entry.body;
        el('article_schedule').hidden=entry.scheduled_at==null;el('article_schedule').textContent=utcDate(entry.scheduled_at);
        el('verse').hidden=!entry.verse;el('verse').textContent=entry.verse?entry.verse.address+' · '+entry.verse.edition+' — '+entry.verse.text:'';el('unpublish').hidden=!canPublish();el('article').scrollIntoView({block:'nearest'})
    }));
    return card;
}
function renderFeedSection(category,page,append=false){
    const grid=el('grid-'+category);if(!append)grid.replaceChildren();
    const ids=new Set([...grid.children].map(c=>c.dataset.id));
    for(const item of page.entries){if(!ids.has(item.id)){grid.append(feedCard(item));ids.add(item.id)}}
    const empty={Upcoming:'No upcoming sermons.',Past:'No past dated sermons.',Unscheduled:'No undated sermons.',Other:'No announcements or devotionals.'};
    el('empty-'+category).textContent=grid.children.length?'':empty[category];
    feedOffsets.set(category,page.next_offset);el('more-'+category).hidden=page.next_offset==null;
}
async function feed(){
    const r=await scoped('scheduled_feed',{limit:20});clearFeed();feedAsOf=r.as_of_utc;
    el('feed_time').textContent='Sermon dates shown in UTC · as of '+utcDate(feedAsOf);
    for(const category of categories)renderFeedSection(category,r.sections[category]);
    if(article&&!categories.some(c=>[...el('grid-'+c).children].some(e=>e.dataset.id===article.id)))wipeArticle();
}
for(const category of categories)el('more-'+category).onclick=run(async()=>{
    const offset=feedOffsets.get(category);if(offset==null||feedAsOf==null)return;
    const r=await scoped('scheduled_feed',{category,offset,limit:20,as_of_utc:feedAsOf});renderFeedSection(category,r,true);
});
async function drafts(append=false){
    if(!canPublish())return;
    const r=await scoped('drafts',{after:append?draftCursor:null,include_schedule:true});
    if(!append)el('draftlist').replaceChildren();
    for(const item of r.entries){const row=document.createElement('div');row.className='draftrow';const title=document.createElement('span');title.textContent=item.title+' · '+item.kind+(item.scheduled_at!=null?' · '+utcDate(item.scheduled_at):'');row.append(title,button('Open draft',()=>loadDraft(item.id)));el('draftlist').append(row)}
    draftCursor=r.next_after;el('moredrafts').hidden=!draftCursor;el('draftempty').textContent=el('draftlist').children.length?'':'No saved drafts.';
}
async function refresh(){await feed();if(canPublish())await drafts();if(el('communitypanel').open)await refreshCommunity()}
el('refresh').onclick=run(()=>refresh());
el('moredrafts').onclick=run(()=>drafts(true));
async function loadDraft(id){
    if(dirty&&!window.confirm('Discard unsaved draft changes?'))return;
    const d=await scoped('preview_draft',{id,include_schedule:true});if(d.status!=='Draft')throw Error('This item is no longer a draft. Refresh the list.');
    draft={id:d.id,revision:d.revision};dirty=false;const f=el('draft');f.elements.kind.value=d.kind;f.elements.title.value=d.title;f.elements.body.value=d.body;f.elements.edition.value=d.verse?.edition||'ASV';f.elements.verse.value=d.verse?.address||'';f.elements.scheduled_at.value=d.scheduled_at==null?'':new Date(d.scheduled_at*1000).toISOString().slice(0,19);editMode(true);el('publish').disabled=false;el('draftstate').textContent='Draft opened. Revision '+d.revision;f.elements.title.focus();
}
el('newdraft').onclick=run(async()=>{if(dirty&&!window.confirm('Discard unsaved draft changes?'))return;resetDraft();el('draft').elements.title.focus()});
el('invite').oninput=()=>{preview=null;el('accept').disabled=true;el('preview').textContent=''};
el('invite').onsubmit=run(async()=>{const f=data(el('invite'));let p;try{p=await call('preview_invite',f)}catch(err){if(err instanceof ApiError&&err.status===404)return unavailable();if(err instanceof ApiError&&err.status===400)throw Error('Check the church ID, invitation code, and signed-in recipient account.');throw err}preview=f;el('preview').textContent='Invited role: '+p.role+'. Review before accepting.';el('accept').disabled=false});
el('accept').onclick=run(async()=>{if(!preview)return;try{await call('redeem',{...preview,accepted:true})}catch(err){if(err instanceof ApiError&&err.status===404){resetInvite();return unavailable()}throw err}const c=preview.church;resetInvite();await openChurch(c)});
el('draft').onsubmit=run(async()=>{
    const form=el('draft'),f=data(form),sermon=form.elements.kind.value==='Sermon';
    const at=sermon?eventSeconds(form.elements.scheduled_at.value):null;
    delete f.scheduled_at;
    if(draft){
        const fields={id:draft.id,revision:draft.revision,title:f.title,body:f.body};
        if(sermon)fields.schedule=at==null?{mode:'clear'}:{mode:'set',at};
        const r=await scoped('edit',fields);draft.revision=r.revision;
    }else{draft=await scoped('draft',{...f,scheduled_at:at})}
    dirty=false;editMode(true);el('publish').disabled=false;el('draftstate').textContent='Draft saved. Revision '+draft.revision;await drafts();
});
el('draft').oninput=()=>{updateScheduleVisibility();dirty=true;el('publish').disabled=true;el('draftstate').textContent='Unsaved changes. Save before publishing.'};
el('publish').onclick=run(async()=>{if(!draft||dirty)return;await scoped('publish',{id:draft.id,revision:draft.revision,published:true});resetDraft();el('draftstate').textContent='Published.';await refresh()});
el('unpublish').onclick=run(async()=>{if(!article||!canPublish())return;await scoped('publish',{id:article.id,revision:article.revision,published:false});wipeArticle();await refresh();notice('Unpublished. Available in Church drafts.')});
el('issue').onsubmit=run(async()=>{const r=await scoped('issue',{...data(el('issue')),ttl:3600});el('issued').textContent=r.token});

let communityGroups=[],prayerCursor=null;
function resetCommunity(){
    communityGroups=[];prayerCursor=null;el('communitypanel').open=false;el('groupslist').replaceChildren();el('groupempty').textContent='';el('groupmanagement').hidden=true;el('groupmembers').hidden=true;el('roster').replaceChildren();el('groupcreate').reset();el('groupmembers').reset();el('groupmembers').elements.group.replaceChildren();el('prayerlist').replaceChildren();el('prayerempty').textContent='';el('moreprayers').hidden=true;el('showarchive').checked=false;el('shareprayer').reset();el('shareprayer').elements.audience.replaceChildren(new Option('Select visibility',''),new Option('All current church members','Church'));
}
async function communityRequest(action,fields={}){
    try{return await call(action,{church,...fields})}
    catch(err){
        if(err instanceof ApiError&&err.status===404)return unavailable();
        throw err;
    }
}
function groupCard(g){const box=document.createElement('article');box.className='membership';const title=document.createElement('h4');title.textContent=g.name;const lab=document.createElement('p');lab.textContent=g.is_member?'Group member':(g.can_manage?'Manage only · not a prayer participant':'');box.append(title,lab);return box}
async function loadGroups(){
    const r=await communityRequest('groups');communityGroups=r.entries;
    const list=el('groupslist');list.replaceChildren(...communityGroups.map(groupCard));el('groupempty').textContent=communityGroups.length?'':'No groups available yet.';
    el('groupmanagement').hidden=!canManage();const managed=communityGroups.filter(g=>g.can_manage);
    const select=el('groupmembers').elements.group,previous=select.value;
    select.replaceChildren(...managed.map(g=>new Option(g.name,g.id)));if(managed.some(g=>g.id===previous))select.value=previous;
    el('groupmembers').hidden=!canManage()||!managed.length;el('roster').replaceChildren();
    const scope=el('shareprayer').elements.audience,old=scope.value;
    scope.replaceChildren(new Option('Select visibility',''),new Option('All current church members','Church'),...communityGroups.filter(g=>g.is_member).map(g=>new Option('Group: '+g.name,g.id)));
    if([...scope.options].some(o=>o.value===old))scope.value=old;else scope.value='';
}
async function roster(){
    const group=el('groupmembers').elements.group.value;if(!group)return;
    const r=await communityRequest('group_roster',{group});el('roster').replaceChildren(...r.entries.map(username=>{const li=document.createElement('li');li.textContent=username;return li}));
}
el('groupmembers').elements.group.onchange=()=>el('roster').replaceChildren();
el('viewroster').onclick=run(roster);
el('groupcreate').onsubmit=run(async()=>{await communityRequest('group_create',data(el('groupcreate')));el('groupcreate').reset();await refreshCommunity();notice('Group created.')});
async function changeGroupMember(add){
    const f=el('groupmembers');if(!f.reportValidity())return;
    const fields=data(f);await communityRequest('group_member',{...fields,add});f.elements.recipient.value='';await refreshCommunity();await roster();notice(add?'Group member added.':'Group member removed.');
}
el('groupmembers').onsubmit=run(()=>changeGroupMember(true));
el('removemember').onclick=run(()=>changeGroupMember(false));
function prayerCard(p){
    const card=document.createElement('article');card.className='card shared-prayer';
    const visibility=document.createElement('p');visibility.className='eyebrow';const group=communityGroups.find(g=>g.id===p.group);
    visibility.textContent=(p.visibility==='Church'?'Church':'Group: '+(group?.name||'Current group'))+' · '+p.status+(p.archived?' · Archived':'')+(p.country?' · '+p.country:'');
    const title=document.createElement('h4');title.textContent=p.title;const body=document.createElement('p');body.className='body';body.textContent=p.body;card.append(visibility,title,body);
    if(p.is_author){
        const badge=document.createElement('span');badge.className='badge';badge.textContent='Your request';card.append(badge);
        if(!p.archived){
            const details=document.createElement('details'),summary=document.createElement('summary');summary.textContent='Edit request / status';details.append(summary);
            const form=document.createElement('form');
            function field(name,label,value,type='input'){const l=document.createElement('label');l.textContent=label;const i=document.createElement(type);i.name=name;i.value=value??'';l.append(i);form.append(l);return i}
            const title=field('title','Title',p.title);title.required=true;title.maxLength=120;
            const body=field('body','Request',p.body,'textarea');body.required=true;body.maxLength=4096;body.rows=4;
            const country=field('country','Country code (optional)',p.country);country.maxLength=2;country.pattern='[A-Za-z]{2}';
            const stat=field('status','Status',p.status,'select');stat.replaceChildren(new Option('Active','Active'),new Option('Answered','Answered'));stat.value=p.status;
            const save=document.createElement('button');save.textContent='Save changes';form.append(save);
            form.onsubmit=run(async()=>{await communityRequest('edit_shared_prayer',{id:p.id,revision:p.revision,...data(form)});await refreshCommunity();notice('Shared prayer updated.')});
            details.append(form);card.append(details)
        }
        card.append(button(p.archived?'Restore request':'Archive request',async()=>{await communityRequest('archive_shared_prayer',{id:p.id,revision:p.revision,archived:!p.archived});await refreshCommunity();notice(p.archived?'Request restored.':'Request archived. Other members can no longer see it.')}));
    }
    return card;
}
async function loadPrayers(append=false){
    const r=await communityRequest('shared_prayers',{after:append?prayerCursor:null,include_archived:el('showarchive').checked});
    const list=el('prayerlist');if(!append)list.replaceChildren();
    for(const p of r.entries)list.append(prayerCard(p));
    prayerCursor=r.next_after;el('moreprayers').hidden=!prayerCursor;el('prayerempty').textContent=list.children.length?'':'No shared requests in your current church/group scope.';
}
async function refreshCommunity(){await loadGroups();await loadPrayers()}
const openCommunity=run(async()=>{await refreshCommunity()});
el('communitypanel').ontoggle=e=>{if(el('communitypanel').open&&church)return openCommunity(e)};
el('refreshcommunity').onclick=run(refreshCommunity);
el('showarchive').onchange=run(()=>loadPrayers());
el('moreprayers').onclick=run(()=>loadPrayers(true));
el('shareprayer').onsubmit=run(async()=>{
    const f=el('shareprayer'),values=data(f);const audience=values.audience;
    await communityRequest('create_shared_prayer',{visibility:audience==='Church'?'Church':'Group',group:audience==='Church'?null:audience,consent:f.elements.consent.checked,title:values.title,body:values.body,country:values.country});
    f.reset();await refreshCommunity();notice('Shared prayer request posted to the selected audience.');
});
