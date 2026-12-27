use super::*;
mod context;
mod evidence;

pub(super) fn edition(source: &str) -> io::Result<Catalog> {
    match source {
        "" => Ok(Catalog::demo()),
        "ASV" | "WEB" => super::bundled::edition(source),
        _ => {
            let c = Catalog::import(std::path::Path::new(source))?;
            if matches!(c.first().unwrap().address.edition.as_str(), "ASV" | "WEB") {
                return Err(io::Error::other(
                    "ASV and WEB are reserved for bundled editions. Give the TSV a unique edition ID.",
                ));
            }
            Ok(c)
        }
    }
}

pub(super) struct Workspace {
    starts: Vec<usize>,
    pub(super) desk: bool,
    pub(super) focus: bool,
    tab: usize,
    evidence: evidence::Browser,
    plan: Option<Result<bibledesk_native_reader::reading_plan::ReadingPlanRepository, String>>,
    guided: Option<guided_learning::GuidedLesson>,
    guided_notice: Option<String>,
    guided_picker: bool,
    pub(super) drawer: bool,
    pub(super) nav_rail: bool,
    pub(super) controls: bool,
    pub(super) words: words::State,
    crossrefs: graph_ui::CrossReferences,
    named: graph_ui::NamedStudy,
    reader_links: words::ReaderLinks,
    all_word_context: bool,
    pub(super) resources: words::resources::Browser,
    parallel: bool,
    flowing: bool,
    reveal: bool,
    pub(super) comparison: Option<Catalog>,
    pub(super) path: String,
}

impl Workspace {
    pub(super) fn new(catalog: &Catalog) -> Self {
        let rows = catalog.readings();
        let starts = (0..rows.len())
            .filter(|&i| {
                i == 0 || {
                    let a = &rows[i - 1].address;
                    let b = &rows[i].address;
                    a.book != b.book || a.chapter != b.chapter
                }
            })
            .collect();
        Self {
            starts,
            desk: false,
            focus: false,
            tab: 0,
            evidence: Default::default(),
            plan: None,
            guided: None,
            guided_notice: None,
            guided_picker: false,
            drawer: false,
            nav_rail: false,
            controls: false,
            words: Default::default(),
            crossrefs: Default::default(),
            named: Default::default(),
            reader_links: Default::default(),
            all_word_context: false,
            resources: Default::default(),
            parallel: false,
            flowing: false,
            reveal: true,
            comparison: None,
            path: String::new(),
        }
    }
    pub(super) fn reveal(&mut self) {
        self.reveal = true;
    }
    pub(super) fn keep_margin_editor_visible(&mut self){self.drawer=true;self.tab=0;self.focus=false;}
    pub(super) fn open_learning(&mut self){self.drawer=true;self.tab=9;self.focus=false;self.guided_picker=true;}
    pub(super) fn open_study_guide(&mut self){self.drawer=true;self.tab=4;self.focus=false;}
    pub(super) fn is_study_guide_tab(&self)->bool{matches!(self.tab,4|9)}
}

impl Reader {
    fn margin_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        let available = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let width = available.width().min(w).max(1.);
        // A narrow viewport needs a full-width study surface, not a dock that
        // consumes most of the reading column. Separate panel IDs retain sizes.
        let controls=controller::layout(ui);
        let large=controls.control_height>32.;
        // Study guide opens on demand as a dedicated RIGHT-hand pane/drawer whenever usable
        // (>= 720px central width and >= 360px height), falling back to an adaptive bottom sheet
        // only on narrow/short screens. General study tools keep the >= 900px right-drawer threshold.
        let guide_mode = self.workspace.is_study_guide_tab();
        let bottom = if guide_mode {
            controller::active(ui) || width < 720. || available.height() < 320.
        } else {
            controls.bottom_study || width < 900. || available.height() < 460.
        };
        if ui.input(|i| i.key_pressed(egui::Key::Escape))
            && !self.study.margin_dirty()
            && !self.nav_locked()
            && !self.workspace.desk
        {
            self.study.close_margin_if_clean();
            self.workspace.drawer = false;
            return;
        }
        let dock = if bottom {
            let max_height = (available.height() * 0.50).max(140.);
            let min_height = (available.height() * 0.32).max(120.).min(max_height);
            egui::Panel::bottom("margin-bottom").resizable(true)
                .default_size((available.height() * 0.48).clamp(min_height, max_height))
                .size_range(min_height..=max_height)
        } else {
            egui::Panel::right("margin").resizable(true)
                .default_size((width * 0.34).clamp(295., 380.))
                .size_range(260. ..=(width * 0.38).clamp(280., 400.))
        };
        dock
            .frame(egui::Frame::new().fill(if self.preferences.active.night {egui::Color32::from_rgb(30,39,51)}else{egui::Color32::from_rgb(255,253,247)}).inner_margin(16.))
            .show(ui, |ui| {
                surface_style(ui,self.preferences.active.night);
                if !bottom { ui.set_max_width(ui.available_width()); }
                ui.spacing_mut().item_spacing.y=5.;
                ui.spacing_mut().button_padding=egui::vec2(8.,4.);
                ui.spacing_mut().interact_size.y=if large{controls.control_height}else{25.};
                if bottom {
                    let p=&self.current;
                    let passage=format!("{} {} {}:{}",p.edition,p.book,p.chapter,p.verse);
                    ui.horizontal_wrapped(|ui|{
                        ui.label(RichText::new("Study panel").size(17.).strong());
                        ui.strong(passage);
                        if !self.workspace.desk || self.workspace.drawer {
                            let allowed=!self.study.margin_dirty()&&!self.nav_locked();
                            let dismiss=ui.add_enabled(allowed,Button::new("Dismiss")).on_hover_text("Close study panel");
                            if controller::clicked(ui,&dismiss,allowed){self.study.close_margin_if_clean();self.workspace.drawer=false;}
                        }
                        if (self.workspace.guided.is_some()||self.workspace.guided_picker)&&self.workspace.tab!=9 {
                            let allowed=!self.nav_locked();let back=ui.add_enabled(allowed,Button::new("Return to guided learning"));
                            if controller::clicked(ui,&back,allowed)&&self.guided_return_to_learning().is_err(){self.error=Some("Save or cancel your private note before returning to practice.".into());}
                        }
                        if let Some(prev)=self.refs.history.last().cloned(){
                            let allowed=!self.nav_locked();let back=ui.add_enabled(allowed,Button::new("Back one passage"));
                            if controller::clicked(ui,&back,allowed){self.visit(prev,false);}
                        }
                    });
                    if self.study.margin_dirty(){ui.small("Save or cancel the margin note before switching study tools.");}
                    else {
                        const PRIMARY:&[(usize,&str)]=&[(6,"Word"),(1,"References"),(12,"Sources"),(0,"Notes")];
                        const EXTRA:&[(usize,&str)]=&[(9,"Reading plan"),(11,"Study context"),(2,"Glossary"),(3,"Commentary"),(4,"Study guide"),(5,"History"),(7,"Lexicons"),(8,"Linked Scripture"),(10,"Evidence context")];
                        let allowed=!self.nav_locked();
                        ui.horizontal_wrapped(|ui|{
                            for &(id,name) in PRIMARY{
                                let choice=ui.add_enabled(allowed,egui::Button::selectable(self.workspace.tab==id,name));
                                if controller::clicked(ui,&choice,allowed){self.workspace.tab=id;}
                            }
                            // Popup scrolls in its own bounded viewport; it never grows the inline header.
                            ui.add_enabled_ui(allowed,|ui|{
                                ui.menu_button("More study tools", |ui| {
                                    egui::ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                                        for &(id,name) in EXTRA{
                                            let choice=ui.selectable_label(self.workspace.tab==id,name);
                                            if controller::clicked(ui,&choice,allowed){self.workspace.tab=id;ui.close();}
                                        }
                                    });
                                });
                            });
                            if let Some((_,name))=EXTRA.iter().find(|(id,_)|*id==self.workspace.tab){ui.strong(*name);}
                        });
                    }
                } else if guide_mode {
                    let anchor = {
                        let p = &self.current;
                        format!("{} · {} {}:{}", p.edition, p.book, p.chapter, p.verse)
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Study guide").size(18.).strong());
                        let allowed = !self.study.margin_dirty() && !self.nav_locked();
                        let close = ui.add_enabled(allowed, Button::new("Close")).on_hover_text("Close Study guide (Esc)");
                        if controller::clicked(ui, &close, allowed) {
                            self.study.close_margin_if_clean();
                            self.workspace.drawer = false;
                        }
                        let tools = ui.add_enabled(allowed, Button::new("Study tools")).on_hover_text("Switch to Word, References, Sources, and Notes");
                        if controller::clicked(ui, &tools, allowed) {
                            self.workspace.tab = 6;
                        }
                    });
                    ui.small(&anchor);
                }else{
                let anchor = {
                    let p = &self.current;
                    format!("{} · {} {}:{}", p.edition, p.book, p.chapter, p.verse)
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Study panel").size(18.).strong());
                    if !self.workspace.desk || self.workspace.drawer {let allowed=!self.study.margin_dirty()&&!self.nav_locked();let dismiss=ui.add_enabled(allowed,Button::new("Dismiss")).on_hover_text("Close study panel");if controller::clicked(ui,&dismiss,allowed){self.study.close_margin_if_clean();self.workspace.drawer=false;}}
                });
                if (self.workspace.guided.is_some()||self.workspace.guided_picker)&&self.workspace.tab!=9{let allowed=!self.nav_locked();let response=ui.add_enabled(allowed,Button::new("Return to guided learning"));if controller::clicked(ui,&response,allowed)&&self.guided_return_to_learning().is_err(){self.error=Some("Save or cancel your private note before returning to practice.".into());}}
                if let Some(prev) = self.refs.history.last().cloned() {
                    let allowed = !self.nav_locked();
                    let back = ui.add_enabled(allowed, Button::new("Back one passage"));
                    if controller::clicked(ui, &back, allowed) { self.visit(prev,false); }
                }
                ui.label(RichText::new(&anchor).size(15.).strong());
                if self.study.margin_dirty(){ui.small("Save or cancel the margin note before switching study tools.");}
                else if !self.workspace.desk {
                    const PRIMARY:&[(usize,&str)]=&[(6,"Word"),(1,"References"),(12,"Sources"),(0,"Notes")];
                    const EXTRA:&[(usize,&str)]=&[(9,"Reading plan"),(11,"Study context"),(2,"Glossary"),(3,"Commentary"),(4,"Study guide"),(5,"History"),(7,"Lexicons"),(8,"Linked Scripture"),(10,"Evidence context")];
                    let allowed=!self.nav_locked();
                    ui.horizontal_wrapped(|ui| {
                        for &(id,name) in PRIMARY {
                            let choice=ui.add_enabled(allowed,egui::Button::selectable(self.workspace.tab==id,name));
                            if controller::clicked(ui,&choice,allowed){self.workspace.tab=id;}
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(allowed,|ui|{
                            ui.menu_button("More study tools", |ui| {
                                egui::ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                                    for &(id,name) in EXTRA {
                                        let choice=ui.selectable_label(self.workspace.tab==id,name);
                                        if controller::clicked(ui,&choice,allowed){self.workspace.tab=id;ui.close();}
                                    }
                                });
                            });
                        });
                        if let Some((_,name))=EXTRA.iter().find(|(id,_)|*id==self.workspace.tab){ui.strong(*name);}
                    });
                } else {
                ui.horizontal_wrapped(|ui| {
                    for (i, name) in [
                        "Notes",
                        "Links",
                        "Glossary",
                        "Commentary",
                        "Study guide",
                        "History",
                        "Word study",
                        "Lexicons",
                        "Linked Scripture",
                        "Reading plan",
                        "Evidence context",
                        "Study context",
                        "Sources",
                    ]
                    .iter()
                    .enumerate()
                    {
                        if self.workspace.desk || [0, 1, 6, 9, 11, 12].contains(&i) {
                            if controller::active(ui){let tab=ui.selectable_label(self.workspace.tab==i,*name);if controller::clicked(ui,&tab,!self.nav_locked()){self.workspace.tab=i;}}
                            else{ui.selectable_value(&mut self.workspace.tab,i,*name);}
                        }
                    }
                });
                if !self.workspace.desk {
                    ui.collapsing("More study tools", |ui| {
                        for (i, name) in [(2,"Glossary"),(3,"Commentary"),(4,"Study guide"),(5,"History"),(7,"Lexicons"),(8,"Linked Scripture"),(10,"Evidence context")] {
                            ui.selectable_value(&mut self.workspace.tab, i, name);
                        }
                    });
                }
                }
                }
                // Calculate the source body from the available panel, not from an open inline menu.
                let p=&self.current;
                let anchor=format!("{} {}:{}",p.book,p.chapter,p.verse);
                ui.separator();
                let mut jump: Option<Passage> = None;
                let mut word_jump: Option<words::WordJump> = None;
                egui::ScrollArea::vertical()
                    .id_salt(("margin", self.workspace.tab, &anchor))
                    .show(ui, |ui| {match self.workspace.tab {
                        0 => self.margin_note_ui(ui),
                        7 => {
                            jump = self
                                .workspace
                                .resources
                                .panel(ui, &self.catalog, &self.current);
                        }
                        6 => {
                            ui.checkbox(&mut self.workspace.all_word_context,"All English word context controls").on_hover_text("Optional advanced reader affordance; original source rows stay available in either mode. No English alignment is asserted.");
                            match words::panel(
                                ui,
                                &self.current,
                                &mut self.workspace.words,
                                self.preferences.active.script,
                                &self.catalog,
                            ) {
                                Some(words::PanelJump::Word(p))=>word_jump=Some(p),
                                Some(words::PanelJump::Other(p))=>jump=Some(p),
                                None=>{},
                            }
                        }
                        12 => jump = self.workspace.named.panel(ui,&self.current,&self.catalog),
                        9 => jump = self.plan_panel(ui),
                        10 => {
                            jump = self.workspace.evidence.panel(
                                ui,
                                &self.catalog,
                                &self.current,
                                &self.journal,
                                &mut self.library,
                            )
                        }
                        11 => jump = self.context_panel(ui),
                        8 => match self.linked_scripture(ui, &anchor) {
                            Some(words::PanelJump::Word(p)) => word_jump = Some(p),
                            Some(words::PanelJump::Other(p)) => jump = Some(p),
                            None => {}
                        },
                        1 => {
                            jump = self.workspace.crossrefs.panel(ui, &self.current, &self.catalog);
                            let targets = self.refs.links.targets(&self.catalog, &self.current);
                            if !targets.is_empty() { ui.separator(); ui.strong("Your imported links (local only)"); }
                            for target in targets {
                                match target.result {
                                    Ok((p, end)) => {
                                        let text = if p == end {
                                            target.label
                                        } else {
                                            format!("{} (range start)", target.label)
                                        };
                                        if ui.button(text).clicked() {
                                            jump = Some(p);
                                        }
                                    }
                                    Err(error) => {
                                        ui.add_enabled(false, Button::new(target.label));
                                        ui.small(error);
                                    }
                                }
                            }
                        }
                        5 => {
                            if self.refs.history.is_empty() {
                                ui.label("No earlier passages this session.");
                            }
                            for dest in self.refs.history.iter().rev() {
                                if ui
                                    .button(format!(
                                        "{} {}:{}",
                                        dest.book, dest.chapter, dest.verse
                                    ))
                                    .clicked()
                                {
                                    jump = Some(dest.clone());
                                }
                            }
                        }
                        2 => {
                            ui.label(
                                "Local glossary · English terms are not original-language tokens.",
                            );
                            if ui.button("Look up verse words").clicked() {
                                self.open_resources();
                            }
                        }
                        3 => {
                            ui.label(self.modules.commentary(&self.current));
                        }
                        4 => self.study_guide_entry_panel(ui),
                        _ => {
                            ui.label("Observation · What does the passage say in context?");
                            ui.label("Interpretation · What evidence supports your reading?");
                            ui.label("Application · What questions remain?");
                            if ui.button("Write a verse note").clicked() {
                                self.modules.reset();
                                self.show_study();
                            }
                        }
                    };controller::scroll_page(ui);});
                if let Some(p) = word_jump {
                    self.navigate_from_words(p);
                } else if let Some(p) = jump {
                    self.navigate(p);
                }
            });
    }
    /// Entry to the existing human-guided learning and source context pathways.
    /// Selecting a view never starts a lesson, saves progress, writes notes or moves the verse.
    fn study_guide_entry_panel(&mut self,ui:&mut egui::Ui){
        ui.heading("Study guide");
        ui.small("Read, Notice, Explore, Reflect. Follow your own observations and the cited sources, not generated answers.");
        ui.add_space(3.);
        let unlocked=!self.nav_locked();
        ui.strong("Guided practice");
        let guided=ui.add_enabled(unlocked,Button::new("Open guided practice"));
        if controller::clicked(ui,&guided,unlocked){self.workspace.open_learning();return;}
        ui.separator();
        ui.strong("Study context and private guide document");
        let context=ui.add_enabled(unlocked,Button::new("Open Study context"));
        if controller::clicked(ui,&context,unlocked){self.workspace.tab=11;self.workspace.drawer=true;self.workspace.focus=false;return;}
        if !unlocked{ui.small("Save or cancel unsaved changes before switching study tools.");}
        ui.small("Missing or unsupported source records are not answers. Cite the source and retain uncertainty.");
    }
    pub(super) fn set_mode(&mut self, desk: bool) {
        if self.study.margin_dirty(){return;}
        self.study.close_margin_if_clean();
        self.workspace.desk = desk;
        self.workspace.drawer = false;
        if let Err(e) =
            library::write_settings(self.journal.with_extension("state.view.json"), &desk)
        {
            self.error = Some(format!("Could not save reading mode: {e}"));
        }
    }
    // Controller chapter edges share the reader's existing indexed chapter starts and visit guard.
    pub(super) fn controller_study_tab(&mut self,forward:bool){
        if self.nav_locked() || self.destination()!="Read" {return;}
        if !self.workspace.drawer && !self.workspace.desk{
            self.workspace.drawer=true;self.workspace.focus=false;
            self.workspace.tab=if forward{6}else{0};return;
        }
        let order:[usize;6]=[6,1,12,0,9,11];
        self.workspace.tab=controller::cycle_tab(&order,self.workspace.tab,forward);
    }
    pub(super) fn controller_chapter(&mut self,forward:bool){
        if self.destination()!="Read"||self.nav_locked(){return;}
        let rows=self.catalog.readings();let starts=&self.workspace.starts;
        let Some(index)=starts.iter().position(|&i|rows[i].address.book==self.current.book&&rows[i].address.chapter==self.current.chapter) else{return;};
        let next=if forward{index.checked_add(1)}else{index.checked_sub(1)};
        if let Some(p)=next.and_then(|n|starts.get(n)).map(|&i|rows[i].address.clone()){self.navigate(p);}
    }
    pub(super) fn inspect(&mut self, ui: &mut egui::Ui) {
        if self.study.margin_dirty(){self.workspace.keep_margin_editor_visible();self.margin_panel(ui,ui.available_width());return;}
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.study.close_margin_if_clean();self.workspace.drawer = false;
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::I)) {
            self.workspace.drawer = !self.workspace.drawer;
        }
        if self.workspace.drawer {
            self.margin_panel(ui, ui.available_width());
        }
    }
    pub(super) fn desk(&mut self, ui: &mut egui::Ui) -> bool {
        if self.study.margin_dirty(){return false;}
        if self.workspace.focus {
            if ui.button("Exit focus").clicked() {
                self.workspace.focus = false;
            }
            self.chapter_view(ui);
            return true;
        }
        if !self.workspace.desk || controller::layout(ui).bottom_study || ui.available_width() < 850. {
            return false;
        }
        let w = ui.available_width();
        egui::Panel::left("shelf")
            .resizable(true)
            .default_size(155.)
            .size_range(125. ..=w * 0.22)
            .show(ui, |ui| {
                if ui.button("Close workspace").clicked() {
                    self.set_mode(false);
                }
                if ui.button("Imports").clicked() {
                    self.library.visible = true;
                }
                ui.heading(&self.current.edition);
                let mut target = None;
                egui::ScrollArea::vertical()
                    .id_salt("books")
                    .show(ui, |ui| {
                        let mut last = "";
                        for &i in &self.workspace.starts {
                            let p = &self.catalog.readings()[i].address;
                            if p.book != last {
                                last = &p.book;
                                if ui
                                    .selectable_label(p.book == self.current.book, &p.book)
                                    .clicked()
                                {
                                    target = Some(p.clone());
                                }
                            }
                        }
                    });
                if let Some(p) = target {
                    self.navigate(p);
                }
            });
        self.margin_panel(ui, w);
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut self.workspace.focus, "Focus");
            ui.toggle_value(&mut self.workspace.flowing, "Continuous text");
            if self.workspace.comparison.is_some() {
                ui.toggle_value(&mut self.workspace.parallel, "Parallel");
            }
            if ui.button("Settings").clicked() {
                self.preferences.begin();
            }
            if ui.button("Reading page").clicked() {
                self.set_mode(false);
            }
        });
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        let compact = ui.available_width() < 740.;
        ui.horizontal_wrapped(|ui| self.query_controls(ui, compact));
        self.query_results(ui, compact);
        self.chapter_view_in_layout(ui, true);
        true
    }
    pub(super) fn chapter_view(&mut self, ui: &mut egui::Ui) {
        self.chapter_view_in_layout(ui, false);
    }
    fn chapter_view_in_layout(&mut self, ui: &mut egui::Ui, in_desk: bool) {
        let nav_unlocked = !self.nav_locked();
        let rows = self.catalog.readings();
        let starts = &self.workspace.starts;
        let p = &self.current;
        let first = |i: usize| &rows[starts[i]].address;
        let index = starts
            .iter()
            .position(|&i| rows[i].address.book == p.book && rows[i].address.chapter == p.chapter)
            .unwrap();
        let mut jump = None;
        let mut word_click = None;
        let mut margin_click=false;
        let mut desk = false;
        let key = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, k));
        if nav_unlocked {
            if key(egui::Key::ArrowLeft) {
                jump = self.catalog.previous(p).map(|r| r.address.clone());
            }
            if key(egui::Key::ArrowRight) {
                jump = self.catalog.next(p).map(|r| r.address.clone());
            }
            if key(egui::Key::PageUp) && index > 0 {
                jump = Some(first(index - 1).clone());
            }
            if key(egui::Key::PageDown) && index + 1 < starts.len() {
                jump = Some(first(index + 1).clone());
            }
        }
        let simple_page = !in_desk && !self.workspace.controls && (self.workspace.nav_rail || (!self.workspace.desk && !self.files && matches!(p.edition.as_str(), "ASV" | "WEB")));
        if !self.workspace.focus && !simple_page {
            if !in_desk {
                let can_open_desk = ui.available_width() >= 850.;
                ui.horizontal_wrapped(|ui| {
                    if !self.workspace.nav_rail {
                        if ui.add_enabled(!self.study.margin_dirty(),Button::new("Prayer Atlas")).clicked() { self.atlas.open(&self.journal); }
                        if ui.add_enabled(!self.study.margin_dirty(),Button::new("Documents")).clicked() { self.documents.open(&self.journal); }
                    }
                    if can_open_desk && (self.workspace.controls || !matches!(p.edition.as_str(), "ASV" | "WEB")) && ui.button("Study workspace").clicked() {
                        desk = true;
                    }
                    ui.toggle_value(&mut self.workspace.focus,"Focus");
                    if !self.workspace.nav_rail {
                        ui.toggle_value(&mut self.workspace.drawer,"Inspect").on_hover_text("Ctrl+I | Notes, links and original words. Escape dismisses.");
                        ui.toggle_value(&mut self.workspace.controls,"Compare / size");
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                let book_label = ui.label("Book");
                egui::ComboBox::from_id_salt("book")
                    .selected_text(&p.book)
                    .show_ui(ui, |ui| {
                        for i in 0..starts.len() {
                            let a = first(i);
                            if (i == 0 || a.book != first(i - 1).book)
                                && ui.selectable_label(a.book == p.book, &a.book).clicked()
                            {
                                jump = Some(a.clone());
                            }
                        }
                    })
                    .response
                    .labelled_by(book_label.id);
                let chapter_label = ui.label("Chapter");
                egui::ComboBox::from_id_salt("chapter")
                    .width(60.)
                    .selected_text(p.chapter.to_string())
                    .show_ui(ui, |ui| {
                        for i in 0..starts.len() {
                            let a = first(i);
                            if a.book == p.book
                                && ui
                                    .selectable_label(index == i, a.chapter.to_string())
                                    .clicked()
                            {
                                jump = Some(a.clone());
                            }
                        }
                    })
                    .response
                    .labelled_by(chapter_label.id);
                if ui
                    .add_enabled(index > 0, Button::new("Earlier chapter"))
                    .clicked()
                {
                    jump = Some(first(index - 1).clone());
                }
                if ui
                    .add_enabled(index + 1 < starts.len(), Button::new("Later chapter"))
                    .clicked()
                {
                    jump = Some(first(index + 1).clone());
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.catalog.previous(p).is_some(),
                        Button::new("Previous verse"),
                    )
                    .clicked()
                {
                    jump = Some(self.catalog.previous(p).unwrap().address.clone());
                }
                ui.heading(format!("{} {}:{}", p.book, p.chapter, p.verse));
                if ui
                    .add_enabled(self.catalog.next(p).is_some(), Button::new("Next verse"))
                    .clicked()
                {
                    jump = Some(self.catalog.next(p).unwrap().address.clone());
                }
            });
            if in_desk || self.files || self.workspace.controls {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Compare verse");
                    let mut choice = None;
                    for id in ["ASV", "WEB"] {
                        if ui.add_enabled(p.edition != id, Button::new(id)).clicked() {
                            choice = Some(id.to_owned());
                        }
                    }
                    if self.files {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.workspace.path)
                                .hint_text("Second .tsv path")
                                .desired_width(185.),
                        );
                        if ui.button("Compare file").clicked() {
                            choice = Some(self.workspace.path.trim().trim_matches('"').to_owned());
                        }
                    }
                    ui.separator();
                    if ui
                        .add_enabled(self.font_size > 16., Button::new("Smaller"))
                        .clicked()
                    {
                        self.font_size -= 2.;
                        self.preferences.active.size = self.font_size;
                        if let Err(e) = self.preferences.persist_active(&self.journal) {
                            self.error = Some(format!(
                                "Reading size changed but could not be saved. {e}"
                            ));
                        }
                    }
                    ui.label(format!("{} pt", self.font_size));
                    if ui
                        .add_enabled(self.font_size < 32., Button::new("Larger"))
                        .clicked()
                    {
                        self.font_size += 2.;
                        self.preferences.active.size = self.font_size;
                        if let Err(e) = self.preferences.persist_active(&self.journal) {
                            self.error = Some(format!(
                                "Reading size changed but could not be saved. {e}"
                            ));
                        }
                    }
                    ui.label("Keys").on_hover_text(
                        "Ctrl+F   Search\nCtrl+G   Go to verse\nAlt+Left / Right   Verse\nAlt+Page Up / Down   Chapter",
                    );
                    if let Some(source) = choice {
                        let result = if source.is_empty() {
                            Err(io::Error::other("Enter a comparison file path"))
                        } else {
                            edition(&source)
                        };
                        match result {
                            Ok(c) if c.first().unwrap().address.edition != p.edition => {
                                self.workspace.comparison = Some(c);
                                self.preferences.active.compare = source.clone();
                                match self.preferences.persist_active(&self.journal) {
                                    Ok(()) => self.error = None,
                                    Err(e) => {
                                        self.error = Some(format!(
                                            "Comparison set but choice could not be saved. {e}"
                                        ))
                                    }
                                }
                            }
                            Ok(_) => self.error = Some("Select a different edition".into()),
                            Err(e) => self.error = Some(format!("Comparison failed. {e}")),
                        }
                    }
                    if self.workspace.comparison.is_some() && ui.button("Hide").clicked() {
                        self.workspace.comparison = None;
                        self.preferences.active.compare.clear();
                        if let Err(e) = self.preferences.persist_active(&self.journal) {
                            self.error = Some(format!(
                                "Comparison hidden but choice could not be saved. {e}"
                            ));
                        }
                    }
                });
            }
        }
        let parallel = in_desk
            && self.workspace.parallel
            && !self.workspace.focus
            && self.workspace.comparison.is_some()
            && ui.available_width() > 370.;
        if let Some(c) = self
            .workspace
            .comparison
            .as_ref()
            .filter(|_| !parallel && !self.workspace.focus && (!self.workspace.nav_rail || self.workspace.controls || in_desk))
        {
            let id = &c.first().unwrap().address.edition;
            let key = Passage {
                edition: id.clone(),
                ..p.clone()
            };
            let text = c
                .lookup(&key)
                .map_or("Verse unavailable in this edition", |r| r.text.as_str());
            egui::ScrollArea::vertical()
                .id_salt("comparison")
                .max_height(72.)
                .show(ui, |ui| {
                    ui.label(RichText::new(format!("{id}   {text}")).size(self.font_size - 2.));
                });
        }
        ui.separator();
        if parallel {
            let c = self.workspace.comparison.as_ref().unwrap();
            ui.label(format!(
                "{}  |  {} · Exact references only",
                p.edition,
                c.first().unwrap().address.edition
            ));
        }
        // On deep verse jumps (verse > 4), show a quiet borderless breadcrumb on the paper canvas
        // so book/chapter context remains clear without a heavy shaded sticky banner.
        if !in_desk && !parallel && p.verse > 4 {
            let night = self.preferences.active.night;
            let paper = if night { egui::Color32::from_rgb(32, 36, 41) } else { egui::Color32::from_rgb(250, 247, 237) };
            let ink = if night { egui::Color32::from_rgb(239, 235, 226) } else { egui::Color32::from_rgb(49, 44, 38) };
            let accent = if night { egui::Color32::from_rgb(225, 190, 126) } else { egui::Color32::from_rgb(125, 83, 40) };
            let edition_name = match p.edition.as_str() {
                "ASV" => "American Standard Version",
                "WEB" => "World English Bible",
                _ => p.edition.as_str(),
            };
            let reading_font = self.preferences.active.reading(ui.ctx());
            let bounds = ui.available_rect_before_wrap().intersect(ui.clip_rect());
            ui.scope(|ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(bounds));
                egui::Frame::new()
                    .fill(paper)
                    .inner_margin(egui::Margin::symmetric(12, 3))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.;
                            ui.label(RichText::new(format!("{} {}", p.book, p.chapter)).size(14.).family(reading_font).color(ink).strong());
                            ui.label(RichText::new(format!("· {edition_name}")).size(12.).color(accent));
                        });
                    });
            });
        }
        let end = starts.get(index + 1).copied().unwrap_or(rows.len());
        // The right inspector has already reserved its panel width; the
        // central UI clip may still span it. Bound every reader paint to
        // the remaining allocated reader viewport, not that inherited clip.
        let reader_viewport = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let mut chapter_scroll=egui::ScrollArea::vertical().id_salt("chapter");
        if self.workspace.reveal && !in_desk && p.verse<=4 {chapter_scroll=chapter_scroll.vertical_scroll_offset(0.);}
        chapter_scroll
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let reader_clip = ui.clip_rect().intersect(reader_viewport);
                ui.set_clip_rect(reader_clip);
                ui.spacing_mut().button_padding = egui::vec2(9., self.preferences.active.space);
                if !in_desk {
                    let night = self.preferences.active.night;
                    let paper = if night {
                        egui::Color32::from_rgb(32, 36, 41)
                    } else {
                        egui::Color32::from_rgb(250, 247, 237)
                    };
                    ui.painter().rect_filled(reader_clip, 4., paper);
                    ui.style_mut().visuals.override_text_color = Some(if night {
                        egui::Color32::WHITE
                    } else {
                        egui::Color32::from_rgb(49, 44, 38)
                    });
                    ui.style_mut().visuals.widgets.hovered.weak_bg_fill = if night {
                        egui::Color32::from_rgb(52, 62, 72)
                    } else {
                        egui::Color32::from_rgb(235, 229, 213)
                    };
                    ui.style_mut().visuals.selection.bg_fill = if night {
                        egui::Color32::from_rgb(50, 80, 85)
                    } else {
                        egui::Color32::from_rgb(208, 229, 220)
                    };
                    ui.style_mut().visuals.selection.stroke.color =
                        egui::Color32::from_rgb(20, 70, 64);
                }
                let mut render_body = |ui: &mut egui::Ui| {
                let reading_font = self.preferences.active.reading(ui.ctx());
                if !in_desk && !parallel {
                    let night = self.preferences.active.night;
                    let ink = if night { egui::Color32::WHITE } else { egui::Color32::from_rgb(49, 44, 38) };
                    let muted_ink = if night { egui::Color32::from_rgb(162, 174, 188) } else { egui::Color32::from_rgb(112, 102, 88) };
                    let accent = if night { egui::Color32::from_rgb(225, 190, 126) } else { egui::Color32::from_rgb(125, 83, 40) };
                    let edition_name = match p.edition.as_str() {
                        "ASV" => "American Standard Version",
                        "WEB" => "World English Bible",
                        _ => p.edition.as_str(),
                    };
                    ui.add_space(8.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.;
                        ui.label(RichText::new(&p.book).size(32.).family(reading_font.clone()).color(ink));
                        ui.label(RichText::new(format!("CHAPTER {}", p.chapter)).size(12.).strong().color(accent));
                    });
                    ui.label(RichText::new(edition_name).size(15.).color(ink));
                    ui.add_space(3.);
                    if simple_page {
                        let unlocked = nav_unlocked;
                        let prev_ch_on = unlocked && index > 0;
                        let next_ch_on = unlocked && index + 1 < starts.len();
                        let prev_v_on = unlocked && self.catalog.previous(p).is_some();
                        let next_v_on = unlocked && self.catalog.next(p).is_some();
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.;
                            ui.spacing_mut().button_padding.x = 5.;
                            if ui.add_enabled(prev_ch_on, Button::new(RichText::new("Earlier chapter").color(if prev_ch_on { ink } else { muted_ink })).frame(false)).clicked() { jump = Some(first(index - 1).clone()); }
                            ui.label(RichText::new(format!("{} {}:{}", p.book, p.chapter, p.verse)).size(15.).strong().color(ink));
                            if ui.add_enabled(next_ch_on, Button::new(RichText::new("Later chapter").color(if next_ch_on { ink } else { muted_ink })).frame(false)).clicked() { jump = Some(first(index + 1).clone()); }
                            if ui.add_enabled(prev_v_on, Button::new(RichText::new("Previous verse").color(if prev_v_on { ink } else { muted_ink })).frame(false)).clicked() { jump = self.catalog.previous(p).map(|r| r.address.clone()); }
                            if ui.add_enabled(next_v_on, Button::new(RichText::new("Next verse").color(if next_v_on { ink } else { muted_ink })).frame(false)).clicked() { jump = self.catalog.next(p).map(|r| r.address.clone()); }
                        });
                        ui.separator();
                    }
                    ui.add_space(4.);
                }
                let chapter = &rows[starts[index]..end];
                if self.workspace.flowing && in_desk && !parallel {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4., 4.);
                        for r in chapter {
                            let active = r.address == *p;
                            let number =
                                ui.selectable_label(active, format!("v{}", r.address.verse));
                            let mut t = RichText::new(&r.text)
                                .family(reading_font.clone())
                                .size(self.font_size);
                            if active {
                                t = t.strong().underline().color(ui.visuals().hyperlink_color);
                            }
                            if let Some(color) = self.study.color(&r.address) {
                                t = t.background_color(color).color(egui::Color32::BLACK);
                            }
                            let response = ui.add(
                                egui::Label::new(t)
                                    .sense(egui::Sense::click())
                                    .selectable(false),
                            );
                            if number.clicked() || response.clicked() {
                                jump = Some(r.address.clone());
                            }
                            if active && self.workspace.reveal {
                                response.scroll_to_me(Some(egui::Align::Center));
                            }
                        }
                    });
                    return;
                }
                let aligned: Vec<_> = if parallel {
                    bibledesk_native_reader::reference::chapter_alignment(
                        &self.catalog,
                        self.workspace.comparison.as_ref().unwrap(),
                        &p.book,
                        p.chapter,
                    )
                } else {
                    chapter
                        .iter()
                        .map(|r| bibledesk_native_reader::reference::AlignedVerse {
                            number: r.address.verse,
                            primary: Some(r),
                            secondary: None,
                        })
                        .collect()
                };
                for row in aligned {
                    let Some(r) = row.primary else {
                        ui.columns(2, |cols| {
                            for col in cols.iter_mut() {
                                col.set_clip_rect(col.clip_rect().intersect(col.max_rect()));
                            }
                            cols[0].label(format!(
                                "{}   Verse unavailable in {}",
                                row.number, p.edition
                            ));
                            if let Some(other) = row.secondary {
                                cols[1].add(
                                    egui::Label::new(RichText::new(&other.text)
                                        .family(reading_font.clone())
                                        .size(self.font_size)).wrap(),
                                );
                            }
                        });
                        continue;
                    };
                    let active = r.address == *p;
                    if !in_desk && !parallel && matches!(p.edition.as_str(), "ASV" | "WEB") {
                        let night = self.preferences.active.night;
                        let ink = if night { egui::Color32::WHITE } else { egui::Color32::from_rgb(49, 44, 38) };
                        let accent = if night { egui::Color32::from_rgb(225,190,126) } else { egui::Color32::from_rgb(125,83,40) };
                        let row_ui = ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(3., 2.);
                            ui.spacing_mut().button_padding = egui::vec2(1., 0.);
                            ui.spacing_mut().interact_size.y = self.font_size + 3.;
                            let number = ui.add(Button::new(RichText::new(format!("{}", r.address.verse)).size(13.).color(accent).strong()).selected(active).frame_when_inactive(false));
                            if number.clicked() {
                                self.workspace.drawer = self.preferences.active.inspect;
                                jump = Some(r.address.clone());
                            }
                            let family = self.preferences.active.reading(ui.ctx());
                            let all_context=self.workspace.all_word_context;
                            let links=if all_context{&[][..]}else{self.workspace.reader_links.positions(&r.address,&r.text)};
                            for (position,word) in r.text.split_whitespace().enumerate() {
                                let mut styled = RichText::new(word).family(family.clone()).size(self.font_size).color(ink);
                                if let Some(color) = self.study.color(&r.address) { styled = styled.background_color(color).color(egui::Color32::BLACK); }
                                if active && self.workspace.words.selected_english_position(&r.address,position) {
                                    styled = styled.background_color(egui::Color32::from_rgb(231,207,151)).color(egui::Color32::from_rgb(49,44,38)).strong();
                                }
                                if all_context||links.get(position).copied().unwrap_or(false) {
                                    if ui.add(Button::new(styled).frame(false)).on_hover_text("Explore source-gloss candidates in the equal-number verse; not English alignment").clicked() {
                                        jump = Some(r.address.clone());
                                        word_click = Some((word.to_owned(),position));
                                    }
                                } else {ui.add(egui::Label::new(styled).selectable(false));}
                            }
                        });
                        // Subtle left-margin hairline keeps active verse scannable without boxing Scripture.
                        // Verified Kokoro playback highlights the actively playing verse only.
                        let speaking_this = self.narrator.active_verse().as_ref() == Some(&r.address);
                        if speaking_this {
                            let rr = row_ui.response.rect;
                            let gold = egui::Color32::from_rgb(198, 146, 52);
                            ui.painter().rect_filled(
                                rr.expand2(egui::vec2(6., 2.)),
                                4.,
                                if self.preferences.active.night {
                                    egui::Color32::from_rgba_unmultiplied(198, 146, 52, 42)
                                } else {
                                    egui::Color32::from_rgba_unmultiplied(231, 210, 166, 85)
                                },
                            );
                            ui.painter().vline(rr.left() - 8., rr.y_range(), egui::Stroke::new(3., gold));
                            ui.small(RichText::new("Speaking (Kokoro ONNX)").color(gold));
                        } else if active && r.address.verse > 1 {
                            let rr = row_ui.response.rect;
                            let x = rr.left() - 8.;
                            ui.painter().vline(x, rr.y_range(), egui::Stroke::new(2., accent));
                        }
                        if active && self.workspace.reveal && r.address.verse > 4 { row_ui.response.scroll_to_me(Some(egui::Align::Center)); }
                        ui.add_space(self.preferences.active.space * 0.45);
                        if !self.workspace.focus && self.study.margin_marker(ui,&r.address,active){jump=Some(r.address.clone());margin_click=true;word_click=None;}
                        continue;
                    }
                    let text = RichText::new(format!("{}   {}", r.address.verse, r.text))
                        .family(reading_font.clone())
                        .size(self.font_size);
                    let display = |ui: &mut egui::Ui| {
                        let mut rich = if let Some(color) = self.study.color(&r.address) {
                            text.background_color(color).color(egui::Color32::BLACK)
                        } else if !in_desk {
                            // Reader paper and chrome may use different themes. Selected
                            // button state must not replace the paper's readable ink.
                            text.color(if self.preferences.active.night {
                                egui::Color32::WHITE
                            } else {
                                egui::Color32::from_rgb(49, 44, 38)
                            })
                        } else {
                            text
                        };
                        if active {
                            rich = rich.strong().underline();
                        }
                        ui.add(
                            Button::new(rich)
                                .wrap()
                                .selected(active)
                                .frame_when_inactive(false),
                        )
                    };
                    let response = if parallel {
                        ui.columns(2, |cols| {
                            for col in cols.iter_mut() {
                                col.set_clip_rect(col.clip_rect().intersect(col.max_rect()));
                            }
                            let response = display(&mut cols[0]);
                            cols[1].add(
                                egui::Label::new(RichText::new(
                                    row.secondary
                                        .map(|v| v.text.as_str())
                                        .unwrap_or("Verse unavailable"),
                                )
                                .family(reading_font.clone())
                                .size(self.font_size)).wrap(),
                            );
                            response
                        })
                    } else {
                        display(ui)
                    };
                    if !in_desk && !self.workspace.focus && self.study.margin_marker(ui,&r.address,active){jump=Some(r.address.clone());margin_click=true;word_click=None;}
                    if response.clicked() {
                        if !in_desk && !self.workspace.focus {
                            self.workspace.drawer = self.preferences.active.inspect;
                        }
                        jump = Some(r.address.clone());
                    }
                    if active && self.workspace.reveal {
                        response.scroll_to_me(Some(egui::Align::Center));
                    }
                }
                };
                if !in_desk && !parallel {
                    let available = ui.available_width().min(reader_viewport.width()).max(1.);
                    let width = (available - 24.).min(740.).max(1.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x=0.;
                        ui.add_space(((available - width)/2.).max(0.));
                        ui.allocate_ui_with_layout(egui::vec2(width,0.),egui::Layout::top_down(egui::Align::LEFT), |ui| {
                            ui.set_max_width(width);
                            ui.set_width(width);
                            ui.set_clip_rect(ui.clip_rect().intersect(reader_clip));
                            render_body(ui);
                        });
                    });
                } else { render_body(ui); }
                controller::scroll_page(ui);
            });
        self.workspace.reveal = false;
        if desk {
            self.set_mode(true);
        }
        if let Some(a) = jump {
            self.navigate(a.clone());
            if self.current==a&&self.error.is_none()&&margin_click {self.workspace.keep_margin_editor_visible();}
            if let Some((word,position)) = word_click.filter(|_|self.current==a&&self.error.is_none()&&!self.study.margin_dirty()) {
                self.workspace.words.choose_english_at(&self.current, &word, position);
                self.workspace.drawer = true;
                self.workspace.tab = 6;
            }
            ui.ctx().request_repaint();
        }
    }
}
#[test]
fn bundled_chapters() {
    for (id, count) in [("ASV", 31086), ("WEB", 31098)] {
        let catalog = edition(id).unwrap();
        assert_eq!(catalog.readings().len(), count);
        assert_eq!(Workspace::new(&catalog).starts.len(), 1189);
        assert!(
            catalog
                .lookup(&Passage::new("Acts", 8, 37, id).unwrap())
                .is_none()
        );
        assert!(
            catalog
                .lookup(&Passage::new("Acts", 8, 38, id).unwrap())
                .is_some()
        );
    }
}
impl Workspace {
    pub(crate) fn open_notes(&mut self) {
        self.tab = 0;
    }
    pub(super) fn clear_word_context(&mut self){ self.words.clear_verse_context(); }
    pub(super) fn apply_word_target(&mut self, jump:&words::WordJump){ self.words.apply_word_target(jump); }
}

mod plan;
mod learning;

#[test]
fn parallel_chapter_renders_secondary_only_verse() {
    let root = env::temp_dir().join(format!(
        "bd-parallel-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let journal = root.join("comparison.state");
    let mut reader = Reader::load(journal, "ASV".into()).unwrap();
    reader.navigate(Passage::new("John", 5, 1, "ASV").unwrap());
    reader.workspace.desk = true;
    reader.workspace.parallel = true;
    reader.workspace.comparison = Some(edition("WEB").unwrap());
    let ctx = egui::Context::default();
    let frame = |r: &mut Reader| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1800., 1200.),
                )),
                ..Default::default()
            },
            |ui| r.render(ui),
        )
    };
    frame(&mut reader).drop_without_applying_deltas();
    let output = frame(&mut reader);
    assert!(
        output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(t) => t.galley.text().contains("Verse unavailable in ASV"),
            _ => false,
        }),
        "Secondary-only verse was not rendered"
    );
    assert_eq!(reader.current.verse, 1);
    output.drop_without_applying_deltas();
}

#[test]
fn compact_saved_desk_preserves_reader_tools_and_restores_wide() {
    use egui::{Event, Modifiers, RawInput};
    let root = env::temp_dir().join(format!(
        "bd-compact-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let journal = root.join("fixture.state");
    let mut r = Reader::load(journal.clone(), "ASV".into()).unwrap();
    r.navigate(Passage::new("John", 5, 1, "ASV").unwrap());
    r.set_mode(true);
    r.workspace.parallel = true;
    r.workspace.flowing = true;
    r.workspace.comparison = Some(edition("WEB").unwrap());
    let ctx = egui::Context::default();
    let frame = |r: &mut Reader, w: f32, h: f32, events: Vec<Event>| {
        ctx.run_ui(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(w, h),
                )),
                events,
                ..Default::default()
            },
            |ui| r.render(ui),
        )
    };
    let labels = |r: &mut Reader, w: f32, h: f32| {
        frame(r, w, h, vec![]).drop_without_applying_deltas();
        let out = frame(r, w, h, vec![]);
        let text = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        out.drop_without_applying_deltas();
        text
    };
    let narrow = labels(&mut r, 660., 820.);
    for label in [
        "Prayer Atlas",
        "Documents",
        "Inspect",
        "Compare / size",
        "Go to verse",
    ] {
        assert!(narrow.contains(label), "Missing compact control {label}");
    }
    assert!(!narrow.contains("Close workspace"));
    assert!(!narrow.contains("Verse unavailable in ASV"));
    assert!(r.workspace.desk);
    let click = test_clicks(ctx.clone(), std::cell::Cell::new(false));
    click(&mut r, "Prayer Atlas");
    click(&mut r, "Return to reading");
    click(&mut r, "Documents");
    assert!(r.documents.visible);
    click(&mut r, "Close documents");
    assert!(!r.documents.visible);
    click(&mut r, "Inspect");
    assert!(r.workspace.drawer);
    let inspector = labels(&mut r, 660., 820.);
    assert!(inspector.contains("Word study"));
    click(&mut r, "Word study");
    assert_eq!(r.workspace.tab, 6);
    let close = [Event::Key {
        key: egui::Key::I,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::CTRL,
    }];
    // Keyboard event is processed in the same compact render, with no mode rewrite.
    frame(&mut r, 660., 820., close.to_vec()).drop_without_applying_deltas();
    assert!(!r.workspace.drawer);
    let old = r.current.clone();
    let step = [Event::Key {
        key: egui::Key::ArrowRight,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::ALT,
    }];
    frame(&mut r, 660., 820., step.to_vec()).drop_without_applying_deltas();
    assert_eq!(r.current, r.catalog.next(&old).unwrap().address);
    assert!(r.workspace.desk);
    let wide = labels(&mut r, 1800., 1200.);
    assert!(wide.contains("Close workspace") && wide.contains("Parallel"));
    assert!(!wide.contains("Prayer Atlas"));
    assert!(
        wide.contains("Verse unavailable in ASV"),
        "Wide parallel comparison did not return"
    );
    assert_eq!(
        std::fs::read(journal.with_extension("state.view.json")).unwrap(),
        b"true\n"
    );
}

#[test]
fn study_workspace_quick_jump_search_and_settings_without_mode_switch() {
    use egui::{Event, Key, Modifiers, RawInput};
    let root = env::temp_dir().join(format!(
        "bd-study-nav-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let journal = root.join("fixture.state");
    let mut r = Reader::load(journal.clone(), "ASV".into()).unwrap();
    r.set_mode(true);
    let ctx = egui::Context::default();
    let frame = |r: &mut Reader, events: Vec<Event>, _mods: Modifiers| {
        ctx.run_ui(
            RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1800., 1200.),
                )),
                ..Default::default()
            },
            |ui| r.render(ui),
        )
        .drop_without_applying_deltas();
    };
    let key = |r: &mut Reader, k: Key, mods: Modifiers| {
        frame(
            r,
            vec![Event::Key {
                key: k,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: mods,
            }],
            mods,
        );
        frame(
            r,
            vec![Event::Key {
                key: k,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: mods,
            }],
            Modifiers::NONE,
        );
    };
    frame(&mut r, vec![], Modifiers::NONE);
    key(&mut r, Key::G, Modifiers::CTRL);
    assert_eq!(
        ctx.memory(|m| m.focused()),
        Some(egui::Id::unique("reader-query"))
    );
    frame(
        &mut r,
        vec![Event::Text("Jn. 3:16".into())],
        Modifiers::NONE,
    );
    assert_eq!(r.query, "Jn. 3:16");
    key(&mut r, Key::Enter, Modifiers::NONE);
    let expected = Passage::new("John", 3, 16, "ASV").unwrap();
    assert_eq!(r.current, expected);
    assert!(r.results.is_none() && r.workspace.desk);
    let click = test_clicks(ctx.clone(), std::cell::Cell::new(true));
    click(&mut r, "Clear");
    key(&mut r, Key::F, Modifiers::CTRL);
    assert_eq!(
        ctx.memory(|m| m.focused()),
        Some(egui::Id::unique("reader-query"))
    );
    frame(
        &mut r,
        vec![Event::Text("=beginning God".into())],
        Modifiers::NONE,
    );
    key(&mut r, Key::Enter, Modifiers::NONE);
    assert_eq!(r.current, expected, "Word search unexpectedly jumped");
    assert_eq!(r.results.as_ref().unwrap().len(), 12);
    assert!(r.workspace.desk);
    click(&mut r, "Genesis 1:1");
    assert_eq!(r.current, Passage::new("Genesis", 1, 1, "ASV").unwrap());
    assert!(r.workspace.desk && r.results.is_none());
    click(&mut r, "Settings");
    click(&mut r, "Night page");
    click(&mut r, "Apply settings");
    assert!(r.preferences.active.night && r.workspace.desk);
    assert_eq!(
        std::fs::read(journal.with_extension("state.view.json")).unwrap(),
        b"true\n"
    );
    drop(r);
    let reopened = Reader::startup(journal).unwrap();
    assert!(reopened.workspace.desk && reopened.preferences.active.night);
    assert_eq!(
        reopened.current,
        Passage::new("Genesis", 1, 1, "ASV").unwrap()
    );
}

#[test]
fn selected_verse_uses_paper_ink_in_dark_chrome() {
    let root = env::temp_dir().join(format!("bd-ink-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    let mut reader = Reader::load(root.join("reading.state"), "ASV".into()).unwrap();
    reader.workspace.desk = false;
    let ctx = egui::Context::default();
    ctx.set_visuals(egui::Visuals::dark());
    for (night, expected) in [(false, egui::Color32::from_rgb(49, 44, 38)), (true, egui::Color32::WHITE)] {
        reader.preferences.active.night = night;
        let frame = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.,720.))), ..Default::default() };
        ctx.run_ui(frame(), |ui| reader.render(ui)).drop_without_applying_deltas();
        let output = ctx.run_ui(frame(), |ui| reader.render(ui));
        let selected = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "In" => Some(t),
            _ => None,
        }).expect("Selected Genesis 1:1 text not rendered");
        for section in &selected.galley.job.sections {
            let color = selected.override_text_color.unwrap_or(if section.format.color == egui::Color32::PLACEHOLDER { selected.fallback_color } else { section.format.color });
            assert_eq!(color, expected, "selected verse ink, night={night}");
        }
        output.drop_without_applying_deltas();
    }
}

#[test]
fn parallel_right_verse_stays_in_its_column_at_1280() {
    let root = env::temp_dir().join(format!("bd-parallel1280-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    let mut reader = Reader::load(root.join("reading.state"), "WEB".into()).unwrap();
    reader.navigate(Passage::new("Genesis", 1, 2, "WEB").unwrap());
    reader.workspace.desk = true;
    reader.workspace.parallel = true;
    let comparison = edition("ASV").unwrap();
    let right = comparison.lookup(&Passage::new("Genesis", 1, 2, "ASV").unwrap()).unwrap().text.clone();
    reader.workspace.comparison = Some(comparison);
    let ctx = egui::Context::default();
    let frame = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.,720.))), ..Default::default() };
    ctx.run_ui(frame(), |ui| reader.render(ui)).drop_without_applying_deltas();
    let output = ctx.run_ui(frame(), |ui| reader.render(ui));
    let rendered = output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == right => Some((s.clip_rect, t)),
        _ => None,
    }).expect("ASV second verse did not render");
    assert!(rendered.1.pos.x + rendered.1.galley.rect.right() <= rendered.0.right() + 2., "parallel verse exceeds its own clip bounds: {:?} vs {:?}", rendered.1.galley.rect, rendered.0);
    assert!(rendered.1.galley.rows.len() > 1, "narrow verse should wrap");
    output.drop_without_applying_deltas();
}

#[test]
fn clicking_english_word_opens_actual_study_panel_and_concordance() {
    let root = env::temp_dir().join(format!("bd-wordclick-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    let mut r = Reader::load(root.join("reading.state"), "ASV".into()).unwrap();
    r.workspace.desk = false;
    let click = test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    click(&mut r, "God");
    assert!(r.workspace.drawer);
    assert_eq!(r.workspace.tab, 6);
    click(&mut r, "Candidate Gen.1.1#03");
    click(&mut r, "Next passage Genesis 1:2");
    assert_eq!(r.current.verse, 2);
    click(&mut r, "Back one passage");
    assert_eq!(r.current.verse, 1);
}

#[test]
fn word_inspector_paper_paint_stays_inside_reader_viewport() {
    use egui::{Event, Modifiers, PointerButton, RawInput};
    let root = env::temp_dir().join(format!("bd-reader-clip-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    let mut reader = Reader::load(root.join("reading.state"), "ASV".into()).unwrap();
    let ctx = egui::Context::default();
    ctx.set_visuals(egui::Visuals::dark());
    let frame = |r: &mut Reader, events| ctx.run_ui(RawInput { events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1280.,720.))), ..Default::default() }, |ui| r.render(ui));
    frame(&mut reader, vec![]).drop_without_applying_deltas();
    let initial = frame(&mut reader, vec![]);
    let god = initial.shapes.iter().find_map(|s| match &s.shape {egui::Shape::Text(t) if t.galley.text() == "God" => Some(t.pos + t.galley.size()*0.5), _ => None}).expect("visible word God");
    initial.drop_without_applying_deltas();
    for pressed in [true,false] {
        frame(&mut reader, vec![Event::PointerMoved(god),Event::PointerButton {pos:god,button:PointerButton::Primary,pressed,modifiers:Modifiers::NONE}]).drop_without_applying_deltas();
    }
    assert!(reader.workspace.drawer);
    frame(&mut reader, vec![]).drop_without_applying_deltas();
    let output = frame(&mut reader, vec![]);
    let side = output.shapes.iter().find_map(|s| match &s.shape {egui::Shape::Text(t) if t.galley.text().contains("English word: God") => Some((t.pos.x,s.clip_rect)),_=>None}).expect("word inspector heading visible");
    assert!(side.0 > 800., "expected right inspector at 1280px: {side:?}");
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("H0430G") && t.pos.x >= side.1.left()-1. && t.pos.y < 720.)), "source ID not painted in inspector");
    for (idx, shape) in output.shapes.iter().enumerate() {
        if let egui::Shape::Rect(rect) = &shape.shape {
            if rect.fill == egui::Color32::from_rgb(250,247,237) {
                assert!(rect.rect.right() <= side.1.left()+2., "paper paint {idx} extends under word inspector: {:?}; inspector clip {:?}", rect.rect, side.1);
                assert!(shape.clip_rect.right() <= side.1.left()+2., "paper painter clip spills under inspector: {:?}", shape.clip_rect);
            }
        }
    }
    assert!(output.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.fill==egui::Color32::from_rgb(250,247,237))), "paper missing");
    output.drop_without_applying_deltas();
}

#[cfg(test)]
impl Workspace {
    pub(super) fn tab_word_for_test(&mut self) { self.drawer=true; self.tab=6; }
}

#[test]
fn controller_chapter_bounds_and_dirty_navigation_guard(){
    let dir=env::temp_dir().join(format!("bd-controller-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();
    let mut r=Reader::load(dir.join("fixture.state"),"ASV".into()).unwrap();
    let first=r.current.clone();assert_eq!((&*first.book,first.chapter,first.verse),("Genesis",1,1));
    r.controller_chapter(false);assert_eq!(r.current,first);
    r.controller_chapter(true);assert_eq!((&*r.current.book,r.current.chapter,r.current.verse),("Genesis",2,1));
    r.controller_chapter(false);assert_eq!(r.current,first);
    r.preferences.begin();r.preferences.draft.as_mut().unwrap().size+=1.;assert!(r.nav_locked());
    r.controller_chapter(true);assert_eq!(r.current,first);
    std::fs::remove_dir_all(dir).unwrap();
}


#[test]
fn study_guide_tab_routes_to_real_learning_and_context_without_writes(){
    use std::fs;
    let dir=env::temp_dir().join(format!("bd-guide-entry-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let mut r=Reader::open(journal.clone()).unwrap();let before=r.current.clone();let reading=fs::read(&journal).ok();
    r.workspace.desk=true;r.workspace.drawer=true;r.workspace.tab=4;
    let ctx=egui::Context::default();
    let render=|r:&mut Reader,events| {
        let mut frame=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,800.))),events,..Default::default()},|ui|r.margin_panel(ui,700.));
        fn collect(s:&egui::Shape,labels:&mut Vec<(String,egui::Pos2)>){match s{egui::Shape::Text(t)=>labels.push((t.galley.text().to_owned(),t.pos+t.galley.size()*0.5)),egui::Shape::Vec(v)=>for t in v{collect(t,labels);},_=>{}}}
        let mut labels=Vec::new();for s in &frame.shapes{collect(&s.shape,&mut labels);}frame.textures_delta.clear();labels
    };
    let press=|r:&mut Reader,pos|{for pressed in [true,false]{render(r,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}};
    render(&mut r,vec![]);let labels=render(&mut r,vec![]);
    let pos=labels.iter().find(|(s,_)|s=="Open guided practice").expect("Study guide needs an explicit route to real guided practice").1;
    assert!(labels.iter().any(|(s,_)|s=="Open Study context"));
    assert!(labels.iter().any(|(s,_)|s.contains("Read, Notice, Explore, Reflect")));
    press(&mut r,pos);
    assert_eq!(r.workspace.tab,9);assert!(r.workspace.guided_picker);assert!(r.workspace.guided.is_none());assert_eq!(r.current,before);
    // Opening the picker is a view transition, not a lesson start or a progress write.
    assert!(!journal.with_extension("state.guided-practice.v1.json").exists());
    assert!(!journal.with_extension("state.john-1-3.v1.json").exists());
    r.workspace.tab=4;render(&mut r,vec![]);let labels=render(&mut r,vec![]);
    let pos=labels.iter().find(|(s,_)|s=="Open Study context").unwrap().1;press(&mut r,pos);
    assert_eq!(r.workspace.tab,11);assert_eq!(r.current,before);assert_eq!(fs::read(&journal).ok(),reading);
    // An unsaved note must not be discarded by either guide action.
    r.workspace.tab=4;r.show_study();r.set_draft("Synthetic unsaved reflection");
    assert!(r.nav_locked());render(&mut r,vec![]);let labels=render(&mut r,vec![]);
    let pos=labels.iter().find(|(s,_)|s=="Open guided practice").unwrap().1;press(&mut r,pos);
    assert_eq!(r.workspace.tab,4);assert!(r.nav_locked());assert_eq!(r.current,before);
    assert!(!journal.with_extension("state.guided-practice.v1.json").exists());
}
 
#[test]
fn compact_study_tools_popup_keeps_selected_body_visible(){
    use std::fs;
    let dir=env::temp_dir().join(format!("bd-compact-tools-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let mut r=Reader::open(journal.clone()).unwrap();let before=r.current.clone();
    r.workspace.desk=false;r.workspace.drawer=true;r.workspace.nav_rail=true;r.workspace.tab=1;
    let ctx=egui::Context::default();
    let render=|r:&mut Reader,events| {
        let mut frame=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1280.,672.))),events,..Default::default()},|ui|{
            ui.add_space(110.);r.margin_panel(ui,1100.);
        });
        fn collect(s:&egui::Shape,clip:egui::Rect,labels:&mut Vec<(String,egui::Pos2)>){match s{
            egui::Shape::Text(t)=>{let center=t.pos+t.galley.size()*0.5;if clip.contains(center){labels.push((t.galley.text().to_owned(),center));}},
            egui::Shape::Vec(v)=>for t in v{collect(t,clip,labels);},_=>{}
        }}
        let mut labels=Vec::new();for s in &frame.shapes{collect(&s.shape,s.clip_rect,&mut labels);}frame.textures_delta.clear();labels
    };
    let press=|r:&mut Reader,pos|{for pressed in [true,false]{render(r,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}};
    render(&mut r,vec![]);let labels=render(&mut r,vec![]);
    let more=labels.iter().find(|(s,_)|s=="More study tools").expect("tool chooser must remain visible").1;
    press(&mut r,more);render(&mut r,vec![]);
    let labels=render(&mut r,vec![]);
    let guide=labels.iter().find(|(s,_)|s=="Study guide").expect("compact tool menu must expose Study guide, not clip it").1;
    press(&mut r,guide);assert_eq!(r.workspace.tab,4);assert_eq!(r.current,before);
    render(&mut r,vec![]);let labels=render(&mut r,vec![]);
    assert!(labels.iter().any(|(s,_)|s=="Open guided practice"),"selected tool needs visible body, not an expanded menu filling the drawer");
    assert!(labels.iter().any(|(s,_)|s.contains(&format!("{} {}:{}",before.book,before.chapter,before.verse))),"selected passage must remain visible");
    assert!(!labels.iter().any(|(s,_)|s=="Glossary"),"menu must close on selection");
    assert_eq!(r.current,before);
}