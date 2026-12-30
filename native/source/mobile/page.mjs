import { guestReader, home, adjacent } from './reader.mjs';
import { bindStudy } from './study.mjs';
import { index } from './pins.mjs';

const reader = guestReader((path,options)=>fetch(path,options), ()=>localStorage);
const $ = id => document.getElementById(id);
const label = a => a.book+' '+a.chapter+':'+a.verse;
const isBlank = v => v.text===null;
let target=home, ready=false, epoch=0;

const resetStudy = bindStudy(reader, load);

function options(id, values, selected) {
  $(id).replaceChildren(...values.map(x=>new Option(x,x,false,String(selected)===String(x))));
}

function choices(a) {
  const books=index[a.edition], chapters=books[a.book];
  $('edition').value=a.edition;
  options('book',Object.keys(books),a.book);
  options('chapter',chapters.map((_,i)=>i+1),a.chapter);
  options('verse',Array.from({length:chapters[a.chapter-1].count},(_,i)=>i+1),a.verse);
  $('title').textContent=a.book+' '+a.chapter;
  $('previous').disabled=!adjacent(a,-1);
  $('next').disabled=!adjacent(a,1);
}

function closeNote() {
  $('editor').hidden=true;
  $('note').setAttribute('aria-expanded','false');
  $('text').value='';
}

function showMarks() {
  const entries=reader.bookmarks();
  $('summary').textContent='Saved verses ('+entries.length+')';
  $('marks').replaceChildren(...entries.map(a=>{
    const button=document.createElement('button');
    button.textContent=label(a)+' · '+a.edition;
    button.onclick=()=>{ $('library').open=false; load(a,false,true); };
    return button;
  }));
  if(!entries.length) $('marks').textContent='Select a verse and choose Save.';
}

function updateSelection() {
  const {address:a,chapter}=reader.active();
  const blank=isBlank(chapter.verses[a.verse-1]);
  $('verse').value=a.verse;
  $('ref').textContent=label(a);
  resetStudy();
  $('study').disabled=blank;
  $('mark').disabled=$('note').disabled=blank;
  $('mark').setAttribute('aria-pressed',String(reader.marked()));
  $('mark').textContent=reader.marked()?'Saved':'Save';
  $('note').textContent=reader.note()?'Edit note':'Note';
  $('actions').hidden=!$('v'+a.verse);
  for(const row of $('rows').children) row.setAttribute('aria-current',String(row.id==='v'+a.verse));
}

function rows() {
  const {chapter,saved}=reader.active();
  const query=$('find').value.trim();
  const matches=query?reader.find(query):chapter.verses;
  $('status').textContent=(saved?'Saved copy':'Guest')+' · '+(query
    ? matches.length?(matches.length===1?'1 match':matches.length+' matches'):'No matching verses'
    : chapter.verses.length+' verses');
  $('rows').replaceChildren(...matches.map(v=>{
    const row=document.createElement('button');
    row.className='verseRow';
    row.id='v'+v.verse;
    const n=document.createElement('span');
    n.className='verseNumber';
    n.textContent=v.verse+' ';
    const text=document.createElement('span');
    text.className='verseText';
    text.textContent=v.text??'No text in this edition.';
    row.append(n,text);
    row.onclick=()=>{ closeNote(); target=reader.select(v.verse).address; updateSelection(); };
    return row;
  }));
  updateSelection();
}

function reveal() {
  const row=$('v'+target.verse);
  row?.focus({preventScroll:true});
  row?.scrollIntoView({block:'center'});
}

async function load(a,saved=false,focus=false) {
  resetStudy();
  const attempt=++epoch;
  target=a;
  ready=false;
  choices(a);
  closeNote();
  $('rows').replaceChildren();
  $('find').value=$('copyStatus').textContent='';
  $('actions').hidden=$('recovery').hidden=true;
  $('find').disabled=$('verse').disabled=$('keep').disabled=true;
  $('status').textContent='Opening '+label(a)+'…';
  $('passage').setAttribute('aria-busy','true');
  try {
    const view=await reader.open(a,saved);
    if(!view || attempt!==epoch) return;
    ready=true;
    $('find').disabled=$('verse').disabled=$('keep').disabled=false;
    rows();
    if(focus) reveal();
  } catch {
    if(attempt!==epoch) return;
    $('status').textContent=saved?'No verified saved copy for this chapter.':'Could not verify this chapter. Retry or choose a saved copy.';
    $('recovery').hidden=false;
  } finally {
    if(attempt===epoch) $('passage').setAttribute('aria-busy','false');
  }
}

$('edition').onchange=e=>load({...target,edition:e.target.value},false,true);
$('book').onchange=e=>load({...target,book:e.target.value,chapter:1,verse:1});
$('chapter').onchange=e=>load({...target,chapter:Number(e.target.value),verse:1});
$('verse').onchange=e=>{
  closeNote();
  target=reader.select(Number(e.target.value)).address;
  $('find').value='';
  rows();
  reveal();
};
for(const [id,delta] of [['previous',-1],['next',1]]) {
  $(id).onclick=()=>{ const next=adjacent(target,delta); if(next) load(next); };
}
$('find').oninput=()=>{ if(ready) { closeNote(); rows(); } };
$('mark').onclick=()=>{ reader.toggle(); updateSelection(); showMarks(); };
$('note').onclick=()=>{
  if(!$('editor').hidden) return closeNote();
  $('editor').hidden=false;
  $('note').setAttribute('aria-expanded','true');
  $('text').value=reader.note();
  $('text').focus();
};
$('text').oninput=e=>{ reader.edit(e.target.value); updateSelection(); };
$('done').onclick=()=>{ closeNote(); $('note').focus(); };
$('text').onkeydown=e=>{ if(e.key==='Escape') $('done').click(); };
$('retry').onclick=()=>load(target);
$('saved').onclick=()=>load(target,true,true);
for(const action of ['keep','forget']) $(action).onclick=()=>{
  try {
    if(action==='keep') reader.saveCopy(); else reader.forgetCopy(target);
    $('copyStatus').textContent=(action==='keep'?'Saved copy of ':'Removed copy of ')+target.book+' '+target.chapter+' · '+target.edition;
  } catch { $('copyStatus').textContent='Device storage unavailable. Change not confirmed.'; }
};
window.addEventListener('pagehide',()=>{
  resetStudy();
  ++epoch; ready=false; reader.clear(); closeNote(); showMarks();
  $('find').value='';
  $('rows').replaceChildren();
  $('actions').hidden=true;
});
window.addEventListener('pageshow',e=>{ if(e.persisted) load(home); });
showMarks();
load(home);
