//! A read-only, loopback-only browser reader; no user data or external services.
#[path = "../bundled.rs"]
mod bundled;
#[path = "../step_index.rs"]
mod step_index;

use bibledesk_native_reader::catalog::Catalog;
use std::{
    collections::HashMap,
    fmt::Write as _,
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    time::{Duration, Instant},
};

const MAX_HEADER: usize = 8192;
const TIMEOUT: Duration = Duration::from_secs(2);
const PAGE_LIMIT: usize = 50;
struct Library {
    asv: Catalog,
    web: Catalog,
}
impl Library {
    fn open() -> io::Result<Self> {
        Ok(Self {
            asv: bundled::edition("ASV")?,
            web: bundled::edition("WEB")?,
        })
    }
    fn edition(&self, id: &str) -> Option<&Catalog> {
        match id {
            "ASV" => Some(&self.asv),
            "WEB" => Some(&self.web),
            _ => None,
        }
    }
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            write!(out, "%{b:02X}").unwrap();
        }
    }
    out
}
fn decode(s: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bs = s.bytes();
    while let Some(b) = bs.next() {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let h = (bs.next()? as char).to_digit(16)?;
                let l = (bs.next()? as char).to_digit(16)?;
                out.push((h * 16 + l) as u8);
            }
            _ => out.push(b),
        }
    }
    let t = String::from_utf8(out).ok()?;
    (!t.chars().any(char::is_control)).then_some(t)
}
fn query(q: &str) -> Option<HashMap<String, String>> {
    let mut fields = HashMap::new();
    if q.is_empty() {
        return Some(fields);
    }
    for item in q.split('&') {
        let (k, v) = item.split_once('=')?;
        if fields.insert(decode(k)?, decode(v)?).is_some() {
            return None;
        }
    }
    Some(fields)
}
fn link(ed: &str, book: &str, ch: u16, compare: bool, focus: Option<u16>) -> String {
    let mut url = format!(
        "/read?edition={}&amp;book={}&amp;chapter={ch}",
        encode(ed),
        encode(book)
    );
    if compare {
        url.push_str("&amp;compare=1");
    }
    if let Some(v) = focus {
        write!(url, "&amp;verse={v}#v{v}").unwrap();
    }
    url
}
fn word_link(p: &bibledesk_native_reader::Passage) -> String {
    format!(
        "/word?edition={}&amp;ref={}",
        encode(&p.edition),
        encode(&format!("{} {}:{}", p.book, p.chapter, p.verse))
    )
}
fn word_page(c: &Catalog, p: &bibledesk_native_reader::Passage) -> (u16, String) {
    let Some(r) = c.lookup(p) else {
        return problem(404, "Verse unavailable in this edition");
    };
    let mut out = forms(c, &p.edition, &p.book, p.chapter, "");
    write!(out,"<h2>Original-language study: {} {}:{} ({})</h2><p><a href=\"{}\">Return to this verse</a></p><article><p>{}</p></article>",escape(&p.book),p.chapter,p.verse,escape(&p.edition),link(&p.edition,&p.book,p.chapter,false,Some(p.verse)),escape(&r.text)).unwrap();
    out.push_str("<p><strong>Source:</strong> STEPBible.org data based on work at Tyndale House, Cambridge (CC BY 4.0).</p><p>STEP uses NRSV reference numbering. English reference numbers are matched exactly; this is not English-word alignment, translation equivalence, or a claim of identical versification. Variants remain distinct.</p><p><small>Source and attribution: STEPBible Data (stepbible.org), TAHOT / TAGNT / brief lexicon. License: https://creativecommons.org/licenses/by/4.0/ . See the bundled STEP.md and STEP-manifest.json for source revisions and transformations.</small></p>");
    let Some(ix) = step_index::index() else {
        out.push_str(
            "<p>Verified STEP pack unavailable. The scripture reader is still available.</p>",
        );
        return (200, html(out));
    };
    let range = ix.range(p);
    if range.is_empty() {
        out.push_str("<p>No equal-number source reference in STEP.</p>");
        return (200, html(out));
    }
    let nt = ix.address(range.start) >> 24 >= 39;
    let (direction, lang, source) = if nt {
        ("ltr", "grc", "TAGNT | Greek")
    } else {
        ("rtl", "he", "TAHOT | Hebrew/Aramaic")
    };
    let total = range.len();
    write!(out,"<h3>{source} source rows ({total})</h3><p>Each item is a source row, not a word in the English sentence.</p>").unwrap();
    for i in range.take(100) {
        let raw = ix.line(i);
        let parts: Vec<_> = raw.split('\t').collect();
        if parts.len() < 6 {
            continue;
        }
        let (form, tr, gloss, tag, morph) = if nt {
            let (form, tr) = parts[1]
                .rsplit_once(" (")
                .map(|(f, t)| (f, t.trim_end_matches(')')))
                .unwrap_or((parts[1], ""));
            let (tag, morph) = parts[3].split_once('=').unwrap_or((parts[3], ""));
            (form, tr, parts[2], tag, morph)
        } else {
            (parts[1], parts[2], parts[3], parts[4], parts[5])
        };
        let keys = step_index::ids(tag);
        write!(out,"<article class=\"source-word\"><h4><bdi lang=\"{lang}\" dir=\"{direction}\">{}</bdi> <small>{}</small></h4><p>Transliteration: {}<br>Gloss: {}<br>Source IDs: {}<br>Morphology: {}</p>",escape(form),escape(parts[0]),escape(tr),escape(gloss),escape(if keys.is_empty(){"Untagged".into()}else{keys.join(", ")}.as_str()),escape(morph)).unwrap();
        for key in keys.iter().take(8) {
            if let Some(lex) = ix.dictionary(key) {
                write!(
                    out,
                    "<details><summary>Brief lexicon {}</summary><pre>{}</pre></details>",
                    escape(key),
                    escape(&lex.chars().take(3500).collect::<String>())
                )
                .unwrap();
            }
        }
        write!(out,"<details><summary>Original source row / variant</summary><pre>{}</pre></details></article>",escape(raw)).unwrap();
    }
    if total > 100 {
        out.push_str(
            "<p>Showing first 100 source rows. Use the desktop reader for the remaining rows.</p>",
        );
    }
    (200, html(out))
}

fn html(content: String) -> String {
    format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>BibleDesk · Local reader</title><style>body{{font:1rem/1.6 system-ui,sans-serif;max-width:52rem;margin:0 auto;padding:1rem;color:#172332;background:#f9f7f1}}header{{border-bottom:1px solid #c9c1b4}}label,button,select,input{{font:inherit}}button,select,input{{padding:.4rem;max-width:100%}}form{{display:flex;flex-wrap:wrap;align-items:end;gap:.5rem;margin:1rem 0}}label{{display:grid;gap:.2rem}}a{{color:#14548b}}article{{background:#fff;border:1px solid #ded7cb;border-radius:.5rem;padding:1rem}}article p{{margin:.7rem 0}}.source-word{{margin:.75rem 0}}.source-word h4{{margin:.2rem 0}}.source-word bdi{{font-family:serif;font-size:1.5rem}}pre{{white-space:pre-wrap;overflow-wrap:anywhere}}details{{margin:.5rem 0}}b{{color:#80532a}}nav{{display:flex;gap:1rem;flex-wrap:wrap}}small{{display:block;color:#495462}}:target,.selected{{background:#f9edbd}}.comparison{{display:grid;grid-template-columns:1fr 1fr;gap:1rem;border-bottom:1px solid #e4ded2}}.comparison p{{margin:.6rem 0}}.missing{{font-style:italic;color:#5b6068}}@media(max-width:35rem){{.comparison{{grid-template-columns:1fr;gap:0}}}}@media print{{form,nav,footer,header p{{display:none}}body{{background:white;color:black;max-width:none}}article{{border:none}}.comparison{{break-inside:avoid}}}}</style></head><body><header><h1>BibleDesk</h1><small>Local, read-only Scripture and attributed STEP study · ASV (1901) and WEB</small><p><a href="/">Reader home</a> | <a href="/provenance">Translation sources</a></p></header><main>{content}</main><footer><p><small>No study profile, accounts, imports, or cloud connection. Stop the local server in its terminal.</small></p></footer></body></html>"#
    )
}
fn edition_controls(ed: &str) -> String {
    format!(
        "<label>Edition<select name=\"edition\"><option{}>ASV</option><option{}>WEB</option></select></label>",
        if ed == "ASV" { " selected" } else { "" },
        if ed == "WEB" { " selected" } else { "" }
    )
}
fn forms(c: &Catalog, ed: &str, book: &str, ch: u16, q: &str) -> String {
    let mut f = format!(
        "<form action=\"/read\">{}<label>Book<select name=\"book\">",
        edition_controls(ed)
    );
    let mut prev = "";
    for row in c.readings() {
        let b = row.address.book.as_str();
        if b != prev {
            write!(
                f,
                "<option{}>{}</option>",
                if b == book { " selected" } else { "" },
                escape(b)
            )
            .unwrap();
            prev = b;
        }
    }
    write!(f,"</select></label><label>Chapter<input name=\"chapter\" type=\"number\" min=\"1\" max=\"65535\" value=\"{ch}\" required></label><button>Read</button></form><form action=\"/jump\">{}<label>Go to verse<input name=\"ref\" maxlength=\"120\" placeholder=\"Jn. 3:16\" required></label><button>Jump</button></form><form action=\"/search\">{}<label>Search text or reference (= whole words)<input name=\"q\" maxlength=\"120\" value=\"{}\" required></label><button>Search</button></form>",edition_controls(ed),edition_controls(ed),escape(q)).unwrap();
    f
}

fn chapter_page(
    lib: &Library,
    c: &Catalog,
    ed: &str,
    book: &str,
    ch: u16,
    compare: bool,
    focus: Option<u16>,
) -> (u16, String) {
    let first = &c.readings()[0].address;
    let rows = c.readings();
    let Some(start) = rows
        .iter()
        .position(|r| r.address.book == book && r.address.chapter == ch)
    else {
        return (
            404,
            html(format!(
                "{}<h2>Chapter unavailable</h2><p>Choose an available book and chapter.</p>",
                forms(c, ed, &first.book, first.chapter, "")
            )),
        );
    };
    let end = start
        + rows[start..]
            .iter()
            .take_while(|r| r.address.book == book && r.address.chapter == ch)
            .count();
    let other_ed = if ed == "ASV" { "WEB" } else { "ASV" };
    let other = lib.edition(other_ed).unwrap();
    let alignment =
        compare.then(|| bibledesk_native_reader::reference::chapter_alignment(c, other, book, ch));
    if let Some(v) = focus {
        let present = if let Some(a) = &alignment {
            a.iter().any(|row| row.number == v)
        } else {
            rows[start..end].iter().any(|row| row.address.verse == v)
        };
        if !present {
            return problem(404, "Verse unavailable in this edition");
        }
    }
    let mut out = forms(c, ed, book, ch, "");
    write!(out, "<h2>{} {} · {ed}</h2>", escape(book), ch).unwrap();
    if let Some(v) = focus {
        write!(
            out,
            "<p><strong>Selected verse: {} {}:{v}</strong></p>",
            escape(book),
            ch
        )
        .unwrap();
    }
    if let Some(v) = focus {
        if let Ok(p) = bibledesk_native_reader::Passage::new(book, ch, v, ed) {
            if c.lookup(&p).is_some() {
                write!(
                    out,
                    "<p><a href=\"{}\">Original-language study for selected verse</a></p>",
                    word_link(&p)
                )
                .unwrap();
            }
        }
    }
    out.push_str("<nav>");
    if start > 0 {
        let p = &rows[start - 1].address;
        write!(
            out,
            "<a href=\"{}\">Previous chapter</a>",
            link(ed, &p.book, p.chapter, compare, None)
        )
        .unwrap();
    }
    if end < rows.len() {
        let p = &rows[end].address;
        write!(
            out,
            "<a href=\"{}\">Next chapter</a>",
            link(ed, &p.book, p.chapter, compare, None)
        )
        .unwrap();
    }
    let compare_focus = if compare {
        focus.filter(|v| rows[start..end].iter().any(|r| r.address.verse == *v))
    } else {
        focus
    };
    write!(
        out,
        "<a href=\"{}\">{}</a></nav><article>",
        link(ed, book, ch, !compare, compare_focus),
        if compare {
            "Read one edition"
        } else {
            "Compare ASV and WEB"
        }
    )
    .unwrap();
    if let Some(alignment) = alignment {
        write!(out,"<p>Comparing {ed} and {other_ed} by exact book, chapter and verse number. Missing verse numbers are shown explicitly; this is not equivalent-word alignment.</p>").unwrap();
        for row in alignment {
            write!(
                out,
                "<section id=\"v{}\" class=\"comparison{}\">",
                row.number,
                if focus == Some(row.number) {
                    " selected"
                } else {
                    ""
                }
            )
            .unwrap();
            for (id, v) in [(ed, row.primary), (other_ed, row.secondary)] {
                write!(
                    out,
                    "<p><b>{id} {}</b> {} </p>",
                    row.number,
                    v.map(|r| escape(&r.text)).unwrap_or_else(|| {
                        "<span class=\"missing\">Verse unavailable in this edition</span>".into()
                    })
                )
                .unwrap();
            }
            out.push_str("</section>");
        }
    } else {
        for row in &rows[start..end] {
            write!(
                out,
                "<p id=\"v{}\"{}><b>{}</b> {}</p>",
                row.address.verse,
                if focus == Some(row.address.verse) {
                    " class=\"selected\""
                } else {
                    ""
                },
                row.address.verse,
                escape(&row.text)
            )
            .unwrap();
        }
    }
    out.push_str("</article>");
    out.push_str(
        "<h3>Original-language study</h3><p>Choose a verse in the active edition:</p><nav>",
    );
    for row in &rows[start..end] {
        let p = &row.address;
        write!(
            out,
            "<a href=\"{}\">Word study {}:{}</a>",
            word_link(p),
            p.chapter,
            p.verse
        )
        .unwrap();
    }
    out.push_str("</nav>");
    (200, html(out))
}

fn route(lib: &Library, target: &str) -> (u16, String) {
    let (path, q) = target.split_once('?').unwrap_or((target, ""));
    let Some(args) = query(q) else {
        return problem(400, "Invalid query");
    };
    let allowed: &[&str] = match path {
        "/provenance" => &[],
        "/search" => &["edition", "q"],
        "/jump" | "/word" => &["edition", "ref"],
        "/" | "/read" => &["edition", "book", "chapter", "compare", "verse"],
        _ => return problem(404, "Page unavailable"),
    };
    if args.keys().any(|k| !allowed.contains(&k.as_str())) {
        return problem(400, "Unknown query field");
    }
    if path == "/provenance" {
        let mut content = String::from("<h2>Translation sources and rights</h2><p>Version labels are not proof of redistribution rights. This local reader serves bundled editions only.</p>");
        for id in ["ASV", "WEB"] {
            let Ok(p) = bundled::provenance(id) else { return problem(500, "Translation metadata unavailable"); };
            write!(content, "<article><h3>{}</h3><p>Bundled repository data: {} readable verses; {} bytes</p><p>SHA-256: <code>{}</code></p><p>Repository Git blob: <code>{}</code></p><p>Recorded ingestion source: {}</p><p>Exact source edition/revision: {}</p><p>{}</p><p>Redistribution status: {}</p></article>", escape(&p.title), p.verses, p.bytes, escape(&p.sha256), escape(&p.repository_blob), escape(&p.source_url), escape(&p.source_revision), escape(&p.license_context), escape(&p.redistribution_status)).unwrap();
        }
        return (200, html(content));
    }
    let ed = args.get("edition").map(String::as_str).unwrap_or("ASV");
    let Some(c) = lib.edition(ed) else {
        return problem(400, "Choose ASV or WEB");
    };
    let first = &c.readings()[0].address;
    if path == "/jump" || path == "/word" {
        let reference = args.get("ref").map(String::as_str).unwrap_or("").trim();
        if reference.is_empty() || reference.chars().count() > 120 {
            return problem(400, "Enter 1–120 reference characters");
        }
        return match bibledesk_native_reader::reference::resolve(c, reference) {
            Ok(p) if path == "/word" => word_page(c, &p),
            Ok(p) => chapter_page(lib, c, ed, &p.book, p.chapter, false, Some(p.verse)),
            Err(msg) => (
                404,
                html(format!(
                    "{}<h2>Cannot find verse</h2><p>{}</p>",
                    forms(c, ed, &first.book, first.chapter, ""),
                    escape(msg)
                )),
            ),
        };
    }
    if path == "/search" {
        let term = args.get("q").map(String::as_str).unwrap_or("").trim();
        if term.is_empty() || term.chars().count() > 120 {
            return problem(400, "Enter 1–120 search characters");
        }
        // Prefer the shared exact reference resolver before ordinary substring search.
        let hits = bibledesk_native_reader::reference::resolve(c, term)
            .map(|p| vec![p])
            .unwrap_or_else(|_| {
                term.strip_prefix('=')
                    .and_then(|q| step_index::full_text(c, q))
                    .unwrap_or_else(|| c.search(term.trim_start_matches('=')))
            });
        let mut out = forms(c, ed, &first.book, first.chapter, term);
        write!(
            out,
            "<h2>Search: {}</h2><p>Showing {}{} result(s) in {}.</p>",
            escape(term),
            hits.len().min(PAGE_LIMIT),
            if hits.len() > PAGE_LIMIT { "+" } else { "" },
            ed
        )
        .unwrap();
        for p in hits.iter().take(PAGE_LIMIT) {
            let r = c.lookup(p).unwrap();
            write!(
                out,
                "<p><a href=\"{}\">{} {}:{}</a> — {}</p>",
                link(ed, &p.book, p.chapter, false, Some(p.verse)),
                escape(&p.book),
                p.chapter,
                p.verse,
                escape(&r.text)
            )
            .unwrap();
        }
        return (200, html(out));
    }
    let book = args.get("book").map(String::as_str).unwrap_or(&first.book);
    let positive = |v: &str| v.parse::<u16>().ok().filter(|n| *n > 0);
    let Some(ch) = args
        .get("chapter")
        .map(|v| positive(v))
        .unwrap_or(Some(first.chapter))
    else {
        return problem(400, "Enter a positive chapter number");
    };
    let compare = match args.get("compare").map(String::as_str) {
        None => false,
        Some("1") => true,
        _ => return problem(400, "Invalid comparison flag"),
    };
    let focus = match args.get("verse") {
        None => None,
        Some(v) => match positive(v) {
            Some(n) => Some(n),
            None => return problem(400, "Invalid verse number"),
        },
    };
    chapter_page(lib, c, ed, book, ch, compare, focus)
}
fn problem(code: u16, msg: &str) -> (u16, String) {
    (code, html(format!("<h2>{code}</h2><p>{}</p>", escape(msg))))
}

fn request(stream: &mut TcpStream, host: &str) -> Result<String, u16> {
    let deadline = Instant::now() + TIMEOUT;
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        if bytes.len() >= MAX_HEADER {
            return Err(431);
        }
        let remain = deadline.saturating_duration_since(Instant::now());
        if remain.is_zero() {
            return Err(408);
        }
        stream.set_read_timeout(Some(remain)).map_err(|_| 400u16)?;
        let cap = (MAX_HEADER - bytes.len()).min(chunk.len());
        let n = stream.read(&mut chunk[..cap]).map_err(|_| 408u16)?;
        if n == 0 {
            return Err(400);
        }
        bytes.extend_from_slice(&chunk[..n]);
        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            if end + 4 != bytes.len() {
                return Err(400);
            }
            break;
        }
    }
    let raw = std::str::from_utf8(&bytes).map_err(|_| 400u16)?;
    let mut lines = raw.strip_suffix("\r\n\r\n").ok_or(400u16)?.split("\r\n");
    let mut first = lines.next().ok_or(400u16)?.split(' ');
    let method = first.next().ok_or(400u16)?;
    let target = first.next().ok_or(400u16)?;
    let version = first.next().ok_or(400u16)?;
    if first.next().is_some()
        || version != "HTTP/1.1"
        || !target.starts_with('/')
        || target.starts_with("//")
        || target.chars().any(char::is_control)
    {
        return Err(400);
    }
    if method != "GET" {
        return Err(405);
    }
    let mut seen_host = false;
    for line in lines {
        let (key, value) = line.split_once(':').ok_or(400u16)?;
        let value = value.trim();
        if key.eq_ignore_ascii_case("Host") {
            if seen_host || value != host {
                return Err(403);
            }
            seen_host = true;
        } else if key.eq_ignore_ascii_case("Origin") && value != format!("http://{host}") {
            return Err(403);
        } else if key.eq_ignore_ascii_case("Transfer-Encoding")
            || (key.eq_ignore_ascii_case("Content-Length") && value != "0")
        {
            return Err(400);
        }
    }
    if !seen_host {
        return Err(403);
    }
    Ok(target.into())
}
fn write_reply(stream: &mut TcpStream, code: u16, body: &str) -> io::Result<()> {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    };
    stream.set_write_timeout(Some(TIMEOUT))?;
    write!(
        stream,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'\r\n\r\n{}",
        body.len(),
        body
    )?;
    stream.flush()
}
fn handle(mut stream: TcpStream, lib: &Library, host: &str) {
    let (code, body) = match request(&mut stream, host) {
        Ok(target) => route(lib, &target),
        Err(code) => problem(code, "Request refused"),
    };
    let _ = write_reply(&mut stream, code, &body);
}
fn main() -> io::Result<()> {
    if std::env::args_os().len() != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "No arguments: loopback only",
        ));
    }
    let lib = Library::open()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let host = listener.local_addr()?.to_string();
    println!("BibleDesk local reader: http://{host}/ (Ctrl+C to stop)");
    io::stdout().flush()?;
    for connection in listener.incoming() {
        if let Ok(stream) = connection {
            handle(stream, &lib, &host);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_reader_and_search() {
        let lib = Library::open().unwrap();
        assert_eq!(lib.asv.readings().len(), 31086);
        assert_eq!(lib.web.readings().len(), 31098);
        let (code, body) = route(&lib, "/read?edition=WEB&book=John&chapter=3");
        assert_eq!(code, 200);
        assert!(body.contains("John 3 · WEB"));
        assert!(body.contains("id=\"v16\""));
        assert!(body.contains("Next chapter"));
        let (code, body) = route(&lib, "/search?edition=ASV&q=John+3%3A16");
        assert_eq!(code, 200);
        assert!(body.contains("John 3:16</a>"));
        let (code, body) = route(&lib, "/jump?edition=WEB&ref=Jn.%203%3A16");
        assert_eq!(code, 200);
        assert!(body.contains("Selected verse: John 3:16"));
        assert!(body.contains("verse=16#v16"));
        let (code, body) = route(
            &lib,
            "/read?edition=ASV&book=John&chapter=5&compare=1&verse=4",
        );
        assert_eq!(code, 200);
        assert!(body.contains("ASV 4</b> <span class=\"missing\">"));
        assert!(body.contains("WEB 4</b>"));
        assert!(body.contains("id=\"v4\" class=\"comparison selected\""));
        let (code, body) = route(
            &lib,
            "/read?edition=WEB&book=Romans&chapter=16&compare=1&verse=27",
        );
        assert_eq!(code, 200);
        assert!(body.contains("WEB 27</b> <span class=\"missing\">"));
        assert!(body.contains("ASV 27</b>"));
        assert_eq!(route(&lib, "/jump?edition=ASV&ref=Jo+1%3A1").0, 404);
        assert_eq!(route(&lib, "/jump?edition=WEB&ref=Acts+8%3A37").0, 404);
        assert_eq!(
            route(&lib, "/read?edition=ASV&book=John&chapter=5&verse=4").0,
            404
        );
        for bad in [
            "/read?edition=C%3A%5Cprivate.tsv",
            "/read?edition=ASV&edition=WEB",
            "/search?q=%0A",
            "/read?chapter=0",
        ] {
            assert_eq!(route(&lib, bad).0, 400);
        }
        assert_eq!(route(&lib, "/read?book=Nope&chapter=1").0, 404);
        assert_eq!(route(&lib, "/profile").0, 404);
        assert_eq!(escape("<script>\"'&"), "&lt;script&gt;&quot;&#39;&amp;");
    }
    #[test]
    fn loopback_requests_only() {
        let lib = Library {
            asv: Catalog::demo(),
            web: Catalog::demo(),
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let addr = listener.local_addr().unwrap();
        let h = host.clone();
        let worker = std::thread::spawn(move || {
            for _ in 0..4 {
                let (s, _) = listener.accept().unwrap();
                handle(s, &lib, &h);
            }
        });
        for (line, header, wanted) in [
            ("GET / HTTP/1.1", format!("Host: {host}"), 200),
            ("GET / HTTP/1.1", "Host: attacker.invalid".into(), 403),
            ("POST / HTTP/1.1", format!("Host: {host}"), 405),
            (
                "GET / HTTP/1.1",
                format!("Host: {host}\r\nOrigin: http://attacker.invalid"),
                403,
            ),
        ] {
            let mut s = TcpStream::connect(addr).unwrap();
            write!(s, "{line}\r\n{header}\r\n\r\n").unwrap();
            let mut res = String::new();
            s.read_to_string(&mut res).unwrap();
            assert!(res.starts_with(&format!("HTTP/1.1 {wanted} ")));
            assert!(res.contains("Cache-Control: no-store"));
        }
        worker.join().unwrap();
    }
    #[cfg(step_pack)]
    #[test]
    fn actual_original_language_http() {
        let lib = Library::open().unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let host = addr.to_string();
        let h = host.clone();
        let worker = std::thread::spawn(move || {
            for _ in 0..5 {
                let (s, _) = listener.accept().unwrap();
                handle(s, &lib, &h);
            }
        });
        for (target, code, markers) in [
            (
                "/word?edition=ASV&ref=Gen%201%3A1",
                200,
                vec![
                    "TAHOT",
                    "dir=\"rtl\"",
                    "H0430",
                    "STEPBible.org",
                    "not English-word alignment",
                ],
            ),
            (
                "/word?edition=WEB&ref=John%201%3A1",
                200,
                vec![
                    "TAGNT",
                    "lang=\"grc\"",
                    "G3056",
                    "Brief lexicon",
                    "Return to this verse",
                ],
            ),
            (
                "/word?edition=ASV&ref=Acts%208%3A37",
                404,
                vec!["Cannot find verse"],
            ),
            (
                "/word?edition=WEB&ref=John%201%3A1&profile=x",
                400,
                vec!["Unknown query field"],
            ),
            (
                "/read?edition=WEB&book=John&chapter=1&verse=1",
                200,
                vec![
                    "Original-language study for selected verse",
                    "/word?edition=WEB&amp;ref=John%201%3A1",
                ],
            ),
        ] {
            let mut stream = TcpStream::connect(addr).unwrap();
            write!(stream, "GET {target} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            assert!(
                response.starts_with(&format!("HTTP/1.1 {code} ")),
                "{target}"
            );
            for marker in markers {
                assert!(response.contains(marker), "{target}: missing {marker}");
            }
            assert!(response.contains("Cache-Control: no-store"));
            assert!(response.contains("default-src 'none'"));
        }
        worker.join().unwrap();
    }
}

#[test]
fn bundled_translation_provenance_route() {
    let lib = Library::open().unwrap();
    let (status, body) = route(&lib, "/provenance");
    assert_eq!(status, 200);
    assert!(body.contains("Translation sources and rights"));
    for id in ["ASV", "WEB"] {
        assert!(body.contains(&bundled::provenance(id).unwrap().sha256));
    }
    assert!(body.contains("public redistribution approval not established"));
    assert_eq!(route(&lib, "/provenance?file=private").0, 400);
}
