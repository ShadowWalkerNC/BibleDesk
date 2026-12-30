use super::*;
#[path = "prayer_map.rs"]
mod prayer_map;
#[cfg(test)]
use bibledesk_native_reader::prayer_store::stamp;
use bibledesk_native_reader::prayer_store::{
    linked_passage, status, PrayerRepository, Request, CATEGORIES,
};
#[cfg(test)]
use std::fs;
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub(super) struct Atlas {
    pub(super) visible: bool,
    blocked: bool,
    repository: Option<PrayerRepository>,
    #[cfg(test)]
    demo:Option<PrayerRepository>,
    #[cfg(test)]
    demo_original_notice:String,
    jump: Option<Passage>,

    map_visible: bool,
    map_filter: prayer_map::Filter,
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
            map_visible: true,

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
    pub(super) fn dirty(&self) -> bool {
        self.draft.is_some()
            && (!self.entry.trim().is_empty()
                || self.editing.and_then(|i| self.requests().get(i)) != self.draft.as_ref())
    }
    fn is_demo(&self)->bool{
        #[cfg(test)] {self.demo.is_some()}
        #[cfg(not(test))] {false}
    }
    fn active_repository(&self)->Option<&PrayerRepository>{
        #[cfg(test)] if let Some(demo)=self.demo.as_ref(){return Some(demo);}
        self.repository.as_ref()
    }
    fn requests(&self) -> &[Request] {self.active_repository().map_or(&[],PrayerRepository::requests)}
    #[cfg(test)]
    fn reset_demo_view(&mut self){self.draft=None;self.editing=None;self.entry.clear();self.answered=None;self.filter=None;self.query.clear();self.map_filter=prayer_map::Filter::All;self.jump=None;}
    #[cfg(test)]
    fn open_demo(&mut self){if self.demo.is_none()&&self.draft.is_none(){self.demo_original_notice=std::mem::take(&mut self.notice);self.demo=Some(PrayerRepository::fictional_demo());self.reset_demo_view();}}
    #[cfg(test)]
    fn close_demo(&mut self){if self.demo.take().is_some(){self.reset_demo_view();self.notice=std::mem::take(&mut self.demo_original_notice);}}
    fn save(&mut self) -> io::Result<()> {
        let item = self
            .draft
            .clone()
            .ok_or_else(|| io::Error::other("No request draft"))?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        // A fictional edit never falls through to the private repository.
        #[cfg(test)]
        let repository=if self.demo.is_some(){self.demo.as_mut()}else{self.repository.as_mut()};
        #[cfg(not(test))]
        let repository=self.repository.as_mut();
        repository.ok_or_else(||io::Error::other("Prayer Atlas unavailable. Reopen."))?.save(self.editing,item,&self.entry,now)?;
        self.draft = None;
        self.entry.clear();
        self.editing = None;
        // Filters describe the current view. A new request need not match it.
        Ok(())
    }
    fn results(&self) -> Vec<usize> {
        self.active_repository().map_or_else(Vec::new, |repo| {
            repo.results(self.filter, self.answered, &self.query)
                .into_iter()
                .filter(|&i| self.map_filter.matches(&repo.requests()[i].region))
                .collect()
        })
    }

    fn map_panel(&mut self, ui: &mut egui::Ui) {
        use prayer_map::{countries, outlines, regions, totals, Filter};
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.map_visible, "World map (offline)");
            if self.map_visible {
                let hits = self.results();
                let (_, unknown) = totals(hits.iter().map(|&i| self.requests()[i].region.as_str()));
                ui.small(format!("{} mapped | {unknown} unplaced", hits.len() - unknown));
            } else {
                ui.small(self.map_filter.label());
            }
            if self.map_filter != Filter::All && ui.small_button("Clear location filter").clicked()
            {
                self.map_filter = Filter::All;
            }
        });
        if !self.map_visible {
            return;
        }

        let mut selected = self.map_filter.clone();
        egui::ComboBox::from_id_salt("atlas-location-filter")
            .selected_text(selected.label().to_owned())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut selected, Filter::All, "All locations");
                ui.selectable_value(
                    &mut selected,
                    Filter::Unplaced,
                    "Unplaced (no exact country)",
                );
                for region in regions() {
                    ui.selectable_value(&mut selected, Filter::Region(region), region);
                }
                ui.separator();
                let mut by_name: Vec<_> = countries().iter().collect();
                by_name.sort_by_key(|c| c.name);
                for c in by_name {
                    ui.selectable_value(&mut selected, Filter::Country(c.code), c.name);
                }
            });
        self.map_filter = selected;
        let hits = self.results();
        let (counts, _) = totals(hits.iter().map(|&i| self.requests()[i].region.as_str()));
        let width = ui.available_width().max(40.0);
        // Keep geography legible in short windows. The card scrolls independently.
        let cap = if ui.ctx().content_rect().height() < 620. { 182. } else { 256. };
        let height = (width * 0.5 + 4.).clamp(120., cap);
        let (resp, painter) = ui.allocate_painter(egui::vec2(width, height), egui::Sense::click());
        let inner=resp.rect.shrink(4.0);
        let map_width=inner.width().min(inner.height()*2.0);
        let rect=egui::Rect::from_center_size(inner.center(),egui::vec2(map_width,map_width*0.5));
        let project = |lon: f32, lat: f32| {
            egui::pos2(
                rect.left() + (lon + 180.0) / 360.0 * rect.width(),
                rect.top() + (90.0 - lat) / 180.0 * rect.height(),
            )
        };
        painter.rect_filled(resp.rect, 3.0, ui.visuals().faint_bg_color);
        let line = egui::Stroke::new(0.8, ui.visuals().text_color().gamma_multiply(0.90));
        for ring in outlines() {
            for pair in ring.windows(2) {
                if (pair[1].0 - pair[0].0).abs() <= 180.0 {
                    painter.line_segment(
                        [project(pair[0].0, pair[0].1), project(pair[1].0, pair[1].1)],
                        line,
                    );
                }
            }
        }
        let mut nearest: Option<(&'static str, f32)> = None;
        let pointer = resp.interact_pointer_pos();
        for (c, n) in counts {
            let pos = project(c.lon, c.lat);
            let radius = (9.0 + (n as f32).sqrt()).min(15.0);
            painter.circle_filled(pos, radius, ui.visuals().selection.bg_fill);
            painter.text(
                pos,
                egui::Align2::CENTER_CENTER,
                n.to_string(),
                egui::FontId::proportional(13.0),
                ui.visuals().selection.stroke.color,
            );
            if let Some(p) = pointer {
                let distance = pos.distance(p);
                if distance <= (radius + 4.0).max(16.0) && nearest.is_none_or(|(_, d)| distance < d) {
                    nearest = Some((c.code, distance));
                }
            }
        }
        if resp.clicked() {
            if let Some((code, _)) = nearest {
                self.map_filter = Filter::Country(code);
            }
        }
        let info = ui.collapsing("Map sources and privacy", |ui| {
            ui.label("Natural Earth v5.1.2, public domain. Markers count requests by country, not addresses. Unrecognized or blank entries stay unplaced. Even a country or alias can identify someone.");
        });
        if info.header_response.clicked() && info.body_response.is_some() {
            info.header_response.scroll_to_me(Some(egui::Align::Min));
        }
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Return to reading").clicked() {
                *self = Self::default();
                return;
            }
            if (!self.blocked||self.is_demo()) && ui.button("New request").clicked() {
                self.draft = Some(Request::default());
                self.editing = None;
                self.notice.clear();
            }
        });
        if self.blocked&&!self.is_demo() {return;}
        if ui.available_width().min(ui.clip_rect().width()) >= 680. {
            ui.columns(2, |cols| {
                egui::ScrollArea::vertical().id_salt("atlas-map").auto_shrink([false, false])
                    .show(&mut cols[0], |ui| {
                        surface_card(ui).inner_margin(10.).show(ui, |ui| self.map_panel(ui));
                    });
                egui::ScrollArea::vertical().id_salt("private-list").auto_shrink([false, false])
                    .show(&mut cols[1], |ui| {
                        self.filters(ui);
                        self.request_list(ui);
                        controller::scroll_page(ui);
                    });
            });
        } else {
            egui::ScrollArea::vertical().id_salt("atlas-stacked").auto_shrink([false, false])
                .show(ui, |ui| {
                    surface_card(ui).inner_margin(10.).show(ui, |ui| self.map_panel(ui));
                    self.filters(ui);
                    self.request_list(ui);
                    controller::scroll_page(ui);
                });
        }
    }

    fn filters(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| { ui.label("Find a prayer request"); ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("Search requests, regions, journal or verse")
                .desired_width(280.),
        );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Status");
            ui.selectable_value(&mut self.answered, None, "All statuses");
            ui.selectable_value(&mut self.answered, Some(false), "Active");
            ui.selectable_value(&mut self.answered, Some(true), "Answered");
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Category");
            ui.selectable_value(&mut self.filter, None, "All categories");
            for (i, c) in CATEGORIES.iter().enumerate() {
                ui.selectable_value(&mut self.filter, Some(i), *c);
            }
        });
        ui.add_space(6.);
    }

    fn request_list(&mut self, ui: &mut egui::Ui) {
        let hits = self.results();
        ui.label(RichText::new(format!("Prayer requests · {}",hits.len())).size(18.).strong());
        if hits.is_empty() {
            if self.requests().is_empty() {
                ui.label("No requests yet. Choose New request to start your journal.");
            } else {
                ui.label("No requests match these filters.");
                if ui.button("Clear all filters").clicked() {
                    self.filter = None;
                    self.answered = None;
                    self.query.clear();
                    self.map_filter = prayer_map::Filter::All;
                }
            }
            return;
        }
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
    }

    pub fn take_jump(&mut self) -> Option<Passage> {
        self.jump.take()
    }
    pub fn panel(&mut self, ui: &mut egui::Ui, selected: &Passage, catalog: &Catalog) -> bool {
        if !self.visible {
            return false;
        }
        ui.horizontal_wrapped(|ui|{ui.label(RichText::new("Prayer Atlas").size(28.).strong());ui.label(RichText::new(if self.is_demo(){"FICTIONAL QA"}else{"PRIVATE JOURNAL"}).size(12.).strong().color(ui.visuals().hyperlink_color));});
        #[cfg(test)]
        if self.is_demo(){
            ui.label("Explicit fictional QA fixture. Changes stay in memory and never enter your private journal.");
            if ui.button("Exit fictional demo (discard sample edits)").clicked(){self.close_demo();return true;}
        }
        if !self.is_demo(){
            ui.collapsing("About this private journal",|ui|{ui.label("This local file is unencrypted. Anyone with access to the file or its backups may read it. Leave locations blank and avoid identifying details.");});
            if self.requests().is_empty() && !self.blocked && self.draft.is_none(){
                ui.label("No prayer requests yet. Add your own request to begin.");
            }
        }
        ui.separator();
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
            let fictional=self.is_demo();
            self.notice = match self.save() {
                Ok(()) => (if fictional{"Sample request and history saved in memory only."}else{"Request and history saved locally."}).into(),
                Err(e) => e.to_string(),
            };
            return true;
        }
        let fictional=self.is_demo();
        let r = self.draft.as_mut().unwrap();
        egui::ScrollArea::vertical()
            .id_salt(("request", self.editing))
            .show(ui, |ui| {
                ui.label(RichText::new("Request details").size(20.).strong());
                ui.label("Name (required)");
                let name = ui.add(
                    egui::TextEdit::singleline(&mut r.name)
                        .hint_text("Use a non-identifying label")
                        .char_limit(160),
                );
                if name.changed() && !r.name.trim().is_empty() && self.notice == "Enter a request name." {
                    self.notice.clear();
                }
                ui.horizontal_wrapped(|ui| {
                    for (i, c) in CATEGORIES.iter().enumerate() {
                        ui.selectable_value(&mut r.category, i, *c);
                    }
                });
                ui.label("Country or region (optional, blank stays unplaced)");
                ui.add(
                    egui::TextEdit::singleline(&mut r.region)
                        .hint_text("Country name/code or broad region (optional)")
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
                    if ui.add_enabled(!fictional&&!dirty && target.is_some(),Button::new("Open linked verse")).clicked(){
                        self.jump=target.clone();
                    }
                    if fictional{ui.small("Fictional QA does not navigate your private reader.");}
                    else if dirty {ui.small("Save or discard edits before opening the verse.");}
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
                controller::scroll_page(ui);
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

#[test]
fn prayer_atlas_offline_map_workflow() {
    let click = test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    let dir = env::temp_dir().join(format!(
        "atlas-map-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let mut r = Reader::open(dir.join("reading.state")).unwrap();
    click(&mut r, "Prayer Atlas");
    for (label, region, category) in [
        ("Synthetic Canada", "Canada", 2),
        ("Synthetic USA", "United States", 3),
        ("Synthetic region", "North America", 2),
    ] {
        click(&mut r, "New request");
        let draft = r.atlas.draft.as_mut().unwrap();
        draft.name = label.into();
        draft.region = region.into();
        draft.category = category;
        click(&mut r, "Save request");
    }
    if !r.atlas.map_visible {click(&mut r, "World map (offline)");}
    assert!(r.atlas.map_visible);
    assert_eq!(r.atlas.results().len(), 3);
    r.atlas.map_filter = prayer_map::Filter::Country("CAN");
    assert_eq!(r.atlas.results().len(), 1);
    assert_eq!(
        r.atlas.requests()[r.atlas.results()[0]].name,
        "Synthetic Canada"
    );
    r.atlas.map_filter = prayer_map::Filter::Unplaced;
    assert_eq!(
        r.atlas.requests()[r.atlas.results()[0]].name,
        "Synthetic region"
    );
    r.atlas.map_filter = prayer_map::Filter::Region("North America");
    assert_eq!(r.atlas.results().len(), 3);
    r.atlas.filter = Some(2);
    assert_eq!(r.atlas.results().len(), 2);
    click(&mut r, "Clear location filter");
    assert_eq!(r.atlas.map_filter, prayer_map::Filter::All);
}

#[test]
fn prayer_atlas_stacked_list_reachable_after_scroll() {
    use egui::{Event, Modifiers, MouseWheelUnit, RawInput};
    let dir = env::temp_dir().join(format!("atlas-scroll-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let mut reader = Reader::open(dir.join("reading.state")).unwrap();
    reader.atlas.open(&reader.journal);
    reader.atlas.map_visible = true;
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 620.));
    let frame = |reader: &mut Reader, events| ctx.run_ui(RawInput { screen_rect: Some(rect), events, ..Default::default() }, |ui| reader.render(ui));
    frame(&mut reader, vec![]).drop_without_applying_deltas();
    frame(&mut reader, vec![]).drop_without_applying_deltas();
    let pos = egui::pos2(750., 550.);
    frame(&mut reader, vec![Event::PointerMoved(pos), Event::MouseWheel { unit: MouseWheelUnit::Point, delta: egui::vec2(0., -750.), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE }]).drop_without_applying_deltas();
    let mut visible = false;
    for _ in 0..20 {
        let output = frame(&mut reader, vec![Event::PointerMoved(pos)]);
        visible |= output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("Prayer requests") => {
                let bounds = egui::Rect::from_min_size(t.pos, t.galley.size());
                rect.expand(1.).contains_rect(bounds) && shape.clip_rect.expand(2.).contains_rect(bounds)
            }, _ => false,
        });
        output.drop_without_applying_deltas();
        if visible { break; }
    }
    assert!(visible, "Stacked prayer request list must be reachable by scrolling");
}

#[test]
fn fictional_atlas_edits_and_filters_never_touch_private_requests(){
    let dir=env::temp_dir().join(format!("bd-demo-atlas-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let mut real=PrayerRepository::open(&journal).unwrap();let private=Request{name:"Fictional isolation control".into(),category:0,..Default::default()};real.save(None,private,"Control",0).unwrap();
    let path=bibledesk_native_reader::prayer_store::prayer_path(&journal);let before=std::fs::read(&path).unwrap();let mut atlas=Atlas::default();atlas.open(&journal);assert_eq!(atlas.requests().len(),1);
    atlas.open_demo();assert_eq!(atlas.requests().len(),4);assert!(atlas.requests().iter().all(|r|r.name.starts_with("Sample")));atlas.answered=Some(true);assert_eq!(atlas.results().len(),1);
    atlas.editing=Some(0);atlas.draft=Some(atlas.requests()[0].clone());atlas.draft.as_mut().unwrap().answered=true;atlas.entry="Fictional edit".into();atlas.save().unwrap();assert_eq!(atlas.requests()[0].history.len(),2);
    atlas.draft=Some(Request{name:"Sample new".into(),category:2,..Default::default()});atlas.save().unwrap();assert_eq!(atlas.requests().len(),5);
    assert_eq!(std::fs::read(&path).unwrap(),before);atlas.close_demo();assert_eq!(atlas.requests().len(),1);assert_eq!(atlas.requests()[0].name,"Fictional isolation control");assert_eq!(std::fs::read(&path).unwrap(),before);
}

#[test]
fn clean_prayer_atlas_starts_empty_without_sample_entry(){
    let dir=env::temp_dir().join(format!("bd-empty-atlas-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();let journal=dir.join("qa.state");
    let mut atlas=Atlas::default();atlas.open(&journal);
    assert!(!atlas.is_demo());assert!(atlas.requests().is_empty());
    let catalog=Catalog::parse("edition\tbook\tchapter\tverse\ttext\nASV\tJohn\t3\t16\tSynthetic QA passage\n").unwrap();
    let selected=Passage::new("John",3,16,"ASV").unwrap();
    let ctx=egui::Context::default();
    let out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1280.,696.))),..Default::default()},|ui|{atlas.panel(ui,&selected,&catalog);});
    fn gather(s:&egui::Shape,out:&mut Vec<String>){match s{egui::Shape::Text(t)=>out.push(t.galley.text().to_owned()),egui::Shape::Vec(v)=>for s in v{gather(s,out)},_=>{}}}
    let mut labels=vec![];for shape in &out.shapes{gather(&shape.shape,&mut labels);}
    out.drop_without_applying_deltas();
    assert!(labels.iter().any(|s|s.contains("No prayer requests yet.")));
    assert!(!labels.iter().any(|s|s.contains("Explore fictional")||s.contains("Sample request")));
    drop(atlas);let _=std::fs::remove_dir_all(dir);
}
