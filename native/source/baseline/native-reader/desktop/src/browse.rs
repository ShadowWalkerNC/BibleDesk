use super::{egui, Catalog, Passage};
use bibledesk_native_reader::reference::resolve;

// The Testament filter uses the reader's existing book names. Imported books
// outside that list remain accessible under All books.
fn testament(book: &str) -> usize {
    super::openbible_xref::BOOKS
        .iter()
        .position(|(_, name)| *name == book)
        .map_or(0, |i| if i < 39 { 1 } else { 2 })
}
pub(super) struct Picker {
    group: usize,
    selected: Passage,
}
impl Picker {
    pub(super) fn new(p: &Passage) -> Self {
        Self {
            group: 0,
            selected: p.clone(),
        }
    }
    fn rows<'a>(&self, c: &'a Catalog) -> impl Iterator<Item = &'a Passage> {
        let group = self.group;
        let mut last = "";
        let mut section = 0;
        c.readings()
            .iter()
            .filter(|v| !v.text.trim().is_empty())
            .map(|v| &v.address)
            .filter(move |p| {
                if group == 0 {
                    return true;
                }
                if last != p.book {
                    last = &p.book;
                    section = testament(last);
                }
                section == group
            })
    }
    pub(super) fn panel(&mut self, ctx: &egui::Context, c: &Catalog) -> (bool, Option<Passage>) {
        let mut target = None;
        let modal = egui::Modal::new(egui::Id::unique("browse-passage")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 60.).clamp(180., 450.));
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 60.).max(120.))
                .show(ui, |ui| {
                    ui.heading("Browse a passage");
                    ui.label(format!("Edition: {}", self.selected.edition));
                    let mut group = self.group;
                    ui.horizontal_wrapped(|ui| {
                        for (i, title) in ["All books", "Old Testament", "New Testament"]
                            .into_iter()
                            .enumerate()
                        {
                            if ui.selectable_label(group == i, title).clicked() {
                                group = i;
                            }
                        }
                    });
                    self.group = group;
                    let rows: Vec<_> = self.rows(c).collect();
                    if let Some(first) = rows.first() {
                        if !rows.contains(&&self.selected) {
                            self.selected = (*first).clone();
                        }
                        let mut book = self.selected.book.clone();
                        egui::ComboBox::from_label("Book")
                            .selected_text(&book)
                            .show_ui(ui, |ui| {
                                let mut previous = "";
                                for p in &rows {
                                    if p.book != previous {
                                        if ui.selectable_label(p.book == book, &p.book).clicked() {
                                            book = p.book.clone();
                                        }
                                        previous = &p.book;
                                    }
                                }
                            });
                        let chapter_rows: Vec<_> =
                            rows.into_iter().filter(|p| p.book == book).collect();
                        if book != self.selected.book {
                            self.selected = chapter_rows[0].clone();
                        }
                        egui::ComboBox::from_label("Chapter")
                            .selected_text(self.selected.chapter.to_string())
                            .show_ui(ui, |ui| {
                                let mut previous = 0;
                                for &p in &chapter_rows {
                                    if p.chapter != previous {
                                        if ui
                                            .selectable_label(
                                                p.chapter == self.selected.chapter,
                                                p.chapter.to_string(),
                                            )
                                            .clicked()
                                        {
                                            self.selected = p.clone();
                                        }
                                        previous = p.chapter;
                                    }
                                }
                            });
                        egui::ComboBox::from_label("Verse")
                            .selected_text(self.selected.verse.to_string())
                            .show_ui(ui, |ui| {
                                for p in chapter_rows {
                                    if p.chapter == self.selected.chapter
                                        && ui
                                            .selectable_label(
                                                p.verse == self.selected.verse,
                                                p.verse.to_string(),
                                            )
                                            .clicked()
                                    {
                                        self.selected = p.clone();
                                    }
                                }
                            });
                        if ui
                            .button(format!(
                                "Open {} {}:{}",
                                self.selected.book, self.selected.chapter, self.selected.verse
                            ))
                            .clicked()
                        {
                            target = Some(self.selected.clone());
                        }
                    } else {
                        ui.label("This edition has no available verses in that section.");
                    }
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                });
        });
        (modal.should_close() || target.is_some(), target)
    }
}

fn nearby(a: &[u8], b: &[u8]) -> bool {
    if a.len().abs_diff(b.len()) > 1 || a == b {
        return false;
    }
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if a.len() > b.len() {
        return a[i + 1..] == b[i..];
    }
    if b.len() > a.len() {
        return a[i..] == b[i + 1..];
    }
    a[i + 1..] == b[i + 1..]
        || (i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..])
}

// Only on a failed explicit query, never while typing. Suppress ambiguous
// corrections. A suggestion changes the search box only after confirmation.
pub(super) fn suggest(c: &Catalog, query: &str) -> Option<String> {
    let q = query.trim();
    let (prefix, suffix) = if let Some((left, _)) = q.rsplit_once(':') {
        let name = left
            .trim_end()
            .trim_end_matches(|x: char| x.is_ascii_digit())
            .trim_end();
        (name, &q[name.len()..])
    } else {
        (q, "")
    };
    if !prefix.is_ascii() || !(4..=40).contains(&prefix.len()) {
        return None;
    }
    let key = prefix.to_ascii_lowercase();
    let mut result = None;
    if !suffix.is_empty() {
        let mut last = "";
        for r in c.readings() {
            let name = r.address.book.as_str();
            if name == last {
                continue;
            }
            last = name;
            if nearby(key.as_bytes(), name.to_ascii_lowercase().as_bytes()) {
                let candidate = format!("{name}{suffix}");
                if resolve(c, &candidate).is_ok() {
                    if result.is_some() {
                        return None;
                    }
                    result = Some(candidate);
                }
            }
        }
    } else if key.bytes().all(|b| b.is_ascii_alphabetic()) {
        // Adjacent swapped letters are a conservative correction for a word.
        let mut candidates = std::collections::HashSet::new();
        for i in 1..key.len() {
            let mut bytes = key.as_bytes().to_vec();
            if bytes[i - 1] == bytes[i] {
                continue;
            }
            bytes.swap(i - 1, i);
            candidates.insert(String::from_utf8(bytes).ok()?);
        }
        for r in c.readings() {
            for w in r
                .text
                .split(|ch: char| !ch.is_alphabetic())
                .filter(|w| w.len() == key.len() && w.is_ascii())
            {
                let word = w.to_ascii_lowercase();
                if candidates.contains(&word) {
                    if result.as_ref().is_some_and(|old| *old != word) {
                        return None;
                    }
                    result = Some(word);
                }
            }
        }
    }
    result
}
