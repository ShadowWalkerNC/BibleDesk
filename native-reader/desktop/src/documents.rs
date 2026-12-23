use super::*;
use bibledesk_native_reader::document_store::{Document, DocumentRepository, SECTIONS, TYPES};
use bibledesk_native_reader::documents::quote;
#[cfg(test)]
use std::fs;
use std::path::Path;

#[derive(Default)]
pub(super) struct Editor {
    pub visible: bool,
    path: PathBuf,
    repository: Option<DocumentRepository>,
    blocked: bool,
    draft: Option<Document>,
    search: String,
    end: String,
    anchor: Option<Passage>,
    section: usize,
    notice: String,
    exported: Option<PathBuf>,
}
impl Editor {
    pub fn open(&mut self, journal: &Path) {
        self.path = journal.with_extension("state.documents.json");
        self.visible = true;
        self.blocked = false;
        self.notice.clear();
        match DocumentRepository::open(journal) {
            Ok(repo) => self.repository = Some(repo),
            Err(e) => {
                self.repository = None;
                self.blocked = true;
                self.notice = format!("Cannot read documents. {e}");
            }
        }
    }
    pub fn dirty(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| self.items().iter().find(|x| x.id == d.id) != Some(d))
    }
    fn items(&self) -> &[Document] {
        self.repository
            .as_ref()
            .map_or(&[], DocumentRepository::documents)
    }
    fn save(&mut self) -> io::Result<()> {
        let d = self
            .draft
            .clone()
            .ok_or_else(|| io::Error::other("No document draft"))?;
        self.draft = Some(
            self.repository
                .as_mut()
                .ok_or_else(|| io::Error::other("Documents unavailable. Reopen."))?
                .save(d)?,
        );
        Ok(())
    }
    pub(super) fn context_button(&self) -> &'static str {
        if self.draft.is_some() {
            "Add selected verse to current document draft"
        } else {
            "Start study guide with selected verse"
        }
    }
    pub(super) fn insert_from_context(
        &mut self,
        journal: &Path,
        catalog: &Catalog,
        p: &Passage,
    ) -> io::Result<()> {
        let text = quote(catalog, p, p.verse).map_err(io::Error::other)?;
        if self.repository.is_none() {
            self.open(journal);
        }
        if self.blocked || self.repository.is_none() {
            return Err(io::Error::other(
                "Document collection unavailable. No draft changed.",
            ));
        }
        let draft = self.draft.get_or_insert_with(|| Document {
            kind: 1,
            title: format!("Study of {} {}:{}", p.book, p.chapter, p.verse),
            ..Default::default()
        });
        // An existing draft is retained; only the explicitly requested scripture is added.
        if !draft.scripture.contains(&text) {
            draft.scripture.push(text);
        }
        self.visible = true;
        self.section = 0;
        self.notice = "Selected exact verse added. Review and save your draft.".into();
        Ok(())
    }
    pub fn panel(&mut self, ui: &mut egui::Ui, p: &Passage, c: &Catalog, font: egui::FontId) {
        if self.draft.is_none() {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Close documents").clicked() {
                    self.visible = false;
                }
                if !self.blocked && ui.button("New document").clicked() {
                    self.section = 0;
                    self.draft = Some(Document::default());
                    self.notice.clear();
                    self.end.clear();
                }
            });
            ui.label(RichText::new("PRIVATE STUDY").size(12.).strong().color(ui.visuals().hyperlink_color));
            ui.label(RichText::new("Study documents").size(28.).strong());
            ui.label("Prepare and save sermons, devotionals and study notes on this device.");
            if !self.notice.is_empty(){ui.label(&self.notice);}
            if self.blocked {
                return;
            }
            ui.separator();
            ui.label(RichText::new("Find a document").size(15.).strong());
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search title, type, text or citation"),
            );
            let q = self.search.trim().to_lowercase();
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut found = false;
                for d in self
                    .items()
                    .iter()
                    .rev()
                    .filter(|d| q.is_empty() || d.text().to_lowercase().contains(&q))
                {
                    found = true;
                    if ui
                        .button(format!("{} | {} #{}", d.title, TYPES[d.kind], d.id))
                        .clicked()
                    {
                        let draft = d.clone();
                        self.draft = Some(draft);
                        self.section = 0;
                        self.notice.clear();
                        self.end.clear();
                        break;
                    }
                }
                if !found {
                    ui.weak("No matching documents.");
                }
            });
            return;
        }
        if ui.input(|i| i.viewport().close_requested()) && self.dirty() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.notice = "Save or discard this draft before closing.".into();
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Save document").clicked() {
                self.notice = match self.save() {
                    Ok(()) => "Saved locally".into(),
                    Err(e) => e.to_string(),
                };
            }
            if ui.button("Export text").clicked() {
                match self.draft.as_ref().unwrap().export(&self.path) {
                    Ok(dest) => {
                        self.notice = format!("Exported {}", dest.display());
                        self.exported = Some(dest);
                    }
                    Err(e) => self.notice = e.to_string(),
                }
            }
            ui.label(if self.dirty(){"Unsaved"}else{"Saved locally"});
        });
        if ui
            .button(if self.dirty() {
                "Discard edits and list"
            } else {
                "Document list"
            })
            .clicked()
        {
            self.draft = None;
            self.notice.clear();
            return;
        }
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        if self.anchor.as_ref() != Some(p) {
            self.anchor = Some(p.clone());
            self.end.clear();
        }
        let d = self.draft.as_mut().unwrap();
        egui::ScrollArea::vertical()
            .id_salt(("editor", d.id))
            .show(ui, |ui| {
                ui.label(RichText::new("Document title").size(20.).strong());
                ui.add(
                    egui::TextEdit::singleline(&mut d.title)
                        .hint_text("Document title")
                        .char_limit(160)
                        .desired_width(ui.available_width()),
                );
                ui.horizontal_wrapped(|ui| {
                    for (i, kind) in TYPES.iter().enumerate() {
                        ui.selectable_value(&mut d.kind, i, *kind);
                    }
                });
                ui.separator();
                ui.label(RichText::new("Scripture").size(18.).strong());
                ui.label(format!(
                    "{} {}:{} ({})",
                    p.book, p.chapter, p.verse, p.edition
                ));
                if matches!(p.edition.as_str(), "ASV" | "WEB") {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Through verse");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.end)
                                .hint_text(p.verse.to_string())
                                .desired_width(45.)
                                .char_limit(5),
                        );
                        if ui.button("Insert passage").clicked() {
                            let last = if self.end.trim().is_empty() {
                                Ok(p.verse)
                            } else {
                                self.end
                                    .trim()
                                    .parse()
                                    .map_err(|_| "Enter a verse number.".to_owned())
                            };
                            match last.and_then(|v| quote(c, p, v)) {
                                Ok(text) => {
                                    d.scripture.push(text);
                                    self.notice = "Added to Scripture".into();
                                }
                                Err(e) => self.notice = e,
                            }
                        }
                    });
                } else {
                    ui.small("Open ASV or WEB to insert public-domain Scripture.");
                }
                if !d.scripture.is_empty() {
                    ui.collapsing(format!("Scripture ({})", d.scripture.len()), |ui| {
                        let mut remove = None;
                        for (i, q) in d.scripture.iter().enumerate() {
                            ui.label(q);
                            if ui
                                .small_button(format!("Remove quotation {}", i + 1))
                                .clicked()
                            {
                                remove = Some(i);
                            }
                        }
                        if let Some(i) = remove {
                            d.scripture.remove(i);
                        }
                    });
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    for (i, name) in SECTIONS.iter().enumerate() {
                        ui.selectable_value(&mut self.section, i, *name);
                    }
                });
                ui.add(
                    egui::TextEdit::multiline(&mut d.sections[self.section])
                        .id_salt(("body", d.id, self.section))
                        .font(font)
                        .desired_width(ui.available_width())
                        .desired_rows(14),
                );
            });
    }
}
impl Reader {
    pub(super) fn documents_panel(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.documents.visible {
            return false;
        }
        let width = ui.available_width();
        egui::Panel::right("documents")
            .resizable(true)
            .default_size(410.)
            .size_range(245. ..=(width * 0.56).max(245.))
            .show(ui, |ui| {
                self.documents.panel(
                    ui,
                    &self.current,
                    &self.catalog,
                    self.preferences.active.note_font(),
                );
            });
        if let Some(msg) = &self.error {
            ui.label(msg);
        }
        self.chapter_view(ui);
        true
    }
}
#[test]
fn document_workflow() {
    let click = test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    let folder = env::temp_dir().join(format!(
        "bd-writing-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&folder).unwrap();
    let journal = folder.join("reading.state");
    let mut r = Reader::startup(journal.clone()).unwrap();
    click(&mut r, "Documents");
    click(&mut r, "New document");
    r.documents.draft.as_mut().unwrap().title = "Workshop".into();
    r.documents.draft.as_mut().unwrap().sections[0] = "Synthetic outline".into();
    click(&mut r, "Study guide");
    r.documents.end = "2".into();
    click(&mut r, "Insert passage");
    click(&mut r, "Save document");
    assert!(!r.documents.dirty(), "{}", r.documents.notice);
    click(&mut r, "Document list");
    click(&mut r, "New document");
    r.documents.draft.as_mut().unwrap().title = "Second".into();
    click(&mut r, "Save document");
    drop(r);
    let mut r = Reader::startup(journal.clone()).unwrap();
    click(&mut r, "Documents");
    assert_eq!(r.documents.items().len(), 2);
    r.documents.search = "genesis 1:1-2".into();
    click(&mut r, "Workshop | Study guide");
    r.documents.draft.as_mut().unwrap().title = "Edited workshop".into();
    click(&mut r, "Save document");
    click(&mut r, "Export text");
    let path = r.documents.exported.as_ref().unwrap();
    let text = fs::read_to_string(path).unwrap();
    assert!(text.contains("Edited workshop\nStudy guide") && text.contains("Synthetic outline"));
    assert!(text.contains("Genesis 1:1-2 (ASV, American Standard Version)"));
    for n in 1..=2 {
        let addr = Passage::new("Genesis", 1, n, "ASV").unwrap();
        assert!(text.contains(&format!("[{n}] {}", r.catalog.lookup(&addr).unwrap().text)));
    }
    assert!(quote(&r.catalog, &Passage::new("Acts", 8, 36, "ASV").unwrap(), 38).is_err());
    assert_eq!(
        DocumentRepository::open(&journal).unwrap().documents()[0].title,
        "Edited workshop"
    );
    for ext in [
        "state.study",
        "state.annotations.json",
        "state.highlights.json",
    ] {
        assert!(!journal.with_extension(ext).exists());
    }
    eprintln!(
        "Two documents reopened, both verses matched, missing Acts 8:37 rejected, text export {} bytes at {}",
        text.len(),
        path.display()
    );
}

#[test]
fn context_keeps_existing_draft() {
    let dir = std::env::temp_dir().join(format!(
        "bd-docdraft-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let mut r = Reader::load(dir.join("fixture.state"), "ASV".into()).unwrap();
    r.documents.open(&r.journal);
    r.documents.draft = Some(Document {
        kind: 2,
        title: "Existing draft".into(),
        sections: ["Own outline".into(), String::new(), String::new()],
        ..Default::default()
    });
    let p = Passage::new("Genesis", 1, 1, "ASV").unwrap();
    r.documents
        .insert_from_context(&r.journal, &r.catalog, &p)
        .unwrap();
    r.documents
        .insert_from_context(&r.journal, &r.catalog, &p)
        .unwrap();
    let d = r.documents.draft.as_ref().unwrap();
    assert_eq!(d.title, "Existing draft");
    assert_eq!(d.kind, 2);
    assert_eq!(d.sections[0], "Own outline");
    assert_eq!(d.scripture.len(), 1);
    assert!(r.documents.dirty());
    assert!(!r.journal.with_extension("state.documents.json").exists());
}
