//! Verified, read-only STEP data index shared by native desktop and loopback web.
//! The build script enables the embedded pack only when its manifest SHA matches.
use bibledesk_native_reader::search::{self, Postings};
use bibledesk_native_reader::{Passage, catalog::Catalog};
use std::{collections::HashMap, sync::OnceLock};
pub(crate) type Map = HashMap<String, [usize; 2]>;
#[cfg(step_pack)]
static PACK: &[u8] = include_bytes!("../step.pack");
#[cfg(not(step_pack))]
static PACK: &[u8] = &[];
/// Exact immutable pack identity shared by the graph, native reader, legacy
/// local query and loopback reader; a manifest cannot grant public export rights.
pub(crate) fn pack_sha256() -> Option<&'static str> {
    use sha2::{Digest, Sha256};
    static HASH: OnceLock<String> = OnceLock::new();
    if PACK.is_empty() { return None; }
    Some(HASH.get_or_init(|| format!("{:X}", Sha256::digest(PACK))).as_str())
}
fn number(bytes: &[u8], i: usize) -> usize {
    u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize
}
pub(crate) struct Index {
    pub(crate) books: Vec<String>,
    pub(crate) keys: Map,
    pub(crate) lexpos: Map,
    pub(crate) idx: &'static [u8],
    pub(crate) rows: &'static [u8],
    pub(crate) links: &'static [u8],
    pub(crate) lex: &'static [u8],
    pub(crate) search: &'static [u8],
}
const REVIEWED_MANIFEST_SHA256:&str="5E04793ECAC67CE9EAFB5B8C6DBCA2F0B55791DEC684F5678C3792C966CC41AE";
const REVIEWED_PACK_SHA256:&str="DE02925076315504EA27C669F80A02C15FB9DAE45237904F29578D4E3D9708FB";
fn reviewed_step_input(manifest:&[u8],pack_sha256:Option<&str>)->bool{
    use sha2::{Digest,Sha256};
    pack_sha256==Some(REVIEWED_PACK_SHA256)&&format!("{:X}",Sha256::digest(manifest))==REVIEWED_MANIFEST_SHA256
}
pub(crate) fn index() -> Option<&'static Index> {
    static INSTANCE: OnceLock<Option<Index>> = OnceLock::new();
    INSTANCE
        .get_or_init(|| {
            // Defense in depth: refuse any non-reviewed manifest/pack before parsing
            // index offsets, regardless of how cfg(step_pack) was supplied to this build.
            if !reviewed_step_input(include_bytes!("../../STEP-manifest.json"),pack_sha256()) {
                return None;
            }
            let head = number(PACK, 0) + 4;
            let dir: Map = serde_json::from_slice(&PACK[4..head]).ok()?;
            let chunk = |key: &str| {
                let [a, n] = dir[key];
                &PACK[head + a..head + a + n]
            };
            let (books, keys) = serde_json::from_slice(chunk("keys")).ok()?;
            Some(Index {
                books,
                keys,
                lexpos: serde_json::from_slice(chunk("lexpos")).ok()?,
                idx: chunk("index"),
                rows: chunk("rows"),
                links: chunk("links"),
                lex: chunk("lex"),
                search: chunk("search"),
            })
        })
        .as_ref()
}
impl Index {
    pub(crate) fn queries(&self) -> &'static Map {
        static SEARCH: OnceLock<Map> = OnceLock::new();
        SEARCH.get_or_init(|| serde_json::from_slice(self.search).unwrap())
    }
    pub(crate) fn address(&self, i: usize) -> usize {
        number(self.idx, i * 8)
    }
    pub(crate) fn passage(&self, v: usize, edition: &str) -> Option<Passage> {
        search::passage(&self.books, v, edition)
    }
    pub(crate) fn range(&self, p: &Passage) -> std::ops::Range<usize> {
        let Some(b) = self.books.iter().position(|s| s == &p.book) else {
            return 0..0;
        };
        let v = (b << 24) | ((p.chapter as usize) << 12) | p.verse as usize;
        let bound = |key| {
            let (mut l, mut r) = (0, self.idx.len() / 8 - 1);
            while l < r {
                let m = (l + r) / 2;
                if self.address(m) < key {
                    l = m + 1
                } else {
                    r = m
                }
            }
            l
        };
        bound(v)..bound(v + 1)
    }
    pub(crate) fn line(&self, i: usize) -> &'static str {
        let offset = |n| number(self.idx, n * 8 + 4);
        std::str::from_utf8(&self.rows[offset(i)..offset(i + 1) - 1]).unwrap()
    }
    pub(crate) fn post(&self, span: [usize; 2], n: usize) -> usize {
        Postings(self.links)
            .get(span, n)
            .expect("verified STEP posting")
    }
    pub(crate) fn dictionary(&self, key: &str) -> Option<&'static str> {
        let &[a, n] = self.lexpos.get(key)?;
        std::str::from_utf8(&self.lex[a..a + n]).ok()
    }
}
pub(crate) fn full_text(c: &Catalog, q: &str) -> Option<Vec<Passage>> {
    let ix = index()?;
    Postings(ix.links).verses(c, &ix.books, ix.queries(), q, 51)
}
pub(crate) fn ids(s: &str) -> Vec<&str> {
    let mut keys = vec![];
    for k in s.split(|c: char| !c.is_ascii_alphanumeric()) {
        if k.len() >= 5
            && k.starts_with(['G', 'H'])
            && k.as_bytes()[1..5].iter().all(u8::is_ascii_digit)
            && !keys.contains(&k)
        {
            keys.push(k);
        }
    }
    keys
}

#[test]
fn step_pack_and_manifest_require_exact_reviewed_pair(){
    use sha2::{Digest,Sha256};
    let real=include_bytes!("../../STEP-manifest.json");
    assert!(reviewed_step_input(real,Some(REVIEWED_PACK_SHA256)));
    assert!(!reviewed_step_input(real,None));
    let substitute=format!("{:X}",Sha256::digest(b"fictional unreviewed replacement pack"));
    let self_authorized=serde_json::json!({"pack_sha256":substitute.to_lowercase(),"license":"unreviewed"}).to_string();
    assert!(!reviewed_step_input(self_authorized.as_bytes(),Some(&substitute)));
    assert!(!reviewed_step_input(self_authorized.as_bytes(),Some(REVIEWED_PACK_SHA256)));
    assert!(!reviewed_step_input(real,Some(&substitute)));
    // If an exact pack was embedded in this test build, the actual shared loader
    // must admit it; absent packs remain unavailable, not synthetic successes.
    if cfg!(step_pack){assert_eq!(pack_sha256(),Some(REVIEWED_PACK_SHA256));assert!(index().is_some());}
    else{assert!(index().is_none());}
}
