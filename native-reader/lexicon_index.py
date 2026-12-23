"""Derive a reproducible brief-lexicon index from a verified local STEP pack."""
from pathlib import Path
from collections import defaultdict
import hashlib, json, os, re, struct, unicodedata

root = Path(__file__).resolve().parent
manifest = json.loads((root/'STEP-manifest.json').read_bytes())
with (root/'desktop/step.pack').open('rb') as f:
    if hashlib.file_digest(f, 'sha256').hexdigest() != manifest['pack_sha256']:
        raise ValueError('STEP checksum mismatch')
    f.seek(0)
    n = struct.unpack('<I', f.read(4))[0]
    sections = json.loads(f.read(n))
    def read(name):
        start, size = sections[name]
        f.seek(4+n+start)
        return f.read(size)
    text = read('lex')
    positions = json.loads(read('lexpos'))

def terms(value):
    value = ''.join(c for c in unicodedata.normalize('NFD',value.casefold())
                    if not unicodedata.combining(c))
    return re.findall(r'[^\W_]+',value)

ids = sorted(positions)
postings = defaultdict(list)
for i, code in enumerate(ids):
    start, length = positions[code]
    fields = text[start:start+length].decode().split('\t')
    # Exact stable ID, traditional Strong, lemma, transliteration and brief gloss.
    for term in sorted(set(terms(' '.join([code,fields[0],fields[3],fields[4],fields[6]])))):
        postings[term].append(i)
buf = json.dumps([manifest['pack_sha256'],ids,postings],ensure_ascii=False,
                 sort_keys=True,separators=(',',':')).encode()
dest = root/'desktop/lexicon.index'
temp = dest.with_suffix(f'.{os.getpid()}.tmp')
with temp.open('xb') as out:
    out.write(buf)
os.replace(temp,dest)
print('Lexicon keys, terms, bytes, sha256:',len(ids),len(postings),len(buf),hashlib.sha256(buf).hexdigest())
for term in ('logos','word','h0430g','god'):
    print(term,len(postings[term]),[ids[i] for i in postings[term][:5]])
