use super::*;
use bibledesk_native_reader::search::{Lexicon, Postings, Scope};
use std::{collections::HashMap, sync::OnceLock};
#[cfg(step_lexicon)]
const DATA: &[u8] = include_bytes!("../../lexicon.index");
#[cfg(not(step_lexicon))]
const DATA: &[u8] = &[];
fn lexicon() -> Option<&'static Lexicon> {
    static INDEX: OnceLock<Option<Lexicon>> = OnceLock::new();
    INDEX
        .get_or_init(|| {
            let (revision, ids, terms): (String, Vec<String>, HashMap<String, Vec<usize>>) =
                serde_json::from_slice(DATA).ok()?;
            let manifest: serde_json::Value =
                serde_json::from_str(include_str!("../../../STEP-manifest.json")).ok()?;
            if revision != manifest["pack_sha256"].as_str()? {
                return None;
            }
            Some(Lexicon {
                revision,
                ids,
                terms,
            })
        })
        .as_ref()
}
fn tokens(query: &str) -> Vec<String> {
    query
        .split(|c: char| {
            !c.is_alphanumeric() && !matches!(c,'\u{300}'..='\u{36f}'|'\u{591}'..='\u{5c7}')
        })
        .map(|part| {
            if part.is_ascii() {
                part.to_ascii_lowercase()
            } else {
                normalized(part)
            }
        })
        .filter(|s| !s.is_empty())
        .collect()
}
#[derive(Default)]
pub(crate) struct Browser {
    pub(crate) query: String,
    scope: Scope,
    detail: Option<String>,
    page: usize,
    occ_page: usize,
}
impl Browser {
    pub(crate) fn panel(&mut self, ui: &mut egui::Ui, c: &Catalog, p: &Passage) -> Option<Passage> {
        let (Some(ix), Some(lex)) = (index(), lexicon()) else {
            ui.label("Search index missing or out of date. Rebuild STEP assets from the pinned manifest (see STEP.md).");
            return None;
        };
        ui.small("STEP brief lexicons | CC BY 4.0")
            .on_hover_text(format!(
                "Tyndale House / STEPBible.org | 5de0a47f35f0\nPack {}",
                lex.revision
            ));
        if let Some(key) = self.detail.clone() {
            if ui.button("Back to results").clicked() {
                self.detail = None;
                return None;
            }
            ui.heading(format!(
                "{} | {key}",
                if key.starts_with('G') {
                    "TBESG"
                } else {
                    "TBESH"
                }
            ));
            let Some(raw) = ix.dictionary(&key) else {
                ui.label("Missing dictionary record.");
                return None;
            };
            let fields: Vec<_> = raw.split('\t').collect();
            ui.label(format!(
                "{} | {} | {}",
                display(fields[3]),
                fields[4],
                fields[5]
            ));
            ui.label(fields[6]);
            ui.collapsing("Full source record", |ui| {
                ui.label(raw);
            });
            let Some(&span) = ix.keys.get(&key) else {
                ui.label("No exact tagged occurrences for this ID.");
                return None;
            };
            if !matches!(p.edition.as_str(), "ASV" | "WEB") {
                ui.label("Choose ASV or WEB to follow numbered links.");
                return None;
            }
            ui.small(format!(
                "{} source rows | NRSV numbering to {} | No word alignment",
                span[1], p.edition
            ));
            pages(ui, &mut self.occ_page, span[1]);
            for n in (self.occ_page * 12..span[1]).take(12) {
                let i = Postings(ix.links).get(span, n)?;
                let id = ix.line(i).split('\t').next()?;
                let dest = ix
                    .passage(ix.address(i), &p.edition)
                    .filter(|v| c.lookup(v).is_some());
                if ui
                    .add_enabled(dest.is_some(), Button::new(format!("Open {id}")))
                    .on_hover_text(ix.line(i))
                    .clicked()
                {
                    return dest;
                }
            }
        } else {
            ui.label("Headword, transliteration, gloss or Strong ID");
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.query)
                        .desired_width(ui.available_width())
                        .hint_text("Try logos or H0430G"),
                )
                .changed()
            {
                self.page = 0;
            }
            ui.horizontal_wrapped(|ui| {
                for (scope, name) in [
                    (Scope::Both, "Both"),
                    (Scope::HebrewAramaic, "Hebrew / Aramaic"),
                    (Scope::Greek, "Greek"),
                ] {
                    if ui.selectable_value(&mut self.scope, scope, name).clicked() {
                        self.page = 0;
                    }
                }
            });
            if self.query.trim().is_empty() {
                ui.weak("22,717 indexed entries");
                return None;
            }
            let results = lex.find(&tokens(&self.query), self.scope);
            ui.label(format!("{} matching entries", results.len()));
            pages(ui, &mut self.page, results.len());
            for &id in results.iter().skip(self.page * 12).take(12) {
                let gloss = ix.dictionary(id)?.split('\t').nth(6)?;
                if ui.button(format!("{id} | {gloss}")).clicked() {
                    self.detail = Some(id.to_owned());
                    self.occ_page = 0;
                }
            }
        }
        None
    }
}
fn pages(ui: &mut egui::Ui, page: &mut usize, len: usize) {
    *page = (*page).min(len.saturating_sub(1) / 12);
    if len > 12 {
        ui.horizontal_wrapped(|ui| {
            if *page > 0 && ui.button("Previous").clicked() {
                *page -= 1;
            }
            ui.label(format!("{}/{}", *page + 1, len.div_ceil(12)));
            if (*page + 1) * 12 < len && ui.button("Next").clicked() {
                *page += 1;
            }
        });
    }
}
#[test]
fn indexed_resources() {
    let now = std::time::Instant::now();
    let lex = lexicon().unwrap();
    eprintln!("lexicon open {:?}", now.elapsed());
    let now = std::time::Instant::now();
    let hits = lex.find(&tokens("word"), Scope::Both);
    eprintln!("resource word {:?} hits {}", now.elapsed(), hits.len());
    assert_eq!(hits.len(), 17);
    assert_eq!(lex.find(&tokens("word"), Scope::Greek).len(), 2);
    assert_eq!(lex.find(&tokens("logos word"), Scope::Greek), ["G3056"]);
    assert!(lex.find(&tokens("logos"), Scope::HebrewAramaic).is_empty());
    let ix = index().unwrap();
    for key in &lex.ids {
        assert!(ix.dictionary(key).is_some());
    }
    let now = std::time::Instant::now();
    let span = ix.keys["G3056"];
    let n = Postings(ix.links)
        .hits(span)
        .filter(|&i| ix.line(i).contains("G3056"))
        .count();
    eprintln!("lemma G3056 {:?} rows {n}", now.elapsed());
    assert_eq!(n, span[1]);
}
