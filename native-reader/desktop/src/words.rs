use super::*;
pub(super) mod resources;
mod linked;
pub(super) use crate::step_index::full_text;
use crate::step_index::{Index,index,ids};
use std::{collections::HashMap,sync::OnceLock};
#[derive(Default)]
pub(super) struct State {
    pub selected: Option<usize>,
    key: String,
    page: usize,
    query: String,
    book: Option<usize>,
    english: Option<EnglishSelection>,
}

#[derive(Clone)]
struct EnglishSelection {
    passage: Passage,
    word: String,
    candidates: Vec<usize>,
    position: Option<usize>,
}

fn english_parts(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphabetic()).filter(|part| !part.is_empty())
}
fn gloss_candidates(ix: &Index, p: &Passage, word: &str) -> Vec<usize> {
    if !matches!(p.edition.as_str(), "ASV" | "WEB") {
        return Vec::new();
    }
    let selected: Vec<_> = english_parts(word).collect();
    if selected.len() != 1 {
        return Vec::new();
    }
    ix.range(p).filter(|i| {
        let a: Vec<_> = ix.line(*i).split('\t').collect();
        let nt = ix.address(*i) >> 24 >= 39;
        // These are source glosses for the equal-number verse, not alignment
        // metadata for the untagged English ASV/WEB translation.
        let gloss = a.get(if nt { 2 } else { 3 }).unwrap_or(&"");
        english_parts(gloss).any(|part| part.eq_ignore_ascii_case(selected[0]))
    }).collect()
}
impl State {
    #[cfg(test)]
    pub(super) fn choose_english(&mut self, p: &Passage, word: &str) { self.choose_english_at(p,word,0); }
    pub(super) fn selected_english_position(&self,p:&Passage,position:usize)->bool {
        self.english.as_ref().is_some_and(|s| &s.passage==p && s.position==Some(position))
    }
    pub(super) fn choose_english_at(&mut self, p: &Passage, word: &str, position: usize) {
        let candidates = index().map_or_else(Vec::new, |ix| gloss_candidates(ix, p, word));
        let selected = if candidates.len() == 1 { candidates.first().copied() } else { None };
        *self = State { selected, english: Some(EnglishSelection { passage: p.clone(), word: word.to_owned(), candidates, position: Some(position) }), ..Default::default() };
    }
}
fn normalized(s: &str) -> String {
    static FOLD: OnceLock<HashMap<char, String>> = OnceLock::new();
    let fold = FOLD.get_or_init(|| serde_json::from_str(include_str!("fold.json")).unwrap());
    let mut out = String::new();
    for c in s.chars() {
        if let Some(x) = fold.get(&c) {
            out.push_str(x)
        } else if c.is_alphabetic() {
            out.extend(c.to_lowercase())
        }
    }
    out
}

fn display(s: &str) -> String {
    if s.chars().any(|c| ('\u{05d0}'..='\u{05ea}').contains(&c)) {
        s.chars()
            .filter(|c| ('\u{05d0}'..='\u{05ea}').contains(c))
            .rev()
            .collect()
    } else {
        s.to_owned()
    }
}
pub(super) fn fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/times.ttf") {
        fonts
            .font_data
            .insert("script".into(), egui::FontData::from_owned(bytes).into());
        fonts
            .families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .push("script".into());
    }
    // Use a locally available reading serif; never bundle or download system fonts.
    if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/georgia.ttf").or_else(|_| std::fs::read("C:/Windows/Fonts/times.ttf")) {
        fonts.font_data.insert("reading-serif".into(),egui::FontData::from_owned(bytes).into());
        let mut family=vec!["reading-serif".into()];
        family.extend(fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default());
        fonts.families.insert(egui::FontFamily::Name("reading-serif".into()),family);
    }
    ctx.set_fonts(fonts);
}
pub(super) fn panel(
    ui: &mut egui::Ui,
    p: &Passage,
    state: &mut State,
    script_size: f32,
    c: &Catalog,
) -> Option<Passage> {
    let Some(ix) = index() else {
        ui.label("STEP index unavailable. Verify and rebuild the local data pack.");
        return None;
    };
    ui.small("STEP | 66 books | NRSV numbering. English links by number only.").on_hover_text("447,743 source rows including variants. ASV 31,085 and WEB 31,094 matching verse numbers. No English word alignment.");

    if !matches!(p.edition.as_str(), "ASV" | "WEB") {
        ui.label("Choose ASV or WEB for source links.");
        return None;
    }
    let mut jump = None;
    let anchored = state.english.as_ref().is_some_and(|s| &s.passage==p);
    if !anchored { ui.horizontal_wrapped(|ui| {
        for b in ["Genesis", "John"] {
            if ui.button(format!("{b} 1:1")).clicked() {
                jump = Passage::new(b, 1, 1, &p.edition).ok();
                *state = State::default();
            }
        }
    }); }
    let range = ix.range(p);
    let nt = range.start < range.end && ix.address(range.start) >> 24 >= 39;
    if range.is_empty() {
        ui.label("No equal-number source reference.");
    } else {
        ui.small(if nt {
            "TAGNT | All readings"
        } else {
            "TAHOT | Hebrew / Aramaic RTL consonants. Copy pointed form."
        });
    }
    let english = state.english.clone().filter(|selection| &selection.passage == p);
    if let Some(selection) = &english {
        ui.label(RichText::new("WORD STUDY").size(11.).strong().color(egui::Color32::from_rgb(225,190,126)));
        ui.label(RichText::new(format!("English word: {}", selection.word)).size(25.).strong());
        ui.small("Contextual STEP gloss match, not verified English-to-source alignment.");
        if let Some(i)=state.selected.filter(|i| selection.candidates.contains(i)) {
            let fields: Vec<_>=ix.line(i).split('\t').collect();
            let greek=ix.address(i)>>24>=39;
            let form=fields[1].split(" (").next().unwrap_or(fields[1]);
            ui.label(RichText::new(display(form)).size(30.));
            ui.strong(if greek {"Greek source"} else {"Hebrew / Aramaic source"});
        }
        if selection.candidates.is_empty() {
            ui.label("No exact source gloss match. Use verse context below; no original word inferred.");
        } else if selection.candidates.len() == 1 {
            ui.strong("One contextual gloss candidate (not a verified alignment)");
        } else {
            ui.strong(format!("{} contextual gloss candidates; choose an original token", selection.candidates.len()));
        }
        for &i in &selection.candidates {
            let row: Vec<_> = ix.line(i).split('\t').collect();
            let nt = ix.address(i) >> 24 >= 39;
            let gloss = row.get(if nt { 2 } else { 3 }).copied().unwrap_or("");
            let tag = row.get(if nt { 3 } else { 4 }).copied().unwrap_or("");
            let key = ids(tag).join(" / ");
            let transliteration = if nt { row[1].rsplit_once(" (").map(|(_,t)| t.trim_end_matches(')')).unwrap_or("") } else { row[2] };
            if ui.selectable_label(state.selected == Some(i), format!("Candidate {} | {} | {} | {}", row[0], key, transliteration, gloss)).clicked() {
                state.selected = Some(i);
                state.key.clear();
                state.page = 0;
                state.book = None;
            }
        }
    }
    let mut row = |ui: &mut egui::Ui| {
        ui.spacing_mut().button_padding = egui::vec2(3., 2.);
        ui.spacing_mut().item_spacing = egui::vec2(3., 3.);
        for i in range.clone() {
            let mut parts = ix.line(i).split('\t');
            let id = parts.next().unwrap();
            let form = parts.next().unwrap_or("").split(" (").next().unwrap();
            let text = display(form);
            {
                if ui
                    .selectable_label(
                        state.selected == Some(i),
                        RichText::new(if text.is_empty() { id.into() } else { text })
                            .size(script_size),
                    )
                    .on_hover_text(id)
                    .clicked()
                {
                    *state = State {
                        selected: Some(i),
                        english: english.clone(),
                        ..Default::default()
                    };
                }
            }
        }
    };
    let mut source_forms = |ui: &mut egui::Ui| {
        egui::ScrollArea::vertical()
            .max_height(190.)
            .id_salt(("forms", range.start))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 24.),
                    if nt {
                        egui::Layout::left_to_right(egui::Align::Center)
                    } else {
                        egui::Layout::right_to_left(egui::Align::Center)
                    }
                    .with_main_wrap(true),
                    &mut row,
                );
            });
    };
    if english.is_some() {
        ui.collapsing("Other source words in this verse (context only)", &mut source_forms);
    } else {
        source_forms(ui);
    }
    if let Some(i) = state.selected.filter(|i| range.contains(i)) {
        let raw = ix.line(i);
        let a: Vec<_> = raw.split('\t').collect();
        let (form, tr) = if nt {
            a[1].rsplit_once(" (")
                .map(|(f, t)| (f, t.trim_end_matches(')')))
                .unwrap_or((a[1], ""))
        } else {
            (a[1], a[2])
        };
        let (tag, morph) = if nt {
            a[3].split_once('=').unwrap_or((a[3], ""))
        } else {
            (a[4], a[5])
        };
        let keys = ids(tag);
        if state.key.is_empty() && keys.len() == 1 {
            state.key = keys[0].into();
        }
        if keys.len() > 1 {
            ui.label("Compound or multi-tag source row. Choose one source identifier; none is automatically mapped to the English word.");
        }
        ui.strong(format!(
            "{} | {tr}",
            if state.key.is_empty() {
                "Untagged"
            } else {
                &state.key
            }
        ));
        ui.label(format!("Source gloss: {} | Morphology: {morph}", if nt { a[2] } else { a[3] }));
        ui.label(RichText::new(display(form)).size(script_size));
        ui.small("The pointed source form is available under Source and variants.");
        ui.small(format!("{} | {}", a[0], if nt { a[5] } else { tag }));
        if keys.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for key in keys {
                    if ui
                        .selectable_value(&mut state.key, key.to_owned(), key)
                        .clicked()
                    {
                        state.page = 0;
                        state.book = None;
                    }
                }
            });
        }
        // A useful next distinct passage lives directly below the source ID,
        // before the longer lexicon/source-row list.
        if let Some(&span) = ix.keys.get(&state.key) {
            let current_address = ix.address(i);
            let mut previous = None;
            let mut distinct = 0;
            let mut next = None;
            for n in 0..span[1] {
                let j = ix.post(span, n);
                let address = ix.address(j);
                if previous != Some(address) { distinct += 1; previous = Some(address); }
                if next.is_none() && address > current_address {
                    if let Some(dest) = ix.passage(address, &p.edition).filter(|dest| c.lookup(dest).is_some()) { next = Some((j, dest)); }
                }
            }
            ui.small(format!("{} source rows | {distinct} distinct source reference numbers", span[1]));
            if let Some((j, dest)) = next {
                if ui.button(format!("Next passage {} {}:{}", dest.book, dest.chapter, dest.verse)).clicked() {
                    state.selected = Some(j);
                    state.page = 0;
                    return Some(dest);
                }
            }
        }
        let lemma = if state.key.contains(':') {
            ids(tag).first().copied().unwrap_or("")
        } else {
            state.key.as_str()
        };
        if state.key.contains(':')
            && !lemma.is_empty()
            && ui.button(format!("Study lemma {lemma}")).clicked()
        {
            state.key = lemma.to_string();
            state.book = None;
            state.page = 0;
        }
        let entry = if state.key.contains(':') {
            ids(tag).first().copied().unwrap_or("")
        } else {
            state.key.as_str()
        };
        if entry.is_empty() {
            ui.label("Choose a source identifier to see its definition and occurrences.");
        } else if let Some(lex) = ix.dictionary(entry) {
            for line in lex.lines() {
                let x: Vec<_> = line.split('\t').collect();
                ui.label(format!(
                    "{} | {} | {} | {}",
                    display(x[3]),
                    x[4],
                    x[5],
                    x[6]
                ));
                ui.collapsing(format!("Lexicon entry {}", x[0]), |ui| {
                    ui.label(line.replace("<BR>", "\n").replace("<BR />", "\n"));
                });
            }
        } else {
            ui.label("No exact brief lexicon entry for this ID.");
        }
        ui.collapsing("Source and variants", |ui| {
            ui.label(raw);
            if ui.button("Copy source form").clicked() {
                ui.ctx().copy_text(form.to_owned());
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        let entry = ui.add(
            egui::TextEdit::singleline(&mut state.query)
                .desired_width(122.)
                .hint_text("ID, word, m:code"),
        );
        if ui.button("Find").clicked()
            || (entry.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
        {
            let s = state.query.trim();
            state.key = if s.starts_with("m:") {
                s.to_owned()
            } else if s.is_ascii() {
                s.to_uppercase()
            } else {
                format!("w:{}", normalized(s))
            };
            state.page = 0;
            state.book = None;
            state.selected = None;
        }
    });
    if !state.key.is_empty() {
        let span = if state.key.contains(':') {
            ix.queries().get(&state.key)
        } else {
            ix.keys.get(&state.key)
        };
        if let Some(&a) = span {
            if let Some(current) = state.selected.filter(|i| range.contains(i)) {
                let mut l = 0;
                let mut r = a[1];
                while l < r {
                    let m = (l + r) / 2;
                    if ix.post(a, m) <= current {
                        l = m + 1
                    } else {
                        r = m
                    }
                }
                if l < a[1] && state.book.is_none() {
                    let j = ix.post(a, l);
                    if let Some(dest) = ix
                        .passage(ix.address(j), &p.edition)
                        .filter(|p| c.lookup(p).is_some())
                    {
                        if ui
                            .button(format!(
                                "Next hit {}",
                                ix.line(j).split('\t').next().unwrap()
                            ))
                            .clicked()
                        {
                            state.selected = Some(j);
                            state.page = l / 16;
                            jump = Some(dest);
                        }
                    }
                }
            }
            let mut start = 0;
            let mut end = a[1];
            let bound = |b| {
                let (mut lo, mut hi) = (0, a[1]);
                while lo < hi {
                    let m = (lo + hi) / 2;
                    if ix.address(ix.post(a, m)) >> 24 < b {
                        lo = m + 1
                    } else {
                        hi = m
                    }
                }
                lo
            };
            if let Some(i) = state.selected.filter(|i| range.contains(i)) {
                let n = bound((ix.address(i) >> 24) + 1);
                if n < a[1] && state.book.is_none() {
                    let j = ix.post(a, n);
                    if let Some(dest) = ix
                        .passage(ix.address(j), &p.edition)
                        .filter(|p| c.lookup(p).is_some())
                    {
                        if ui.button(format!("Next book: {}", dest.book)).clicked() {
                            state.selected = Some(j);
                            state.page = n / 16;
                            jump = Some(dest);
                        }
                    }
                }
            }
            ui.label("Book");
            egui::ComboBox::from_id_salt("limit")
                .selected_text(state.book.map_or("All books", |b| ix.books[b].as_str()))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(&mut state.book, None, "All books")
                        .clicked()
                    {
                        state.page = 0;
                    }
                    for (b, name) in ix.books.iter().enumerate() {
                        if bound(b) < bound(b + 1)
                            && ui
                                .selectable_value(&mut state.book, Some(b), name)
                                .clicked()
                        {
                            state.page = 0;
                        }
                    }
                });
            if let Some(b) = state.book {
                start = bound(b);
                end = bound(b + 1);
            }
            let count = end - start;
            ui.small("Only references available in this English edition can be visited.");
            state.page = state.page.min(count.saturating_sub(1) / 16);
            ui.horizontal_wrapped(|ui| {
                ui.small(format!("{count} indexed source rows (includes variants) | page {}", state.page + 1));
                if state.page > 0 && ui.button("Prev").clicked() {
                    state.page -= 1;
                }
                if (state.page + 1) * 16 < count && ui.button("More").clicked() {
                    state.page += 1;
                }
            });
            for n in (start + 16 * state.page..end).take(16) {
                let j = ix.post(a, n);
                if Some(j) == state.selected {
                    continue;
                }
                let id = ix.line(j).split('\t').next().unwrap();
                let dest = ix
                    .passage(ix.address(j), &p.edition)
                    .filter(|p| c.lookup(p).is_some());
                if ui
                    .add_enabled(dest.is_some(), Button::new(format!("Visit {id}")))
                    .on_hover_text(ix.line(j))
                    .clicked()
                {
                    state.selected = Some(j);
                    jump = dest;
                }
            }
        } else {
            ui.label("No exact matches.");
        }
    }
    ui.small("Tyndale House / STEPBible.org | CC BY 4.0 | 5de0a47f35f0");
    ui.hyperlink_to("STEP source", "https://stepbible.github.io/STEPBible-Data/");
    jump
}
#[test]
fn verified_corpus() {
    let start = std::time::Instant::now();
    let ix = index().expect("run python step_import.py --fetch");
    eprintln!("index open {:?}", start.elapsed());
    assert_eq!(ix.idx.len() / 8 - 1, 447743);
    assert_eq!(ix.keys.len(), 17041);
    assert_eq!(ix.books.len(), 66);
    let t = std::time::Instant::now();
    for i in 0..447743 {
        let line = ix.line(i);
        assert!(line.split('\t').count() >= 8);
        assert!(ix.address(i) <= ix.address(i + 1));
    }
    eprintln!("scan {:?}", t.elapsed());
    for (ed, total) in [("ASV", 31085), ("WEB", 31094)] {
        let t = std::time::Instant::now();
        let c = workspace::edition(ed).unwrap();
        eprintln!("{ed} load {:?}", t.elapsed());
        let t = std::time::Instant::now();
        assert_eq!(
            c.readings()
                .iter()
                .filter(|r| !ix.range(&r.address).is_empty())
                .count(),
            total
        );
        eprintln!("all verse lookups {:?}", t.elapsed());
        for q in ["beginning God", "earth", "light"] {
            let t = std::time::Instant::now();
            let results = full_text(&c, q).unwrap();
            eprintln!("{q} {:?} {}", t.elapsed(), results.len());
            assert!(!results.is_empty());
        }
        for (key, b) in [("H0430G", "Exodus"), ("G2316", "Acts")] {
            let a = ix.keys[key];
            let j = (0..a[1])
                .map(|n| ix.post(a, n))
                .find(|&i| ix.books[ix.address(i) >> 24] == b)
                .unwrap();
            assert!(c.lookup(&ix.passage(ix.address(j), ed).unwrap()).is_some());
        }
    }
    assert_eq!(
        normalized("\u{3bb}\u{3cc}\u{3b3}\u{3bf}\u{3c2}"),
        normalized("\u{3bb}\u{3bf}\u{301}\u{3b3}\u{3bf}\u{3c2}")
    );
    assert!(ix.queries().contains_key("m:N-NSM"));
    assert!(ix
        .queries()
        .contains_key("w:\u{5d0}\u{5dc}\u{5d4}\u{5d9}\u{5dd}"));
}

#[test]
fn english_gloss_candidates_are_source_context_not_alignment() {
    let ix = index().unwrap();
    let genesis = Passage::new("Genesis", 1, 1, "ASV").unwrap();
    let god = gloss_candidates(ix, &genesis, "God,");
    assert_eq!(god.len(), 1);
    assert!(ix.line(god[0]).contains("H0430G"));
    assert!(ix.dictionary("H0430G").unwrap().contains("God"));
    let span = *ix.keys.get("H0430G").unwrap();
    assert_eq!(span[1], 2385);
    let mut addresses = std::collections::HashSet::new();
    for n in 0..span[1] { addresses.insert(ix.address(ix.post(span,n))); }
    assert_eq!(addresses.len(), 2088);
    let compound = gloss_candidates(ix, &genesis, "the");
    assert_eq!(compound.len(), 2);
    assert!(compound.iter().all(|&i| ids(ix.line(i).split('\t').nth(4).unwrap()).len() > 1));
    let john = Passage::new("John", 1, 1, "WEB").unwrap();
    let god = gloss_candidates(ix, &john, "God");
    assert_eq!(god.len(), 2);
    assert!(god.iter().all(|i| ix.line(*i).contains("G2316")));
    let mut state = State::default();
    state.choose_english(&john, "God");
    assert!(state.selected.is_none());
    state.choose_english(&genesis, "God");
    assert!(state.selected.is_some());
    state.choose_english(&genesis, "unrelated");
    assert!(state.selected.is_none());
    assert!(state.english.unwrap().candidates.is_empty());
}
