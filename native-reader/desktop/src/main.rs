#![cfg_attr(windows, windows_subsystem = "windows")]
mod backup;
mod bundled;
mod documents;
mod library;
mod modules;
mod prayer;
mod preferences;
mod references;
mod step_index;
mod study;
mod words;
mod workspace;
use bibledesk_native_reader::{Passage, catalog::Catalog, remember};
use eframe::egui::{self, Button, RichText};
use std::{env, io, path::PathBuf};

struct Reader {
    recovery_path: String,
    backup_path: String,
    backup_requested: bool,
    documents: documents::Editor,
    atlas: prayer::Atlas,
    preferences: preferences::Preferences,
    modules: modules::Modules,
    font_size: f32,
    files: bool,
    library: library::Library,
    refs: references::References,
    workspace: workspace::Workspace,
    catalog: Catalog,
    study: study::Study,
    current: Passage,
    journal: PathBuf,
    error: Option<String>,
    source: String,
    query: String,
    results: Option<Vec<Passage>>,
}

impl Reader {
    fn open(journal: PathBuf) -> io::Result<Self> {
        Self::load(journal, String::new())
    }
    fn load(journal: PathBuf, source: String) -> io::Result<Self> {
        if journal
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("tsv"))
        {
            return Err(io::Error::other(
                "Use a separate .state file for the journal",
            ));
        }
        let catalog = workspace::edition(&source)?;
        Self::from_catalog(journal, source, catalog)
    }
    fn from_catalog(journal: PathBuf, source: String, catalog: Catalog) -> io::Result<Self> {
        let current = match catalog.resume(&journal)? {
            Some(r) => r.address.clone(),
            None => {
                let first = catalog.first().expect("demo includes an opening passage");
                remember(&journal, &first.address)?;
                first.address.clone()
            }
        };
        let mut reader = Self {
            recovery_path: String::new(),
            backup_path: String::new(),
            backup_requested: false,
            documents: Default::default(),
            atlas: Default::default(),
            modules: modules::Modules::open(&journal, &catalog, &current.edition),
            font_size: 20.,
            preferences: preferences::Preferences::open(&journal),
            files: false,
            library: library::Library::open(&journal),
            refs: Default::default(),
            workspace: workspace::Workspace::new(&catalog),
            catalog,
            study: study::Study::open(&journal, &current),
            current,
            journal,
            error: None,
            source,
            query: String::new(),
            results: None,
        };
        reader.font_size = reader.preferences.active.size;
        let choice = reader.preferences.active.compare.clone();
        if !choice.is_empty() {
            if let Ok(other) = workspace::edition(&choice) {
                let same = other
                    .first()
                    .is_some_and(|r| r.address.edition == reader.current.edition);
                if !same {
                    if !matches!(choice.as_str(), "ASV" | "WEB") {
                        reader.workspace.path = choice;
                    }
                    reader.workspace.comparison = Some(other);
                }
            }
        }
        reader.workspace.desk = std::fs::read(reader.journal.with_extension("state.view.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or(false);
        reader.restore_links();
        reader.restore_evidence();
        Ok(reader)
    }

    fn navigate(&mut self, destination: Passage) {
        self.visit(destination, true);
    }
    fn visit(&mut self, destination: Passage, forward: bool) {
        if self.catalog.lookup(&destination).is_none() {
            self.error = Some("Passage unavailable".into());
            return;
        }
        match remember(&self.journal, &destination) {
            Ok(()) => {
                if !forward {
                    self.refs.history.pop();
                } else if self.current != destination {
                    if self.refs.history.len() == 100 {
                        self.refs.history.remove(0);
                    }
                    self.refs.history.push(self.current.clone());
                }
                self.modules.reset();
                self.current = destination;
                self.workspace.reveal();
                self.error = None;
            }
            Err(e) => self.error = Some(format!("Could not save position. {e}")),
        }
    }
}

impl eframe::App for Reader {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.render(ui);
        let p = &self.current;
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Title(format!(
                "BibleDesk Review - {} {} {}:{}",
                p.edition, p.book, p.chapter, p.verse
            )));
    }
}

impl Reader {
    fn query_controls(&mut self, ui: &mut egui::Ui, compact: bool) {
        let label = ui.label("Find / jump");
        let entry = ui
            .add(
                egui::TextEdit::singleline(&mut self.query)
                    .id(egui::Id::unique("reader-query"))
                    .hint_text("Words or John 3:16")
                    .char_limit(160)
                    .desired_width(if compact { 165. } else { 270. }),
            )
            .labelled_by(label.id);
        if ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::CTRL, egui::Key::F)
                || i.consume_key(egui::Modifiers::CTRL, egui::Key::G)
        }) {
            entry.request_focus();
        }
        if entry.changed() {
            self.results = None;
        }
        let enter = entry.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Go to verse").clicked() || (enter && self.query.contains(':')) {
            self.lookup_reference();
        }
        if ui
            .button("Search")
            .on_hover_text("Prefix = for indexed whole words, e.g. =beginning God")
            .clicked()
            || (enter && !self.query.contains(':'))
        {
            self.error = None;
            self.preferences.remember(&self.query);
            self.results = Some(
                self.query
                    .strip_prefix('=')
                    .and_then(|q| words::full_text(&self.catalog, q))
                    .unwrap_or_else(|| self.catalog.search(self.query.trim_start_matches('='))),
            );
        }
        if ui.button("Clear").clicked() {
            self.query.clear();
            self.error = None;
            self.results = None;
        }
    }
    fn query_results(&mut self, ui: &mut egui::Ui, compact: bool) {
        if !self.preferences.recent.is_empty() {
            ui.menu_button("Recent searches", |ui| {
                for q in &self.preferences.recent {
                    if ui.button(q).clicked() {
                        self.query = q.clone();
                        self.results = None;
                        ui.close();
                    }
                }
            });
        }
        let mut hit = None;
        if let Some(results) = &self.results {
            if results.is_empty() {
                ui.label("No matches. Try a word or a book ID.");
            }
            if results.len() > 50 {
                ui.label("First 50 matches. Refine your search to see others.");
            }
            egui::ScrollArea::vertical()
                .id_salt("matches")
                .max_height(if compact { 75. } else { 115. })
                .show(ui, |ui| {
                    for p in results.iter().take(50) {
                        let preview: String = self
                            .catalog
                            .lookup(p)
                            .unwrap()
                            .text
                            .chars()
                            .take(55)
                            .collect();
                        if ui
                            .selectable_label(
                                p == &self.current,
                                format!("{} {}:{}   {}", p.book, p.chapter, p.verse, preview),
                            )
                            .clicked()
                        {
                            hit = Some(p.clone());
                        }
                    }
                });
        }
        if let Some(p) = hit {
            self.results = None;
            self.navigate(p);
        }
    }
    fn primary_navigation(&mut self, ui: &mut egui::Ui) {
        let navy = egui::Color32::from_rgb(20, 34, 52);
        let gold = egui::Color32::from_rgb(225, 190, 126);
        let light = egui::Color32::from_rgb(229, 235, 243);
        egui::Panel::left("main-navigation").resizable(false).exact_size(180.)
            .frame(egui::Frame::new().fill(navy).inner_margin(12.))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 9.;
                ui.add_space(9.);
                ui.label(RichText::new("BibleDesk").size(24.).strong().color(light));
                ui.label(RichText::new("LOCAL STUDY").size(10.).strong().color(gold));
                ui.add_space(18.);
                let dest = |ui: &mut egui::Ui, name: &str, active: bool| {
                    let button = Button::new(RichText::new(name).size(15.).color(light)).fill(if active { egui::Color32::from_rgb(46, 67, 89) } else { navy });
                    ui.add_sized([ui.available_width(),36.],button).clicked()
                };
                if dest(ui,"Read",true) { self.workspace.drawer=false; self.workspace.reveal(); }
                if dest(ui,"Notebook",false) { self.show_study(); }
                if dest(ui,"Prayer Atlas",false) { self.atlas.open(&self.journal); }
                ui.add_enabled(false,Button::new("Church · preview")).on_hover_text("Church workspace is planned, not available in this local build.");
                if dest(ui,"Library",false) { self.library.visible=true; }
                if dest(ui,"Settings",false) { self.preferences.begin(); }
                ui.separator();
                if dest(ui,"Documents",false) { self.documents.open(&self.journal); }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT),|ui| {
                    ui.label(RichText::new("Your study stays local").size(11.).color(light));
                    ui.label(RichText::new("PRIVATE WORKSPACE").size(10.).color(gold));
                });
            });
    }
    fn render(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().frame(egui::Frame::new().fill(egui::Color32::from_rgb(28, 43, 60)).inner_margin(8.)).show(ui, |ui| {
            ui.style_mut().visuals = egui::Visuals::dark();
            self.workspace.nav_rail = false;
            ui.spacing_mut().button_padding = egui::vec2(7., 4.);
            if self.settings_panel(ui)
                || self.tags_panel(ui)
                || self.study_panel(ui)
                || self.library_panel(ui)
            {
                return;
            }
            if self.atlas.panel(ui, &self.current, &self.catalog) {
                if let Some(target) = self.atlas.take_jump() {
                    self.atlas = prayer::Atlas::default();
                    self.navigate(target);
                }
                return;
            }
            if self.documents_panel(ui) || self.desk(ui) {
                return;
            }
            self.workspace.nav_rail = ui.available_width() >= 1080. && !self.workspace.focus;
            if self.workspace.nav_rail { self.primary_navigation(ui); }
            let compact = ui.available_width() < 740.;
            ui.horizontal_wrapped(|ui| {
                self.query_controls(ui, compact);
                ui.separator();
                ui.label("Edition");
                ui.strong(&self.current.edition);
                let asv = ui.button("Read ASV").clicked();
                let web = ui.button("Read WEB").clicked();
                ui.toggle_value(&mut self.files, "Add translation");
                let mut import = false;
                let mut demo = false;
                if self.files {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.source)
                            .hint_text("Translation .tsv path")
                            .desired_width(220.),
                    );
                    import = ui.button("Import").clicked();
                    demo = ui.button("Demo").clicked();
                }
                if !self.workspace.nav_rail && ui.button("Imports").clicked() {
                    self.library.visible = true;
                }
                if import || demo || asv || web {
                    let path = self.source.trim().trim_matches('"').to_owned();
                    if import && path.is_empty() {
                        self.error = Some("Enter a local TSV path first".into());
                    } else {
                        match Self::load(
                            self.journal.clone(),
                            if asv {
                                "ASV".into()
                            } else if web {
                                "WEB".into()
                            } else if demo {
                                String::new()
                            } else {
                                path
                            },
                        ) {
                            Ok(reader) => {
                                if let Err(e) = self.select(reader) {
                                    self.error = Some(e.to_string());
                                }
                            }
                            Err(e) => self.error = Some(format!("Could not import. {e}")),
                        }
                    }
                }
                ui.separator();
                if !self.workspace.nav_rail {
                    if ui.button("Bookmarks and notes").clicked() { self.show_study(); }
                    if ui.button("Settings").clicked() { self.preferences.begin(); }
                }
            });
            if let Some(message) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            ui.separator();
            self.query_results(ui, compact);
            ui.separator();
            self.references(ui);
            self.inspect(ui);
            self.chapter_view(ui);
        });
    }
}

// Reader is replaced on edition changes. The session owns the lock across them.
struct Session {
    reader: Reader,
    _guard: bibledesk_native_reader::profile_lock::ProfileLock,
}
impl Session {
    fn open(custom: Option<PathBuf>, source: Option<String>) -> io::Result<Self> {
        let explicit = custom.is_some();
        let journal = match custom {
            Some(path) => path,
            None => {
                let root = PathBuf::from(
                    env::var_os("LOCALAPPDATA")
                        .ok_or_else(|| io::Error::other("Local application data unavailable"))?,
                );
                if !root.is_absolute() {
                    return Err(io::Error::other("Expected an absolute profile path"));
                }
                let dir = root.join("BibleDesk Review");
                std::fs::create_dir_all(&dir)?;
                dir.join("reading.state")
            }
        };
        let guard = bibledesk_native_reader::profile_lock::ProfileLock::acquire(&journal)?;
        let reader = match source {
            Some(path) => Reader::load(journal, path)?,
            None if explicit => Reader::open(journal)?,
            None => Reader::startup(journal)?,
        };
        Ok(Self {
            reader,
            _guard: guard,
        })
    }
}
struct Startup(Result<Session, io::Error>);
impl eframe::App for Startup {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        match &mut self.0 {
            Ok(session) => {
                eframe::App::ui(&mut session.reader, ui, frame);
                if std::mem::take(&mut session.reader.backup_requested) {
                    session.reader.preferences.notice = match session.backup() {
                        Ok(path) => {
                            session.reader.backup_path = path.display().to_string();
                            format!("Backup verified at {}", path.display())
                        }
                        Err(e) => format!("Backup failed. {e}"),
                    };
                    ui.ctx().request_repaint();
                }
            }
            Err(error) => {
                ui.heading("BibleDesk could not open this profile");
                ui.label(error.to_string());
                if ui.button("Close").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let session = Session::open(
        env::args_os().nth(1).map(PathBuf::from),
        env::args_os()
            .nth(2)
            .map(|s| s.to_string_lossy().into_owned()),
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900., 780.])
            .with_min_inner_size([540., 650.]),
        ..Default::default()
    };
    eframe::run_native(
        "BibleDesk",
        options,
        Box::new(move |cc| {
            words::fonts(&cc.egui_ctx);
            Ok(Box::new(Startup(session)))
        }),
    )?;
    Ok(())
}

#[test]
fn render_and_reopen() {
    let path = env::temp_dir().join(format!(
        "bibledesk-window-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut reader = Reader::open(path.clone()).unwrap();
    let ctx = egui::Context::default();
    let frame = ctx.run_ui(Default::default(), |ui| reader.render(ui));
    assert!(!frame.shapes.is_empty());
    frame.drop_without_applying_deltas();
    let next = reader
        .catalog
        .next(&reader.current)
        .unwrap()
        .address
        .clone();
    reader.navigate(next.clone());
    drop(reader);
    assert_eq!(Reader::open(path.clone()).unwrap().current, next);
    std::fs::remove_file(path).unwrap();
}
#[test]
fn import_search_click_and_resume() {
    use egui::{Event, PointerButton, RawInput};
    let ctx = egui::Context::default();
    let journal = env::temp_dir().join(format!(
        "reader-click-{}-{}.state",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut reader = Reader::open(journal.clone()).unwrap();
    let wide = std::cell::Cell::new(false);
    let click = |reader: &mut Reader, label: &str| {
        let frame = |reader: &mut Reader, events| {
            ctx.run_ui(
                RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        if wide.get() {
                            egui::vec2(1200., 800.)
                        } else {
                            egui::vec2(660., 660.)
                        },
                    )),
                    ..Default::default()
                },
                |ui| reader.render(ui),
            )
        };
        frame(reader, vec![]).drop_without_applying_deltas();
        let output = frame(reader, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with(label) => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .or_else(|| {
                let alias = match label { "Imports" => "Library", "Bookmarks and notes" => "Notebook", _ => return None };
                output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == alias => Some(t.pos+t.galley.size()*0.5), _=>None,
                })
            })
            .unwrap_or_else(|| panic!("Missing control {label}"));
        output.drop_without_applying_deltas();
        for pressed in [true, false] {
            frame(
                reader,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
    };
    click(&mut reader, "Add translation");
    reader.source = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/workshop.tsv").into();
    click(&mut reader, "Import");
    assert_eq!(reader.current.edition, "Workshop", "{:?}", reader.error);
    reader.query = "Note 1:3".into();
    click(&mut reader, "Go to verse");
    assert_eq!(reader.current.verse, 3);
    click(&mut reader, "Cross-references");
    reader.refs.path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/links.tsv").into();
    click(&mut reader, "Load links");
    click(&mut reader, "Visit Field Notes");
    assert_eq!(reader.current.book, "Field Notes");
    click(&mut reader, "Visit Notebook");
    assert_eq!(reader.current.verse, 1);
    click(&mut reader, "Go back");
    assert_eq!(reader.current.book, "Field Notes");
    click(&mut reader, "Go back");
    assert_eq!(reader.current.verse, 3);
    assert_eq!(reader.current.edition, "Workshop");
    click(&mut reader, "Cross-references");
    click(&mut reader, "Go back");
    assert_eq!(reader.current.verse, 1);
    click(&mut reader, "3   The red");
    assert!(reader.workspace.drawer);
    click(&mut reader, "Dismiss");
    assert!(!reader.workspace.drawer);
    assert_eq!(reader.current.verse, 3);
    reader.workspace.path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/studio.tsv").into();
    click(&mut reader, "Compare file");
    let other = reader.workspace.comparison.as_ref().unwrap();
    assert_eq!(
        other
            .lookup(&Passage::new("Notebook", 1, 3, "Studio").unwrap())
            .unwrap()
            .text,
        "A scarlet kite leaned sideways."
    );
    assert_eq!(reader.current.edition, "Workshop");
    click(&mut reader, "Later chapter");
    assert_eq!(reader.current.book, "Field Notes");
    assert_eq!(reader.current.chapter, 2);
    click(&mut reader, "Earlier chapter");
    assert_eq!(reader.current.verse, 1);
    click(&mut reader, "Hide");
    assert!(reader.workspace.comparison.is_none());
    reader.query = "kite".into();
    click(&mut reader, "Search");
    assert_eq!(reader.results.as_ref().unwrap().len(), 2);
    click(&mut reader, "Notebook 1:3");
    assert_eq!(reader.current.verse, 3);
    click(&mut reader, "Next");
    assert_eq!(reader.current.book, "Field Notes");
    let saved = reader.current.clone();
    click(&mut reader, "Demo");
    assert_eq!(reader.current.edition, "demo");
    click(&mut reader, "Import");
    assert_eq!(reader.current, saved);
    assert_eq!(
        Reader::load(journal.clone(), reader.source.clone())
            .unwrap()
            .current,
        saved
    );
    let source = reader.source.clone();
    click(&mut reader, "Bookmarks and notes");
    click(&mut reader, "Add bookmark");
    reader.set_draft("First synthetic note");
    click(&mut reader, "Save note");
    assert_eq!(reader.saved_note(), "First synthetic note");
    reader.set_draft("Edited synthetic note");
    click(&mut reader, "Back to reader");
    click(&mut reader, "Save note");
    assert_eq!(reader.saved_note(), "Edited synthetic note");
    click(&mut reader, "Back to reader");
    click(&mut reader, "Previous");
    assert_ne!(reader.current, saved);
    drop(reader);
    let mut reader = Reader::startup(journal.clone()).unwrap();
    assert_eq!(reader.current.edition, "Workshop");
    assert_eq!(reader.refs.links.len(), 2);
    click(&mut reader, "Imports");
    click(&mut reader, "Reload links Workshop");
    assert_eq!(reader.refs.links.len(), 2);
    click(&mut reader, "Bookmarks and notes");
    click(&mut reader, "Find note, reference or edition");
    let mut raw = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(660., 660.),
        )),
        ..Default::default()
    };
    raw.events.push(Event::Text("SYNTHETIC".into()));
    ctx.run_ui(raw, |ui| reader.render(ui))
        .drop_without_applying_deltas();
    click(&mut reader, "Bookmarks only");
    click(&mut reader, "Bookmark | Field Notes");
    assert_eq!(reader.current, saved);
    assert_eq!(reader.saved_note(), "Edited synthetic note");
    click(&mut reader, "Bookmarks and notes");
    click(&mut reader, "Remove bookmark");
    click(&mut reader, "No matching saved passages");
    click(&mut reader, "Reset filters");
    click(&mut reader, "Note | Field Notes");
    assert_eq!(reader.saved_note(), "Edited synthetic note");
    let before = std::fs::read(journal.with_extension("state.study")).unwrap();
    click(&mut reader, "Bookmarks and notes");
    click(&mut reader, "Highlight verse");
    click(&mut reader, "Export all saved notes");
    let export = reader.study.exported.clone().unwrap();
    assert_eq!(
        std::fs::read_to_string(&export).unwrap(),
        "Field Notes 2:5 (Workshop)\nEdited synthetic note\n\n"
    );
    std::fs::remove_file(export).unwrap();
    drop(reader);
    let mut reader = Reader::startup(journal.clone()).unwrap();
    assert!(reader.study.highlighted(&saved));
    assert!(!reader.study.highlighted(&Passage {
        edition: "Other".into(),
        ..saved.clone()
    }));
    click(&mut reader, "Bookmarks and notes");
    click(&mut reader, "Remove highlight");
    assert!(
        !Reader::startup(journal.clone())
            .unwrap()
            .study
            .highlighted(&saved)
    );
    click(&mut reader, "Back to reader");
    std::fs::remove_file(journal.with_extension("state.highlights.json")).unwrap();
    let position = std::fs::read(&journal).unwrap();
    click(&mut reader, "Imports");
    reader.modules.fixture_path(
        0,
        concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/commentary.tsv"),
    );
    click(&mut reader, "Load commentary");
    reader.modules.fixture_path(
        1,
        concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/glossary.tsv"),
    );
    click(&mut reader, "Load glossary");
    assert_eq!(reader.modules.counts(), (2, 2));
    click(&mut reader, "Return to reader");
    drop(reader);
    let mut reader = Reader::startup(journal.clone()).unwrap();
    assert_eq!(reader.current, saved);
    assert_eq!(reader.modules.counts(), (2, 2));
    click(&mut reader, "Bookmarks and notes");
    reader.set_draft("Unsaved test draft");
    click(&mut reader, "Commentary and glossary");
    click(&mut reader, "The field log records");
    click(&mut reader, "pond");
    click(&mut reader, "A small body of water");
    click(&mut reader, "Commentary and glossary");
    click(&mut reader, "Discard edits");
    click(&mut reader, "Back to reader");
    assert_eq!(reader.saved_note(), "Edited synthetic note");
    click(&mut reader, "Imports");
    assert_eq!(position, std::fs::read(&journal).unwrap());
    click(&mut reader, "Return to reader");
    wide.set(true);
    if !reader.workspace.controls {
        click(&mut reader, "Compare / size");
    }
    click(&mut reader, "Study workspace");
    click(&mut reader, "Edited synthetic note");
    click(&mut reader, "Commentary");
    click(&mut reader, "The field log records");
    click(&mut reader, "Notebook");
    assert_eq!(reader.current.book, "Notebook");
    click(&mut reader, "History");
    click(&mut reader, "Field Notes 2:5");
    assert_eq!(reader.current, saved);
    click(&mut reader, "Focus");
    assert!(reader.workspace.focus);
    click(&mut reader, "Exit focus");
    click(&mut reader, "Close workspace");
    wide.set(false);
    click(&mut reader, "Imports");
    click(&mut reader, "Browse commentary");
    click(&mut reader, "Find a reference or comment");
    let mut filter = RawInput::default();
    filter.events.push(Event::Text("BEFORE LANDING".into()));
    ctx.run_ui(filter, |ui| reader.render(ui))
        .drop_without_applying_deltas();
    click(&mut reader, "Study Notebook 1:3");
    assert_eq!(reader.current.book, "Notebook");
    assert_eq!(reader.current.verse, 3);
    click(&mut reader, "The notebook describes");
    click(&mut reader, "Back to reader");
    click(&mut reader, "Go back");
    assert_eq!(reader.current, saved);
    click(&mut reader, "Imports");
    let position = std::fs::read(&journal).unwrap();
    click(&mut reader, "Open glossary");
    click(&mut reader, "A lightweight frame");
    click(&mut reader, "Back to reader");
    click(&mut reader, "Imports");
    click(&mut reader, "Forget glossary");
    click(&mut reader, "Forget commentary");
    assert_eq!(reader.modules.counts(), (0, 0));
    click(&mut reader, "Return to reader");
    assert_eq!(
        before,
        std::fs::read(journal.with_extension("state.study")).unwrap()
    );
    assert_eq!(position, std::fs::read(&journal).unwrap());
    std::fs::remove_file(journal.with_extension("state.modules.json")).unwrap();
    let study_path = journal.with_extension("state.study");
    let snapshot = std::fs::read(&study_path).unwrap();
    click(&mut reader, "Imports");
    click(&mut reader, "Forget links Workshop");
    assert!(reader.refs.links.is_empty());
    click(&mut reader, "Forget edition Workshop");
    assert_eq!(reader.current.edition, "ASV");
    assert_eq!(
        Reader::startup(journal.clone()).unwrap().current.edition,
        "ASV"
    );
    if !reader.files {
        click(&mut reader, "Add translation");
    }
    reader.source = source.clone();
    click(&mut reader, "Import");
    assert_eq!(reader.current, saved);
    assert_eq!(reader.saved_note(), "Edited synthetic note");
    assert!(reader.refs.links.is_empty());
    assert_eq!(snapshot, std::fs::read(&study_path).unwrap());
    click(&mut reader, "Read WEB");
    click(&mut reader, "Imports");
    click(&mut reader, "Open Workshop");
    assert_eq!(reader.current, saved);
    std::fs::remove_file(study_path).unwrap();
    if !reader.files {
        click(&mut reader, "Add translation");
    }
    reader.source = "missing-file.tsv".into();
    click(&mut reader, "Import");
    assert!(reader.error.is_some());
    assert_eq!(reader.current, saved);
    click(&mut reader, "Read ASV");
    assert_eq!(reader.current.book, "Genesis");
    reader.query = "=beginning God".into();
    click(&mut reader, "Search");
    assert_eq!(reader.results.as_ref().unwrap().len(), 12);
    click(&mut reader, "Clear");
    if !reader.files {
        click(&mut reader, "Compare / size");
    }
    click(&mut reader, "WEB");
    assert_eq!(
        reader
            .workspace
            .comparison
            .as_ref()
            .unwrap()
            .first()
            .unwrap()
            .address
            .edition,
        "WEB"
    );
    wide.set(true);
    if !reader.workspace.controls {
        click(&mut reader, "Compare / size");
    }
    click(&mut reader, "Study workspace");
    assert!(Reader::startup(journal.clone()).unwrap().workspace.desk);
    click(&mut reader, "Lexicons");
    reader.workspace.resources.query = "logos".into();
    click(&mut reader, "Greek");
    click(&mut reader, "G3056 |");
    click(&mut reader, "Open Mat.5.32#13");
    assert_eq!(
        reader.current,
        Passage::new("Matthew", 5, 32, "ASV").unwrap()
    );
    click(&mut reader, "Back one passage");
    assert_eq!(
        reader.current,
        Passage::new("Genesis", 1, 1, "ASV").unwrap()
    );
    click(&mut reader, "Back to results");
    click(&mut reader, "G3056 |");
    click(&mut reader, "Word study");
    click(&mut reader, "\u{05dd}\u{05d9}\u{05d4}\u{05dc}\u{05d0}");
    click(&mut reader, "H0430G |");
    click(&mut reader, "Next hit Gen.1.2#10");
    assert_eq!(reader.current.verse, 2);
    assert!(reader.workspace.words.selected.is_some());
    click(&mut reader, "Next book: Exodus");
    assert_eq!(
        reader.current,
        Passage::new("Exodus", 1, 17, "ASV").unwrap()
    );
    click(&mut reader, "Back one passage");
    assert_eq!(
        reader.current,
        Passage::new("Genesis", 1, 2, "ASV").unwrap()
    );
    click(&mut reader, "John 1:1");
    assert_eq!(reader.current.book, "John");
    click(&mut reader, "\u{03b8}\u{03b5}");
    click(&mut reader, "Next hit Jhn.1.1#14");
    click(&mut reader, "Next hit Jhn.1.2#07");
    assert_eq!(reader.current, Passage::new("John", 1, 2, "ASV").unwrap());
    click(&mut reader, "Next book: Acts");
    assert_eq!(reader.current, Passage::new("Acts", 1, 3, "ASV").unwrap());
    click(&mut reader, "Genesis 1:1");
    click(&mut reader, "Parallel");
    click(&mut reader, "ASV  |  WEB");
    click(&mut reader, "Parallel");
    click(&mut reader, "Continuous text");
    click(&mut reader, "v2");
    assert_eq!(reader.current.verse, 2);
    click(&mut reader, "Close workspace");
    wide.set(false);
    click(&mut reader, "Later chapter");
    assert_eq!(reader.current.chapter, 2);
    assert_eq!(reader.current.edition, "ASV");
    click(&mut reader, "Earlier chapter");
    assert_eq!(reader.current.chapter, 1);
    assert!(!Reader::startup(journal.clone()).unwrap().workspace.desk);
    std::fs::remove_file(journal.with_extension("state.view.json")).unwrap();
    std::fs::remove_file(journal.with_extension("state.library.json")).unwrap();
    std::fs::remove_file(journal).unwrap();
}

#[test]
fn first_launch_layout_and_shortcuts() {
    use egui::{Event, Key, Modifiers, RawInput};
    let journal = env::temp_dir().join(format!(
        "layout-{}-{}.state",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut reader = Reader::startup(journal.clone()).unwrap();
    assert_eq!(reader.current.edition, "ASV");
    for (width, height) in [(540., 650.), (1440., 960.)] {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
        let frame = |reader: &mut Reader, key: Option<(Modifiers, Key)>| {
            let mut raw = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            if let Some((modifiers, key)) = key {
                raw.events.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                });
            }
            ctx.run_ui(raw, |ui| reader.render(ui))
        };
        frame(&mut reader, None).drop_without_applying_deltas();
        let output = frame(&mut reader, None);
        let mut seen = Vec::new();
        let mut first_token = false;
        for shape in &output.shapes {
            if let egui::Shape::Text(t) = &shape.shape {
                let text = t.galley.text();
                if text == "In" {
                    let bounds = egui::Rect::from_min_size(t.pos,t.galley.size());
                    assert!(screen.expand(1.).contains_rect(bounds));
                    assert!(shape.clip_rect.expand(2.).contains_rect(bounds));
                    first_token = true;
                }
                if [
                        "Bookmarks and notes",
                        "Imports",
                        "Notebook",
                        "Library",
                        "Read WEB",
                        "Search",
                        "Go to verse",
                        "Cross-references",
                        "Later chapter",
                        "Compare / size",
                        "Inspect",
                        "Genesis 1:1",
                    ]
                    .contains(&text)
                {
                    let bounds = egui::Rect::from_min_size(t.pos, t.galley.size());
                    assert!(
                        screen.expand(1.).contains_rect(bounds),
                        "{width} {text} {bounds:?}"
                    );
                    assert!(
                        shape.clip_rect.expand(2.).contains_rect(bounds),
                        "clipped {width} {text} {bounds:?} {:?}",
                        shape.clip_rect
                    );
                    if text.starts_with("1   ") {
                        println!("{width}x{height}: first verse bounds {bounds:?}");
                    }
                    seen.push(text.to_owned());
                }
            }
        }
        assert_eq!(seen.len(), 10, "{seen:?}");
        if width >= 1080. { assert!(seen.iter().any(|s| s=="Notebook") && seen.iter().any(|s| s=="Library")); }
        assert!(first_token,"First visible verse word must be rendered");
        output.drop_without_applying_deltas();
        for (k, ch, v) in [
            (Key::ArrowRight, 1, 2),
            (Key::PageDown, 2, 1),
            (Key::PageUp, 1, 1),
        ] {
            frame(&mut reader, Some((Modifiers::ALT, k))).drop_without_applying_deltas();
            assert_eq!((reader.current.chapter, reader.current.verse), (ch, v));
        }
        frame(&mut reader, Some((Modifiers::CTRL, Key::F))).drop_without_applying_deltas();
        assert!(ctx.memory(|m| m.focused().is_some()));
    }
    std::fs::remove_file(journal).unwrap();
}

#[test]
fn header_matches_highlighted_verse() {
    let journal = env::temp_dir().join(format!(
        "agree-{}-{}.state",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut reader = Reader::startup(journal.clone()).unwrap();
    let check = |reader: &Reader| {
        let p = reader.current.clone();
        assert!(reader.catalog.lookup(&p).is_some());
        assert!(
            reader.catalog.readings().iter().any(|r| {
                r.address.book == p.book && r.address.chapter == p.chapter && r.address == p
            }),
            "header verse {} {}:{} ({}) is outside its displayed chapter",
            p.book,
            p.chapter,
            p.verse,
            p.edition
        );
    };
    check(&reader);
    for _ in 0..40 {
        let next = reader
            .catalog
            .next(&reader.current)
            .unwrap()
            .address
            .clone();
        reader.navigate(next);
        check(&reader);
    }
    let web = Reader::load(journal.clone(), "WEB".into()).unwrap();
    reader.select(web).unwrap();
    check(&reader);
    let hit = reader.catalog.search("psalm")[0].clone();
    reader.navigate(hit);
    check(&reader);
    let back = reader.refs.history.last().unwrap().clone();
    reader.visit(back, false);
    check(&reader);
    std::fs::remove_file(journal).unwrap();
}

#[test]
fn reading_size_and_compare_survive_restart() {
    let journal = env::temp_dir().join(format!(
        "persist-{}-{}.state",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut reader = Reader::startup(journal.clone()).unwrap();
    assert_eq!(reader.current.edition, "ASV");
    reader.font_size = 24.;
    reader.preferences.active.size = 24.;
    reader.preferences.active.compare = "WEB".into();
    reader.preferences.persist_active(&journal).unwrap();
    drop(reader);
    let reader = Reader::startup(journal.clone()).unwrap();
    assert_eq!(reader.font_size, 24.);
    assert_eq!(reader.preferences.active.compare, "WEB");
    assert_eq!(
        reader
            .workspace
            .comparison
            .as_ref()
            .expect("comparison restored")
            .first()
            .unwrap()
            .address
            .edition,
        "WEB"
    );
    std::fs::remove_file(journal.with_extension("state.preferences.json")).unwrap();
    std::fs::remove_file(journal).unwrap();
}

#[test]
fn preferences_tags_reopen() {
    let ctx = egui::Context::default();
    let dir = env::temp_dir().join(format!(
        "bd-prefs-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let journal = dir.join("reading.state");
    let mut reader = Reader::open(journal.clone()).unwrap();
    let wide = std::cell::Cell::new(true);
    let click = test_clicks(ctx, wide);
    let origin = reader.current.clone();
    assert!(reader.preferences.recent.is_empty());
    reader.preferences.remember("private fixture");
    assert!(reader.preferences.recent.is_empty());
    click(&mut reader, "Settings");
    click(&mut reader, "Night page");
    click(&mut reader, "Mint");
    reader.preferences.draft.as_mut().unwrap().size = 24.;
    reader.preferences.draft.as_mut().unwrap().edition = "WEB".into();
    click(&mut reader, "Apply settings");
    assert!(reader.preferences.active.night);
    assert_eq!(reader.font_size, 24.);
    click(&mut reader, "Bookmarks and notes");
    reader.set_draft("Synthetic retained");
    click(&mut reader, "Save note");
    click(&mut reader, "Highlight verse");
    assert_eq!(reader.study.color(&origin), Some(preferences::tint(1)));
    click(&mut reader, "Colors and tags");
    reader.study.palette.tags = "Teaching, review, REVIEW".into();
    click(&mut reader, "Sky");
    click(&mut reader, "Save annotation");
    assert_eq!(reader.study.color(&origin), Some(preferences::tint(2)));
    assert!(!reader.study.highlighted(&Passage {
        edition: "Other".to_owned(),
        ..origin.clone()
    }));
    drop(reader);
    let mut reader = Reader::startup(journal.clone()).unwrap();
    assert_eq!(reader.current.edition, "WEB");
    assert_eq!(reader.font_size, 24.);
    assert!(reader.preferences.active.night);
    click(&mut reader, "Settings");
    click(&mut reader, "Reset preferences");
    click(&mut reader, "Apply settings");
    assert_eq!(reader.font_size, 20.);
    let mut reader = Reader::open(journal.clone()).unwrap();
    assert_eq!(reader.saved_note(), "Synthetic retained");
    assert_eq!(reader.study.color(&origin), Some(preferences::tint(2)));
    click(&mut reader, "Next verse");
    assert_ne!(reader.current, origin);
    click(&mut reader, "Bookmarks and notes");
    click(&mut reader, "Colors and tags");
    reader.study.palette.filter = "TEACHING".into();
    click(&mut reader, "Only Sky");
    click(
        &mut reader,
        "Sample Book 2:4 (demo) | Sky | Teaching, review",
    );
    assert_eq!(reader.current, origin);
    assert_eq!(reader.saved_note(), "Synthetic retained");
    eprintln!(
        "Settings and two tags survived reopen and preference reset. Filter restored Sample Book 2:4 (demo)."
    );
}

#[cfg(test)]
fn test_clicks(ctx: egui::Context, wide: std::cell::Cell<bool>) -> impl Fn(&mut Reader, &str) {
    use egui::{Event, PointerButton, RawInput};
    move |reader: &mut Reader, label: &str| {
        let frame = |reader: &mut Reader, events| {
            ctx.run_ui(
                RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        if wide.get() {
                            egui::vec2(1200., 800.)
                        } else {
                            egui::vec2(660., 660.)
                        },
                    )),
                    ..Default::default()
                },
                |ui| reader.render(ui),
            )
        };
        frame(reader, vec![]).drop_without_applying_deltas();
        let output = frame(reader, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with(label) => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .or_else(|| {
                let alias = match label { "Imports" => "Library", "Bookmarks and notes" => "Notebook", _ => return None };
                output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == alias => Some(t.pos+t.galley.size()*0.5), _=>None,
                })
            })
            .unwrap_or_else(|| panic!("Missing control {label}"));
        output.drop_without_applying_deltas();
        for pressed in [true, false] {
            frame(
                reader,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
    }
}

#[cfg(test)]
mod session_test;
