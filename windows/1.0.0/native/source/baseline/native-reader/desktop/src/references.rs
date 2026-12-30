use super::*;
use std::{collections::HashMap, io::Read, path::Path};

fn label(p: &Passage) -> String {
    format!("{} {}:{}", p.book, p.chapter, p.verse)
}

use bibledesk_native_reader::reference::resolve;

use bibledesk_native_reader::cross_references::{CrossRefs, Target};

#[derive(Default)]
pub(super) enum Links {
    #[default]
    Empty,
    Tsv(HashMap<String, Vec<Passage>>),
    Canonical(CrossRefs),
}
impl Links {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::Tsv(m) => m.len(),
            Self::Canonical(m) => m.source_count(),
        }
    }
    pub(super) fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub(super) fn clear(&mut self) {
        *self = Self::Empty;
    }
    pub(super) fn targets(&self, catalog: &Catalog, source: &Passage) -> Vec<Target> {
        match self {
            Self::Empty => Vec::new(),
            Self::Tsv(m) => m
                .get(&label(source))
                .into_iter()
                .flatten()
                .map(|p| Target {
                    label: label(p),
                    result: if catalog.lookup(p).is_some() {
                        Ok((p.clone(), p.clone()))
                    } else {
                        Err("Target unavailable in this edition")
                    },
                })
                .collect(),
            Self::Canonical(m) => m.lookup(catalog, source).unwrap_or_default(),
        }
    }
    fn diagnostics(&self) -> Option<String> {
        match self {
            Self::Canonical(m) => Some(format!(
                "Directional collection: {} sources, {} links; {} invalid sources, {} invalid targets skipped.",
                m.source_count(),
                m.edge_count(),
                m.invalid_sources,
                m.invalid_targets
            )),
            _ => None,
        }
    }
}

pub(super) fn import(file: &str, catalog: &Catalog) -> io::Result<Links> {
    let file = file.trim().trim_matches('"');
    let path = Path::new(file);
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase);
    if file.replace('/', "\\").starts_with("\\\\") || !path.is_file() {
        return Err(io::Error::other(
            "Choose a trusted local TSV or JSON links file",
        ));
    }
    match ext.as_deref() {
        Some("json") => {
            const MAX: u64 = 32 * 1024 * 1024;
            let mut bytes = Vec::new();
            std::fs::File::open(path)?
                .take(MAX + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX {
                return Err(io::Error::other("JSON collection exceeds 32 MiB"));
            }
            let map: std::collections::BTreeMap<String, Vec<String>> =
                serde_json::from_slice(&bytes)?;
            CrossRefs::from_pairs(map)
                .map(Links::Canonical)
                .map_err(io::Error::other)
        }
        Some("tsv") => {
            let mut data = String::new();
            std::fs::File::open(path)?
                .take(4_194_305)
                .read_to_string(&mut data)?;
            if data.len() > 4_194_304 {
                return Err(io::Error::other("Maximum TSV size is 4 MiB"));
            }
            parse(&data, catalog)
        }
        _ => Err(io::Error::other("Choose a local .tsv or .json file")),
    }
}

fn parse(data: &str, catalog: &Catalog) -> io::Result<Links> {
    let mut lines = data.trim_start_matches('\u{feff}').lines();
    if lines.next() != Some("edition\tfrom\tto") {
        return Err(io::Error::other(
            "Expected tab-separated header: edition, from, to",
        ));
    }
    let index: HashMap<_, _> = catalog
        .readings()
        .iter()
        .map(|r| (label(&r.address), &r.address))
        .collect();
    let mut links: HashMap<String, Vec<Passage>> = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for (i, line) in lines.enumerate() {
        let fail = |reason: &str| io::Error::other(format!("Line {}: {reason}", i + 2));
        let fields: Vec<_> = line.splitn(3, '\t').collect();
        let [edition, from, to] = fields.as_slice() else {
            return Err(fail("Expected three columns"));
        };
        if *edition != catalog.first().unwrap().address.edition {
            return Err(fail("Edition must match the reader"));
        }
        if !index.contains_key(*from) {
            return Err(fail("Use an exact available source reference"));
        }
        let target = index
            .get(*to)
            .ok_or_else(|| fail("Use an exact available target reference"))?;
        if from == to {
            return Err(fail("Source and target must differ"));
        }
        if seen.insert((*from, *to)) {
            links
                .entry(from.to_string())
                .or_default()
                .push((*target).clone());
        }
    }
    if links.is_empty() {
        return Err(io::Error::other("Add a link below the header"));
    }
    Ok(Links::Tsv(links))
}

#[derive(Default)]
pub(super) struct References {
    pub(super) path: String,
    pub(super) links: Links,
    pub(super) history: Vec<Passage>,
    expanded: bool,
}

impl Reader {
    pub(super) fn references(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.refs.history.is_empty(), Button::new("Go back"))
                .clicked()
            {
                let p = self.refs.history.last().unwrap().clone();
                self.visit(p, false);
            }
            ui.toggle_value(&mut self.refs.expanded, "Cross-references");
            if self.refs.links.is_empty() {
                ui.weak("Cross-references not installed");
            } else {
                ui.label(format!(
                    "{} links for {}",
                    self.refs.links.targets(&self.catalog, &self.current).len(),
                    label(&self.current)
                ));
            }
        });
        if !self.refs.expanded {
            return;
        }
        if self.refs.links.is_empty() {
            ui.small("Load a trusted local links TSV (edition, from, to) or directional JSON (source reference to target labels).");
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.refs.path)
                    .hint_text("Local links .tsv or .json path")
                    .desired_width(260.),
            );
            if ui.button("Load links").clicked() {
                match import(&self.refs.path, &self.catalog) {
                    Ok(links) => {
                        if let Err(e) = self.library.links(
                            &self.journal,
                            &self.current.edition,
                            &self.refs.path,
                        ) {
                            self.error = Some(e.to_string());
                            return;
                        }
                        self.refs.links = links;
                        self.error = None;
                    }
                    Err(e) => self.error = Some(format!("Links unchanged. {e}")),
                }
            }
        });
        if let Some(info) = self.refs.links.diagnostics() {
            ui.small(info);
        }
        let mut jump = None;
        let targets = self.refs.links.targets(&self.catalog, &self.current);
        if !targets.is_empty() {
            egui::ScrollArea::vertical()
                .id_salt("links")
                .max_height(100.)
                .show(ui, |ui| {
                    for target in targets {
                        match target.result {
                            Ok((p, end)) => {
                                let title = if p == end {
                                    format!("Visit {}", target.label)
                                } else {
                                    format!("Visit {} (range start)", target.label)
                                };
                                if ui.button(title).clicked() {
                                    jump = Some(p);
                                }
                            }
                            Err(error) => {
                                ui.add_enabled(false, Button::new(target.label));
                                ui.small(error);
                            }
                        }
                    }
                });
        }
        if let Some(p) = jump {
            self.navigate(p);
        }
    }
    pub(super) fn lookup_reference(&mut self) {
        self.correction=None;
        self.reference_problem=None;
        match resolve(&self.catalog, &self.query) {
            Ok(p) => {
                self.results = None;
                self.navigate(p);
            }
            Err(msg) => {
                self.results=None;
                self.reference_problem=Some(msg.into());
                self.error=self.reference_problem.clone();
                self.correction=browse::suggest(&self.catalog,&self.query);
            }
        }
    }
}

#[test]
fn references_and_links() {
    let c = workspace::edition("WEB").unwrap();
    for (input, expected) in [
        ("Jn. 3:16", "John 3:16"),
        ("1 Cor 13:4", "1 Corinthians 13:4"),
        ("Gen1:1", "Genesis 1:1"),
        ("Ps 23:1", "Psalms 23:1"),
    ] {
        assert_eq!(label(&resolve(&c, input).unwrap()), expected);
    }
    assert!(resolve(&c, "Jo 1:1").unwrap_err().contains("Ambiguous"));
    assert!(resolve(&c, "Acts 8:37").is_err());
    let data = include_str!("../../tests/links.tsv");
    assert!(parse(data, &c).is_err());
    let demo = Catalog::parse(include_str!("../../tests/workshop.tsv")).unwrap();
    assert!(parse(&data.replace("2:5", "2:6"), &demo).is_err());
}

#[test]
fn local_canonical_collection_and_link_click() {
    let asset = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src/data/lexicon/cross_references.json"
    );
    for id in ["ASV", "WEB"] {
        let c = workspace::edition(id).unwrap();
        let links = import(asset, &c).unwrap();
        assert_eq!(links.len(), 29336);
        let Links::Canonical(index) = &links else {
            panic!("Expected canonical JSON collection")
        };
        assert_eq!(index.edge_count(), 313258);
        let source = Passage::new("Genesis", 1, 1, id).unwrap();
        let hits = links.targets(&c, &source);
        assert_eq!(hits[0].label, "Proverbs 8:22");
        let (first, _) = hits[0].result.as_ref().unwrap();
        assert_eq!(first.edition, id);
        assert_eq!(first.book, "Proverbs");
        assert!(
            hits.iter()
                .any(|t| t.result.as_ref().is_ok_and(|(a, _)| a.book == "Psalms"
                    && a.chapter == 33
                    && a.verse == 9
                    && a.edition == id))
        );
    }
    let root = env::temp_dir().join(format!(
        "bd-cross-ref-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let journal = root.join("fixture.state");
    let mut reader = Reader::load(journal.clone(), "ASV".into()).unwrap();
    let click = super::test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    click(&mut reader, "Cross-references");
    reader.refs.path = asset.into();
    click(&mut reader, "Load links");
    assert_eq!(reader.refs.links.len(), 29336);
    click(&mut reader, "Visit Proverbs 8:22");
    assert_eq!(
        reader.current,
        Passage::new("Proverbs", 8, 22, "ASV").unwrap()
    );
    click(&mut reader, "Go back");
    assert_eq!(
        reader.current,
        Passage::new("Genesis", 1, 1, "ASV").unwrap()
    );
    drop(reader);
    let reopened = Reader::load(journal, "ASV".into()).unwrap();
    assert_eq!(reopened.refs.links.len(), 29336);
}
