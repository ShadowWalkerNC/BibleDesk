mod annotations;
use super::*;
use serde::{Deserialize, Serialize};
use std::{fs::OpenOptions, io::Write, path::Path};

use bibledesk_native_reader::study::{Entry, StudyRepository};
#[cfg(test)] use bibledesk_native_reader::study::study_path as path;

#[derive(Default)]
pub(super) struct Study {
    pub(super) palette: annotations::Palette,
    marks: Marks,
    notice: Option<String>,
    pub(super) exported: Option<PathBuf>,
    repository: Option<StudyRepository>,
    draft: String,
    restored: Option<(Passage, String)>,
    search: String,
    bookmarks_only: bool,
    pub(super) visible: bool,
    unavailable: Option<String>,
}

fn draft_path(journal: &Path) -> PathBuf {
    journal.with_extension("state.draft.json")
}

#[derive(Serialize, Deserialize)]
struct DraftFile {
    edition: String,
    book: String,
    chapter: u16,
    verse: u16,
    text: String,
}

fn read_draft(journal: &Path) -> Option<(Passage, String)> {
    let bytes = std::fs::read(draft_path(journal)).ok()?;
    let file: DraftFile = serde_json::from_slice(&bytes).ok()?;
    if file.text.len() > 8000 {
        return None;
    }
    let p = Passage::new(&file.book, file.chapter, file.verse, &file.edition).ok()?;
    Some((p, file.text))
}

impl Study {
    pub(super) fn open(journal: &Path, current: &Passage) -> Self {
        match Self::read(journal) {
            Ok(mut study) => {
                study.palette = annotations::Palette::open(journal);
                match read_marks(journal) {
                    Ok(m) => study.marks = m,
                    Err(e) => study.notice = Some(format!("Cannot read highlights. {e}")),
                }
                study.draft = study.entry(current).note;
                study.restored = read_draft(journal);
                if let Some((p, text)) = study.restored.clone() {
                    if &p == current {
                        if text == study.draft {
                            study.restored = None;
                            let _ = std::fs::remove_file(draft_path(journal));
                        } else {
                            study.draft = text;
                        }
                    }
                }
                study
            }
            Err(e) => Self {
                unavailable: Some(format!(
                    "Study file unavailable. {e} Back up and inspect the .study file before reopening."
                )),
                ..Default::default()
            },
        }
    }

    fn read(journal: &Path) -> io::Result<Self> {
        Ok(Self {
            repository: Some(StudyRepository::open(journal)?),
            ..Default::default()
        })
    }
    fn entries(&self) -> &[(Passage, Entry)] {
        self.repository
            .as_ref()
            .map(StudyRepository::entries)
            .unwrap_or(&[])
    }
    pub(super) fn annotated(&self, p: &Passage) -> bool {
        self.tagged(p)
            || self
                .entries()
                .iter()
                .any(|(a, e)| a == p && (e.marked || !e.note.is_empty()))
    }
    pub(super) fn saved_context_entry(&self, p:&Passage)->Result<Option<(&Passage,&Entry)>,()>{
        let repo=self.repository.as_ref().ok_or(())?;
        Ok(repo.entries().iter().find(|(a,_)|a==p).map(|(a,e)|(a,e)))
    }
    pub(super) fn margin(&self, p: &Passage) -> String {
        self.entry(p).note
    }
    pub(super) fn nav_dirty(&self,p:&Passage)->bool {self.visible && self.draft!=self.entry(p).note}
    fn entry(&self, p: &Passage) -> Entry {
        self.repository
            .as_ref()
            .map(|r| r.entry(p))
            .unwrap_or_default()
    }
    fn save(&mut self, journal: &Path, catalog: &Catalog, p: &Passage, e: Entry) -> io::Result<()> {
        if self.unavailable.is_some() || catalog.lookup(p).is_none() {
            return Err(io::Error::other("Study file or verse unavailable"));
        }
        let repo = self
            .repository
            .as_mut()
            .filter(|r| r.belongs_to(journal))
            .ok_or_else(|| io::Error::other("Study file unavailable"))?;
        repo.save(p, e)
    }
}

impl Reader {
    pub(super) fn show_study(&mut self) {
        self.study.visible = true;
        self.study.draft = self.study.entry(&self.current).note;
        if let Some((p, text)) = self.study.restored.clone() {
            if p == self.current && text != self.study.draft {
                self.study.draft = text;
            }
        }
    }
    fn autosave_draft(study: &mut Study, journal: &Path, current: &Passage) {
        let entry = study.entry(current);
        let want = (study.draft != entry.note).then(|| (current.clone(), study.draft.clone()));
        if want == study.restored {
            return;
        }
        if let Some((p, text)) = &want {
            let file = DraftFile {
                edition: p.edition.clone(),
                book: p.book.clone(),
                chapter: p.chapter,
                verse: p.verse,
                text: text.clone(),
            };
            match library::write_settings(draft_path(journal), &file) {
                Ok(()) => study.restored = want,
                Err(e) => {
                    study.notice = Some(format!("Draft kept in memory only. Autosave failed. {e}"))
                }
            }
        } else {
            match std::fs::remove_file(draft_path(journal)) {
                Ok(()) => study.restored = None,
                Err(e) if e.kind() == io::ErrorKind::NotFound => study.restored = None,
                Err(e) => {
                    study.notice = Some(format!("Note saved. Stale draft cleanup failed. {e}"))
                }
            }
        }
    }
    pub(super) fn study_panel(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.study.visible {
            return false;
        }
        let compact = ui.available_rect_before_wrap().intersect(ui.clip_rect()).height() < 680.;
        if compact {
            ui.spacing_mut().item_spacing.y = 4.;
            ui.spacing_mut().button_padding.y = 4.;
            ui.spacing_mut().interact_size.y = 24.;
        }
        let p = &self.current;
        let entry = self.study.entry(p);
        let dirty = self.study.draft != entry.note;
        if ui
            .add_enabled(!dirty, Button::new("Back to reader"))
            .clicked()
        {
            self.study.visible = false;
        }
        if !compact {
            ui.label(RichText::new("PRIVATE NOTEBOOK").size(12.).strong().color(ui.visuals().hyperlink_color));
        }
        ui.label(RichText::new(format!("{} {}:{}",p.book,p.chapter,p.verse)).size(if compact { 23. } else { 29. }).strong());
        ui.label(RichText::new(format!("Reading {} · Notes, bookmarks and study context",p.edition)).size(15.));
        ui.separator();
        if self
            .modules
            .study(ui, p, &self.catalog.lookup(p).unwrap().text, dirty)
        {
            return true;
        }
        if let Some(msg) = &self.study.unavailable {
            ui.label(msg);
            return true;
        }
        egui::ScrollArea::vertical()
            .id_salt("context")
            .max_height(if compact { 45. } else { 70. })
            .show(ui, |ui| {
                egui::Frame::new().fill(egui::Color32::from_rgb(250,247,237)).inner_margin(12.).show(ui,|ui| {
                    ui.label(RichText::new(&self.catalog.lookup(p).unwrap().text).size(18.).color(egui::Color32::from_rgb(49,44,38)));
                });
            });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!dirty, Button::new("Colors and tags"))
                .clicked()
            {
                self.study.begin_tags(p);
            }
            let label = if self.study.highlighted(p) {
                "Remove highlight"
            } else {
                "Highlight verse"
            };
            if ui.button(label).clicked() {
                self.study.notice = self
                    .study
                    .toggle_mark(&self.journal, p, self.preferences.active.color)
                    .err()
                    .map(|e| e.to_string());
            }
            if ui
                .add_enabled(!dirty, Button::new("Export all saved notes"))
                .clicked()
            {
                match self.study.export(&self.journal) {
                    Ok(path) => {
                        self.study.notice =
                            Some(format!("Private plain text saved to {}", path.display()));
                        self.study.exported = Some(path);
                    }
                    Err(e) => self.study.notice = Some(e.to_string()),
                }
            }
        });
        if let Some(msg) = &self.study.notice {
            ui.label(msg);
        }
        if !compact {
            ui.weak("Bookmarks and personal notes are saved separately from highlights and tags.");
        }
        let toggle = ui
            .button(if entry.marked {
                "Remove bookmark"
            } else {
                "Add bookmark"
            })
            .clicked();
        egui::ScrollArea::vertical()
            .id_salt("draft")
            .max_height(if compact { 65. } else { 110. })
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.study.draft)
                        .font(self.preferences.active.note_font())
                        .desired_width(f32::INFINITY)
                        .desired_rows(if compact { 2 } else { 4 })
                        .hint_text("Personal note")
                        .char_limit(8000),
                );
            });
        let dirty = self.study.draft != entry.note;
        Self::autosave_draft(&mut self.study, &self.journal, p);
        let mut save = false;
        ui.horizontal(|ui| {
            save = ui.add_enabled(dirty, Button::new("Save note")).clicked();
            if ui
                .add_enabled(dirty, Button::new("Discard edits"))
                .clicked()
            {
                self.study.draft = entry.note.clone();
            }
            if dirty {
                ui.label("Unsaved changes");
            }
        });
        if save || toggle {
            let change = Entry {
                marked: entry.marked ^ toggle,
                note: if save {
                    self.study.draft.clone()
                } else {
                    entry.note
                },
            };
            match self.study.save(&self.journal, &self.catalog, p, change) {
                Ok(()) => {
                    self.error = None;
                    if toggle {
                        let marked = self.study.entry(p).marked;
                        if marked {
                            self.study.search.clear();
                            self.study.bookmarks_only = false;
                        }
                        self.study.notice = Some(if marked { "Bookmark added to Saved passages." } else { "Bookmark removed." }.into());
                    } else {
                        self.study.search.clear();
                        self.study.bookmarks_only = false;
                        self.study.notice = Some("Note saved to Saved passages.".into());
                    }
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        if let Some(msg) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, msg);
        }
        ui.separator();
        ui.label("Saved passages • Open the matching edition to visit unavailable entries.");
        if self.study.entries().is_empty() {
            ui.weak("No bookmarks or notes yet.");
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.study.search)
                    .hint_text("Find note, reference or edition")
                    .desired_width(230.)
                    .char_limit(160),
            );
            ui.checkbox(&mut self.study.bookmarks_only, "Bookmarks only");
            if ui.button("Reset filters").clicked() {
                self.study.search.clear();
                self.study.bookmarks_only = false;
            }
        });
        let query = self.study.search.trim().to_lowercase();
        let mut found = false;
        let mut visit = None;
        egui::ScrollArea::vertical()
            .id_salt("saved")
            .show(ui, |ui| {
                for (a, e) in self.study.entries().iter().rev() {
                    if self.study.bookmarks_only && !e.marked {
                        continue;
                    }
                    if !query.is_empty()
                        && !format!("{} {}:{} ({})", a.book, a.chapter, a.verse, a.edition)
                            .to_lowercase()
                            .contains(&query)
                        && !e.note.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    found = true;
                    let available = self.catalog.lookup(a).is_some();
                    let kind = if e.marked { "Bookmark" } else { "Note" };
                    let label = format!(
                        "{kind} | {} {}:{} ({}){}",
                        a.book,
                        a.chapter,
                        a.verse,
                        a.edition,
                        if available { "" } else { " — unavailable" }
                    );
                    if ui
                        .add_enabled(available && !dirty, Button::new(label))
                        .clicked()
                    {
                        visit = Some(a.clone());
                    }
                    if !e.note.is_empty() {
                        ui.label(e.note.chars().take(90).collect::<String>());
                    }
                }
            });
        if !found && !self.study.entries().is_empty() {
            ui.label("No matching saved passages.");
        }
        if let Some(a) = visit {
            self.navigate(a);
            if self.error.is_none() {
                self.study.visible = false;
            }
        }
        true
    }
}
#[test]
fn editions_and_missing_verses() {
    use std::fs;
    let dir = env::temp_dir().join(format!(
        "study-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let journal = dir.join("test.state");
    let source = dir.join("fixture.tsv");
    let load = |edition: &str, verse: u16| {
        fs::write(
            &source,
            format!("edition\tbook\tchapter\tverse\ttext\n{edition}\tBook\t1\t{verse}\tExample\n"),
        )
        .unwrap();
        Reader::load(journal.clone(), source.to_string_lossy().into()).unwrap()
    };
    let mut a = load("A", 1);
    let original = a.current.clone();
    let note = Entry {
        marked: true,
        note: "Line one\n%0A\tCafé".into(),
    };
    a.study
        .save(&journal, &a.catalog, &original, note.clone())
        .unwrap();
    drop(a);
    let mut b = load("B", 1);
    assert_eq!(b.study.entry(&b.current), Entry::default());
    b.study
        .save(
            &journal,
            &b.catalog,
            &b.current,
            Entry {
                marked: false,
                note: "Second".into(),
            },
        )
        .unwrap();
    let mut missing = load("A", 2);
    let before = fs::read(path(&journal)).unwrap();
    missing.navigate(original.clone());
    assert_eq!(missing.current.verse, 2);
    assert!(
        missing
            .study
            .save(&journal, &missing.catalog, &original, Entry::default())
            .is_err()
    );
    assert_eq!(before, fs::read(path(&journal)).unwrap());
    assert_eq!(load("A", 1).study.entry(&original), note);
    assert_eq!(load("B", 1).study.entry(&b.current).note, "Second");
    let mut damaged = before;
    damaged.extend_from_slice(b"partial");
    fs::write(path(&journal), &damaged).unwrap();
    let mut blocked = load("A", 1);
    assert!(blocked.study.unavailable.is_some());
    assert!(
        blocked
            .study
            .save(&journal, &blocked.catalog, &original, Entry::default())
            .is_err()
    );
    assert_eq!(damaged, fs::read(path(&journal)).unwrap());
    for file in [path(&journal), journal, source] {
        fs::remove_file(file).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn note_draft_autosaves_and_restores() {
    let dir = env::temp_dir().join(format!(
        "bd-draft-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let journal = dir.join("reading.state");
    let ctx = egui::Context::default();
    let mut reader = Reader::open(journal.clone()).unwrap();
    let origin = reader.current.clone();
    reader.show_study();
    reader.set_draft("Autosaved half-written note");
    ctx.run_ui(Default::default(), |ui| reader.render(ui))
        .drop_without_applying_deltas();
    let draft = draft_path(&journal);
    assert!(draft.exists(), "edited draft should autosave to disk");
    drop(reader);
    let mut reader = Reader::open(journal.clone()).unwrap();
    assert_eq!(reader.current, origin);
    assert_eq!(reader.study.draft, "Autosaved half-written note");
    reader.show_study();
    assert_eq!(reader.study.draft, "Autosaved half-written note");
    let click = test_clicks(ctx, std::cell::Cell::new(true));
    click(&mut reader, "Save note");
    assert_eq!(reader.saved_note(), "Autosaved half-written note");
    click(&mut reader, "Back to reader");
    assert!(
        !draft.exists(),
        "saved draft should clear the autosave file"
    );
    click(&mut reader, "Bookmarks and notes");
    reader.set_draft("Second half-written note");
    click(&mut reader, "Reset filters");
    assert!(draft.exists(), "second draft should autosave to disk");
    click(&mut reader, "Discard edits");
    click(&mut reader, "Back to reader");
    assert!(
        !draft.exists(),
        "discarded draft should clear the autosave file"
    );
    assert_eq!(reader.study.draft, "Autosaved half-written note");
}

#[cfg(test)]
impl Reader {
    pub(super) fn set_draft(&mut self, text: &str) {
        self.study.draft = text.into();
    }
    pub(super) fn saved_note(&self) -> String {
        self.study.entry(&self.current).note
    }
}
type Marks = std::collections::BTreeSet<(String, String, u16, u16)>;
fn key(p: &Passage) -> (String, String, u16, u16) {
    (p.edition.clone(), p.book.clone(), p.chapter, p.verse)
}
fn mark_path(journal: &Path) -> PathBuf {
    let mut name = journal.as_os_str().to_owned();
    name.push(".highlights.json");
    name.into()
}
fn read_marks(journal: &Path) -> io::Result<Marks> {
    match std::fs::read(mark_path(journal)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Marks::new()),
        Err(e) => Err(e),
    }
}
impl Study {
    pub(super) fn highlighted(&self, p: &Passage) -> bool {
        self.color(p).is_some()
    }
    fn toggle_mark(&mut self, journal: &Path, p: &Passage, default_color: usize) -> io::Result<()> {
        let active = self.highlighted(p);
        if self.palette.custom(&key(p)) || (!active && default_color != 0) {
            return self
                .palette
                .set_color(journal, key(p), (!active).then_some(default_color));
        }
        if read_marks(journal)? != self.marks {
            return Err(io::Error::other("Highlights changed. Reopen the reader."));
        }
        let mut next = self.marks.clone();
        if !next.remove(&key(p)) {
            next.insert(key(p));
        }
        library::write_settings(mark_path(journal), &next)?;
        self.marks = next;
        Ok(())
    }
    fn export(&self, journal: &Path) -> io::Result<PathBuf> {
        let mut data = String::new();
        for (p, e) in self.entries() {
            if !e.note.trim().is_empty() {
                data.push_str(&format!(
                    "{} {}:{} ({})\n{}\n\n",
                    p.book, p.chapter, p.verse, p.edition, e.note
                ));
            }
        }
        if data.is_empty() {
            return Err(io::Error::other("No saved notes to export"));
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let dest = journal.with_file_name(format!("BibleDesk-notes-{stamp}.txt"));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&dest)?;
        file.write_all(data.as_bytes())?;
        file.sync_all()?;
        Ok(dest)
    }
}
