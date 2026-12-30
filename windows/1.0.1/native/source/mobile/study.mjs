import {read, reference} from './reader.mjs';

const indexSha='690bb506542f434ddaf6ec09033cd84dd94f7a8681631ca8bbafe179acf85046';
const $=id=>document.getElementById(id);
const label=a=>a.book+' '+a.chapter+':'+a.verse+' · '+a.edition;

export function bindStudy(reader, load) {
  const dialog=$('sheet'), body=$('worksheet');
  let request;
  function reset() {
    request?.abort();
    request=undefined;
    body.hidden=true;
    $('printSheet').disabled=true;
    $('links').replaceChildren();
    for(const id of ['citation','quote','pack','index','linkStatus','sheetStatus']) $(id).textContent='';
    if(dialog.open) dialog.close();
  }
  $('closeSheet').onclick=reset;
  dialog.oncancel=e=>{ e.preventDefault(); reset(); };
  $('study').onclick=async()=>{
    reset();
    const view=reader.active();
    const {address:a,chapter}=view;
    const quote=chapter.verses[a.verse-1].text;
    if(!quote) return;
    const call=request=new AbortController();
    const current=()=>request===call && dialog.open && reader.active()===view;
    $('sheetStatus').textContent='Checking sources for '+label(a)+'…';
    dialog.showModal();
    dialog.scrollTop=0;
    const timeout=setTimeout(()=>call.abort(),5000);
    try {
      const path='/api/v1/study/'+[a.edition,a.book,a.chapter,a.verse].join('/');
      const data=await read(fetch,path,call.signal);
      if(!current()) return;
      if(call.signal.aborted || data.api!=='v1' || data.index_sha256!==indexSha ||
         data.rights!=='synthetic test only' || data.pack_sha256!==chapter.pack_sha256 ||
         data.text!==quote || Object.keys(a).some(key=>data[key]!==a[key]) ||
         !Array.isArray(data.links) || !Number.isInteger(data.unavailable) ||
         data.unavailable<0 || data.links.length+data.unavailable>1) throw Error('Invalid study response');
      const buttons=data.links.map(link=>{
        if(!Array.isArray(link)||link.length!==3) throw Error('Invalid link');
        const [book,chapter,verse]=link;
        const dest=reference({edition:a.edition,book,chapter,verse});
        const b=document.createElement('button');
        b.textContent=label(dest);
        b.onclick=()=>{ if(current()) load(dest,false,true); };
        return b;
      });
      $('citation').textContent=label(a);
      $('quote').textContent=quote;
      $('pack').textContent='Edition '+a.edition+' · SHA-256 '+chapter.pack_sha256;
      $('index').textContent='Editorial index · SHA-256 '+indexSha;
      $('links').replaceChildren(...buttons);
      $('linkStatus').textContent=data.unavailable?'Related text unavailable in this edition.':
        buttons.length?'':'No links in this sample index.';
      $('sheetStatus').textContent='';
      body.hidden=false;
      $('printSheet').disabled=false;
      $('printSheet').onclick=()=>{ if(current() && !body.hidden) window.print(); };
    } catch {
      if(current()) $('sheetStatus').textContent='Could not verify sources for '+label(a)+'. Reopen Study when connected.';
    } finally { clearTimeout(timeout); }
  };
  return reset;
}
