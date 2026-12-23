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
    pub(super) fn custom(&self, id: &Id) -> bool {
        self.items.contains_key(id)
    }
    pub(super) fn set_color(&mut self, j: &Path, id: Id, color: Option<usize>) -> io::Result<()> {
        let mut style = self.items.get(&id).cloned().unwrap_or_default();
        style.color = color;
        self.store(j, id, style)
    }
    fn save(&mut self, j: &Path, p: &Passage) -> io::Result<()> {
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
        self.store(
            j,
            key(p),
            Style {
                color: self.color,
                tags,
            },
        )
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
        let a = &mut self.study.palette;
        let p = &self.current;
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
                a.notice = match a.save(&self.journal, p) {
                    Ok(()) => "Annotation saved".into(),
                    Err(e) => e.to_string(),
                };
            }
        });
        if !a.notice.is_empty() {
            ui.label(&a.notice);
        }
        ui.separator();
        ui.strong("Saved annotations");
        ui.small(
            "Open the matching edition to visit unavailable verses. Save changes before leaving.",
        );
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut a.filter)
                    .hint_text("Tag, edition or verse")
                    .desired_width(160.),
            );
            ui.selectable_value(&mut a.shade, None, "All colors");
            for (i, name) in preferences::COLORS.iter().enumerate() {
                ui.selectable_value(&mut a.shade, Some(i), format!("Only {name}"));
            }
        });
        let q = a.filter.trim().to_lowercase();
        let mut jump = None;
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
                    if ui.add_enabled(dest.is_some(), Button::new(label)).clicked() {
                        jump = dest;
                    }
                }
                if !found {
                    ui.label("No matching annotations.");
                }
            });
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
