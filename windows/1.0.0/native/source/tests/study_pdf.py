"""Optional independent printed output check with an existing PyMuPDF installation."""
import json
import sys
from hashlib import sha256
from pathlib import Path

import pymupdf

root = Path(__file__).resolve().parent.parent / "mobile"
books = json.loads((root / "fixture.json").read_text(encoding="utf-8"))
index = sha256((root / "links.json").read_bytes()).hexdigest()
for name, edition, chapter, verse, link in [
    ("study", "QA", 1, 3, "Harbor 1:5 · QA"),
    ("after", "QB", 2, 4, "No links in this sample index."),
]:
    file = Path(sys.argv[1]) / (name + ".pdf")
    with pymupdf.open(file) as pdf:
        assert len(pdf) == 1
        text = pdf[0].get_text()
    pack = json.dumps([edition, books[edition]], separators=(",", ":"), sort_keys=True).encode()
    expected = [f"Harbor {chapter}:{verse} · {edition}", books[edition]["Harbor"][chapter-1][verse-1],
                link, index, sha256(pack).hexdigest(), "Synthetic test only"]
    assert all(s in text for s in expected), file
    assert not any(s in text for s in ("PRIVATE_GUEST_SENTINEL", "Guest note", "Saved verses", "Print worksheet"))
    if name == "after":
        assert "Harbor 1:" not in text and "QA" not in text
    print("PASS", file.name, "one page, exact target, quote, links, rights and digests, no guest note")
