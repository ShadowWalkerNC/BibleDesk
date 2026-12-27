#![cfg_attr(windows, windows_subsystem = "windows")]
mod backup;
mod church_client;
mod bundled;
mod documents;
mod library;
mod modules;
mod prayer;
mod preferences;
mod references;
mod step_index;
mod openbible_xref;
mod named_sources;
#[path = "bin/query/matthew_henry.rs"]
mod matthew_henry;
mod public_knowledge;
mod graph_ui;
mod guided_learning;
mod study;
mod words;
mod workspace;
mod input_policy;
mod controller;
mod narrator;
use bibledesk_native_reader::{Passage, catalog::Catalog, remember};
use eframe::egui::{self, Button, RichText};
use std::{env, io, path::PathBuf};

struct Reader {
    recovery_path: String,
    backup_path: String,
    backup_requested: bool,
    documents: documents::Editor,
    church: church_client::Church,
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
    narrator: narrator::Narrator,
}

impl Reader {
    fn open(journal: PathBuf) -> io::Result<Self> {
        Self::load(journal, String::new())
    }
    fn load(journal: PathBuf, source: String) -> io::Result<Self> {Self::load_with(journal,source,true)}
    // Candidate loading is read-only for profile state until explicit selection.
    fn load_with(journal: PathBuf, source: String, persist_initial:bool) -> io::Result<Self> {
        if journal
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("tsv"))
        {
            return Err(io::Error::other(
                "Use a separate .state file for the journal",
            ));
        }
        let catalog = workspace::edition(&source)?;
        Self::from_catalog(journal, source, catalog,persist_initial)
    }
    fn from_catalog(journal: PathBuf, source: String, catalog: Catalog,persist_initial:bool) -> io::Result<Self> {
        let mut library=library::Library::open(&journal);
        // Check imported source identity before reading or writing passage state
        // and before opening annotations against its text.
        library.import_identity(&journal,&catalog)?;
        let resumed=catalog.resume(&journal)?;
        let current=resumed.map(|r|r.address.clone()).unwrap_or_else(||catalog.first().expect("nonempty catalog").address.clone());
        if persist_initial{
            library.admit_live_import(&journal,&source,&catalog)?;
            if resumed.is_none(){remember(&journal,&current)?;}
        }
        let mut reader = Self {
            recovery_path: String::new(),
            backup_path: String::new(),
            backup_requested: false,
            documents: Default::default(),
            church: Default::default(),
            atlas: Default::default(),
            modules: modules::Modules::open(&journal, &catalog, &current.edition),
            font_size: 20.,
            preferences: preferences::Preferences::open(&journal),
            files: false,
            library,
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
            narrator: narrator::Narrator::default(),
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
    fn navigate_from_words(&mut self, jump: words::WordJump) {
        if self.current.edition!=jump.destination.edition||!jump.valid(){self.error=Some("Exact word-source target unavailable".into());return;}
        self.visit_inner(jump.destination.clone(), true, true);
        if self.current==jump.destination&&self.error.is_none(){self.workspace.apply_word_target(&jump);}
    }
    fn visit(&mut self, destination: Passage, forward: bool) {
        self.visit_inner(destination, forward, false);
    }
    fn visit_inner(&mut self, destination: Passage, forward: bool, from_words: bool) {
        if self.study.margin_dirty() && destination!=self.current {self.error=Some("Save or cancel your margin note before changing passages.".into());return;}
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
                if destination!=self.current {self.study.close_margin_if_clean();}
                let changed = destination != self.current;
                let chapter_changed = destination.book != self.current.book || destination.chapter != self.current.chapter || destination.edition != self.current.edition;
                if chapter_changed { self.narrator.stop(); }
                self.current = destination;
                if changed&&!from_words {self.workspace.clear_word_context();}
                self.workspace.reveal();
                self.error = None;
            }
            Err(e) => self.error = Some(format!("Could not save position. {e}")),
        }
    }
}

impl eframe::App for Reader {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        if ui.ctx().input(|i|i.viewport().close_requested()){
            if self.study.close_requires_resolution(&self.current){ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);self.study.close_pending=true;}
            else{self.study.consume_close_confirmation();}
        }
        self.render(ui);
        self.note_close_confirmation(ui.ctx());
        publish_reader_title(ui.ctx(), &self.current);
    }
}

fn publish_reader_title(ctx:&egui::Context,p:&Passage){
    let title=format!("BibleDesk Review - {} {} {}:{}",p.edition,p.book,p.chapter,p.verse);
    // Sending any viewport command unconditionally requests another repaint.
    // Session-only key, separate per viewport/context. Never schedule a new
    // native window update for an unchanged title.
    let id=egui::Id::new(("bibledesk-review-title",ctx.viewport_id()));
    let changed=ctx.data_mut(|data|{
        if data.get_temp::<String>(id).as_deref()==Some(title.as_str()){false}
        else{data.insert_temp(id,title.clone());true}
    });
    if changed{ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));}
}

fn truncate_words(text: &str, max_chars: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        return clean;
    }
    let slice: String = clean.chars().take(max_chars).collect();
    let cut = slice.rfind(' ').unwrap_or(slice.len());
    let trimmed = slice[..cut].trim_end_matches([',', ';', ':', '-', '—', ' ']);
    format!("{trimmed}…")
}

impl Reader {
    fn query_controls(&mut self, ui: &mut egui::Ui, compact: bool) {
        let narrow = ui.available_rect_before_wrap().intersect(ui.clip_rect()).width() < 560.;
        let label = ui.label("Find");
        let locked = self.nav_locked();
        let focus_find=if controller::active(ui){let r=ui.add_enabled(!locked,Button::new("Enter text"));controller::clicked(ui,&r,!locked)}else{false};
        let entry = ui
            .add(
                egui::TextEdit::singleline(&mut self.query)
                    .id(egui::Id::unique("reader-query"))
                    .hint_text(if narrow { "Word or John 3:16" } else { "Words or John 3:16" })
                    .char_limit(160)
                    .desired_width(if narrow { 115. } else if !self.workspace.nav_rail { 140. } else if compact || ui.available_rect_before_wrap().width() < 920. { 135. } else { 195. }),
            )
            .labelled_by(label.id);
        if focus_find || ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::CTRL, egui::Key::F)
                || i.consume_key(egui::Modifiers::CTRL, egui::Key::G)
        }) {
            entry.request_focus();
        }
        if entry.changed() {
            self.results = None;
        }
        let enter = entry.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let go=ui.add_enabled(!locked,Button::new("Go to verse"));
        if controller::clicked(ui,&go,!locked) || (!locked && enter && self.query.contains(':')) {
            self.lookup_reference();
        }
        let search=ui.add_enabled(!locked,Button::new("Search")).on_hover_text("Prefix = for indexed whole words, e.g. =beginning God");
        if controller::clicked(ui,&search,!locked) || (!locked && enter && !self.query.contains(':'))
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
        if (!self.query.is_empty()) && ui.button("Clear").clicked() {
            self.query.clear();
            self.error = None;
            self.results = None;
        }
    }
    fn query_results(&mut self, ui: &mut egui::Ui, compact: bool) {
        if self.results.is_none() {
            return;
        }
        let mut hit = None;
        let mut close_overlay = false;
        let screen = ui.ctx().content_rect();
        let anchor_x = if self.workspace.nav_rail { if screen.width() < 1040. { 168. } else { 192. } } else { 12. };
        let anchor_y = if compact { 92. } else { 78. };
        let panel_w = (screen.width() - anchor_x - 12.).clamp(260., 680.);
        let max_h = (screen.height() - anchor_y - 24.).clamp(120., if compact { 200. } else { 280. });
        let fill = if self.preferences.active.night {
            egui::Color32::from_rgb(38, 49, 62)
        } else {
            egui::Color32::from_rgb(255, 253, 247)
        };
        let border = if self.preferences.active.night {
            egui::Color32::from_rgb(96, 112, 128)
        } else {
            egui::Color32::from_rgb(198, 185, 162)
        };
        egui::Area::new(egui::Id::unique("search-results-overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(anchor_x, anchor_y))
            .show(ui.ctx(), |ui| {
                surface_style(ui, self.preferences.active.night);
                egui::Frame::new()
                    .fill(fill)
                    .stroke(egui::Stroke::new(1., border))
                    .corner_radius(8)
                    .inner_margin(10.)
                    .shadow(egui::Shadow::NONE)
                    .show(ui, |ui| {
                        ui.set_width(panel_w);
                        ui.set_max_width(panel_w);
                        if let Some(results) = &self.results {
                            ui.horizontal_wrapped(|ui| {
                                if results.is_empty() {
                                    ui.label("No matches. Try a word or a book ID.");
                                } else if results.len() > 50 {
                                    ui.label("First 50 matches. Refine your search to see others.");
                                } else {
                                    ui.label(format!("{} match(es)", results.len()));
                                }
                                if ui.button("Close results").clicked() {
                                    close_overlay = true;
                                }
                            });
                            if !results.is_empty() {
                                ui.separator();
                                egui::ScrollArea::vertical()
                                    .id_salt("matches")
                                    .max_height(max_h)
                                    .show(ui, |ui| {
                                        for p in results.iter().take(50) {
                                            let preview = truncate_words(&self.catalog.lookup(p).unwrap().text, 78);
                                            let label_text = format!("{} {}:{}   {}", p.book, p.chapter, p.verse, preview);
                                            let result = ui.add(
                                                Button::new(RichText::new(label_text).size(14.))
                                                    .wrap()
                                                    .selected(p == &self.current)
                                                    .frame_when_inactive(false),
                                            );
                                            if controller::clicked(ui, &result, !self.nav_locked()) {
                                                hit = Some(p.clone());
                                            }
                                        }
                                    });
                            }
                        }
                    });
            });
        if close_overlay {
            self.results = None;
        }
        if let Some(p) = hit {
            self.results = None;
            self.navigate(p);
        }
    }
    fn destination(&self) -> &'static str {
        if self.preferences.draft.is_some() { "Settings" }
        else if self.study.visible || self.study.palette.visible { "Notebook" }
        else if self.library.visible { "Library" }
        else if self.atlas.visible { "Prayer Atlas" }
        else if self.documents.visible { "Documents" }
        else if self.church.visible { "Church" }
        else { "Read" }
    }
    fn nav_locked(&self) -> bool {
        self.study.palette.visible || self.study.nav_dirty(&self.current)
        || (self.atlas.visible && self.atlas.dirty())
        || (self.documents.visible && self.documents.dirty())
        || (self.church.visible && self.church.dirty())
        || self.preferences.draft.as_ref().is_some_and(|d| d != &self.preferences.active)
    }
    fn change_destination(&mut self, name: &str) {
        if name == self.destination() || self.nav_locked() { return; }
        self.preferences.draft = None;
        self.study.close_margin_if_clean();
        self.study.visible = false;
        self.study.palette.visible = false;
        self.library.close();
        self.atlas.visible = false;
        self.documents.visible = false;
        self.church.visible = false;
        self.workspace.focus = false;
        match name {
            "Read" => { self.workspace.drawer = false; self.workspace.reveal(); }
            "Notebook" => self.show_study(),
            "Prayer Atlas" => self.atlas.open(&self.journal),
            "Library" => self.library.visible = true,
            "Settings" => self.preferences.begin(),
            "Documents" => self.documents.open(&self.journal),
            "Church" => self.church.open(),
            _ => {}
        }
    }
    fn primary_navigation(&mut self, ui: &mut egui::Ui) {
        let navy = egui::Color32::from_rgb(20,34,52);
        let gold = egui::Color32::from_rgb(225,190,126);
        let light = egui::Color32::from_rgb(229,235,243);
        let active=self.destination();
        let locked=self.nav_locked();
        let mut next=None;
        let mut toggle_expand=false;
        let rect = ui.ctx().content_rect();
        let expanded = self.preferences.active.nav_expanded;
        let rail_w = if expanded {
            if rect.width() < 1040. { 156. } else { 180. }
        } else {
            66.
        };
        let short = rect.height() < 560.;
        egui::Panel::left("main-navigation").resizable(false).exact_size(rail_w)
            .frame(egui::Frame::new().fill(navy).inner_margin(if !expanded { 6. } else if short { 9. } else { 12. }))
            .show(ui, |ui| {
                ui.style_mut().visuals=egui::Visuals::dark();
                ui.spacing_mut().item_spacing.y = if short { 4. } else { 8. };
                if expanded {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("BibleDesk").size(if short { 20. } else { 22. }).strong().color(light));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let btn = Button::new(RichText::new("«").size(14.).strong().color(gold))
                                .fill(egui::Color32::from_rgb(31, 49, 71))
                                .min_size(egui::vec2(26., 24.));
                            if ui.add(btn).on_hover_text("Collapse navigation to slim icon rail").clicked() {
                                toggle_expand = true;
                            }
                        });
                    });
                    ui.label(RichText::new("LOCAL STUDY").size(if short { 11. } else { 12. }).strong().color(gold));
                    ui.add_space(if short { 6. } else { 14. });
                    let btn_h = if short { 29. } else { controller::layout(ui).control_height.max(36.) };
                    for name in ["Read","Notebook","Prayer Atlas","Church","Library","Settings","Documents"] {
                        let selected = active == name;
                        let button=Button::new(RichText::new(name).size(if short { 14. } else { 15. }).color(if selected {gold} else {light}))
                            .fill(if selected {egui::Color32::from_rgb(46,67,89)} else {navy})
                            .min_size(egui::vec2(ui.available_width(),btn_h));
                        let response=ui.add_enabled(!locked || selected,button);
                        if locked && !selected { response.clone().on_hover_text("Save or discard changes before switching pages."); }
                        if controller::clicked(ui,&response,!locked){next=Some(name);}
                    }
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT),|ui| {
                        ui.label(RichText::new("Your study stays local").size(if short { 11. } else { 12. }).color(light));
                        ui.label(RichText::new("PRIVATE WORKSPACE").size(if short { 10. } else { 11. }).color(gold));
                    });
                } else {
                    // Slim readable icon rail by default (expandable via accessible button, persisted).
                    let expand_btn = Button::new(RichText::new("»").size(15.).strong().color(gold))
                        .fill(egui::Color32::from_rgb(31, 49, 71))
                        .min_size(egui::vec2(ui.available_width(), 26.));
                    if ui.add(expand_btn).on_hover_text("Expand navigation sidebar").clicked() {
                        toggle_expand = true;
                    }
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("BD").size(13.).strong().color(gold))
                            .on_hover_text("BibleDesk — Local Study");
                    });
                    ui.add_space(if short { 2. } else { 6. });
                    let btn_h = if short { 32. } else { 38. };
                    const ITEMS: [(&str, &str, &str); 7] = [
                        ("Read", "Read", "Read Scripture"),
                        ("Notebook", "Notes", "Notebook (Private notes & highlights)"),
                        ("Prayer Atlas", "Atlas", "Prayer Atlas (Private journal)"),
                        ("Church", "Church", "Church (Optional local service)"),
                        ("Library", "Lib", "Library (Bundled & imported editions)"),
                        ("Settings", "Prefs", "Settings (Reading & display)"),
                        ("Documents", "Docs", "Study documents"),
                    ];
                    for (name, short_label, tip) in ITEMS {
                        let selected = active == name;
                        let button = Button::new(
                            RichText::new(short_label)
                                .size(11.5)
                                .strong()
                                .color(if selected { gold } else { light }),
                        )
                        .fill(if selected { egui::Color32::from_rgb(46, 67, 89) } else { navy })
                        .min_size(egui::vec2(ui.available_width(), btn_h));
                        let response = ui.add_enabled(!locked || selected, button).on_hover_text(
                            if locked && !selected { "Save or discard changes before switching pages." } else { tip },
                        );
                        if controller::clicked(ui, &response, !locked) {
                            next = Some(name);
                        }
                    }
                }
            });
        if toggle_expand {
            self.preferences.active.nav_expanded = !self.preferences.active.nav_expanded;
            if let Err(e) = self.preferences.persist_active(&self.journal) {
                self.error = Some(format!("Could not save navigation setting: {e}"));
            }
        }
        if let Some(name)=next {
            if name != "Read" { self.narrator.stop(); }
            self.change_destination(name);
        }
    }
    fn content_page(&mut self, ui: &mut egui::Ui) {
        self.apply_surface(ui);
        let w=ui.available_rect_before_wrap().intersect(ui.clip_rect()).width().max(1.);
        let h=ui.available_height();
        let margin=if w<740. {12.} else {24.}; egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(margin).show(ui,|ui|{
            ui.set_min_height((h-2.*margin).max(0.));
            ui.horizontal_top(|ui|{
                let available=ui.available_rect_before_wrap().intersect(ui.clip_rect()).width().max(1.);
                let width=available.min(960.);
                ui.spacing_mut().item_spacing.x=0.;
                ui.add_space(((available-width)/2.).max(0.));
                ui.allocate_ui_with_layout(egui::vec2(width,ui.available_height()),egui::Layout::top_down(egui::Align::Min),|ui|{
                    ui.set_max_width(width);
                    ui.set_width(width);
                    ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                    // Church owns a stable status area so the first edit does not shift widget IDs or layout.
                    if self.nav_locked() && !self.church.visible {ui.label("Save or discard changes before switching pages.");}
                    if self.settings_panel(ui) || self.tags_panel(ui) || self.study_panel(ui) || self.library_panel(ui) {return;}
                    if self.atlas.panel(ui,&self.current,&self.catalog){
                        if let Some(target)=self.atlas.take_jump(){self.atlas=prayer::Atlas::default();self.navigate(target);}
                        return;
                    }
                    if self.church.visible {
                        self.church.panel(ui);
                        if let Some((edition, address))=self.church.take_jump(){
                            let target=workspace::edition(&edition).and_then(|c|bibledesk_native_reader::reference::resolve(&c,&address).map_err(io::Error::other));
                            match target {
                                Ok(p)=>{
                                    if self.current.edition==edition {self.church.visible=false;self.navigate(p);}
                                    else {
                                        match Self::load(self.journal.clone(),edition) {
                                            Ok(reader)=>{if let Err(e)=self.select(reader){self.error=Some(e.to_string());}else{self.church.visible=false;self.navigate(p);}}
                                            Err(e)=>self.error=Some(e.to_string()),
                                        }
                                    }
                                }
                                Err(e)=>self.error=Some(e.to_string()),
                            }
                        }
                        return;
                    }
                    self.documents_panel(ui);
                });
            });
        });
    }
    fn menu_bar(&mut self,ui:&mut egui::Ui){
        let mut destination=None;
        let mut changed=false;
        let controls=controller::layout(ui);
        egui::Panel::top("application-menu").resizable(false).exact_size(if controls.control_height>32.{52.}else{36.})
            .frame(egui::Frame::new().fill(if self.preferences.active.night {egui::Color32::from_rgb(25,33,44)}else{egui::Color32::from_rgb(255,253,247)}).inner_margin(egui::Margin::symmetric(10,4)))
            .show(ui,|ui|{
                surface_style(ui,self.preferences.active.night);
                ui.spacing_mut().button_padding=egui::vec2(10.,4.);
                ui.spacing_mut().interact_size.y=if controls.control_height>32.{controls.control_height}else{26.};
                let compact = !controls.rail || ui.available_rect_before_wrap().intersect(ui.clip_rect()).width() < 820.;
                ui.horizontal(|ui|{
                    {
                        let mut menus = |ui: &mut egui::Ui| {
                    ui.menu_button("File",|ui|{
                        if ui.add_enabled(!self.nav_locked(),Button::new("Open Library")).clicked(){destination=Some("Library");ui.close();}
                        if ui.add_enabled(!self.nav_locked(),Button::new("Local backup and restore")).clicked(){destination=Some("Settings");ui.close();}
                    });
                    ui.menu_button("View",|ui|{
                        let unlocked = !self.nav_locked();
                        ui.add_enabled_ui(unlocked, |ui| controller::mode_option(ui));
                        if ui.add_enabled(self.preferences.draft.is_none(),Button::new(if self.preferences.active.night {"Day theme"}else{"Night theme"})).clicked(){self.preferences.active.night=!self.preferences.active.night;changed=true;ui.close();}
                        if ui.add_enabled(self.preferences.draft.is_none() && self.font_size>16.,Button::new("Smaller reading text")).clicked(){self.font_size-=2.;changed=true;}
                        if ui.add_enabled(self.preferences.draft.is_none() && self.font_size<32.,Button::new("Larger reading text")).clicked(){self.font_size+=2.;changed=true;}
                        ui.add_enabled_ui(unlocked, |ui| {
                            if ui.toggle_value(&mut self.workspace.controls,"Advanced reading tools").clicked(){ui.close();}
                        });
                        if ui.add_enabled(self.destination()=="Read"&&unlocked,Button::new(if self.workspace.focus {"Exit focus"}else{"Focus reading"})).clicked(){self.workspace.focus=!self.workspace.focus;ui.close();}
                    });
                    ui.menu_button("Study",|ui|{
                        if ui.add_enabled(self.destination()=="Read"&&!self.nav_locked(),Button::new("Toggle study panel")).clicked(){self.workspace.drawer=!self.workspace.drawer;ui.close();}
                        if ui.add_enabled(self.destination()=="Read"&&!self.nav_locked(),Button::new("Study guide (right pane)")).clicked(){self.workspace.open_study_guide();ui.close();}
                        if ui.add_enabled(self.destination()=="Read"&&!self.nav_locked(),Button::new("Guided learning / reading plan")).clicked(){self.workspace.open_learning();ui.close();}
                        if ui.add_enabled(self.destination()=="Read",Button::new(if self.narrator.panel_open {"Hide Read aloud"} else {"Read aloud (Kokoro ONNX)"})).clicked(){self.narrator.panel_open=!self.narrator.panel_open;ui.close();}
                        for (name,dest) in [("Open Notebook","Notebook"),("Open Prayer Atlas","Prayer Atlas"),("Study documents","Documents"),("Open Church","Church")]{
                            if ui.add_enabled(!self.nav_locked(),Button::new(name)).clicked(){destination=Some(dest);ui.close();}
                        }
                    });
                    ui.menu_button("Preferences",|ui|{
                        if ui.add_enabled(!self.nav_locked(),Button::new("Open reading settings")).clicked(){destination=Some("Settings");ui.close();}
                    });
                        };
                        if compact { ui.menu_button("Menu", |ui| menus(ui)); }
                        else { menus(ui); }
                    }
                    // Collapse Navigate right into the single top bar when the left rail is hidden.
                    let rail_active = controls.rail && ui.ctx().content_rect().width() >= 820. && (self.destination() != "Read" || (!self.workspace.focus && !self.workspace.desk));
                    if !rail_active {
                        let active = self.destination();
                        ui.menu_button(format!("Navigate: {active}"), |ui| {
                            for name in ["Read","Notebook","Prayer Atlas","Church","Library","Settings","Documents"] {
                                if ui.add_enabled(!self.nav_locked(), Button::new(name)).clicked() {
                                    destination = Some(name);
                                    ui.close();
                                }
                            }
                        }).response.on_hover_text("Navigate between Read, Notebook, Prayer Atlas, Church, Library, Settings, and Documents.");
                    }
                    if !self.preferences.recent.is_empty() && self.destination() == "Read" {
                        ui.menu_button("Recent searches", |ui| {
                            for q in &self.preferences.recent {
                                if ui.add_enabled(!self.nav_locked(), Button::new(q)).clicked() {
                                    self.query = q.clone();
                                    self.results = None;
                                    ui.close();
                                }
                            }
                        });
                    }
                    if self.destination()=="Read" {
                        if let Some(prev)=self.refs.history.last().cloned(){
                            if ui.add_enabled(!self.nav_locked(), Button::new(if compact {"Back"} else {"←"})).on_hover_text("Back to previous passage").clicked(){self.visit(prev,false);}
                        }
                    }
                });
            });
        if changed { self.preferences.active.size=self.font_size; if let Err(e)=self.preferences.persist_active(&self.journal){self.error=Some(format!("Could not save reading settings: {e}"));} }
        if let Some(name)=destination {self.change_destination(name);}
    }
    fn apply_surface(&self, ui: &mut egui::Ui) {
        surface_style(ui,self.preferences.active.night);
    }
    fn render(&mut self, ui: &mut egui::Ui) {
        if self.study.margin_dirty(){self.workspace.keep_margin_editor_visible();}
        egui::CentralPanel::default().frame(egui::Frame::new().fill(if self.preferences.active.night {egui::Color32::from_rgb(30,39,51)}else{egui::Color32::from_rgb(247,243,235)}).inner_margin(0.)).show(ui, |ui| {
            surface_style(ui,self.preferences.active.night);
            self.menu_bar(ui);
            ui.spacing_mut().button_padding=egui::vec2(9.,7.);
            let controls=controller::layout(ui);
            ui.spacing_mut().interact_size.y=controls.control_height;
            let page=self.destination()!="Read";
            self.workspace.nav_rail=controls.rail && ui.available_rect_before_wrap().intersect(ui.clip_rect()).width()>=820. && (page || (!self.workspace.focus && !self.workspace.desk));
            if self.workspace.nav_rail {self.primary_navigation(ui);}
            else if controller::active(ui) {
                ui.horizontal_wrapped(|ui|{
                    for name in ["Read","Notebook","Library","Settings"]{
                        let allowed=!self.nav_locked();let r=ui.add_enabled(allowed,Button::new(name));
                        if controller::clicked(ui,&r,allowed){self.change_destination(name);}
                    }
                });
            }
            if self.destination()!="Read" {self.content_page(ui);return;}
            if self.desk(ui) {return;}
            let compact_shell = !self.workspace.nav_rail && !self.workspace.desk && !self.workspace.controls && !self.files && matches!(self.current.edition.as_str(), "ASV" | "WEB");
            let compact = ui.available_rect_before_wrap().intersect(ui.clip_rect()).width() < 740.;
            egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6., 4.);
                ui.spacing_mut().button_padding = egui::vec2(8., 4.);
                ui.horizontal_wrapped(|ui| {
                    self.query_controls(ui, compact);
                    ui.separator();
                    let (mut asv,mut web)=(false,false);
                    let locked = self.nav_locked();
                    if self.workspace.nav_rail || compact_shell {
                        ui.menu_button(format!("Edition: {}",self.current.edition), |ui| {
                            if ui.add_enabled(!locked,Button::new("Read ASV")).clicked(){asv=true;ui.close();}
                            if ui.add_enabled(!locked,Button::new("Read WEB")).clicked(){web=true;ui.close();}
                        });
                        let allowed = !locked;
                        let label = if controller::active(ui) && self.workspace.drawer { "Close study panel" } else { "Study panel" };
                        let study_btn = ui.add_enabled(allowed, Button::new(label).selected(self.workspace.drawer));
                        if controller::clicked(ui, &study_btn, allowed) {
                            self.workspace.drawer = !self.workspace.drawer;
                        }
                        let guide_open = self.workspace.drawer && self.workspace.is_study_guide_tab();
                        let guide_btn = ui.add_enabled(allowed, Button::new("Study guide").selected(guide_open))
                            .on_hover_text("Open Study guide in right-hand drawer");
                        if controller::clicked(ui, &guide_btn, allowed) {
                            if guide_open {
                                self.workspace.drawer = false;
                            } else {
                                self.workspace.open_study_guide();
                            }
                        }
                        let listen_btn = ui.add(
                            Button::new(if self.narrator.is_busy() { "Listen ●" } else { "Listen" })
                                .selected(self.narrator.panel_open || self.narrator.is_busy()),
                        ).on_hover_text("Local Kokoro ONNX verse/chapter read-aloud");
                        if listen_btn.clicked() {
                            self.narrator.panel_open = !self.narrator.panel_open;
                        }
                    } else {
                        ui.label("Edition");ui.strong(&self.current.edition);
                        asv=ui.add_enabled(!locked,Button::new("Read ASV")).clicked();web=ui.add_enabled(!locked,Button::new("Read WEB")).clicked();
                    }
                    if (!self.workspace.nav_rail && !compact_shell) || self.workspace.controls { ui.add_enabled_ui(!locked, |ui| { ui.toggle_value(&mut self.files,"Add translation"); }); }
                    let mut import = false;
                    let mut demo = false;
                    if self.files && (!self.workspace.nav_rail || self.workspace.controls) {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.source)
                                .hint_text("Translation .tsv path")
                                .desired_width(220.),
                        );
                        import = ui.add_enabled(!locked,Button::new("Import")).clicked();
                        demo = ui.add_enabled(!locked,Button::new("Demo")).clicked();
                    }
                    if !self.workspace.nav_rail && !compact_shell && ui.add_enabled(!locked,Button::new("Imports")).clicked() {
                        self.library.visible = true;
                    }
                    if (import || demo || asv || web)&&!locked {
                        let path = self.source.trim().trim_matches('"').to_owned();
                        if import && path.is_empty() {
                            self.error = Some("Enter a local TSV path first".into());
                        } else {
                            match Self::load_with(
                                self.journal.clone(),
                                if asv {
                                    "ASV".into()
                                } else if web {
                                    "WEB".into()
                                } else if demo {
                                    String::new()
                                } else {
                                    path
                                },false,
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
                    if !self.workspace.nav_rail && !compact_shell {
                        ui.separator();
                        if ui.add_enabled(!locked, Button::new("Bookmarks and notes")).clicked() { self.show_study(); }
                        if ui.add_enabled(!locked,Button::new("Settings")).clicked() { self.preferences.begin(); }
                    }
                });
            });
            if self.narrator.panel_open {
                self.narrator_bar(ui);
            }
            if let Some(message) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            self.query_results(ui, compact);
            if (!self.workspace.nav_rail && !compact_shell) || self.workspace.controls {
                ui.separator();
                self.references(ui);
            }
            self.inspect(ui);
            self.chapter_view(ui);
        });
    }
    fn narrator_bar(&mut self, ui: &mut egui::Ui) {
        let night = self.preferences.active.night;
        let fill = if night { egui::Color32::from_rgb(36, 46, 59) } else { egui::Color32::from_rgb(252, 249, 241) };
        let stroke = egui::Stroke::new(1., ui.visuals().widgets.noninteractive.bg_stroke.color);
        egui::Frame::new()
            .fill(fill)
            .stroke(stroke)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(7., 4.);
                ui.spacing_mut().button_padding = egui::vec2(8., 4.);
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Read aloud · Local Kokoro ONNX");
                    if !self.narrator.available() {
                        ui.small(self.narrator.runtime_note());
                        if ui.button("Close").clicked() {
                            self.narrator.panel_open = false;
                        }
                        return;
                    }
                    ui.menu_button(self.narrator.voice_label(), |ui| {
                        for (idx, (_, label)) in narrator::KOKORO_VOICES.iter().enumerate() {
                            if ui.selectable_label(self.narrator.voice_idx == idx, *label).clicked() {
                                self.narrator.voice_idx = idx;
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button(format!("Rate: {:.2}×", self.narrator.speed), |ui| {
                        for rate in narrator::RATE_PRESETS {
                            if ui.selectable_label((self.narrator.speed - rate).abs() < 0.01, format!("{rate:.2}×")).clicked() {
                                self.narrator.speed = rate;
                                ui.close();
                            }
                        }
                    });
                    let busy = self.narrator.is_busy();
                    if ui.add_enabled(!busy, Button::new("Read verse")).clicked() {
                        if let Some(row) = self.catalog.readings().iter().find(|r| r.address == self.current) {
                            self.narrator.start_verses(vec![(row.address.clone(), row.text.clone())], ui.ctx().clone());
                        }
                    }
                    if ui.add_enabled(!busy, Button::new("Read chapter")).clicked() {
                        let queue: Vec<(Passage, String)> = self
                            .catalog
                            .readings()
                            .iter()
                            .filter(|r| {
                                r.address.book == self.current.book
                                    && r.address.chapter == self.current.chapter
                                    && r.address.verse >= self.current.verse
                            })
                            .map(|r| (r.address.clone(), r.text.clone()))
                            .collect();
                        self.narrator.start_verses(queue, ui.ctx().clone());
                    }
                    let state = self.narrator.playback_state();
                    if matches!(state, narrator::PlaybackState::Playing | narrator::PlaybackState::Paused) {
                        let label = if state == narrator::PlaybackState::Paused { "Resume" } else { "Pause" };
                        if ui.button(label).clicked() {
                            self.narrator.toggle_pause();
                        }
                    }
                    if ui.add_enabled(busy, Button::new("Stop")).clicked() {
                        self.narrator.stop();
                    }
                    if ui.button("Hide").clicked() {
                        self.narrator.panel_open = false;
                    }
                });
                let status = self.narrator.status_text();
                let note = if status.is_empty() { self.narrator.runtime_note().to_string() } else { status };
                ui.small(note);
            });
    }
}

fn surface_style(ui:&mut egui::Ui, night:bool) {
    let c=egui::Color32::from_rgb;
    let mut v=if night {egui::Visuals::dark()} else {egui::Visuals::light()};
    let (paper,card,ink,muted,border,accent,hover,selected)=if night{
        (c(30,39,51),c(41,52,65),c(239,235,226),c(186,194,200),c(83,97,110),c(225,190,126),c(58,72,85),c(76,64,43))
    }else{
        (c(247,243,235),c(255,253,247),c(47,43,37),c(93,83,69),c(209,199,181),c(122,77,27),c(239,229,208),c(231,210,166))
    };
    v.panel_fill=paper;v.window_fill=card;v.extreme_bg_color=card;v.faint_bg_color=card;
    v.override_text_color=Some(ink);
    v.widgets.noninteractive.fg_stroke.color=muted;
    v.widgets.noninteractive.bg_stroke=egui::Stroke::new(1.,border);
    v.widgets.noninteractive.bg_fill=paper;
    for w in [&mut v.widgets.inactive,&mut v.widgets.hovered,&mut v.widgets.active,&mut v.widgets.open]{
        w.fg_stroke=egui::Stroke::new(1.,ink);w.bg_stroke=egui::Stroke::new(1.,border);w.bg_fill=card;w.weak_bg_fill=card;
        w.corner_radius=egui::CornerRadius::same(6);
    }
    v.widgets.hovered.bg_fill=hover;v.widgets.hovered.weak_bg_fill=hover;
    v.widgets.active.bg_fill=selected;v.widgets.active.weak_bg_fill=selected;
    v.selection.bg_fill=selected;v.selection.stroke=egui::Stroke::new(1.,ink);
    v.hyperlink_color=accent;
    ui.style_mut().visuals=v;
    let controls=controller::layout(ui);
    let style=ui.style_mut();
    style.spacing.item_spacing=egui::vec2(9.,9.);
    style.spacing.button_padding=egui::vec2(11.,7.);
    style.spacing.interact_size.y=controls.control_height;
    style.text_styles.insert(egui::TextStyle::Body,egui::FontId::proportional(15.));
    style.text_styles.insert(egui::TextStyle::Button,egui::FontId::proportional(controls.control_font));
    style.text_styles.insert(egui::TextStyle::Small,egui::FontId::proportional(13.));
}
fn surface_card(ui:&egui::Ui)->egui::Frame {
    egui::Frame::new().fill(ui.visuals().window_fill()).stroke(egui::Stroke::new(1.,ui.visuals().widgets.noninteractive.bg_stroke.color))
        .inner_margin(16.).corner_radius(8.)
}

// Reader is replaced on edition changes. The session owns the lock across them.
struct Session {
    reader: Reader,
    controller: controller::Controller,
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
            controller: Default::default(),
            _guard: guard,
        })
    }
}
struct Startup(Result<Session, io::Error>);
impl eframe::App for Startup {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        match &mut self.0 {
            Ok(session) => {
                session.controller.begin(ui,&mut session.reader);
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
            .with_inner_size([900., 620.]).with_maximized(true)
            .with_min_inner_size([480., 360.]),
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
                let alias = match label { "Imports" => "Library", "Bookmarks and notes" => "Notebook", "Compare / size" => "Study tools", "Inspect" => "Study panel", "Word study" => "Word", "Links" => "References", _ => return None };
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
    click(&mut reader, "References");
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
    let (_, entry) = reader.study.saved_context_entry(&saved).unwrap().expect("Saved passage must persist after reopen");
    assert!(entry.marked, "Bookmark flag must persist after reopen");
    assert_eq!(entry.note, "Edited synthetic note");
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
    click(&mut reader, "Study resources");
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
        if wide.get() { click(&mut reader, "View"); click(&mut reader, "Advanced reading tools"); } else {click(&mut reader, "Compare / size");}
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
    click(&mut reader, "Study resources");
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
    click(&mut reader, "Study resources");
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
    click(&mut reader, "References");
    click(&mut reader, "Forget links Workshop");
    assert!(reader.refs.links.is_empty());
    click(&mut reader, "Local imports");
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
    click(&mut reader, "Local imports");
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
        if wide.get() { click(&mut reader, "View"); click(&mut reader, "Advanced reading tools"); } else {click(&mut reader, "Compare / size");}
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
        if wide.get() { click(&mut reader, "View"); click(&mut reader, "Advanced reading tools"); } else {click(&mut reader, "Compare / size");}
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
    click(&mut reader, "H0430G ·");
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
    for (width, height) in [(540., 650.), (903., 644.), (1280., 720.), (1440., 960.)] {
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
                        "Edition: ASV",
                        "Search",
                        "Go to verse",
                        "Cross-references",
                        "Later chapter",
                        "Compare / size",
                        "View",
                        "File",
                        "Study",
                        "Preferences",
                        "Menu",
                        "Inspect",
                        "Study panel",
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
        if width >= 1080. {
            for name in ["Notebook","Library","Edition: ASV","View","File","Study","Preferences","Study panel","Go to verse","Search","Later chapter","Genesis 1:1"] { assert!(seen.iter().any(|s|s==name),"Missing {name}: {seen:?}"); }
            assert!(!seen.iter().any(|s|s=="Cross-references" || s=="Compare / size"),"Advanced tools exposed at first launch");
        } else {
            for name in ["Menu", "Go to verse", "Search", "Edition: ASV", "Study panel", "Later chapter", "Genesis 1:1"] {
                assert!(seen.iter().any(|s| s == name), "Missing compact control {name}: {seen:?}");
            }
            assert!(!seen.iter().any(|s| ["File", "View", "Study", "Preferences"].contains(&s.as_str())), "Compact menu should not duplicate controls");
        }
        assert!(first_token,"First visible verse word must be rendered");
        output.drop_without_applying_deltas();
        if width < 740. {
            use egui::PointerButton;
            let render = |reader: &mut Reader, events| ctx.run_ui(RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| reader.render(ui));
            let output = render(&mut reader, vec![]);
            let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == "Menu" => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            }).expect("Compact menu must be visible");
            output.drop_without_applying_deltas();
            for pressed in [true, false] {
                render(&mut reader, vec![Event::PointerMoved(pos), Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }]).drop_without_applying_deltas();
            }
            let output = render(&mut reader, vec![]);
            for name in ["File", "View", "Study", "Preferences"] {
                assert!(output.shapes.iter().any(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        let bounds = egui::Rect::from_min_size(t.pos, t.galley.size());
                        screen.expand(1.).contains_rect(bounds) && shape.clip_rect.expand(2.).contains_rect(bounds)
                    },
                    _ => false,
                }), "Compact Menu must reveal {name} within viewport");
            }
            output.drop_without_applying_deltas();
            frame(&mut reader, Some((Modifiers::NONE, Key::Escape))).drop_without_applying_deltas();
        }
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
fn word_context_cleared_on_unrelated_navigation_but_kept_for_word_target() {
    let journal = env::temp_dir().join(format!("word-nav-{}-{}.state",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let mut reader = Reader::load(journal.clone(), "ASV".into()).unwrap();
    let genesis = Passage::new("Genesis", 1, 1, "ASV").unwrap();
    reader.navigate(genesis.clone());
    assert_eq!(reader.current, genesis);
    reader.workspace.words.choose_english_at(&genesis, "God", 3);
    assert!(reader.workspace.words.selected.is_some());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200., 800.));
    reader.workspace.tab_word_for_test();
    let render_text = |reader: &mut Reader| {
        ctx.run_ui(egui::RawInput{screen_rect:Some(screen),..Default::default()},|ui| reader.render(ui)).drop_without_applying_deltas();
        let out = ctx.run_ui(egui::RawInput{screen_rect:Some(screen),..Default::default()},|ui| reader.render(ui));
        let text = out.shapes.iter().filter_map(|s| match &s.shape {egui::Shape::Text(t)=>Some(t.galley.text()),_=>None}).collect::<Vec<_>>().join("\n");
        out.drop_without_applying_deltas();
        text
    };
    let text = render_text(&mut reader);
    assert!(text.contains("2385 source rows"),"Genesis God panel must show its H0430G rows before navigation");
    let before=reader.workspace.words.selection_snapshot();
    let next=Passage::new("Genesis",1,2,"ASV").unwrap();
    let ordinal=step_index::index().unwrap().range(&next).next().unwrap();
    // Force real remember failure with an owned disposable directory, not a missing catalog row.
    let blocked=journal.with_extension("blocked-dir");std::fs::create_dir(&blocked).unwrap();
    reader.journal=blocked.clone();
    reader.navigate_from_words(words::WordJump{destination:next,ordinal,page:Some(1)});
    assert!(reader.error.is_some());assert_eq!(reader.current,genesis);
    assert_eq!(reader.workspace.words.selection_snapshot(),before,"failed Word target must leave selected row/key/page/English unchanged");
    reader.journal=journal.clone();std::fs::remove_dir(blocked).unwrap();
    // Explicit source row on the same passage commits selection and drops only old English anchor.
    let same=before.0.unwrap();
    reader.navigate_from_words(words::WordJump{destination:genesis.clone(),ordinal:same,page:Some(1)});
    let after=reader.workspace.words.selection_snapshot();assert!(reader.error.is_none());assert_eq!(after.0,Some(same));assert_eq!(after.1,before.1);assert_eq!(after.2,before.2);assert_eq!(after.3,1);assert!(after.4.is_none());
    reader.workspace.words.choose_english_at(&genesis,"God",3);render_text(&mut reader);
    let missing = Passage::new("Acts", 8, 37, "ASV").unwrap();
    assert!(reader.catalog.lookup(&missing).is_none());
    reader.navigate(missing);
    assert!(reader.error.is_some());
    assert_eq!(reader.current, genesis);
    assert!(reader.workspace.words.selected.is_some(),"failed navigation must retain the word anchor");
    reader.navigate(genesis.clone());
    assert!(reader.error.is_none());
    assert!(reader.workspace.words.selected.is_some(),"same-passage navigation must retain word context");
    reader.query = "John 1:1".into();
    reader.lookup_reference();
    assert_eq!(reader.current, Passage::new("John", 1, 1, "ASV").unwrap());
    assert!(reader.workspace.words.selected.is_none());
    let text = render_text(&mut reader);
    assert!(!text.contains("source rows"),"unrelated John navigation must clear stale verse-context rows");
    assert!(!text.contains("English word:"),"unrelated navigation must clear the old English anchor");
    reader.query = "Genesis 1:1".into();
    reader.lookup_reference();
    assert_eq!(reader.current, genesis);
    reader.workspace.words.choose_english_at(&genesis, "God", 3);
    render_text(&mut reader);
    let click = test_clicks(ctx.clone(), std::cell::Cell::new(true));
    click(&mut reader, "Next hit");
    assert_eq!(reader.current, Passage::new("Genesis", 1, 2, "ASV").unwrap());
    assert!(reader.workspace.words.selected.is_some(),"Word-originated target must keep its source row");
    reader.select(Reader::load(journal.clone(), "WEB".into()).unwrap()).unwrap();
    assert_eq!(reader.current, Passage::new("Genesis", 1, 2, "WEB").unwrap());
    assert!(reader.workspace.words.selected.is_none(),"edition change must reset verse context");
    reader.workspace.tab_word_for_test();
    let text = render_text(&mut reader);
    assert!(!text.contains("source rows"));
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
                let alias = match label { "Imports" => "Library", "Bookmarks and notes" => "Notebook", "Compare / size" => "Study tools", "Inspect" => "Study panel", "Word study" => "Word", "Links" => "References", _ => return None };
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

#[test]
fn compact_word_drawer_keeps_header_and_reading_in_separate_regions() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let journal = env::temp_dir().join(format!("compact-word-{}-{}.state",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    let mut r = Reader::startup(journal).unwrap();
    r.workspace.words.choose_english_at(&r.current, "God", 3);
    r.workspace.tab_word_for_test();
    for (w,h) in [(540.,650.),(903.,644.),(1280.,720.)] {
        let screen=egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(w,h));
        let ctx=egui::Context::default();
        let frame=|r:&mut Reader|ctx.run_ui(egui::RawInput {screen_rect:Some(screen), ..Default::default()},|ui|r.render(ui));
        frame(&mut r).drop_without_applying_deltas();
        let out=frame(&mut r);
        let mut reading=None;
        let mut study=None;
        let mut word_detail=false;
        for shape in &out.shapes {
            if let egui::Shape::Text(t)=&shape.shape {
                let bounds=egui::Rect::from_min_size(t.pos,t.galley.size());
                if t.galley.text()=="In" && shape.clip_rect.expand(2.).contains_rect(bounds) {reading=Some(bounds);}
                if t.galley.text()=="English word: God" && shape.clip_rect.expand(2.).contains_rect(bounds) && screen.expand(2.).contains_rect(bounds) { word_detail=true; }
                if t.galley.text()=="Study panel" && shape.clip_rect.expand(2.).contains_rect(bounds) && bounds.top()>60. {study=Some(bounds);}
            }
        }
        let reading=reading.expect("Visible reading token");
        let study=study.expect("Visible drawer heading");
        assert!(word_detail,"Word detail must be readable in drawer at {w}x{h}");
        assert!(screen.expand(2.).contains_rect(reading) && screen.expand(2.).contains_rect(study));
        assert!(!reading.intersects(study),"overlap {w} {reading:?} {study:?}");
        if w<900. { assert!(reading.bottom() < study.top(),"compact drawer must be stacked: {reading:?} {study:?}"); }
        out.drop_without_applying_deltas();
    }
}



#[test]
fn viewport_title_emits_only_when_passage_changes(){
    fn titles(ctx:&egui::Context,p:&Passage)->Vec<String>{
        let mut output=ctx.run_ui(egui::RawInput::default(),|ui|publish_reader_title(ui.ctx(),p));
        output.textures_delta.clear();
        output.viewport_output.get(&egui::ViewportId::ROOT).expect("root viewport").commands.iter().filter_map(|command|match command{
            egui::ViewportCommand::Title(title)=>Some(title.clone()),
            _=>None,
        }).collect()
    }
    let ctx=egui::Context::default();
    let first=Passage::new("Genesis",1,1,"ASV").unwrap();
    let next=Passage::new("John",3,16,"ASV").unwrap();
    let edition=Passage::new("John",3,16,"WEB").unwrap();
    assert_eq!(titles(&ctx,&first),["BibleDesk Review - ASV Genesis 1:1"]);
    assert!(titles(&ctx,&first).is_empty(),"identical passage requested another title/repaint");
    assert_eq!(titles(&ctx,&next),["BibleDesk Review - ASV John 3:16"]);
    assert!(titles(&ctx,&next).is_empty());
    assert_eq!(titles(&ctx,&edition),["BibleDesk Review - WEB John 3:16"]);
    assert!(titles(&ctx,&edition).is_empty());
    assert_eq!(titles(&egui::Context::default(),&edition),["BibleDesk Review - WEB John 3:16"]);
}

#[test]
fn v24_responsive_floor_and_side_drawer_check() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let journal = env::temp_dir().join(format!(
        "v24-responsive-{}-{}.state",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
    ));
    let mut r = Reader::startup(journal.clone()).unwrap();
    let collect_visible_text = |out: &egui::FullOutput| -> Vec<(String, egui::Rect)> {
        let mut items = Vec::new();
        for shape in &out.shapes {
            if let egui::Shape::Text(t) = &shape.shape {
                let bounds = egui::Rect::from_min_size(t.pos, t.galley.size());
                if shape.clip_rect.expand(2.).contains_rect(bounds) {
                    items.push((t.galley.text().to_owned(), bounds));
                }
            }
        }
        items
    };

    // 1. All 5 v24 Packed Review viewports must show verse text ("In") and single-row top bar
    for (w, h) in [(1920., 1008.), (1280., 720.), (900., 600.), (720., 1000.), (430., 850.)] {
        r.workspace.drawer = false;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let ctx = egui::Context::default();
        let frame = |r: &mut Reader| {
            ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), ..Default::default() },
                |ui| r.render(ui),
            )
        };
        frame(&mut r).drop_without_applying_deltas();
        let out = frame(&mut r);
        let texts = collect_visible_text(&out);
        let has_verse = texts.iter().any(|(s, b)| s == "In" && b.bottom() <= h + 2.);
        assert!(has_verse, "Verse text 'In' must be visible at {w}x{h}; got sample: {:?}", texts.iter().take(25).map(|x| &x.0).collect::<Vec<_>>());
        if w < 1080. {
            let menu_y = texts.iter().find(|(s, _)| s == "Menu").map(|(_, b)| b.center().y);
            let nav_y = texts.iter().find(|(s, _)| s.starts_with("Navigate:")).map(|(_, b)| b.center().y);
            if let (Some(my), Some(ny)) = (menu_y, nav_y) {
                assert!((my - ny).abs() < 12., "Menu ({my}) and Navigate ({ny}) must share one row at {w}x{h}");
            }
        }
        out.drop_without_applying_deltas();
    }

    // 2. Wide viewports (1920x1008, 1280x720) dock Study panel on the right keeping verse visible
    for (w, h) in [(1920., 1008.), (1280., 720.)] {
        r.workspace.drawer = true;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let ctx = egui::Context::default();
        let frame = |r: &mut Reader| {
            ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), ..Default::default() },
                |ui| r.render(ui),
            )
        };
        frame(&mut r).drop_without_applying_deltas();
        let out = frame(&mut r);
        let texts = collect_visible_text(&out);
        let verse = texts.iter().find(|(s, _)| s == "In").map(|(_, b)| *b).expect("verse visible with drawer open");
        let panel_hdr = texts.iter().find(|(s, b)| s == "Study panel" && b.left() > w * 0.5).map(|(_, b)| *b)
            .expect("Study panel must dock on right side on wide viewport");
        assert!(!verse.intersects(panel_hdr), "Study panel must not overlap verse at {w}x{h}");
        out.drop_without_applying_deltas();
    }

    // 3. Verify restored Dec 24 "CHAPTER 1" header on Genesis 1:1 and "John 3" breadcrumb on John 3:16
    r.workspace.drawer = false;
    {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 720.));
        let ctx = egui::Context::default();
        let frame = |r: &mut Reader| {
            ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), ..Default::default() },
                |ui| r.render(ui),
            )
        };
        frame(&mut r).drop_without_applying_deltas();
        let out = frame(&mut r);
        let texts = collect_visible_text(&out);
        assert!(texts.iter().any(|(s, _)| s == "CHAPTER 1"), "Restored Dec 24 'CHAPTER 1' book header must render on Genesis 1:1");
        out.drop_without_applying_deltas();
    }
    r.query = "John 3:16".into();
    r.lookup_reference();
    assert_eq!(r.current.book, "John");
    assert_eq!(r.current.chapter, 3);
    assert_eq!(r.current.verse, 16);
    {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 720.));
        let ctx = egui::Context::default();
        let frame = |r: &mut Reader| {
            ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), ..Default::default() },
                |ui| r.render(ui),
            )
        };
        frame(&mut r).drop_without_applying_deltas();
        let out = frame(&mut r);
        let texts = collect_visible_text(&out);
        assert!(texts.iter().any(|(s, _)| s == "John 3"), "Quiet 'John 3' breadcrumb must stay visible after deep verse jump");
        out.drop_without_applying_deltas();
    }

    // 4. TSV import schema hint visible in Library -> Local imports
    r.library.visible = true;
    {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 720.));
        let ctx = egui::Context::default();
        let frame = |r: &mut Reader, events: Vec<egui::Event>| {
            ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), events, ..Default::default() },
                |ui| r.render(ui),
            )
        };
        frame(&mut r, vec![]).drop_without_applying_deltas();
        let out = frame(&mut r, vec![]);
        let texts = collect_visible_text(&out);
        let tab_pos = texts
            .iter()
            .find(|(s, _)| s == "Local imports")
            .map(|(_, b)| b.center())
            .expect("Local imports tab visible");
        out.drop_without_applying_deltas();
        for pressed in [true, false] {
            frame(
                &mut r,
                vec![
                    egui::Event::PointerMoved(tab_pos),
                    egui::Event::PointerButton {
                        pos: tab_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
        frame(&mut r, vec![]).drop_without_applying_deltas();
        let out2 = frame(&mut r, vec![]);
        let texts2 = collect_visible_text(&out2);
        assert!(texts2.iter().any(|(s, _)| s.contains("edition") && s.contains("chapter") && s.contains("verse")), "Local imports must display TSV column schema hint");
        out2.drop_without_applying_deltas();
    }

    let _ = std::fs::remove_file(&journal);
}

#[test]
fn expanded_menus_and_toolbar_guard_unsaved_notes() {
    let journal = env::temp_dir().join(format!(
        "bd-menu-guard-{}-{}.state",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let mut r = Reader::load(journal.clone(), "ASV".into()).unwrap();
    let origin = r.current.clone();
    r.navigate(Passage::new("John", 3, 16, "ASV").unwrap());
    let anchor = r.current.clone();
    assert!(!r.refs.history.is_empty());
    r.preferences.active.history = true;
    r.preferences.remember("shepherd");
    r.workspace.keep_margin_editor_visible();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 720.));
    let render = |r: &mut Reader, events: Vec<egui::Event>| {
        ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| r.render(ui))
    };
    let find_center = |out: &egui::FullOutput, label: &str| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        })
    };
    let press = |r: &mut Reader, pos: egui::Pos2| {
        for pressed in [true, false] {
            render(r, vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() },
            ]).drop_without_applying_deltas();
        }
    };

    // Open the real margin note editor via "Add note" then type unsaved text.
    render(&mut r, vec![]).drop_without_applying_deltas();
    let out = render(&mut r, vec![]);
    let add_note = find_center(&out, "Add note").expect("Add note button visible in margin panel");
    out.drop_without_applying_deltas();
    press(&mut r, add_note);
    r.set_draft("Unsaved private note");
    assert!(r.nav_locked());

    render(&mut r, vec![]).drop_without_applying_deltas();
    let out = render(&mut r, vec![]);
    let back_btn = find_center(&out, "←").or_else(|| find_center(&out, "Back")).expect("Back button visible");
    let back_one = find_center(&out, "Back one passage").expect("Back one passage visible");
    let go_btn = find_center(&out, "Go to verse").expect("Go to verse visible");
    let view_menu = find_center(&out, "View");
    let recent_menu = find_center(&out, "Recent searches");
    out.drop_without_applying_deltas();

    // Clicking disabled navigation/action controls must not move passage or alter draft.
    r.query = "Genesis 1:1".into();
    press(&mut r, back_btn);
    press(&mut r, back_one);
    press(&mut r, go_btn);
    assert_eq!(r.current, anchor);
    assert_ne!(r.current, origin);

    if let Some(pos) = recent_menu {
        press(&mut r, pos);
        let out = render(&mut r, vec![]);
        if let Some(item) = find_center(&out, "shepherd") {
            out.drop_without_applying_deltas();
            press(&mut r, item);
            assert_eq!(r.query, "Genesis 1:1", "Recent searches must stay guarded while note is unsaved");
        } else {
            out.drop_without_applying_deltas();
        }
    }

    if let Some(pos) = view_menu {
        press(&mut r, pos);
        let out = render(&mut r, vec![]);
        if let Some(item) = find_center(&out, "Advanced reading tools") {
            out.drop_without_applying_deltas();
            press(&mut r, item);
            assert!(!r.workspace.controls, "View -> Advanced reading tools must stay guarded while note is unsaved");
        } else {
            out.drop_without_applying_deltas();
        }
    }

    let _ = std::fs::remove_file(&journal);
}

#[test]
fn v26_slim_rail_persistence_and_right_study_guide_drawer() {
    let journal = env::temp_dir().join(format!(
        "bd-v26-rail-guide-{}-{}.state",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let mut r = Reader::load(journal.clone(), "ASV".into()).expect("ASV load");
    // Slim icon rail by default
    assert!(!r.preferences.active.nav_expanded, "left navy rail must default to slim icon rail");

    // Persist expanded setting and verify reload remembers it
    r.preferences.active.nav_expanded = true;
    r.preferences.persist_active(&journal).expect("persist nav_expanded");
    let reloaded = preferences::Options::read(&journal).expect("reload options");
    assert!(reloaded.nav_expanded, "nav_expanded must persist across restarts");

    // Reset to default slim rail and verify Study guide opens as a RIGHT-hand pane at 853x480 logical (1280x720 @ 150% DPI)
    r.preferences.active.nav_expanded = false;
    r.workspace.open_study_guide();
    let ctx = egui::Context::default();
    let run_size = |r: &mut Reader, w: f32, h: f32| {
        for _ in 0..2 {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                    ..Default::default()
                },
                |ui| r.render(ui),
            )
            .drop_without_applying_deltas();
        }
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                ..Default::default()
            },
            |ui| r.render(ui),
        );
        fn collect(s: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
            match s {
                egui::Shape::Text(t) => out.push((t.galley.text().to_owned(), t.pos)),
                egui::Shape::Vec(v) => for inner in v { collect(inner, out); },
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for s in &out.shapes {
            collect(&s.shape, &mut texts);
        }
        out.drop_without_applying_deltas();
        texts
    };

    let texts_wide = run_size(&mut r, 853., 480.);
    let guide_x = texts_wide
        .iter()
        .find(|(s, _)| s.contains("Open guided practice"))
        .map(|(_, p)| p.x)
        .unwrap_or_else(|| panic!("Study guide body visible at 853x480; got {:?}", texts_wide));
    assert!(guide_x > 440., "Study guide must dock on the right at 1280x720 @ 150% DPI (got x={guide_x})");

    // At compact 600x400 logical (900x600 @ 150% DPI), Study guide falls back to adaptive bottom sheet
    let texts_compact = run_size(&mut r, 600., 400.);
    let guide_y = texts_compact
        .iter()
        .find(|(s, _)| s == "Dismiss")
        .map(|(_, p)| p.y)
        .expect("Study guide bottom sheet visible at compact 600x400");
    assert!(guide_y > 160., "Study guide must use adaptive bottom sheet at compact 600x400 (got y={guide_y})");

    let _ = std::fs::remove_file(&journal);
    let _ = std::fs::remove_file(journal.with_extension("state.preferences.json"));
}

