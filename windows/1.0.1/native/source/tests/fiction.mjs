import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';

const raw=readFileSync(new URL('../mobile/fixture.json', import.meta.url));
export const books=JSON.parse(raw);
export const hash = input => createHash('sha256').update(input).digest('hex');
export const meta={api:'v1',schema:'bibledesk.reader.v1',scope:'local-review-only',
  catalog_sha256:hash(raw),
  editions:Object.entries(books).map(([id,all])=>({
    id, sha256:hash(JSON.stringify([id,all])), redistribution_status:'synthetic test only'
  }))};

export function payload(path) {
  if(path==='/api/v1/catalog') return structuredClone(meta);
  const match=/^\/api\/v1\/chapters\/(QA|QB)\/(Garden|Harbor)\/([12])$/.exec(path);
  if(!match) throw Error('Unexpected route');
  const [,edition,book,number]=match;
  return {api:'v1',edition,book,chapter:Number(number),
    pack_sha256:meta.editions.find(e=>e.id===edition).sha256,
    verses:books[edition][book][number-1].map((text,i)=>({verse:i+1,text}))};
}
