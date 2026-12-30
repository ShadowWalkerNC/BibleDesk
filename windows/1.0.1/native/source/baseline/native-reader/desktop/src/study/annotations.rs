use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
type Id = (String, String, u16, u16);
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Style {
    color: Option<usize>,
    tags: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u8,
    items: Vec<(Id, Style)>,
}
type Styles = BTreeMap<Id, Style>;
fn read(j: &Path) -> io::Result<Styles> {
    let bytes = match std::fs::read(j.with_extension("state.annotations.json")) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Styles::new()),
        Err(e) => return Err(e),
    };
    let f: File = serde_json::from_slice(&bytes)?;
    let mut items = Styles::new();
    if f.version != 1 {
        return Err(io::Error::other("Unrecognized annotations version"));
    }
    for (id, style) in f.items {
        Passage::new(&id.1, id.2, id.3, &id.0)?;
        if style.color.is_some_and(|i| i >= preferences::COLORS.len())
            || items.insert(id, style).is_some()
        {
            return Err(io::Error::other("Invalid or duplicate annotation"));
        }
    }
    Ok(items)
}
pub(super) fn legacy_anchor_present(journal:&Path,id:&str)->io::Result<bool>{
    Ok(read(journal)?.keys().any(|(edition,_,_,_)|edition==id))
}
#[derive(Default)]
pub(crate) struct Palette {
    items: Styles,
    pub(crate) visible: bool,
    anchor: Option<Id>,
    pub(crate) tags: String,
    color: Option<usize>,
    pub(crate) filter: String,
    shade: Option<usize>,
    notice: String,
}
impl Palette {
    pub(super) fn open(j: &Path) -> Self {
        match read(j) {
            Ok(items) => Self {
                items,
                ..Default::default()
            },
            Err(e) => Self {
                notice: format!("Cannot load annotations. {e}"),
                ..Default::default()
            },
        }
    }
    fn store(&mut self, j: &Path, id: Id, style: Style) -> io::Result<()> {
        if read(j)? != self.items {
            return Err(io::Error::other(
                "Annotations changed. Reopen before editing.",
            ));
        }
        let mut next = self.items.clone();
        next.insert(id, style);
        library::write_settings(
            j.with_extension("state.annotations.json"),
            &File {
                version: 1,
                items: next.clone().into_iter().collect(),
            },
        )?;
        self.items = next;
        Ok(())
    }
    pub(super) fn reset_filters(&mut self) {
        self.filter.clear();
        self.shade = None;
    }
    pub(super) fn custom(&self, id: &Id) -> bool {
        self.items.contains_key(id)
    }
    pub(super) fn set_color(&mut self, j: &Path, id: Id, color: Option<usize>) -> io::Result<()> {
        let mut style = self.items.get(&id).cloned().unwrap_or_default();
        style.color = color;
        self.store(j, id, style)
    }
    fn save(&mut self, j: &Path, p: &Passage, legacy_mark: bool) -> io::Result<bool> {
        if self.anchor.as_ref() != Some(&key(p)) {
            return Err(io::Error::other("Verse changed. Reopen annotations."));
        }
        let mut tags: Vec<String> = vec![];
        for t in self
            .tags
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            if t.chars().count() > 36 || t.chars().any(char::is_control) {
                return Err(io::Error::other("Use plain tags up to 36 characters each."));
            }
            if !tags.iter().any(|s| s.to_lowercase() == t.to_lowercase()) {
                tags.push(t.into());
            }
        }
        if tags.len() > 12 {
            return Err(io::Error::other("Use up to 12 tags."));
        }
        let id = key(p);
        let empty = self.color.is_none() && tags.is_empty();
        let existed = self.items.get(&id).map_or(legacy_mark, |s| s.color.is_some() || !s.tags.is_empty());
        if empty && !existed {
            return Err(io::Error::other("Choose a color or add a tag before saving."));
        }
        // An empty existing style is a deliberate tombstone for a legacy highlight.
        // Keep the original store semantics so a cleared legacy mark cannot reappear.
        self.store(j, id, Style { color: self.color, tags })?;
        if !empty {
            self.reset_filters();
        }
        Ok(!empty)
    }
}
impl Study {
    pub(crate) fn color(&self, p: &Passage) -> Option<egui::Color32> {
        let id = key(p);
        self.palette
            .items
            .get(&id)
            .map(|s| s.color)
            .unwrap_or_else(|| self.marks.contains(&id).then_some(0))
            .map(preferences::tint)
    }
    pub(crate) fn saved_tags(&self, p: &Passage) -> &[String] {
        self.palette
            .items
            .get(&key(p))
            .map_or(&[], |s| s.tags.as_slice())
    }
    pub(super) fn tagged(&self, p: &Passage) -> bool {
        self.palette
            .items
            .get(&key(p))
            .is_some_and(|s| !s.tags.is_empty())
    }
    pub(super) fn begin_tags(&mut self, p: &Passage) {
        let id = key(p);
        let style = self
            .palette
            .items
            .get(&id)
            .cloned()
            .unwrap_or_else(|| Style {
                color: self.marks.contains(&id).then_some(0),
                tags: vec![],
            });
        self.palette.anchor = Some(id);
        self.palette.color = style.color;
        self.palette.tags = style.tags.join(", ");
        self.palette.visible = true;
    }
}
impl Reader {
    pub(crate) fn tags_panel(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.study.palette.visible {
            return false;
        }
        let p = &self.current;
        let legacy_mark = self.study.marks.contains(&key(p));
        let a = &mut self.study.palette;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Back to notes").clicked() {
                a.visible = false;
            }
            ui.heading(format!(
                "{} | {} {}:{}",
                p.edition, p.book, p.chapter, p.verse
            ));
        });
        ui.label("Tags separated by commas");
        ui.add(
            egui::TextEdit::singleline(&mut a.tags)
                .desired_width(ui.available_width())
                .char_limit(500),
        );
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut a.color, None, "No color");
            for (i, name) in preferences::COLORS.iter().enumerate() {
                ui.selectable_value(&mut a.color, Some(i), *name);
            }
            if ui.button("Save annotation").clicked() {
                a.notice = match a.save(&self.journal, p, legacy_mark) {
                    Ok(true) => "Annotation saved; filters reset.".into(),
                    Ok(false) => "Annotation cleared.".into(),
                    Err(e) => e.to_string(),
                };
            }
        });
        if !a.notice.is_empty() {
            ui.label(&a.notice);
        }
        ui.separator();
        ui.strong("Saved highlights and tags");
        ui.small(
            "Open the matching edition to visit unavailable verses. Save changes before leaving.",
        );
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut a.filter)
                    .hint_text("Tag, edition or verse")
                    .desired_width(160.),
            );
            if ui.button("Reset filters").clicked() { a.filter.clear(); a.shade = None; }
            ui.selectable_value(&mut a.shade, None, "All colors");
            for (i, name) in preferences::COLORS.iter().enumerate() {
                ui.selectable_value(&mut a.shade, Some(i), format!("Only {name}"));
            }
        });
        let q = a.filter.trim().to_lowercase();
        let mut jump = None;
        let mut clear_id = None;
        egui::ScrollArea::vertical()
            .id_salt("annotations")
            .show(ui, |ui| {
                let mut found = false;
                let ids = self
                    .study
                    .marks
                    .iter()
                    .filter(|k| !a.items.contains_key(*k))
                    .chain(a.items.keys());
                for id in ids {
                    let legacy = Style {
                        color: Some(0),
                        tags: vec![],
                    };
                    let style = a.items.get(id).unwrap_or(&legacy);
                    if (style.color.is_none() && style.tags.is_empty())
                        || (a.shade.is_some() && style.color != a.shade)
                    {
                        continue;
                    }
                    let label = format!(
                        "{} {}:{} ({}) | {} | {}",
                        id.1,
                        id.2,
                        id.3,
                        id.0,
                        style.color.map_or("Uncolored", |i| preferences::COLORS[i]),
                        style.tags.join(", ")
                    );
                    if !label.to_lowercase().contains(&q) {
                        continue;
                    }
                    found = true;
                    let dest = Passage::new(&id.1, id.2, id.3, &id.0)
                        .ok()
                        .filter(|v| self.catalog.lookup(v).is_some());
                    ui.push_id(id, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.add_enabled(dest.is_some(), Button::new(label)).clicked() {
                                jump = dest;
                            }
                            if ui.button("Clear annotation").clicked() {
                                clear_id = Some(id.clone());
                            }
                        });
                    });
                }
                if !found {
                    ui.label("No matching highlights or tags. Bookmarks and notes are in Saved passages.");
                }
            });
        if let Some(id) = clear_id {
            a.notice = match a.store(&self.journal, id.clone(), Style::default()) {
                Ok(()) => {
                    if a.anchor.as_ref() == Some(&id) {
                        a.color = None;
                        a.tags.clear();
                    }
                    "Annotation cleared.".into()
                }
                Err(e) => e.to_string(),
            };
        }
        if let Some(dest) = jump {
            self.navigate(dest);
            if self.error.is_none() {
                self.study.palette.visible = false;
                self.study.visible = false;
                self.workspace.drawer = false;
            }
        }
        true
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;
    #[test]
    fn quick_highlight_reveals_saved_style_and_preserves_filters_on_clear_or_stale_write() {
        for color in [0usize, 1usize] {
            let dir = std::env::temp_dir().join(format!("bibledesk-quick-highlight-{color}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
            std::fs::create_dir(&dir).unwrap();
            let j = dir.join("journal");
            let p = Passage::new("Genesis",1,1,"ASV").unwrap();
            let other = Passage::new("Genesis",1,2,"ASV").unwrap();
            let mut study = Study::open(&j,&p);
            study.palette.filter = "unrelated tag".into();
            study.palette.shade = Some(if color == 0 { 1 } else { 0 });
            study.toggle_mark(&j,&p,color).unwrap();
            assert!(study.palette.filter.is_empty() && study.palette.shade.is_none(),
                "newly saved highlight must be visible in an unfiltered list");
            assert!(Study::open(&j,&p).highlighted(&p));
            assert_eq!(study.color(&p),Some(preferences::tint(color)));
            study.palette.filter = "keep removal filter".into();
            study.palette.shade = Some(1);
            study.toggle_mark(&j,&p,color).unwrap();
            assert!(!Study::open(&j,&p).highlighted(&p));
            assert_eq!(study.palette.filter,"keep removal filter");
            assert_eq!(study.palette.shade,Some(1));
            // A separate repository changes the same underlying highlight store.
            let mut external = Study::open(&j,&other);
            external.toggle_mark(&j,&other,color).unwrap();
            let path = if color == 0 { mark_path(&j) } else { j.with_extension("state.annotations.json") };
            let saved = std::fs::read(&path).unwrap();
            assert!(study.toggle_mark(&j,&p,color).is_err());
            assert_eq!(std::fs::read(&path).unwrap(),saved);
            assert_eq!(study.palette.filter,"keep removal filter");
            assert_eq!(study.palette.shade,Some(1));
            assert!(Study::open(&j,&other).highlighted(&other));
            assert!(!Study::open(&j,&p).highlighted(&p));
        }
    }
    #[test]
    fn empty_annotation_does_not_report_visible_save_and_clear_masks_legacy() {
        let dir = std::env::temp_dir().join(format!("bibledesk-annotation-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&dir).unwrap();
        let j = dir.join("journal");
        let p = Passage::new("Genesis",1,1,"ASV").unwrap();
        let mut a = Palette::open(&j);
        a.anchor = Some(key(&p));
        assert!(a.save(&j,&p,false).is_err());
        assert!(!j.with_extension("state.annotations.json").exists());
        a.tags = "test-only".into();
        a.filter = "unrelated".into();
        a.shade = Some(1);
        assert!(a.save(&j,&p,false).unwrap());
        assert!(a.filter.is_empty() && a.shade.is_none());
        let mut reopened = Palette::open(&j);
        assert_eq!(reopened.items.get(&key(&p)).unwrap().tags, vec!["test-only".to_string()]);
        reopened.anchor = Some(key(&p));
        assert!(!reopened.save(&j,&p,true).unwrap());
        let cleared = Palette::open(&j);
        assert!(cleared.items.get(&key(&p)).is_some_and(|style| style.color.is_none() && style.tags.is_empty()));
    }
}