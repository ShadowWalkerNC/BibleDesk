//! Directional cross-reference domain. No filesystem or JSON dependency here.
//! Labels identify references, not verse text or an asserted reciprocal edge.
use crate::{Passage, catalog::Catalog};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Ref {
    book: String,
    chapter: u16,
    first: u16,
    last: u16,
}
fn book_key(value: &str) -> Option<String> {
    if !value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || c == '.')
    {
        return None;
    }
    let raw = value
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .collect::<String>()
        .to_ascii_lowercase();
    if !raw.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some(match raw.as_str() {
        "ps" | "psa" | "psalm" | "psalms" => "psalms".into(),
        "gn" => "genesis".into(),
        "prv" => "proverbs".into(),
        _ => raw,
    })
}
fn positive(s: &str) -> Option<u16> {
    let s = s.trim();
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok().filter(|n| *n > 0)
}
fn parse(label: &str) -> Option<Ref> {
    if label.len() > 120 {
        return None;
    }
    let (left, verses) = label.trim().rsplit_once(':')?;
    let left = left.trim_end();
    let book = left.trim_end_matches(|c: char| c.is_ascii_digit());
    let chapter = positive(&left[book.len()..])?;
    let (first, last) = match verses.split_once('-') {
        Some((a, b)) => (positive(a)?, positive(b)?),
        None => {
            let n = positive(verses)?;
            (n, n)
        }
    };
    (first <= last && u32::from(last) - u32::from(first) < 512).then_some(Ref {
        book: book_key(book)?,
        chapter,
        first,
        last,
    })
}
#[derive(Default)]
pub struct CrossRefs {
    outgoing: BTreeMap<Ref, Vec<(Ref, String)>>,
    pub invalid_sources: usize,
    pub invalid_targets: usize,
}
#[derive(Debug)]
pub struct Target {
    pub label: String,
    pub result: Result<(Passage, Passage), &'static str>,
}
impl CrossRefs {
    /// Accept original target labels and input order; canonical duplicates keep first occurrence.
    pub fn from_pairs(
        pairs: impl IntoIterator<Item = (String, Vec<String>)>,
    ) -> Result<Self, &'static str> {
        let mut index = Self::default();
        let mut raw_count = 0usize;
        for (i, (label, targets)) in pairs.into_iter().enumerate() {
            raw_count = raw_count.saturating_add(targets.len());
            if i >= 40_000 || raw_count > 500_000 || targets.len() > 512 {
                return Err("Cross-reference collection exceeds reference limit");
            }
            let Some(source) = parse(&label).filter(|x| x.first == x.last) else {
                index.invalid_sources += 1;
                continue;
            };
            let list = index.outgoing.entry(source).or_default();
            for label in targets {
                let Some(target) = parse(&label) else {
                    index.invalid_targets += 1;
                    continue;
                };
                if !list.iter().any(|(r, _)| r == &target) {
                    if list.len() >= 512 {
                        return Err("Too many canonical outgoing links for one source");
                    }
                    list.push((target, label));
                }
            }
        }
        if index.outgoing.values().all(Vec::is_empty) {
            return Err("No valid cross-reference links");
        }
        Ok(index)
    }
    pub fn source_count(&self) -> usize {
        self.outgoing.len()
    }
    pub fn edge_count(&self) -> usize {
        self.outgoing.values().map(Vec::len).sum()
    }
    pub fn lookup(&self, catalog: &Catalog, source: &Passage) -> Result<Vec<Target>, &'static str> {
        if catalog.lookup(source).is_none() {
            return Err("Source not in selected edition");
        }
        let key = parse(&format!(
            "{} {}:{}",
            source.book, source.chapter, source.verse
        ))
        .ok_or("Invalid source")?;
        let Some(links) = self.outgoing.get(&key) else {
            return Ok(Vec::new());
        };
        // Match canonical book names exactly. Ambiguous names in imported editions
        // stay disabled. We do not apply the quick-jump prefix heuristic here.
        let mut books: HashMap<String, Option<&str>> = HashMap::new();
        let mut last = "";
        for row in catalog.readings() {
            let book = row.address.book.as_str();
            if book == last {
                continue;
            }
            last = book;
            if let Some(k) = book_key(book) {
                books
                    .entry(k)
                    .and_modify(|v| {
                        if *v != Some(book) {
                            *v = None;
                        }
                    })
                    .or_insert(Some(book));
            }
        }
        Ok(links
            .iter()
            .map(|(r, label)| {
                let result = (|| {
                    let book = books
                        .get(&r.book)
                        .copied()
                        .flatten()
                        .ok_or("Target book unavailable or ambiguous in this edition")?;
                    let address = |verse| {
                        Passage::new(book, r.chapter, verse, &source.edition)
                            .map_err(|_| "Invalid target address")
                    };
                    let start = address(r.first)?;
                    let end = address(r.last)?;
                    for verse in r.first..=r.last {
                        if catalog.lookup(&address(verse)?).is_none() {
                            return Err(
                                "Target or range contains an unavailable verse in this edition",
                            );
                        }
                    }
                    Ok((start, end))
                })();
                Target {
                    label: label.clone(),
                    result,
                }
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_single_source() {
        assert!(
            CrossRefs::from_pairs([(
                String::from("Genesis 1:1"),
                vec![String::from("Proverbs 8:22"); 513]
            )])
            .is_err()
        );
    }
    #[test]
    fn directional_exact_range_and_missing() {
        let x = CrossRefs::from_pairs([(
            "Genesis 1:1".into(),
            vec![
                "Psalm 33:9".into(),
                "Psalms 33:9".into(),
                "Psalms 33:9-11".into(),
                "Proverbs 8:22".into(),
                "Ps 33:11-9".into(),
                "Pro 8:22".into(),
            ],
        )])
        .unwrap();
        assert_eq!(
            (x.source_count(), x.edge_count(), x.invalid_targets),
            (1, 4, 1)
        );
        for ed in ["ASV", "WEB"] {
            let c=Catalog::parse(&format!("edition\tbook\tchapter\tverse\ttext\n{ed}\tGenesis\t1\t1\tFixture\n{ed}\tPsalms\t33\t9\tFixture\n{ed}\tPsalms\t33\t11\tFixture\n{ed}\tProverbs\t8\t22\tFixture\n")).unwrap();
            let src = Passage::new("Genesis", 1, 1, ed).unwrap();
            let hits = x.lookup(&c, &src).unwrap();
            assert_eq!(hits[0].label, "Psalm 33:9");
            assert_eq!(hits[0].result.as_ref().unwrap().0.edition, ed);
            assert!(hits[1].result.is_err());
            assert_eq!(hits[2].result.as_ref().unwrap().0.book, "Proverbs");
            assert!(hits[3].result.is_err());
            assert!(
                x.lookup(&c, &Passage::new("Psalms", 33, 9, ed).unwrap())
                    .unwrap()
                    .is_empty()
            );
        }
    }
}
