//! Read-only search primitives. No GUI, file system or profile state.
use crate::{catalog::Catalog, Passage};
use std::collections::HashMap;
pub type Spans = HashMap<String, [usize; 2]>;

/// A span identifies rows inside a verified pack, never a persistent user ID.
pub struct Postings<'a>(pub &'a [u8]);
impl Postings<'_> {
    pub fn get(&self, [start, len]: [usize; 2], i: usize) -> Option<usize> {
        if i >= len {
            return None;
        }
        let offset = start.checked_add(i)?.checked_mul(4)?;
        let bytes = self.0.get(offset..offset.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
    }
    pub fn hits(&self, span: [usize; 2]) -> impl Iterator<Item = usize> + '_ {
        (0..span[1]).map_while(move |i| self.get(span, i))
    }
    fn contains(&self, span: [usize; 2], v: usize) -> bool {
        let (mut l, mut r) = (0, span[1]);
        while l < r {
            let m = l + (r - l) / 2;
            if self.get(span, m).is_some_and(|x| x < v) {
                l = m + 1
            } else {
                r = m
            }
        }
        self.get(span, l) == Some(v)
    }
    pub fn verses(
        &self,
        catalog: &Catalog,
        books: &[String],
        terms: &Spans,
        q: &str,
        limit: usize,
    ) -> Option<Vec<Passage>> {
        let edition = &catalog.first()?.address.edition;
        if !matches!(edition.as_str(), "WEB" | "ASV") {
            return None;
        }
        let mut lists = Vec::new();
        for w in q
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
        {
            let k = format!("{edition}:{w}").to_ascii_lowercase();
            let Some(&span) = terms.get(&k) else {
                return Some(vec![]);
            };
            lists.push(span);
        }
        lists.sort_by_key(|a| a[1]);
        let first = *lists.first()?;
        Some(
            self.hits(first)
                .filter(|v| lists[1..].iter().all(|&a| self.contains(a, *v)))
                .filter_map(|v| passage(books, v, edition))
                .filter(|p| catalog.lookup(p).is_some())
                .take(limit)
                .collect(),
        )
    }
}
pub fn passage(books: &[String], v: usize, edition: &str) -> Option<Passage> {
    Passage::new(
        books.get(v >> 24)?,
        ((v >> 12) & 4095) as u16,
        (v & 4095) as u16,
        edition,
    )
    .ok()
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    #[default]
    Both,
    HebrewAramaic,
    Greek,
}
impl Scope {
    pub fn accepts(self, key: &str) -> bool {
        match self {
            Self::Both => true,
            Self::HebrewAramaic => key.starts_with('H'),
            Self::Greek => key.starts_with('G'),
        }
    }
}
pub struct Lexicon {
    pub revision: String,
    pub ids: Vec<String>,
    pub terms: HashMap<String, Vec<usize>>,
}
impl Lexicon {
    /// Return stable extended Strong IDs in sorted order for an AND query.
    pub fn find<'a>(&'a self, terms: &[String], scope: Scope) -> Vec<&'a str> {
        let mut lists = Vec::new();
        for t in terms {
            let Some(list) = self.terms.get(t) else {
                return vec![];
            };
            lists.push(list);
        }
        lists.sort_by_key(|l| l.len());
        let Some(first) = lists.first() else {
            return vec![];
        };
        first
            .iter()
            .filter(|i| lists[1..].iter().all(|l| l.binary_search(i).is_ok()))
            .filter_map(|&i| self.ids.get(i))
            .map(String::as_str)
            .filter(|id| scope.accepts(id))
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checked_postings() {
        let bytes = [8u32.to_le_bytes(), 23u32.to_le_bytes()].concat();
        let p = Postings(&bytes);
        assert!(p.contains([0, 2], 23));
        assert!(!p.contains([0, 1], 23));
        assert_eq!(p.get([usize::MAX, 2], 1), None);
        assert_eq!(p.get([0, 3], 2), None);
    }
    #[test]
    fn resource_scope() {
        let index = Lexicon {
            revision: "test".into(),
            ids: vec!["G1".into(), "H2".into()],
            terms: HashMap::from([("one".into(), vec![0, 1]), ("two".into(), vec![1])]),
        };
        assert_eq!(index.find(&["one".into()], Scope::Greek), ["G1"]);
        assert_eq!(
            index.find(&["one".into(), "two".into()], Scope::Both),
            ["H2"]
        );
        assert!(index.find(&["two".into()], Scope::Greek).is_empty());
    }
}
