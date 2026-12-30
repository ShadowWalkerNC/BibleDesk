// Guest-only Rust v1 client. The pin set identifies *only* the local fiction.
import { catalog, packs, index } from './pins.mjs';

export const home = { edition: 'QA', book: 'Harbor', chapter: 1, verse: 1 };
const check = ok => { if (!ok) throw new Error('Unverified fixture or reference'); };
const exact = (v, names) => v && typeof v === 'object' && !Array.isArray(v)
  && Object.keys(v).length === names.length && names.every(k => Object.hasOwn(v,k));

export function reference(address) {
  const {edition, book, chapter, verse} = address;
  check(Object.hasOwn(packs, edition) && Object.hasOwn(index[edition], book));
  check(Number.isInteger(chapter) && chapter > 0 && Number.isInteger(verse) && verse > 0);
  const pin = index[edition][book][chapter-1];
  check(pin && verse <= pin.count);
  return Object.freeze({edition,book,chapter,verse});
}

export function adjacent(at, delta) {
  const books = Object.entries(index[at.edition]).flatMap(([book,chapters]) =>
    chapters.map((_, i) => ({edition:at.edition,book,chapter:i+1,verse:1})));
  const pos = books.findIndex(x => x.book===at.book && x.chapter===at.chapter);
  return books[pos+delta] ?? null;
}

async function digest(texts) {
  const bytes = new TextEncoder().encode(JSON.stringify(texts));
  const raw = await crypto.subtle.digest('SHA-256', bytes);
  return Array.from(new Uint8Array(raw), b => b.toString(16).padStart(2,'0')).join('');
}

async function verified(data, {edition,book,chapter}) {
  const pin = index[edition][book][chapter-1];
  check(exact(data,['api','edition','book','chapter','pack_sha256','verses'])
    && data.api==='v1' && data.edition===edition && data.book===book
    && data.chapter===chapter && data.pack_sha256===packs[edition]
    && Array.isArray(data.verses) && data.verses.length===pin.count);
  const rows = data.verses.map((row,i) => {
    check(exact(row,['verse','text']) && row.verse===i+1 &&
      (row.text===null || typeof row.text==='string' && row.text.trim()));
    return Object.freeze({verse:row.verse,text:row.text});
  });
  check(await digest(rows.map(r=>r.text))===pin.sha);
  return Object.freeze({...data,verses:Object.freeze(rows)});
}

// Retain the S2 no-credential, no-redirect, exact-response boundary.
export async function read(request,path,signal) {
  const result = await request(path,{ method:'GET', headers:{Accept:'application/json'},
    credentials:'omit', redirect:'error', cache:'no-store', referrerPolicy:'no-referrer', signal });
  check(result.status===200 && result.headers.get('content-type')?.split(';')[0]==='application/json');
  return result.json();
}

const storageKey = at => ['bd-mobile-fiction-1',catalog,packs[at.edition],at.book,at.chapter].join('/');
const targetKey = at => storageKey(at)+'/'+at.verse;

export function guestReader(request, storage) {
  let revision=0, abort, current=null;
  const notes=new Map(), marks=new Map();
  function active() {
    check(current);
    return current;
  }
  function selected() {
    const {address,chapter}=active();
    check(chapter.verses[address.verse-1].text!==null);
    return address;
  }
  async function open(target, saved=false) {
    const attempt=++revision;
    abort?.abort();
    current=null;
    const controller=abort=new AbortController();
    const timer=setTimeout(()=>controller.abort(),5000);
    try {
      const address=reference(target);
      const {edition,book,chapter}=address;
      let data;
      if (saved) {
        data=JSON.parse(storage().getItem(storageKey(address)));
      } else {
        const meta=await read(request,'/api/v1/catalog',controller.signal);
        if(attempt!==revision) return null;
        check(meta.api==='v1' && meta.schema==='bibledesk.reader.v1'
          && meta.catalog_sha256===catalog && meta.scope==='local-review-only'
          && Array.isArray(meta.editions) && meta.editions.length===2
          && Object.entries(packs).every(([id,sha])=>meta.editions.some(e=>
            e.id===id && e.sha256===sha && e.redistribution_status==='synthetic test only')));
        data=await read(request,'/api/v1/chapters/'+edition+'/'+book+'/'+chapter,controller.signal);
      }
      const clean=await verified(data,address);
      if(attempt!==revision) return null;
      check(!controller.signal.aborted);
      current=Object.freeze({address,chapter:clean,saved});
      return current;
    } catch (error) {
      if(attempt!==revision) return null;
      throw error;
    } finally { clearTimeout(timer); }
  }
  return {
    open, active,
    select(verse) {
      const v=active();
      current=Object.freeze({...v,address:reference({...v.address,verse})});
      return current;
    },
    find(query) {
      const needle=query.trim().toLowerCase();
      return needle ? active().chapter.verses.filter(v=>v.text?.toLowerCase().includes(needle)) : [];
    },
    saveCopy() {
      const {address,chapter}=active();
      const key=storageKey(address), text=JSON.stringify(chapter);
      const store=storage();
      store.setItem(key,text);
      check(store.getItem(key)===text);
    },
    forgetCopy(address) {
      const key=storageKey(reference(address)), store=storage();
      store.removeItem(key);
      check(store.getItem(key)===null);
    },
    toggle() {
      const at=selected(), id=targetKey(at);
      if(marks.has(id)) marks.delete(id); else marks.set(id,at);
    },
    marked:()=>marks.has(targetKey(active().address)),
    bookmarks:()=>Array.from(marks.values()),
    note:()=>notes.get(targetKey(active().address)) ?? '',
    edit(text) {
      const id=targetKey(selected());
      check(typeof text==='string' && text.length<=2000);
      if(text) notes.set(id,text); else notes.delete(id);
    },
    clear() { ++revision; abort?.abort(); current=null; notes.clear(); marks.clear(); },
  };
}
