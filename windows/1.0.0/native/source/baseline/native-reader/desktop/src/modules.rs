use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Read,
    path::Path,
};

#[derive(Default, Serialize, Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
struct Registry {
    commentary: BTreeMap<String, String>,
    glossary: Option<String>,
}
impl Registry {
    fn read(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
}
type Entries = BTreeMap<String, String>;
fn reference(p: &Passage) -> String {
    format!("{} {}:{}", p.book, p.chapter, p.verse)
}

fn read(path: &str, catalog: &Catalog, comment: bool) -> io::Result<Entries> {
    if !Path::new(path).is_absolute() {
        return Err(io::Error::other("Expected an absolute TSV path"));
    }
    let path = library::absolute(path)?;
    if !fs::metadata(&path)?.is_file() {
        return Err(io::Error::other("Choose a regular TSV file"));
    }
    let mut data = String::new();
    fs::File::open(path)?
        .take(16_777_217)
        .read_to_string(&mut data)?;
    if data.len() > 16_777_216 {
        return Err(io::Error::other("Maximum size is 16 MiB"));
    }
    parse(&data, catalog, comment)
}
fn parse(data: &str, catalog: &Catalog, comment: bool) -> io::Result<Entries> {
    let mut lines = data.trim_start_matches('\u{feff}').lines();
    let header = if comment {
        "edition\treference\tcomment"
    } else {
        "term\tdefinition"
    };
    if lines.next() != Some(header) {
        return Err(io::Error::other(format!(
            "Line 1 needs tab-separated headings {}",
            header.replace('\t', ", ")
        )));
    }
    let edition = &catalog.first().unwrap().address.edition;
    let refs: HashSet<_> = if comment {
        catalog
            .readings()
            .iter()
            .map(|r| reference(&r.address))
            .collect()
    } else {
        HashSet::new()
    };
    let mut entries = Entries::new();
    for (i, line) in lines.enumerate() {
        let fail = |msg: &str| io::Error::other(format!("Line {}: {msg}", i + 2));
        if i >= 100000 {
            return Err(fail("Maximum 100,000 entries"));
        }
        let fields: Vec<_> = line.splitn(4, '\t').collect();
        let (key, text) = match (comment, fields.as_slice()) {
            (true, [id, key, text]) => {
                if *id != edition {
                    return Err(fail("Edition must match the open translation"));
                }
                if !refs.contains(*key) {
                    return Err(fail("Use an exact available verse reference"));
                }
                (key.to_string(), *text)
            }
            (false, [term, text]) => {
                if term.trim().is_empty()
                    || term.trim() != *term
                    || term.len() > 120
                    || term.chars().any(char::is_control)
                {
                    return Err(fail("Use a trimmed term of 1 to 120 bytes"));
                }
                (term.to_lowercase(), *text)
            }
            _ => return Err(fail("Check the number of tab-separated columns")),
        };
        if text.trim().is_empty() || text.len() > 16384 || text.chars().any(char::is_control) {
            return Err(fail("Supply plain text of 1 to 16384 bytes"));
        }
        if entries.insert(key, text.into()).is_some() {
            return Err(fail("Duplicate entry"));
        }
    }
    if entries.is_empty() {
        return Err(io::Error::other("Add entries below the header"));
    }
    Ok(entries)
}

#[derive(Default)]
struct Source {
    path: String,
    entries: Entries,
    error: Option<String>,
}
#[derive(Default)]
pub(super) struct Modules {
    dest: PathBuf,
    registry: Registry,
    blocked: Option<String>,
    sources: [Source; 2],
    expanded: bool,
    browsing: bool,
    filter: String,
    query: String,
}
impl Reader {
    pub(super) fn resource_browser(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.modules.browsing {
            return false;
        }
        if ui.button("Back to Imports").clicked() {
            self.modules.browsing = false;
        }
        ui.heading(format!("Commentary | {}", self.current.edition));
        ui.add(
            egui::TextEdit::singleline(&mut self.modules.filter)
                .hint_text("Find a reference or comment"),
        );
        let needle = self.modules.filter.trim().to_lowercase();
        let mut target = None;
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        egui::ScrollArea::vertical()
            .id_salt("comment-index")
            .show(ui, |ui| {
                let mut found = false;
                for (index, (key, body)) in self.modules.sources[0]
                    .entries
                    .iter()
                    .filter(|(key, body)| {
                        needle.is_empty()
                            || key.to_lowercase().contains(&needle)
                            || body.to_lowercase().contains(&needle)
                    })
                    .take(51)
                    .enumerate()
                {
                    if index == 50 {
                        ui.label("Showing 50 matches. Refine your search to see more.");
                        break;
                    }
                    found = true;
                    if ui.button(format!("Study {key}")).clicked() {
                        target = Some(key.clone());
                    }
                    ui.label(body.chars().take(140).collect::<String>());
                }
                if !found {
                    ui.label("No matching commentary. Try another reference or word.");
                }
            });
        if let Some(key) = target {
            let Some(row) = self
                .catalog
                .readings()
                .iter()
                .find(|r| reference(&r.address) == key)
            else {
                self.error = Some("Verse unavailable in this edition".into());
                return true;
            };
            self.navigate(row.address.clone());
            if self.error.is_none() {
                self.open_resources();
            }
        }
        true
    }

    pub(super) fn open_resources(&mut self) {
        self.library.visible = false;
        self.modules.reset();
        self.modules.expanded = true;
        self.show_study();
    }

    pub(super) fn resource_actions(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if !self.modules.sources[0].entries.is_empty()
                && ui.button("Browse commentary").clicked()
            {
                self.modules.filter.clear();
                self.modules.browsing = true;
            }
            if !self.modules.sources[1].entries.is_empty() && ui.button("Open glossary").clicked() {
                self.open_resources();
            }
        });
    }
}
impl Modules {
    pub(super) fn open(journal: &Path, catalog: &Catalog, id: &str) -> Self {
        let mut name = journal.as_os_str().to_owned();
        name.push(".modules.json");
        let mut m = Self {
            dest: name.into(),
            ..Default::default()
        };
        match Registry::read(&m.dest) {
            Err(e) => {
                m.blocked = Some(format!(
                    "Module registrations unreadable. Changes disabled. {e}"
                ));
                return m;
            }
            Ok(reg) => m.registry = reg,
        }
        for (i, path) in [m.registry.commentary.get(id), m.registry.glossary.as_ref()]
            .into_iter()
            .enumerate()
        {
            if let Some(path) = path {
                m.sources[i].path = path.clone();
                match read(path, catalog, i == 0) {
                    Ok(entries) => m.sources[i].entries = entries,
                    Err(e) => {
                        m.sources[i].error =
                            Some(format!("Unavailable. Check the path and reload. {e}"))
                    }
                }
            }
        }
        m
    }
    fn change(&mut self, i: usize, catalog: &Catalog, id: &str, forget: bool) -> io::Result<()> {
        let mut next = self.registry.clone();
        let mut source = Source::default();
        if forget {
            if i == 0 {
                next.commentary.remove(id);
            } else {
                next.glossary = None;
            }
        } else {
            let path = library::absolute(&self.sources[i].path)?;
            source.entries = read(&path, catalog, i == 0)?;
            source.path = path.clone();
            if i == 0 {
                next.commentary.insert(id.into(), path);
            } else {
                next.glossary = Some(path);
            }
        }
        if self.blocked.is_some() || Registry::read(&self.dest)? != self.registry {
            return Err(io::Error::other(
                "Registrations changed. Reopen the reader.",
            ));
        }
        if next != self.registry {
            library::write_settings(self.dest.clone(), &next)?;
        }
        self.registry = next;
        self.sources[i] = source;
        self.query.clear();
        Ok(())
    }
    pub(super) fn library(&mut self, ui: &mut egui::Ui, catalog: &Catalog, id: &str) {
        ui.heading("Study resources");
        if let Some(err) = &self.blocked {
            ui.label(err);
            return;
        }
        for (i, title) in ["commentary", "glossary"].iter().enumerate() {
            ui.push_id(i, |ui| {
                let active = if i == 0 {
                    self.registry.commentary.get(id)
                } else {
                    self.registry.glossary.as_ref()
                };
                let scope = if i == 0 { id } else { "All editions" };
                if let Some(path) = active {
                    ui.label(format!(
                        "{scope} • {title} • {} entries • {path}",
                        self.sources[i].entries.len()
                    ));
                } else {
                    ui.label(format!("{scope} • No {title} registered"));
                }
                let mut action = None;
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.sources[i].path)
                            .hint_text("Local TSV path")
                            .desired_width(215.),
                    );
                    if ui.button(format!("Load {title}")).clicked() {
                        action = Some(false);
                    }
                    if active.is_some() && ui.button(format!("Forget {title}")).clicked() {
                        action = Some(true);
                    }
                });
                if let Some(remove) = action {
                    if let Err(e) = self.change(i, catalog, id, remove) {
                        self.sources[i].error = Some(format!("Registration unchanged. {e}"));
                    }
                }
                if let Some(e) = &self.sources[i].error {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
            });
        }
    }
    pub(super) fn commentary(&self, p: &Passage) -> &str {
        let source = &self.sources[0];
        source
            .entries
            .get(&reference(p))
            .map(String::as_str)
            .unwrap_or_else(|| {
                source
                    .error
                    .as_deref()
                    .unwrap_or("No entry for this verse. Browse or load commentary in Imports.")
            })
    }
    pub(super) fn reset(&mut self) {
        self.browsing = false;
        self.expanded = false;
        self.query.clear();
    }
    pub(super) fn study(
        &mut self,
        ui: &mut egui::Ui,
        p: &Passage,
        text: &str,
        dirty: bool,
    ) -> bool {
        ui.toggle_value(&mut self.expanded, "Commentary and glossary");
        if !self.expanded {
            return false;
        }
        if dirty {
            ui.label("Draft retained. Close resources to save or discard edits.");
        }
        if let Some(e) = &self.blocked {
            ui.label(e);
            return true;
        }
        egui::ScrollArea::vertical()
            .id_salt("resources")
            .show(ui, |ui| {
                let [comments, terms] = &self.sources;
                ui.heading("Commentary");
                if let Some(e) = &comments.error {
                    ui.label(e);
                }
                if comments.entries.is_empty() {
                    ui.label("Load commentary for this edition in Imports.");
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("comment")
                        .max_height(135.)
                        .show(ui, |ui| {
                            ui.label(
                                comments
                                    .entries
                                    .get(&reference(p))
                                    .map_or("No entry for this verse", String::as_str),
                            );
                        });
                }
                ui.heading("Glossary");
                if let Some(e) = &terms.error {
                    ui.label(e);
                }
                if terms.entries.is_empty() {
                    ui.label("Load a glossary in Imports.");
                    return;
                }
                ui.label("Select a word from this verse or type a term.");
                egui::ScrollArea::vertical()
                    .id_salt("words")
                    .max_height(100.)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for w in text.split_whitespace() {
                                let word = w.trim_matches(|c: char| !c.is_alphanumeric());
                                if !word.is_empty()
                                    && ui.selectable_label(self.query == word, word).clicked()
                                {
                                    self.query = word.into();
                                }
                            }
                        });
                    });
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.query);
                    if ui.button("All terms").clicked() {
                        self.query.clear();
                    }
                });
                let q = self.query.trim().to_lowercase();
                let mut count = 0;
                for (term, definition) in terms
                    .entries
                    .range(q.clone()..)
                    .take_while(|(term, _)| term.starts_with(&q))
                    .take(51)
                {
                    count += 1;
                    if count > 50 {
                        ui.label("First 50 matches. Type more letters to narrow the list.");
                        break;
                    }
                    ui.strong(term);
                    ui.label(definition);
                }
                if count == 0 {
                    ui.label("No matching term. Try a shorter prefix.");
                }
            });
        true
    }
}

#[cfg(test)]
impl Modules {
    pub(super) fn fixture_path(&mut self, i: usize, path: &str) {
        self.sources[i].path = path.into();
    }
    pub(super) fn counts(&self) -> (usize, usize) {
        (self.sources[0].entries.len(), self.sources[1].entries.len())
    }
}
#[test]
fn validation_and_recovery() {
    let c = Catalog::parse(include_str!("../../tests/workshop.tsv")).unwrap();
    let data = include_str!("../../tests/commentary.tsv");
    assert!(parse(&data.replace("Workshop", "Studio"), &c, true).is_err());
    assert!(parse(&data.replace("1:3", "1:2"), &c, true).is_err());
    assert!(parse("term\tdefinition\nKite\tOne\nkite\tTwo", &c, false).is_err());
    assert!(parse("term\tdefinition\nblank\t ", &c, false).is_err());
    let dir = env::temp_dir().join(format!(
        "modules-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let journal = dir.join("reading.state");
    let path = dir.join("comment.tsv");
    fs::write(&path, data).unwrap();
    let mut m = Modules::open(&journal, &c, "Workshop");
    m.fixture_path(0, path.to_str().unwrap());
    m.change(0, &c, "Workshop", false).unwrap();
    let before = fs::read(&m.dest).unwrap();
    fs::write(&path, "invalid").unwrap();
    assert!(m.change(0, &c, "Workshop", false).is_err());
    assert_eq!(m.counts(), (2, 0));
    assert_eq!(before, fs::read(&m.dest).unwrap());
    assert!(Modules::open(&journal, &c, "Workshop").sources[0]
        .error
        .is_some());
    fs::remove_file(&path).unwrap();
    assert!(Modules::open(&journal, &c, "Workshop").sources[0]
        .error
        .is_some());
    fs::write(&path, data).unwrap();
    assert_eq!(Modules::open(&journal, &c, "Workshop").counts(), (2, 0));
    assert_eq!(
        Modules::open(&journal, &Catalog::demo(), "demo").counts(),
        (0, 0)
    );
    fs::remove_file(path).unwrap();
    fs::remove_file(m.dest).unwrap();
    fs::remove_dir(dir).unwrap();
}
