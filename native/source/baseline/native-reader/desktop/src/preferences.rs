use super::*;

fn preview_text(text: &str) -> &str {
    match text.char_indices().nth(90) {
        Some((end, c)) if !c.is_whitespace() => {
            let prefix = &text[..end];
            prefix.rsplit_once(char::is_whitespace).map_or(text, |(head, _)| head.trim_end())
        }
        Some((end, _)) => &text[..end],
        None => text,
    }
}
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Options {
    version: u8,
    pub size: f32,
    pub space: f32,
    pub night: bool,
    pub mono: bool,
    pub editor: f32,
    pub editor_mono: bool,
    pub script: f32,
    pub inspect: bool,
    pub history: bool,
    pub edition: String,
    pub color: usize,
    #[serde(default)]
    pub compare: String,
    #[serde(default)]
    pub nav_expanded: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            version: 1,
            size: 20.,
            space: 7.,
            night: false,
            mono: false,
            editor: 15.,
            editor_mono: false,
            script: 17.,
            inspect: true,
            history: false,
            edition: "Last used".into(),
            color: 0,
            compare: String::new(),
            nav_expanded: false,
        }
    }
}
pub(super) const COLORS: [&str; 4] = ["Gold", "Mint", "Sky", "Rose"];
pub(super) fn tint(i: usize) -> egui::Color32 {
    let [r, g, b] = [
        [255, 223, 128],
        [159, 225, 186],
        [165, 211, 252],
        [249, 186, 205],
    ][i];
    egui::Color32::from_rgb(r, g, b)
}
fn family(mono: bool) -> egui::FontFamily {
    if mono {
        egui::FontFamily::Monospace
    } else {
        egui::FontFamily::Proportional
    }
}
impl Options {
    pub fn reading(&self, ctx: &egui::Context) -> egui::FontFamily {
        if self.mono { return egui::FontFamily::Monospace; }
        let serif=egui::FontFamily::Name("reading-serif".into());
        if ctx.fonts(|fonts| fonts.families().contains(&serif)) { serif } else { egui::FontFamily::Proportional }
    }
    pub fn note_font(&self) -> egui::FontId {
        egui::FontId::new(self.editor, family(self.editor_mono))
    }
    pub fn read(journal: &Path) -> io::Result<Self> {
        let data = match std::fs::read(journal.with_extension("state.preferences.json")) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let o: Self = serde_json::from_slice(&data)?;
        if o.version != 1
            || !(16. ..=32.).contains(&o.size)
            || !(2. ..=16.).contains(&o.space)
            || !(12. ..=28.).contains(&o.editor)
            || !(14. ..=32.).contains(&o.script)
            || o.color >= COLORS.len()
            || o.compare.len() > 4096
            || !(matches!(o.edition.as_str(),"Last used"|"ASV"|"WEB")||o.edition==bundled::STARTER_WEB)
        {
            return Err(io::Error::other(
                "Unknown or invalid preferences. File unchanged.",
            ));
        }
        Ok(o)
    }
}
pub(super) fn notice_color(
    visuals: &egui::Visuals,
    is_error: bool,
    night: bool,
) -> egui::Color32 {
    if is_error {
        visuals.error_fg_color
    } else if night {
        egui::Color32::from_rgb(138, 214, 173)
    } else {
        egui::Color32::from_rgb(28, 102, 68)
    }
}
#[derive(Default)]
pub(super) struct Preferences {
    pub active: Options,
    pub draft: Option<Options>,
    pub filter: String,
    pub(super) notice: String,
    pub(super) notice_is_error: bool,
    pub(super) open_backup: bool,
    pub recent: Vec<String>,
}
impl Preferences {
    pub fn open(j: &Path) -> Self {
        match Options::read(j) {
            Ok(active) => Self {
                active,
                ..Default::default()
            },
            Err(e) => Self {
                notice: e.to_string(),
                notice_is_error: true,
                ..Default::default()
            },
        }
    }
    pub fn begin(&mut self) {
        self.filter.clear();
        self.draft = Some(self.active.clone());
    }
    pub fn remember(&mut self, q: &str) {
        let q = q.trim();
        if self.active.history && !q.is_empty() {
            self.recent.retain(|v| v != q);
            self.recent.insert(0, q.into());
            self.recent.truncate(8);
        }
    }
    pub(super) fn persist_active(&self, j: &Path) -> io::Result<()> {
        library::write_settings(j.with_extension("state.preferences.json"), &self.active)
    }
    fn save(&mut self, j: &Path, next: Options) -> io::Result<()> {
        if Options::read(j)? != self.active {
            return Err(io::Error::other(
                "Settings changed elsewhere. Reopen the reader.",
            ));
        }
        library::write_settings(j.with_extension("state.preferences.json"), &next)?;
        if !next.history {
            self.recent.clear();
        }
        self.active = next;
        self.draft = None;
        self.notice.clear();
        self.notice_is_error = false;
        Ok(())
    }
}
pub(super) fn focus_ring_color(night: bool) -> egui::Color32 {
    if night {
        egui::Color32::from_rgb(225, 190, 126) // #E1BE7E (>= 8.8:1 on #202429)
    } else {
        egui::Color32::from_rgb(122, 77, 27) // #7A4D1B (>= 6.7:1 on #FAF7ED)
    }
}
pub(super) fn switch_colors(night: bool, on: bool) -> (egui::Color32, egui::Color32) {
    if night {
        let fill = if on {
            egui::Color32::from_rgb(63, 166, 133)
        } else {
            egui::Color32::from_rgb(122, 134, 146)
        };
        (fill, egui::Color32::from_rgb(20, 24, 28))
    } else {
        let fill = if on {
            egui::Color32::from_rgb(35, 113, 91)
        } else {
            egui::Color32::from_rgb(107, 115, 122)
        };
        (fill, egui::Color32::WHITE)
    }
}
// Single accessible switch response; keyboard/touch and allowlisted controller A
// edit the pending Options only, never persist until Apply.
fn setting_switch(ui:&mut egui::Ui,value:&mut bool,label:&str){
    let width=ui.available_width().min(350.).max(1.);let height=ui.spacing().interact_size.y.max(32.);
    let (rect,mut response)=ui.allocate_exact_size(egui::vec2(width,height),egui::Sense::click());
    if controller::clicked(ui,&response,true){*value=!*value;response.mark_changed();}
    response.widget_info(||egui::WidgetInfo::selected(egui::Role::CheckBox,ui.is_enabled(),*value,label));
    let visuals=ui.visuals();let rail=egui::Rect::from_center_size(egui::pos2(rect.right()-28.,rect.center().y),egui::vec2(42.,22.));
    let (fill,knob_color)=switch_colors(visuals.dark_mode,*value);
    ui.painter().rect_filled(rail,11.,fill);let knob=egui::pos2(if *value{rail.right()-11.}else{rail.left()+11.},rail.center().y);ui.painter().circle_filled(knob,8.,knob_color);
    ui.painter().text(egui::pos2(rect.left()+6.,rect.center().y),egui::Align2::LEFT_CENTER,label,egui::TextStyle::Button.resolve(ui.style()),visuals.text_color());
    if response.has_focus(){ui.painter().rect_stroke(rect.shrink(1.),6.,egui::Stroke::new(2.,focus_ring_color(visuals.dark_mode)),egui::StrokeKind::Inside);}
}
impl Reader {
    pub(super) fn settings_panel(&mut self, ui: &mut egui::Ui) -> bool {
        let prefs = &mut self.preferences;
        let Some(mut d) = prefs.draft.take() else {
            return false;
        };
        ui.spacing_mut().item_spacing.x=8.;
        ui.label(RichText::new("Reading settings").size(27.).strong());
        ui.add_space(4.);
        let (mut apply, mut cancel) = (false, false);
        ui.horizontal_wrapped(|ui| {
            // Actions occupy their own row.
            apply = ui.button("Apply settings").clicked();
            let cancel_btn = ui.button("Cancel");
            cancel_btn.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    ui.is_enabled(),
                    "Cancel settings changes (Escape)",
                )
            });
            cancel = cancel_btn.clicked();
            if ui.button("Software updates").clicked() { self.updater.open = true; }
            if ui.button("Reset preferences").clicked() {
                d = Options::default();
                prefs.filter.clear();
            }
        });
        // Escape cancels preview settings without mutating persisted active options.
        let popup_open = egui::Popup::is_any_open(ui.ctx()) || ui.ctx().any_popup_open();
        if !cancel
            && !popup_open
            && !self.updater.open
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            cancel = true;
            ui.ctx().memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        ui.small("Personalize reading and study. Changes are previewed until Apply. Reset does not change your notes.");
        let filter_edit = ui.add(egui::TextEdit::singleline(&mut prefs.filter).hint_text("Search settings").desired_width(ui.available_width().min(420.)));
        filter_edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, ui.is_enabled(), "Search settings"));
        if !prefs.notice.is_empty() {
            ui.colored_label(
                notice_color(ui.visuals(), prefs.notice_is_error, prefs.active.night),
                &prefs.notice,
            );
        }
        let q = prefs.filter.trim().to_lowercase();
        let matches = std::cell::Cell::new(0);
        let show = |name: &str| {
            let yes = name.contains(&q);
            if yes {
                matches.set(matches.get() + 1);
            }
            yes
        };
        egui::ScrollArea::vertical().id_salt("settings").show(ui,|ui|{
            if show("appearance reading font size spacing theme night paper monospace"){
                ui.heading("Appearance & reading");
                setting_switch(ui,&mut d.night,"Night page");setting_switch(ui,&mut d.mono,"Monospace reading");
                ui.horizontal_wrapped(|ui|{let size_lbl=ui.label("Reading size");ui.add(egui::Slider::new(&mut d.size,16. ..=32.).integer()).labelled_by(size_lbl.id);let space_lbl=ui.label("Verse spacing");ui.add(egui::Slider::new(&mut d.space,2. ..=16.).integer()).labelled_by(space_lbl.id);});
                let ink=if d.night{egui::Color32::WHITE}else{egui::Color32::from_rgb(49,44,38)};
                let paper=if d.night{egui::Color32::from_rgb(32,36,41)}else{egui::Color32::from_rgb(250,247,237)};
                egui::Frame::new().fill(paper).inner_margin(8.).show(ui,|ui|{
                    ui.set_width(ui.available_width());ui.label(RichText::new("Reading preview").size(12.).color(ink));
                    ui.label(RichText::new(preview_text(&self.catalog.lookup(&self.current).unwrap().text)).size(d.size).family(d.reading(ui.ctx())).color(ink));
                });ui.separator();
            }
            if show("editor note font script original hebrew greek size"){
                ui.heading("Notes & study");
                let note_lbl=ui.label("Note size");ui.add(egui::Slider::new(&mut d.editor,12. ..=28.).integer()).labelled_by(note_lbl.id);
                let script_lbl=ui.label("Original word size");ui.add(egui::Slider::new(&mut d.script,14. ..=32.).integer()).labelled_by(script_lbl.id);
                setting_switch(ui,&mut d.editor_mono,"Monospace notes");
                ui.label(RichText::new("Editor preview").font(d.note_font()));
                ui.label(RichText::new("Script preview").size(d.script));
            }
            if show("annotation highlight color gold mint sky rose"){
                ui.horizontal_wrapped(|ui|{ui.label("New highlights");for (i,c) in COLORS.iter().enumerate(){ui.selectable_value(&mut d.color,i,*c);}});ui.separator();
            }
            if show("translation default startup edition asv web last used"){
                ui.heading("Startup & navigation");ui.horizontal_wrapped(|ui|{ui.label("At startup");for name in if cfg!(feature="clean-distribution"){vec!["Last used",bundled::STARTER_WEB]}else{vec!["Last used","ASV","WEB"]}{ui.selectable_value(&mut d.edition,name.into(),bundled::display_id(name));}});
            }
            if show("inspector verse context automatic"){setting_switch(ui,&mut d.inspect,"Open inspector on verse click");}
            if show("privacy history search recent"){
                ui.separator();ui.heading("Privacy & local data");setting_switch(ui,&mut d.history,"Recent searches");ui.small("Keep eight recent Bible searches in memory this session. Disabling clears the list on Apply; queries are never saved to disk.");
            }
            if show("privacy telemetry feedback diagnostics support"){
                ui.strong("Privacy and telemetry");
                ui.label("Automatic telemetry is off. Optional version and platform apply only to a feedback draft. You can remove them before sending.");
                if ui.button("Review feedback options").clicked() {
                    self.feedback.open = true;
                }
            }
            if show("backup local data restore recover verification privacy"){
        let expand_backup = std::mem::take(&mut prefs.open_backup);
        let backup = egui::CollapsingHeader::new("Local backup")
            .id_salt("local-backup-section")
            .open(expand_backup.then_some(true))
            .show(ui, |ui| {
            ui.label("Copies saved study data, including private notes, prayer entries and registered paths, unencrypted beside this profile. Save edits first. Imported texts are excluded.");
            if ui.button("Create verified backup").clicked() {
                self.backup_requested = true;
            }
            ui.label("Verify a saved backup for this profile. CRC32 detects accidental damage only.");
            let backup_edit = ui.add(egui::TextEdit::singleline(&mut self.backup_path).hint_text("Full backup folder path"));
            backup_edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, ui.is_enabled(), "Full backup folder path"));
            if ui.button("Verify saved backup").clicked() {
                let path = std::path::Path::new(self.backup_path.trim().trim_matches('"'));
                let (notice, is_error) = match backup::verify(path, &self.journal) {
                    Ok(()) => ("Backup membership, lengths and CRC32 checks passed.".into(), false),
                    Err(e) => (format!("Verification failed. {e}"), true),
                };
                prefs.notice = notice;
                prefs.notice_is_error = is_error;
            }
            ui.separator();
            ui.label("Recover from the backup folder above. Use only trusted backups. CRC32 cannot authenticate private data or registered paths.");
            ui.label("Enter a full path with a new folder and the original journal filename. Your current profile stays open.");
            let recovery_edit = ui.add(egui::TextEdit::singleline(&mut self.recovery_path).hint_text(r"C:\Private\Recovered\reading.state"));
            recovery_edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, ui.is_enabled(), "Full recovery profile journal path"));
            if ui.button("Recover into new profile").clicked() {
                let source=std::path::Path::new(self.backup_path.trim().trim_matches('"'));
                let target=std::path::Path::new(self.recovery_path.trim().trim_matches('"'));
                let (notice, is_error) = match backup::recover(source, target) {
                    Ok(()) => (format!("Recovered {}. Open separately with the journal path and edition argument.", target.display()), false),
                    Err(e) => (format!("Recovery failed. {e}"), true),
                };
                prefs.notice = notice;
                prefs.notice_is_error = is_error;
            }
        });
        if expand_backup {
            backup.header_response.scroll_to_me_animation(
                Some(egui::Align::Min),
                egui::style::ScrollAnimation::none(),
            );
        }
            }
            if matches.get()==0{ui.label("No matching settings.");}
            controller::scroll_page(ui);
        });
        if apply {
            match prefs.save(&self.journal, d.clone()) {
                Ok(()) => {
                    self.font_size = d.size;
                    self.workspace.reveal();
                    return true;
                }
                Err(e) => {
                    prefs.notice = e.to_string();
                    prefs.notice_is_error = true;
                }
            }
        }
        if !cancel {
            prefs.draft = Some(d);
        } else {
            prefs.open_backup = false;
            self.workspace.reveal();
        }
        true
    }
}

#[test]
fn preference_switch_changes_draft_and_cancel_preserves_active(){
    let dir=env::temp_dir().join(format!("bd-settings-switch-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");
    let ctx=egui::Context::default();let click=test_clicks(ctx.clone(),std::cell::Cell::new(true));let mut reader=Reader::open(journal.clone()).unwrap();reader.preferences.begin();
    click(&mut reader,"Night page");assert!(reader.preferences.draft.as_ref().unwrap().night);assert!(!reader.preferences.active.night);assert!(!journal.with_extension("state.preferences.json").exists());
    click(&mut reader,"Cancel");assert!(reader.preferences.draft.is_none());assert!(!reader.preferences.active.night);assert!(!journal.with_extension("state.preferences.json").exists());
    reader.preferences.begin();click(&mut reader,"Night page");click(&mut reader,"Apply settings");assert!(reader.preferences.active.night);assert!(Options::read(&journal).unwrap().night);
}
