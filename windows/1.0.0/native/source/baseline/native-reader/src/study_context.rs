//! Read-only composition; no file, network, serialization, or store ownership.
use crate::{
    Passage,
    catalog::{Catalog, Reading},
    cross_references::{CrossRefs, Target},
    evidence::{Evidence, Record},
    study::Entry,
};
const LINK_LIMIT: usize = 16;
const EVIDENCE_LIMIT: usize = 12;
#[derive(Debug, PartialEq, Eq)]
pub enum QueryError {
    PassageUnavailable,
    AlternateEditionUnavailable,
}
pub struct PublicStudyContext<'a> {
    pub scripture: &'a Reading,
    pub alternate: Option<Alternate<'a>>,
    pub scripture_links_loaded: bool,
    pub scripture_links: Vec<Target>,
    pub more_scripture_links: bool,
    pub contextual_evidence_loaded: bool,
    pub contextual_evidence: Vec<&'a Record>,
    pub more_contextual_evidence: bool,
}
pub enum Alternate<'a> {
    ExactAddress(&'a Reading),
    Unavailable(Passage),
}
/// This type is for trusted desktop use. Do not return it from a web adapter.
pub struct LocalStudyContext<'a> {
    pub public: PublicStudyContext<'a>,
    pub personal: Option<&'a Entry>,
}
impl<'a> PublicStudyContext<'a> {
    /// Catalogs are edition-specific. Exact-address comparison is not word alignment or versification translation.
    pub fn query(
        current: &'a Catalog,
        alternate: Option<&'a Catalog>,
        links: Option<&CrossRefs>,
        evidence: Option<&'a Evidence>,
        passage: &Passage,
    ) -> Result<Self, QueryError> {
        let links = links
            .map(|refs| refs.lookup(current, passage))
            .transpose()
            .map_err(|_| QueryError::PassageUnavailable)?;
        Self::compose(current, alternate, links, evidence, passage)
    }
    /// Adapters may supply resolved, exact-edition legacy TSV links as well as canonical links.
    /// None means no collection is loaded; Some(empty) means no links in that collection.
    pub fn compose(
        current: &'a Catalog,
        alternate: Option<&'a Catalog>,
        links: Option<Vec<Target>>,
        evidence: Option<&'a Evidence>,
        passage: &Passage,
    ) -> Result<Self, QueryError> {
        let scripture = current
            .lookup(passage)
            .ok_or(QueryError::PassageUnavailable)?;
        let alternate = alternate
            .map(|catalog| {
                let edition = &catalog
                    .first()
                    .ok_or(QueryError::AlternateEditionUnavailable)?
                    .address
                    .edition;
                let desired = Passage::new(&passage.book, passage.chapter, passage.verse, edition)
                    .map_err(|_| QueryError::AlternateEditionUnavailable)?;
                Ok(match catalog.lookup(&desired) {
                    Some(row) => Alternate::ExactAddress(row),
                    None => Alternate::Unavailable(desired),
                })
            })
            .transpose()?;
        let scripture_links_loaded = links.is_some();
        let contextual_evidence_loaded = evidence.is_some();
        let mut scripture_links = links.unwrap_or_default();
        // Adapters may not claim a target from another edition or missing verse.
        for target in &mut scripture_links {
            if let Ok((a, b)) = &target.result {
                if a.edition != passage.edition
                    || b.edition != passage.edition
                    || current.lookup(a).is_none()
                    || current.lookup(b).is_none()
                    || a.book != b.book
                    || a.chapter != b.chapter
                    || a.verse > b.verse
                    || u32::from(b.verse) - u32::from(a.verse) >= 512
                    || (a.verse..=b.verse).any(|v| {
                        Passage::new(&a.book, a.chapter, v, &a.edition)
                            .ok()
                            .is_none_or(|p| current.lookup(&p).is_none())
                    })
                {
                    target.result = Err("Target unavailable in selected edition");
                }
            }
        }
        let more_scripture_links = scripture_links.len() > LINK_LIMIT;
        scripture_links.truncate(LINK_LIMIT);
        let mut contextual_evidence = evidence
            .map(|e| e.by_passage(current, passage))
            .unwrap_or_default();
        let more_contextual_evidence = contextual_evidence.len() > EVIDENCE_LIMIT;
        contextual_evidence.truncate(EVIDENCE_LIMIT);
        Ok(Self {
            scripture,
            alternate,
            scripture_links_loaded,
            scripture_links,
            more_scripture_links,
            contextual_evidence_loaded,
            contextual_evidence,
            more_contextual_evidence,
        })
    }
    /// No repository is opened. The caller chooses whether to supply just the matching record.
    pub fn with_local(self, chosen: Option<(&Passage, &'a Entry)>) -> LocalStudyContext<'a> {
        let personal = chosen
            .filter(|(p, _)| *p == &self.scripture.address)
            .map(|(_, entry)| entry);
        LocalStudyContext {
            public: self,
            personal,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn catalog(edition: &str, verse: u16) -> Catalog {
        Catalog::parse(&format!("edition\tbook\tchapter\tverse\ttext\n{edition}\tJoshua\t6\t{verse}\t{edition} fiction\n{edition}\tPsalms\t33\t9\tSynthetic target\n")).unwrap()
    }
    #[test]
    fn composed_and_missing() {
        let asv = catalog("ASV", 1);
        let web = catalog("WEB", 2);
        let p = Passage::new("Joshua", 6, 1, "ASV").unwrap();
        let missing = Passage::new("Joshua", 6, 2, "ASV").unwrap();
        let refs = CrossRefs::from_pairs([(
            "Joshua 6:1".into(),
            vec!["Psalm 33:9".into(), "Psalms 33:12".into()],
        )])
        .unwrap();
        let note = Entry {
            marked: true,
            note: "fixture note".into(),
        };
        let x = PublicStudyContext::query(&asv, Some(&web), Some(&refs), None, &p).unwrap();
        assert!(matches!(&x.alternate,Some(Alternate::Unavailable(p)) if p.edition=="WEB"));
        assert!(x.scripture_links_loaded && !x.contextual_evidence_loaded);
        assert!(x.scripture_links[0].result.is_ok() && x.scripture_links[1].result.is_err());
        assert!(x.with_local(Some((&missing, &note))).personal.is_none());
        let y = PublicStudyContext::query(&asv, None, None, None, &p).unwrap();
        assert!(y.with_local(Some((&p, &note))).personal.unwrap().marked);
        assert!(matches!(
            PublicStudyContext::query(&asv, None, None, None, &missing),
            Err(QueryError::PassageUnavailable)
        ));
    }
}
