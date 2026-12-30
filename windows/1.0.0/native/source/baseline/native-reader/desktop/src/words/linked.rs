use super::*;

enum Relation<'a> {
    Direct(&'a Passage, &'a str),
    Personal(&'a str, &'a str),
    SameLemma(usize, &'a str, &'a Index),
}

fn reference(p: &Passage) -> String {
    format!("{} {} {}:{}", p.edition, p.book, p.chapter, p.verse)
}

fn witness(ix: &Index, i: usize) -> String {
    let fields: Vec<_> = ix.line(i).split('\t').collect();
    let source = if ix.address(i) >> 24 >= 39 {
        format!(
            "TAGNT {}",
            fields
                .get(5)
                .filter(|s| !s.is_empty())
                .unwrap_or(&"witness unspecified")
        )
    } else {
        "TAHOT".into()
    };
    format!("{} | {source}", fields[0])
}

impl Relation<'_> {
    fn show(self, ui: &mut egui::Ui, p: &Passage, c: &Catalog) -> Option<(Passage, Option<usize>)> {
        let origin = reference(p);
        match self {
            Self::Direct(dest, path) => {
                let clicked = ui.button(format!("Follow {}", reference(dest))).clicked();
                ui.small(format!("Direct reference from {origin} | {path}"));
                clicked.then(|| (dest.clone(), None))
            }
            Self::Personal(kind, value) => {
                ui.small(format!("My {kind} | {origin}"));
                ui.label(value);
                None
            }
            Self::SameLemma(j, key, ix) => {
                let dest = ix
                    .passage(ix.address(j), &p.edition)
                    .filter(|v| c.lookup(v).is_some());
                let label = dest
                    .as_ref()
                    .map(reference)
                    .unwrap_or_else(|| "No matching verse number".into());
                let clicked = ui
                    .add_enabled(
                        dest.is_some(),
                        Button::new(format!("Occurrence {}", witness(ix, j))),
                    )
                    .on_hover_text(ix.line(j))
                    .clicked();
                ui.small(format!("STEP {key} | {label}"));
                dest.filter(|_| clicked).map(|v| (v, Some(j)))
            }
        }
    }
}

impl Reader {
    pub(crate) fn linked_scripture(&mut self, ui: &mut egui::Ui, _anchor: &str) -> Option<PanelJump> {
        let p = &self.current;
        let links = self.refs.links.targets(&self.catalog, p);
        ui.strong(format!("Direct references ({})", links.len()));
        if links.is_empty() {
            ui.small("No outgoing links. Import a collection in Cross-references.");
        }
        let path = self
            .library
            .collection(&p.edition)
            .unwrap_or("Local collection");
        egui::ScrollArea::vertical()
            .id_salt("direct-links")
            .max_height(125.)
            .show(ui, |ui| {
                for target in &links {
                    match &target.result {
                        Ok((dest, end)) => {
                            if dest != end {
                                ui.small(format!("{} (range start)", target.label));
                            }
                            if let Some((v, _)) =
                                Relation::Direct(dest, path).show(ui, p, &self.catalog)
                            {
                                return Some(PanelJump::Other(v));
                            }
                        }
                        Err(error) => {
                            ui.add_enabled(false, Button::new(&target.label));
                            ui.small(*error);
                        }
                    }
                }
                None
            })
            .inner
            .or_else(|| {
                let note = self.study.margin(p);
                let tags = self.study.saved_tags(p);
                ui.separator();
                ui.collapsing(
                    format!(
                        "My notes and tags ({})",
                        tags.len() + usize::from(!note.is_empty())
                    ),
                    |ui| {
                        if !note.is_empty() {
                            let _ = Relation::Personal("note", &note).show(ui, p, &self.catalog);
                        }
                        for tag in tags {
                            let _ = Relation::Personal("tag", tag).show(ui, p, &self.catalog);
                        }
                        if ui.button("Open verse annotations").clicked() {
                            self.workspace.drawer = true;
                            self.workspace.open_notes();
                        }
                    },
                );
                ui.separator();
                ui.strong("Same lemma | STEP · NRSV numbers only");
                if !matches!(p.edition.as_str(), "ASV" | "WEB") {
                    ui.label("Source links require ASV or WEB.");
                    return None;
                }
                let Some(ix) = index() else {
                    ui.label("STEP unavailable");
                    return None;
                };
                let range = ix.range(p);
                if range.is_empty() {
                    ui.label("No equal-number source verse.");
                    return None;
                }
                let s = &mut self.workspace.words;
                ui.horizontal_wrapped(|ui| {
                    for i in range.clone() {
                        let fields: Vec<_> = ix.line(i).split('\t').collect();
                        let nt = ix.address(i) >> 24 >= 39;
                        let tag = if nt {
                            fields[3].split('=').next().unwrap()
                        } else {
                            fields[4]
                        };
                        for key in ids(tag) {
                            let form = display(fields[1].split(" (").next().unwrap());
                            if ui
                                .selectable_label(
                                    s.selected == Some(i) && s.key == key,
                                    format!("{key} {form}"),
                                )
                                .on_hover_text(witness(ix, i))
                                .clicked()
                            {
                                *s = State {
                                    selected: Some(i),
                                    key: key.into(),
                                    ..Default::default()
                                };
                            }
                        }
                    }
                });
                let Some(i) = s.selected.filter(|i| range.contains(i)) else {
                    ui.label("Choose a tagged source token. English words are unaligned.");
                    return None;
                };
                let Some(&span) = ix.keys.get(&s.key) else {
                    ui.label("Select a lemma above.");
                    return None;
                };
                ui.label(format!(
                    "{} | {} | {} indexed rows including this token and variants",
                    witness(ix, i),
                    s.key,
                    span[1]
                ));
                s.page = s.page.min(span[1].saturating_sub(1) / 16);
                ui.horizontal(|ui| {
                    if s.page > 0 && ui.button("Previous").clicked() {
                        s.page -= 1;
                    }
                    ui.label(format!("Page {}", s.page + 1));
                    if (s.page + 1) * 16 < span[1] && ui.button("More").clicked() {
                        s.page += 1;
                    }
                });
                for n in (s.page * 16..span[1]).take(16) {
                    let j = ix.post(span, n);
                    if j == i {
                        continue;
                    }
                    if let Some((v, id)) =
                        Relation::SameLemma(j, &s.key, ix).show(ui, p, &self.catalog)
                    {
                        return Some(match id {
                            Some(ordinal)=>PanelJump::Word(WordJump{destination:v,ordinal,page:None}),
                            None=>PanelJump::Other(v),
                        });
                    }
                }
                None
            })
    }
}

#[test]
fn linked_navigation() {
    let dir = std::env::temp_dir().join(format!(
        "bd-links-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let mut r = Reader::startup(dir.join("reading.state")).unwrap();
    let path = dir.join("synthetic.tsv");
    std::fs::write(&path, "edition\tfrom\tto\nASV\tGenesis 1:1\tJohn 1:1\n").unwrap();
    r.library
        .links(&r.journal, "ASV", path.to_str().unwrap())
        .unwrap();
    r.restore_links();
    let click = test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    r.workspace.desk = true;
    click(&mut r, "Linked Scripture");
    click(&mut r, "Follow ASV John");
    assert_eq!(reference(&r.current), "ASV John 1:1");
    click(&mut r, "Back one passage");
    click(&mut r, "H0430G ");
    click(&mut r, "Occurrence Gen.1.2#10");
    assert_eq!(reference(&r.current), "ASV Genesis 1:2");
    click(&mut r, "Back one passage");
    assert_eq!(reference(&r.current), "ASV Genesis 1:1");
}
