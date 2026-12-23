"""Build the local STEP index. Only --fetch enables network access."""
import argparse
from collections import defaultdict, Counter
import hashlib
import json
from pathlib import Path
import re
import struct
import unicodedata as ud
import os
import runpy
from urllib.parse import quote
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parent
PIN = '5de0a47f35f0fc13dfe1430d104e5db8a4285f9c'
VOLUMES = {
    'TAHOT': ('Gen-Deu', '7763EF367BB0E6E1C1A95FB9B652E1D611B2481827611433E82ABBF229216D70'),
    'Jos-Est': ('Jos-Est', 'B79ADD01A8C95673E31EC3AB8AD86183D2312CD96421DDF21F3D1F74377526A7'),
    'Job-Sng': ('Job-Sng', 'E0416880BB78F46715BB17CE526B623C3051DA0EF83F7BF83BEAAD350E6272E8'),
    'Isa-Mal': ('Isa-Mal', 'D5A609F5A4B9F7757A2615E55877B07F9F6931A8AFCCEF012C0B4BF662CAF540'),
    'TAGNT': ('Mat-Jhn', 'D4C0C820FDF9F2B450C9F96CE6103D6875028AFFD2E44094D753F1329CA1FD85'),
    'Act-Rev': ('Act-Rev', '122040EEEAEBA50D6ABBF67B39CACAFF687211BDA69B080E5D53927C830D9968'),
    'TBESH': ('Hebrew', '848EEF2AC16753A43694897DBB9E8F266725E7CC9DA4809F367EE5B990F05DBB'),
    'TBESG': ('Greek', '734A5B64A1152F67604BF09D32F15C0BA537151961752FCF168087B41B4D93EA'),
}
CODES = """Gen Exo Lev Num Deu Jos Jdg Rut 1Sa 2Sa 1Ki 2Ki 1Ch 2Ch Ezr Neh Est Job Psa Pro Ecc Sng
Isa Jer Lam Ezk Dan Hos Jol Amo Oba Jon Mic Nam Hab Zep Hag Zec Mal Mat Mrk Luk Jhn Act Rom 1Co 2Co
Gal Eph Php Col 1Th 2Th 1Ti 2Ti Tit Phm Heb Jas 1Pe 2Pe 1Jn 2Jn 3Jn Jud Rev""".split()
parser = argparse.ArgumentParser()
parser.add_argument('--fetch', action='store_true')
args = parser.parse_args()
cache = ROOT/'target'
cache.mkdir(exist_ok=True)
out = cache/'step-index'
out.mkdir(exist_ok=True)
sources = {}
refs = defaultdict(list)
search = defaultdict(list)
def norm(s):
    return ''.join(c for c in ud.normalize('NFD',s.casefold()) if c.isalpha())
lex = defaultdict(list)
post = defaultdict(list)
stats = Counter()
reference = re.compile(r'^(\w{3})\.(\d+)\.(\d+)[^#]*#')
strong = re.compile(r'[GH]\d{4,}[A-Za-z]*')
for key, (part, digest) in VOLUMES.items():
    nt = key in ('TAGNT', 'Act-Rev')
    if key.startswith('TBES'):
        path = f'Lexicons/{key} - Translators Brief lexicon of Extended Strongs for {part} - STEPBible.org CC BY.txt'
    else:
        name = f'TAGNT {part} - Translators Amalgamated Greek NT - STEPBible.org CC-BY.txt' if nt else f'TAHOT {part} - Translators Amalgamated Hebrew OT - STEPBible.org CC BY.txt'
        path = 'Translators Amalgamated OT+NT/' + name
    url = f'https://raw.githubusercontent.com/STEPBible/STEPBible-Data/{PIN}/' + quote(path)
    f = cache/f'step-{key}.txt'
    if not f.exists() and args.fetch:
        with urlopen(url, timeout=120) as stream:
            raw = stream.read(32000000)
        if hashlib.sha256(raw).hexdigest().upper() != digest:
            raise ValueError(url)
        with f.open('xb') as dst:
            dst.write(raw)
    if hashlib.sha256(f.read_bytes()).hexdigest().upper() != digest:
        raise ValueError(f'Checksum failed for {f}')
    sources[key] = dict(url=url, sha256=digest)
    with f.open(encoding='utf-8-sig') as stream:
        for line in stream:
            line = line.rstrip('\r\n')
            a = line.split('\t')
            if key.startswith('TBES'):
                if re.match(r'^[GH]\d', a[0]):
                    lex[a[1].split()[0]].append(line)
                    stats[key] += 1
                continue
            m = reference.match(a[0])
            if not m:
                if re.match(r'^\w{3}\.\d',a[0]):
                    raise ValueError(a[0])
                continue
            b = CODES.index(m[1])
            v = (b << 24) | (int(m[2]) << 12) | int(m[3])
            tags = a[3].partition('=')[0] if nt else a[4]
            ids = list(dict.fromkeys(strong.findall(tags)))
            if not ids:
                stats['no_id'] += 1
            if a[5].startswith('A') and not nt:
                stats['Aramaic'] += 1
            form = a[1].split(' (')[0]
            morph = a[3].partition('=')[2] if nt else a[5]
            refs[v].append((line,ids,norm(form),morph))
            stats[key] += 1

if len({v>>24 for v in refs}) != 66:
    raise ValueError('Incomplete book set')
books = []
coverage = {}
for edition in ['asv','web']:
    data = json.loads((ROOT.parent/f'src/data/bibles/{edition}.json').read_bytes())['books']
    names = [b['book_name'] for b in data]
    if books and books != names: raise ValueError('Book order differs')
    books = names
    available = {(i<<24)|(int(c['chapter'])<<12)|int(r['verse']) for i,b in enumerate(data)
                 for c in b['chapters'] for r in c['verses'] if r['text']}
    for i,b in enumerate(data):
        for c in b['chapters']:
            for r in c['verses']:
                for word in set(re.findall(r'[a-z0-9]+', r['text'].lower())):
                    search[edition+':'+word].append((i<<24)|(int(c['chapter'])<<12)|int(r['verse']))
    coverage[edition] = [len(available),len(available.intersection(refs))]
idx = bytearray()
rows = bytearray()
for v, group in sorted(refs.items()):
    for line, ids, surface, morph in group:
        if surface: search['w:'+surface].append(len(idx)//8)
        if morph: search['m:'+morph].append(len(idx)//8)
        for k in ids:
            post[k].append(len(idx)//8)
        idx.extend(struct.pack('<II',v,len(rows)))
        rows.extend(line.encode()+b'\n')
count = len(idx)//8
idx.extend(struct.pack('<II',0xffffffff,len(rows)))
spans = {}
links = bytearray()
for k, sequence in sorted(post.items()):
    spans[k] = [len(links)//4,len(sequence)]
    links.extend(struct.pack(f'<{len(sequence)}I',*sequence))
manifest = dict(commit=PIN, attribution='Tyndale House / STEPBible.org', license='https://creativecommons.org/licenses/by/4.0/',
                source='https://stepbible.github.io/STEPBible-Data/', sources=sources, counts=stats, rows=count, verses=len(refs), coverage=coverage,
                keys=len(post), unmatched_keys=sorted(set(post)-set(lex)), outputs={})
lookup = {}
for key, values in sorted(search.items()):
    lookup[key]=[len(links)//4,len(values)]
    links.extend(struct.pack(f'<{len(values)}I',*values))
lexdata = bytearray()
lexpos = {}
for key, items in sorted(lex.items()):
    data = '\n'.join(items).encode()
    lexpos[key]=[len(lexdata),len(data)]
    lexdata.extend(data)
# Single atomically published immutable asset. Offsets relative to payload.
chunks = bytearray()
directory = {}
for name, buf in [('rows',rows),('index',idx),('links',links),('keys',json.dumps([books,spans]).encode()),('lex',lexdata),('lexpos',json.dumps(lexpos).encode()),('search',json.dumps(lookup,ensure_ascii=False).encode())]:
    manifest['outputs'][name] = hashlib.sha256(buf).hexdigest()
    directory[name]=[len(chunks),len(buf)]
    chunks.extend(buf)
header=json.dumps(directory).encode()
dest=ROOT/'desktop'/'step.pack'
tmp=out/f'pack-{os.getpid()}.tmp'
with tmp.open('xb') as f:
    f.write(struct.pack('<I',len(header)))
    f.write(header)
    f.write(chunks)
manifest['pack_sha256']=hashlib.sha256(tmp.read_bytes()).hexdigest()
os.replace(tmp,dest)
manifest_temp=out/f'manifest-{os.getpid()}.tmp'
manifest_temp.write_bytes((json.dumps(manifest,indent=2)+'\n').encode())
print(stats,count,len(refs),coverage,len(post),len(set(post)-set(lex)))


os.replace(manifest_temp,ROOT/'STEP-manifest.json')
runpy.run_path(str(ROOT/'lexicon_index.py'))
