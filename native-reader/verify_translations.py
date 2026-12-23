#!/usr/bin/env python3
"""Offline exact-byte verification for the two currently bundled editions."""
import hashlib
import json
from pathlib import Path

root = Path(__file__).resolve().parent
manifest = json.loads((root / 'translation-manifest.json').read_text(encoding='utf-8'))
assert manifest['schema'] == 1
expected = {'ASV': 'asv.json', 'WEB': 'web.json'}
assert {x['id'] for x in manifest['editions']} == set(expected)
for info in manifest['editions']:
    relative = 'src/data/bibles/' + expected[info['id']]
    if info['path'] != relative:
        raise SystemExit(f"Unexpected manifest path for {info['id']}")
    raw = (root.parent / relative).read_bytes()
    digest = hashlib.sha256(raw).hexdigest().upper()
    blob = hashlib.sha1(f'blob {len(raw)}\0'.encode() + raw).hexdigest()
    if digest != info['sha256'] or len(raw) != info['bytes'] or blob != info['repository_blob']:
        raise SystemExit(f"Exact repository data mismatch for {info['id']}")
    module = json.loads(raw)
    group = [(b['book_name'], c['chapter'], v['verse'], v['text'])
             for b in module['books'] for c in b['chapters'] for v in c['verses']]
    verses = [x for x in group if x[3]]
    if len(verses) != info['verses']:
        raise SystemExit(f"Readable verse count mismatch for {info['id']}")
    print(f"{info['id']}: {len(verses)} nonblank/{len(group)} slots, {len(raw)} bytes, SHA-256 {digest}; exact repository data verified.")
    print('  Source edition and redistribution review still open; checksum is not a license.')
