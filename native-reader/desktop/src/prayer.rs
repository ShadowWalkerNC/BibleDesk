use super::*;
#[cfg(test)]
use bibledesk_native_reader::prayer_store::stamp;
use bibledesk_native_reader::prayer_store::{
    CATEGORIES, PrayerRepository, Request, linked_passage, status,
};
#[cfg(test)]
use std::fs;
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub(super) struct Atlas {
    visible: bool,
    blocked: bool,
    repository: Option<PrayerRepository>,
    jump: Option<Passage>,

    filter: Option<usize>,
    answered: Option<bool>,
    query: String,
    draft: Option<Request>,
    editing: Option<usize>,
    entry: String,
    notice: String,
}
impl Atlas {
    pub fn open(&mut self, journal: &Path) {
        *self = Self {
            visible: true,

            ..Default::default()
        };
        match PrayerRepository::open(journal) {
            Ok(repository) => self.repository = Some(repository),
            Err(e) => {
                self.blocked = true;
                self.notice = format!("Cannot open private requests. {e}");
            }
        }
    }
    fn dirty(&self) -> bool {
        self.draft.is_some()
            && (!self.entry.trim().is_empty()
                || self.editing.and_then(|i| self.requests().get(i)) != self.draft.as_ref())
    }
    fn requests(&self) -> &[Request] {
        self.repository
            .as_ref()
            .map_or(&[], PrayerRepository::requests)
    }
    fn save(&mut self) -> io::Result<()> {
        let item = self
            .draft
            .clone()
            .ok_or_else(|| io::Error::other("No request draft"))?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        self.repository
            .as_mut()
            .ok_or_else(|| io::Error::other("Prayer Atlas unavailable. Reopen."))?
            .save(self.editing, item, &self.entry, now)?;
        self.draft = None;
        self.entry.clear();
        self.editing = None;
        self.answered = None;
        self.filter = None;
        self.query.clear();
        Ok(())
    }
    fn results(&self) -> Vec<usize> {
        self.repository.as_ref().map_or_else(Vec::new, |repo| {
            repo.results(self.filter, self.answered, &self.query)
        })
    }
    fn list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Return to reading").clicked() {
                *self = Self::default();
                return;
            }
            if !self.blocked && ui.button("New request").clicked() {
                self.draft = Some(Request::default());
                self.editing = None;
                self.notice.clear();
            }
        });
        if self.blocked {
            return;
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("Search requests, regions, journal or verse")
                .desired_width(350.),
        );
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.answered, None, "All statuses");
            ui.selectable_value(&mut self.answered, Some(false), "Active");
            ui.selectable_value(&mut self.answered, Some(true), "Answered");
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.filter, None, "All categories");
            for (i, c) in CATEGORIES.iter().enumerate() {
                ui.selectable_value(&mut self.filter, Some(i), *c);
            }
        });
        let hits = self.results();
        if hits.is_empty() {
            ui.label("No matching requests.");
        }
        egui::ScrollArea::vertical()
            .id_salt("private-list")
            .show(ui, |ui| {
                let mut region = None;
                for i in hits {
                    let r = &self.requests()[i];
                    let group = r.region.to_lowercase();
                    if region.as_ref() != Some(&group) {
                        ui.heading(if group.is_empty() {
                            "No region"
                        } else {
                            &r.region
                        });
                        region = Some(group);
                    }
                    if ui
                        .button(format!(
                            "{} | {} | {}",
                            r.name,
                            CATEGORIES[r.category],
                            status(r.answered)
                        ))
                        .clicked()
                    {
                        let draft = r.clone();
                        self.editing = Some(i);
                        self.draft = Some(draft);
                        self.notice.clear();
                        break;
                    }
                    ui.small(&r.history.last().unwrap().date);
                }
            });
    }
    pub fn take_jump(&mut self) -> Option<Passage> {
        self.jump.take()
    }
    pub fn panel(&mut self, ui: &mut egui::Ui, selected: &Passage, catalog: &Catalog) -> bool {
        if !self.visible {
            return false;
        }
        ui.heading("Prayer Atlas");
        ui.small("Private local file, unencrypted. No sharing. Grouped by typed region. Interactive map planned.");
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        if self.draft.is_none() {
            self.list(ui);
            return true;
        }
        let dirty = self.dirty();
        if dirty && ui.input(|i| i.viewport().close_requested()) {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.notice = "Save or discard changes before closing.".into();
        }
        let mut save = false;
        let mut leave = false;
        ui.horizontal_wrapped(|ui| {
            save = ui.add_enabled(dirty, Button::new("Save request")).clicked();
            leave = ui
                .button(if dirty {
                    "Discard draft"
                } else {
                    "Request list"
                })
                .clicked();
        });
        if leave {
            self.draft = None;
            self.editing = None;
            self.entry.clear();
            self.notice.clear();
            return true;
        }
        if save {
            self.notice = match self.save() {
                Ok(()) => "Request and history saved locally.".into(),
                Err(e) => e.to_string(),
            };
            return true;
        }
        let r = self.draft.as_mut().unwrap();
        egui::ScrollArea::vertical()
            .id_salt(("request", self.editing))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut r.name)
                        .hint_text("Request name")
                        .char_limit(160),
                );
                ui.horizontal_wrapped(|ui| {
                    for (i, c) in CATEGORIES.iter().enumerate() {
                        ui.selectable_value(&mut r.category, i, *c);
                    }
                });
                ui.add(
                    egui::TextEdit::singleline(&mut r.region)
                        .hint_text("Region or country (optional)")
                        .char_limit(120),
                );
                ui.add(
                    egui::TextEdit::multiline(&mut r.details)
                        .desired_width(ui.available_width())
                        .desired_rows(4)
                        .hint_text("Request details")
                        .char_limit(12000),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut r.answered, false, "Active");
                    ui.selectable_value(&mut r.answered, true, "Answered");
                });
                let citation = format!(
                    "{} {}:{} ({})",
                    selected.book, selected.chapter, selected.verse, selected.edition
                );
                if ui.button(format!("Attach {citation}")).clicked() {
                    r.citation = Some(citation);
                }
                if let Some(reference) = &r.citation {
                    ui.label(format!("Linked verse | {reference}"));
                    let target=linked_passage(reference).filter(|p|p.edition==selected.edition && catalog.lookup(p).is_some());
                    if ui.add_enabled(!dirty && target.is_some(),Button::new("Open linked verse")).clicked(){
                        self.jump=target.clone();
                    }
                    if dirty {ui.small("Save or discard edits before opening the verse.");}
                    else if target.is_none(){ui.small("Linked verse unavailable in this edition. Switch to its original edition.");}
                    if ui.small_button("Unlink verse").clicked() {
                        r.citation = None;
                    }
                }
                ui.label("Journal update (optional). Each save records the date and status.");
                ui.add(
                    egui::TextEdit::multiline(&mut self.entry)
                        .desired_width(ui.available_width())
                        .desired_rows(3)
                        .char_limit(8000),
                );
                if !r.history.is_empty() {
                    ui.heading("History");
                }
                for h in r.history.iter().rev() {
                    ui.strong(format!("{} | {}", h.date, status(h.answered)));
                    if !h.entry.is_empty() {
                        ui.label(&h.entry);
                    }
                }
            });
        true
    }
}

#[test]
fn prayer_workflow() {
    let click = test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    let dir = env::temp_dir().join(format!(
        "atlas-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let j = dir.join("reading.state");
    let mut r = Reader::open(j.clone()).unwrap();
    click(&mut r, "Prayer Atlas");
    click(&mut r, "New request");
    let d = r.atlas.draft.as_mut().unwrap();
    d.name = "Test shelter".into();
    d.region = "Region A".into();
    r.atlas.entry = "Synthetic update".into();
    click(&mut r, "Community");
    click(&mut r, "Attach Sample Book");
    click(&mut r, "Save request");
    click(&mut r, "New request");
    r.atlas.draft.as_mut().unwrap().name = "Test house".into();
    click(&mut r, "Family");
    click(&mut r, "Save request");
    click(&mut r, "Test shelter");
    r.atlas.draft.as_mut().unwrap().name = "Edited shelter".into();
    r.atlas.entry = "Fixture resolved".into();
    click(&mut r, "Answered");
    click(&mut r, "Save request");
    drop(r);
    let mut r = Reader::open(j.clone()).unwrap();
    click(&mut r, "Prayer Atlas");
    click(&mut r, "Active");
    assert_eq!(r.atlas.results(), vec![1]);
    click(&mut r, "Answered");
    assert_eq!(r.atlas.results(), vec![0]);
    click(&mut r, "Family");
    assert!(r.atlas.results().is_empty());
    click(&mut r, "Community");
    r.atlas.query = "SYNTHETIC UPDATE".into();
    assert_eq!(r.atlas.results(), vec![0]);
    click(&mut r, "Edited shelter");
    let item = r.atlas.draft.as_ref().unwrap();
    assert_eq!(item.region, "Region A");
    assert_eq!(item.citation.as_deref(), Some("Sample Book 2:4 (demo)"));
    assert_eq!(item.history.len(), 2);
    assert!(!item.history[0].answered && item.history[1].answered);
    assert!(item.history.iter().all(|h| h.date.ends_with(" UTC")));
    assert_eq!(stamp(1709164800), "2024-02-29 00:00 UTC");
    for ext in [
        "state.study",
        "state.documents.json",
        "state.annotations.json",
    ] {
        assert!(!j.with_extension(ext).exists());
    }
    eprintln!(
        "Two requests reopened. Status, category, journal search, region, citation and dated history verified."
    );
}
