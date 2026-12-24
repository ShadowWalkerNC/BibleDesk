'use strict';
const el=id=>document.getElementById(id);
const data=form=>Object.fromEntries(new FormData(form));
const notice=(msg,error=false)=>{el('notice').textContent=msg;el('notice').classList.toggle('error',error);if(error)el('notice').focus()};
let session='',church='',role='',draft=null,preview=null,article=null,dirty=false,epoch=0,churchCursor=null,draftCursor=null;
const canPublish=()=>['Owner','Publisher'].includes(role);
const canManage=()=>['Owner','Admin'].includes(role);
class ApiError extends Error{constructor(message,status){super(message);this.status=status}}
class StaleRequest extends Error{}
async function call(action,fields={}){
    const current=epoch,token=session;
    const res=await fetch('/api',{method:'POST',headers:{'Content-Type':'application/json',...(token?{'Authorization':'Bearer '+token}:{})},body:JSON.stringify({action,...fields})});
    if(current!==epoch||token!==session)throw new StaleRequest();
    let out;try{out=await res.json()}catch{throw new ApiError('Check your request and try again.',res.status)}
    if(!res.ok)throw new ApiError(out.error||'Request not available.',res.status);
    return out;
}
function run(fn){return async e=>{e.preventDefault();notice('');try{await fn(e)}catch(err){if(!(err instanceof StaleRequest))notice(err.message,true)}}}
function wipeArticle(){article=null;el('article').hidden=true;for(const id of ['kind','title','body','verse'])el(id).textContent='';el('verse').hidden=true;el('unpublish').hidden=true}
function editMode(existing){const f=el('draft');f.elements.kind.disabled=existing;f.elements.edition.disabled=existing;f.elements.verse.disabled=existing;el('savedraft').textContent=existing?'Save draft changes':'Save new draft';el('editheading').textContent=existing?'Edit publication':'New publication'}
function resetDraft(){draft=null;dirty=false;el('draft').reset();el('publish').disabled=true;el('draftstate').textContent='';editMode(false)}
function resetInvite(){preview=null;el('invite').reset();el('accept').disabled=true;el('preview').textContent=''}
function clearChurch(){
    epoch++;church='';role='';draftCursor=null;el('churchhome').hidden=true;el('heading').textContent='Your church, together.';el('role').textContent='';el('feed').replaceChildren();el('empty').textContent='';wipeArticle();resetDraft();el('draftlist').replaceChildren();el('draftempty').textContent='';el('moredrafts').hidden=true;el('publisher').hidden=true;el('manager').hidden=true;el('issued').textContent='';el('issue').reset();resetInvite();
}
function signOut(){clearChurch();session='';churchCursor=null;el('auth').hidden=false;el('workspace').hidden=true;el('logout').hidden=true;el('connectpanel').hidden=true;el('changechurch').setAttribute('aria-expanded','false');el('memberships').replaceChildren();el('membershipstatus').textContent='';el('morechurches').hidden=true;el('connect').reset()}
function showConnect(show){el('connectpanel').hidden=!show;el('changechurch').setAttribute('aria-expanded',String(show))}
function button(label,fn){const b=document.createElement('button');b.type='button';b.className='secondary';b.textContent=label;b.onclick=run(fn);return b}
function membershipCard(m){const box=document.createElement('article');box.className='membership';const h=document.createElement('h3');h.textContent=m.name;const p=document.createElement('p');p.textContent=m.role;box.append(h,p,button(m.id===church?'Current church':'Open church',()=>openChurch(m.id)));return box}
async function listChurches(append=false,auto=false){
    const r=await call('my_churches',{after:append?churchCursor:null});
    if(!append)el('memberships').replaceChildren();
    for(const m of r.entries)el('memberships').append(membershipCard(m));
    churchCursor=r.next_after;el('morechurches').hidden=!churchCursor;
    el('membershipstatus').textContent=el('memberships').children.length?'Choose a church you belong to.':'No current church memberships. Use a private invitation to join.';
    if(auto&&r.entries.length===1&&!r.next_after){await openChurch(r.entries[0].id);return}
    if(!church)showConnect(true);
}
async function unavailable(){clearChurch();showConnect(true);try{await listChurches()}catch(err){if(err instanceof StaleRequest)throw err;signOut();throw new Error('Your session may have ended. Sign in again.')};throw new Error('This church or item is unavailable. Check your membership or choose another church.')}
async function scoped(action,fields={}){try{return await call(action,{church,...fields})}catch(err){if(err instanceof ApiError&&err.status===404)return unavailable();throw err}}
el('login').onsubmit=run(async()=>{let r;try{r=await call('login',data(el('login')))}catch(err){if(err instanceof ApiError&&err.status===404)throw Error('Check your username and password.');throw err}session=r.token;epoch++;el('login').reset();el('auth').hidden=true;el('workspace').hidden=false;el('logout').hidden=false;showConnect(true);await listChurches(false,true);notice('Signed in.')});
el('register').onclick=run(async()=>{if(!el('login').reportValidity())return;await call('register',data(el('login')));notice('Local account created. Sign in to continue.')});
el('logout').onclick=run(async()=>{try{await call('logout')}finally{signOut()}notice('Signed out.')});
async function openChurch(c){
    let v;try{v=await call('church',{church:c})}catch(err){if(err instanceof ApiError&&(err.status===404||err.status===400))throw Error('Check the church ID and your membership or invitation.');throw err}
    if(dirty&&!window.confirm('Discard the unsaved draft changes and open this church?'))return;
    clearChurch();church=v.id;role=v.role;el('churchhome').hidden=false;el('heading').textContent=v.name;el('role').textContent=role;el('publisher').hidden=!canPublish();el('manager').hidden=!canManage();
    el('inviterole').replaceChildren(...(role==='Owner'?['Member','Publisher','Admin']:['Member']).map(r=>new Option(r,r)));showConnect(false);await refresh();
}
el('connect').onsubmit=run(async()=>{await openChurch(data(el('connect')).church);el('connect').reset()});
el('changechurch').onclick=run(async()=>{const next=el('connectpanel').hidden;showConnect(next);if(next){await listChurches();el('connectheading').focus();el('connectpanel').scrollIntoView({block:'nearest'})}});
el('morechurches').onclick=run(()=>listChurches(true));
async function feed(){
    const r=await scoped('feed');const grid=el('feed');grid.replaceChildren();el('empty').textContent=r.entries.length?'':'Nothing published yet.';
    for(const item of r.entries){const card=document.createElement('article');card.className='card';const k=document.createElement('p');k.className='eyebrow';k.textContent=item.kind;const title=document.createElement('h3');title.textContent=item.title;card.append(k,title,button('Read',async()=>{const entry=await scoped('read',{id:item.id});article=entry;el('article').hidden=false;el('kind').textContent=entry.kind;el('title').textContent=entry.title;el('body').textContent=entry.body;el('verse').hidden=!entry.verse;el('verse').textContent=entry.verse?entry.verse.address+' · '+entry.verse.edition+' — '+entry.verse.text:'';el('unpublish').hidden=!canPublish();el('article').scrollIntoView({block:'nearest'})}));grid.append(card)}
    if(article&&!r.entries.some(e=>e.id===article.id))wipeArticle();
}
async function drafts(append=false){
    if(!canPublish())return;
    const r=await scoped('drafts',{after:append?draftCursor:null});
    if(!append)el('draftlist').replaceChildren();
    for(const item of r.entries){const row=document.createElement('div');row.className='draftrow';const title=document.createElement('span');title.textContent=item.title+' · '+item.kind;row.append(title,button('Open draft',()=>loadDraft(item.id)));el('draftlist').append(row)}
    draftCursor=r.next_after;el('moredrafts').hidden=!draftCursor;el('draftempty').textContent=el('draftlist').children.length?'':'No saved drafts.';
}
async function refresh(){await feed();if(canPublish())await drafts()}
el('refresh').onclick=run(()=>refresh());
el('moredrafts').onclick=run(()=>drafts(true));
async function loadDraft(id){
    if(dirty&&!window.confirm('Discard unsaved draft changes?'))return;
    const d=await scoped('preview_draft',{id});if(d.status!=='Draft')throw Error('This item is no longer a draft. Refresh the list.');
    draft={id:d.id,revision:d.revision};dirty=false;const f=el('draft');f.elements.kind.value=d.kind;f.elements.title.value=d.title;f.elements.body.value=d.body;f.elements.edition.value=d.verse?.edition||'ASV';f.elements.verse.value=d.verse?.address||'';editMode(true);el('publish').disabled=false;el('draftstate').textContent='Draft opened. Revision '+d.revision;f.elements.title.focus();
}
el('newdraft').onclick=run(async()=>{if(dirty&&!window.confirm('Discard unsaved draft changes?'))return;resetDraft();el('draft').elements.title.focus()});
el('invite').oninput=()=>{preview=null;el('accept').disabled=true;el('preview').textContent=''};
el('invite').onsubmit=run(async()=>{const f=data(el('invite'));let p;try{p=await call('preview_invite',f)}catch(err){if(err instanceof ApiError&&[400,404].includes(err.status))throw Error('Check the church ID, invitation code, and signed-in recipient account.');throw err}preview=f;el('preview').textContent='Invited role: '+p.role+'. Review before accepting.';el('accept').disabled=false});
el('accept').onclick=run(async()=>{if(!preview)return;try{await call('redeem',{...preview,accepted:true})}catch(err){if(err instanceof ApiError&&err.status===404){resetInvite();throw Error('This invitation is unavailable. Check with your church.')}throw err}const c=preview.church;resetInvite();await openChurch(c)});
el('draft').onsubmit=run(async()=>{const f=data(el('draft'));if(draft){const r=await scoped('edit',{id:draft.id,revision:draft.revision,title:f.title,body:f.body});draft.revision=r.revision}else{draft=await scoped('draft',f)}dirty=false;editMode(true);el('publish').disabled=false;el('draftstate').textContent='Draft saved. Revision '+draft.revision;await drafts()});
el('draft').oninput=()=>{dirty=true;el('publish').disabled=true;el('draftstate').textContent='Unsaved changes. Save before publishing.'};
el('publish').onclick=run(async()=>{if(!draft||dirty)return;await scoped('publish',{id:draft.id,revision:draft.revision,published:true});resetDraft();el('draftstate').textContent='Published.';await refresh()});
el('unpublish').onclick=run(async()=>{if(!article||!canPublish())return;await scoped('publish',{id:article.id,revision:article.revision,published:false});wipeArticle();await refresh();notice('Unpublished. Available in Church drafts.')});
el('issue').onsubmit=run(async()=>{const r=await scoped('issue',{...data(el('issue')),ttl:3600});el('issued').textContent=r.token});
