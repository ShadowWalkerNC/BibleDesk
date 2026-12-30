use super::*;
mod provenance;
#[cfg(feature = "publisher-review")]
mod publisher_review;
#[cfg(feature = "publisher-reading")]
pub(super) use publisher_review::reading::reserved as publisher_journal;
mod file_picker;
use bibledesk_native_reader::evidence::LocalRegistration;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Write, path::Path};
pub(super) const CLEAN_STARTER_IDENTITY:&[u8]=b"ebible-eng-web-66-20261225-v1 fd0f5dc56569dfc32153ddfe140f31188b1db5581b35e2a350d6b9ce3314c731";

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    active: String,
    editions: BTreeMap<String, String>,
    // Immutable per-profile label binding. None reserves a forgotten legacy
    // unverified label; it is not a permission to adopt the current file.
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    edition_fingerprints: BTreeMap<String,Option<String>>,
    // Untrusted optional envelope: malformed declarations are ignored on display,
    // not a reason to make a previously admitted translation unreadable.
    #[serde(default,skip_serializing_if="Option::is_none")]
    edition_provenance: Option<serde_json::Value>,
    collections: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evidence: Option<LocalRegistration>,
}
#[derive(Default)]
pub(super) struct Library {
    saved: Settings,
    pub(super) visible: bool,
    show_provenance: bool,
    #[cfg(feature = "publisher-review")]
    publisher_preview: publisher_review::Preview,
    #[cfg(feature = "publisher-reading")]
    original: Option<(Box<Reader>, bibledesk_native_reader::profile_lock::ProfileLock)>,
    import_path: String,
    import_notice: Option<String>,
    provenance_draft:String,
    provenance_pin:String,
    tab: usize,
    blocked: Option<String>,
}

fn file(journal: &Path) -> PathBuf {
    let mut name = journal.as_os_str().to_owned();
    name.push(".library.json");
    name.into()
}

pub(super) fn absolute(source: &str) -> io::Result<String> {
    absolute_kind(source, false)
}

fn absolute_kind(source: &str, links: bool) -> io::Result<String> {
    let path = std::path::absolute(source.trim().trim_matches('"'))?;
    let s = path
        .to_str()
        .ok_or_else(|| io::Error::other("Use a Unicode path"))?;
    if s.replace('/', "\\").starts_with("\\\\")
        || !path.extension().is_some_and(|e| {
            e.eq_ignore_ascii_case("tsv") || (links && e.eq_ignore_ascii_case("json"))
        })
    {
        return Err(io::Error::other(if links {
            "Use a local .tsv or .json links file"
        } else {
            "Use a local .tsv file"
        }));
    }
    Ok(s.to_owned())
}

pub(super) fn write_settings(dest: PathBuf, next: &impl Serialize) -> io::Result<()> {
    let temp = dest.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    serde_json::to_writer_pretty(&mut f, &next)?;
    f.write_all(b"\n")?;
    f.sync_all()?;
    drop(f);
    fs::rename(temp, dest)?;
    Ok(())
}
impl Library {
    pub(super) fn close(&mut self){
        self.visible=false;
        #[cfg(feature = "publisher-review")]
        self.publisher_preview.clear();
        self.import_notice=None;
    }
    #[cfg(windows)]
    fn apply_browse(&mut self,choice:io::Result<Option<String>>){
        match choice.and_then(|p|p.map(|s|file_picker::local_tsv_path(&s)).transpose()){
            Ok(None)=>{},
            Ok(Some(path))=>{self.import_path=path;self.import_notice=None;}
            Err(e)=>self.import_notice=Some(format!("Could not choose file. {e}")),
        }
    }

    pub(crate) fn collection(&self, edition: &str) -> Option<&str> {
        self.saved.collections.get(edition).map(String::as_str)
    }

    fn read(journal: &Path) -> io::Result<Settings> {
        let bytes = match fs::read(file(journal)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
            result => result?,
        };
        let s: Settings = serde_json::from_slice(&bytes)?;
        for (path, links) in s
            .editions
            .values()
            .map(|p| (p, false))
            .chain(s.collections.values().map(|p| (p, true)))
        {
            if !Path::new(path).is_absolute() {
                return Err(io::Error::other("Expected an absolute library path"));
            }
            absolute_kind(path, links)?;
        }
        for (id,digest) in &s.edition_fingerprints {
            Passage::new("Genesis",1,1,id)?;
            if bundled::reserved(id)||digest.as_ref().is_some_and(|sha|sha.len()!=64||!sha.bytes().all(|b|b.is_ascii_digit()||(b'A'..=b'F').contains(&b))){
                return Err(io::Error::other("Invalid imported edition fingerprint; library retained."));
            }
        }
        if let Some(reg) = &s.evidence {
            reg.validate().map_err(io::Error::other)?;
        }
        Ok(s)
    }
    pub(super) fn open(journal: &Path) -> Self {
        match Self::read(journal) {
            Ok(saved) => Self {
                saved,
                ..Default::default()
            },
            Err(e) => Self {
                blocked: Some(format!(
                    "Imports settings unreadable. Changes disabled. {e}"
                )),
                ..Default::default()
            },
        }
    }
    #[cfg(feature="clean-distribution")]
    pub(super) fn verify_clean_starter(&self,journal:&Path,persist:bool)->io::Result<()>{
        if self.blocked.is_some()||self.saved.editions.contains_key(bundled::STARTER_WEB)||self.saved.edition_fingerprints.contains_key(bundled::STARTER_WEB){return Err(io::Error::other("Existing dated-edition registration needs review; notes retained."));}
        let receipt=journal.with_extension("state.web-classic-20261225.identity");
        let identity=CLEAN_STARTER_IDENTITY;
        match fs::symlink_metadata(&receipt){
            Ok(meta)=>{
                #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if meta.file_attributes()&0x400!=0{return Err(io::Error::other("Starter receipt is a reparse point; retained."));}}
                if !meta.is_file()||meta.file_type().is_symlink()||meta.len()!=identity.len() as u64||fs::read(&receipt)?.as_slice()!=identity{return Err(io::Error::other("Starter identity receipt changed; notes retained."));}
            }
            Err(e) if e.kind()==io::ErrorKind::NotFound=>{
                if bibledesk_native_reader::resume(journal,|p|p.edition==bundled::STARTER_WEB)?.is_some()||study::Study::legacy_anchor_present(journal,bundled::STARTER_WEB)?{return Err(io::Error::other("Unbound existing dated-edition reading or notes; review required. Original files retained."));}
                if persist{let mut f=fs::OpenOptions::new().write(true).create_new(true).open(&receipt)?;f.write_all(identity)?;f.sync_all()?;}
            }
            Err(e)=>return Err(e)
        } Ok(())
    }
    pub(super) fn check_reviewed_slot(&self, id: &str) -> io::Result<()> {
        if bundled::reviewed_parts(id).is_some() && (self.blocked.is_some()
            || self.saved.editions.contains_key(id) || self.saved.edition_fingerprints.contains_key(id)) {
            return Err(io::Error::other("Edition conflicts with an existing import. Original files retained."));
        }
        Ok(())
    }
    // Admission is read-only. Call before loading a reading position or study
    // state; an unverified or changed source must never attach existing notes.
    pub(super) fn import_identity(&self,journal:&Path,catalog:&Catalog)->io::Result<Option<(String,String)>>{
        let Some(sha)=catalog.imported_sha256() else{return Ok(None);};
        if self.blocked.is_some()||Self::read(journal)?!=self.saved{return Err(io::Error::other("Imports changed or unreadable. Reopen the reader; notes retained."));}
        let id=&catalog.first().ok_or_else(||io::Error::other("Empty imported edition"))?.address.edition;
        if bundled::reserved(id)||bundled::reviewed_parts(id).is_some(){return Err(io::Error::other("Choose a distinct local edition ID; this ID is reserved."));}
        let legacy=||io::Error::other(format!("Edition '{id}' has no verified original file fingerprint. Old notes are retained and not attached. Restore a previously verified registration from backup, or import a copy with a new distinct edition ID. Legacy adoption requires explicit review."));
        match self.saved.edition_fingerprints.get(id){
            Some(Some(expected)) if expected==sha=>{},
            Some(Some(_))=>return Err(io::Error::other(format!("Edition '{id}' file bytes changed. Restore the original exact file or import a copy with a new distinct edition ID. Existing notes are unchanged."))),
            Some(None)=>return Err(legacy()),
            None=>{if self.saved.editions.contains_key(id){return Err(legacy());}
                if study::Study::legacy_anchor_present(journal,id).map_err(|_|io::Error::other("Cannot verify existing note anchors. Repair or restore the study files before importing; no notes changed."))?{return Err(legacy());}}
        }
        Ok(Some((id.clone(),sha.into())))
    }
    pub(super) fn admit_live_import(&mut self,journal:&Path,source:&str,catalog:&Catalog)->io::Result<()> {
        if let Some((id,sha))=self.import_identity(journal,catalog)?{
            let mut next=self.saved.clone();next.edition_fingerprints.insert(id.clone(),Some(sha));next.editions.insert(id,absolute(source)?);self.commit(journal,next)?;
        }
        Ok(())
    }
    // Bind the declaration to the already-registered loaded catalog, never a new path.
    fn declaration_identity(&self,journal:&Path,catalog:&Catalog)->io::Result<(String,String)>{
        let Some((id,sha))=self.import_identity(journal,catalog)? else{return Err(io::Error::other("Open a registered local translation first."));};
        if !self.saved.editions.contains_key(&id)||self.saved.edition_fingerprints.get(&id)!=Some(&Some(sha.clone())){
            return Err(io::Error::other("Register the exact local translation first."));
        }
        Ok((id,sha))
    }
    fn attach_provenance(&mut self,journal:&Path,catalog:&Catalog,raw:&str,pin:&str)->io::Result<()>{
        let (id,sha)=self.declaration_identity(journal,catalog)?;
        let declaration=provenance::attachment(raw,pin,&id,&sha)?;
        let mut next=self.saved.clone();
        let entries=next.edition_provenance.get_or_insert_with(||serde_json::json!({})).as_object_mut()
            .ok_or_else(||io::Error::other("Stored optional declarations have invalid shape. Existing reading and declarations retained."))?;
        if entries.len()>=provenance::MAX_ATTACHMENTS&&!entries.contains_key(&id){
            return Err(io::Error::other("Local provenance attachment limit reached."));
        }
        entries.insert(id,declaration);self.commit(journal,next)
    }
    fn detach_provenance(&mut self,journal:&Path,catalog:&Catalog)->io::Result<()>{
        let (id,_)=self.declaration_identity(journal,catalog)?;
        let mut next=self.saved.clone();
        if let Some(value)=next.edition_provenance.as_mut(){
            let entries=value.as_object_mut().ok_or_else(||io::Error::other("Stored optional declarations invalid; existing declarations retained."))?;
            entries.remove(&id);
            if entries.is_empty(){next.edition_provenance=None;}
        }
        self.commit(journal,next)
    }
    fn attached_provenance(&self,id:&str,catalog:&Catalog)->Vec<String>{
        let Some(raw)=self.saved.edition_provenance.as_ref() else{return vec![];};
        let Some(entries)=raw.as_object() else{return vec!["Attached declaration ignored: stored optional metadata has invalid shape.".into()];};
        let Some(value)=entries.get(id) else{return vec![];};
        let Some(sha)=catalog.imported_sha256() else{return vec!["Attached declaration unavailable; use the exact registered local translation.".into()];};
        if entries.len()>provenance::MAX_ATTACHMENTS
            ||self.saved.edition_fingerprints.get(id).and_then(|h|h.as_deref())!=Some(sha)
            ||!self.saved.editions.contains_key(id)||self.blocked.is_some(){
            return vec!["Attached declaration ignored: registered identity or attachment limit invalid.".into()];
        }
        provenance::details(value,id,sha).unwrap_or_else(|_|vec![
            "Attached declaration ignored: supplied digest, schema or loaded edition identity invalid.".into()])
    }

    fn commit(&mut self, journal: &Path, next: Settings) -> io::Result<()> {
        if self.blocked.is_some() || Self::read(journal)? != self.saved {
            return Err(io::Error::other(
                "Imports changed or unreadable. Reopen the reader.",
            ));
        }
        if next == self.saved {
            return Ok(());
        }
        let dest = file(journal);
        write_settings(dest, &next)?;
        self.saved = next;
        Ok(())
    }
    pub(super) fn evidence_registration(&self) -> Result<Option<&LocalRegistration>, String> {
        if let Some(error) = &self.blocked {
            return Err(error.clone());
        }
        Ok(self.saved.evidence.as_ref())
    }
    pub(super) fn set_evidence(
        &mut self,
        journal: &Path,
        registration: Option<LocalRegistration>,
    ) -> io::Result<()> {
        if let Some(reg) = &registration {
            reg.validate().map_err(io::Error::other)?;
            if let Some(old) = &self.saved.evidence {
                if old.sha256 != reg.sha256
                    || old.bytes != reg.bytes
                    || old.source_records != reg.source_records
                {
                    return Err(io::Error::other(
                        "Forget the prior evidence registration before importing a different collection.",
                    ));
                }
            }
        }
        let mut next = self.saved.clone();
        next.evidence = registration;
        self.commit(journal, next)
    }
    pub(super) fn links(&mut self, journal: &Path, id: &str, source: &str) -> io::Result<()> {
        let mut next = self.saved.clone();
        next.collections
            .insert(id.into(), absolute_kind(source, true)?);
        self.commit(journal, next)
    }
}

impl Reader {
    pub(super) fn restore_links(&mut self) {
        if let Some(path) = self.library.saved.collections.get(&self.current.edition) {
            self.refs.path = path.clone();
            match references::import(path, &self.catalog) {
                Ok(links) => self.refs.links = links,
                Err(e) => {
                    self.error = Some(format!(
                        "Links unavailable for {}. Check Imports or reload the local collection. {e}",
                        self.current.edition
                    ))
                }
            }
        }
    }
    pub(super) fn startup(journal: PathBuf) -> io::Result<Self> {
        let lib = Library::open(&journal);
        let preferred = preferences::Options::read(&journal)
            .unwrap_or_default()
            .edition;
        let id = if preferred == "Last used" {
            &lib.saved.active
        } else {
            &preferred
        };
        let mut warning = lib.blocked.clone();
        if cfg!(feature="clean-distribution") && lib.blocked.is_some(){return Err(io::Error::other("Existing library registration needs review before dated WEB starter can be opened. All files retained."));}
        if let Some(path) = lib.saved.editions.get(id) {
            match Self::registered(&journal, id, path) {
                Ok(reader) => return Ok(reader),
                Err(e) => {
                    warning = Some(format!(
                        "{id} unavailable. Open Imports to retry or import the corrected file. {e}"
                    ))
                }
            }
        }
        #[cfg(feature="clean-distribution")]
        if warning.is_none() && bundled::reviewed_parts(id).is_some() {
            match super::private_editions_panel::reopen_installed(id) {
                Ok(catalog) => return Self::from_catalog(journal, String::new(), catalog, false),
                Err(_) => warning = Some("Saved edition unavailable. Verify installed editions or reopen the reviewed folder. Notes and reading position retained.".into()),
            }
        }
        let edition = if bundled::selectable(id) {
            id.clone()
        } else {
            bibledesk_native_reader::resume(&journal, |p| {
                bundled::selectable(&p.edition)
            })?
            .map_or_else(|| bundled::default_id().into(), |p| p.edition)
        };
        // A failed imported registration must not append a fallback reading
        // position or change the active import; the user may choose a new book.
        let mut reader = Self::load_with(journal, edition, warning.is_none())?;
        if let Some(problem) = warning {
            reader.error = Some(problem);
        } else if cfg!(all(feature = "clean-distribution", debug_assertions))
            && matches!(id.as_str(), "ASV" | "WEB")
        {
            // Successful retention is diagnostic only. Never log the journal or passage.
            let _ = writeln!(io::stderr(), "Historical edition IDs retained separately from WEB Classic.");
        }
        Ok(reader)
    }
    fn registered(journal: &Path, id: &str, path: &str) -> io::Result<Self> {
        let catalog = workspace::edition(path)?;
        if catalog.first().unwrap().address.edition != id {
            return Err(io::Error::other(
                "File edition ID changed. Restore the original ID.",
            ));
        }
        Self::from_catalog(journal.into(), path.into(), catalog, false)
    }
    pub(super) fn select(&mut self, mut reader: Self) -> io::Result<()> {
        if self.study.nav_dirty(&self.current){return Err(io::Error::other("Save or cancel your note before changing editions."));}
        #[cfg(feature = "publisher-reading")]
        if self.library.original.is_some() {
            return Err(io::Error::other("Return to your original library before switching editions."));
        }
        let id = &reader.current.edition;
        #[cfg(feature="clean-distribution")]
        if id==bundled::STARTER_WEB{self.library.verify_clean_starter(&self.journal,true)?;}
        let import=self.library.import_identity(&self.journal,&reader.catalog)?;
        let mut next = self.library.saved.clone();
        if let Some((label,sha))=import {
            next.edition_fingerprints.insert(label.clone(),Some(sha));
            next.editions.insert(label,absolute(&reader.source)?);
        }
        if id != "demo" {
            next.active = id.clone();
        }
        if self.library.blocked.is_none() {
            self.library.commit(&self.journal, next)?;
            reader.library.saved = self.library.saved.clone();
        } else if !bundled::reserved(id) {
            return Err(io::Error::other(
                "Imports unavailable. Repair settings before registering imports.",
            ));
        }
        if bundled::reserved(id) {
            reader.source = self.source.clone();
        }
        // Edition changes preserve the visible canonical reference whenever
        // the destination contains it, rather than jumping to that edition's
        // previously saved position. Keep an explicit fallback notice otherwise.
        let reference = Passage::new(&self.current.book, self.current.chapter, self.current.verse, &reader.current.edition)?;
        if reader.catalog.lookup(&reference).is_some() {
            remember(&reader.journal, &reference)?;
            reader.current = reference;
            reader.workspace.reveal();
        } else {
            // Prepared candidates never write a reading position. Persist only
            // after the accepted edition selection, including the fallback.
            if reader.catalog.resume(&reader.journal)?.map(|r|&r.address)!=Some(&reader.current){remember(&reader.journal,&reader.current)?;}
            reader.error = Some(format!("{} {}:{} is unavailable in {}; showing {} {}:{} instead.",
                self.current.book, self.current.chapter, self.current.verse, reader.current.edition,
                reader.current.book, reader.current.chapter, reader.current.verse));
        }
        reader.font_size = self.font_size;
        reader.files = self.files;
        reader.church = std::mem::take(&mut self.church);
        *self = reader;
        Ok(())
    }
    fn forget(&mut self, id: &str, links: bool) -> io::Result<()> {
        let mut next = self.library.saved.clone();
        if links {
            next.collections.remove(id);
        } else {
            // Forget only the path, never the known fingerprint or legacy reservation.
            if next.editions.contains_key(id){next.edition_fingerprints.entry(id.into()).or_insert(None);}
            next.editions.remove(id);
            if next.active == id {
                next.active = bundled::default_id().into();
            }
        }
        self.library.commit(&self.journal, next)?;
        if self.current.edition == id {
            if links {
                self.refs.links.clear();
                self.refs.path.clear();
            } else {
                *self = Self::load(self.journal.clone(), bundled::default_id().into())?;
            }
        }
        Ok(())
    }
    fn translation_details(&self) -> Vec<String> {
        match self.current.edition.as_str() {
            "ASV" | "WEB" | bundled::STARTER_WEB => match bundled::provenance(&self.current.edition) {
                Ok(p) => vec![
                    format!("Version label: {}", p.title),
                    format!("Exact source data: {} readable verses; {} bytes", p.verses, p.bytes),
                    format!("SHA-256: {}", p.sha256),
                    format!("Repository Git blob: {}", p.repository_blob),
                    format!("Recorded ingestion source: {}", p.source_url),
                    format!("Exact source edition/revision: {}", p.source_revision),
                    p.license_context,
                    format!("Redistribution status: {}", p.redistribution_status),
                ],
                Err(e) => vec![format!("Translation provenance unavailable: {e}")],
            },
            "demo" => vec!["Synthetic demo text; not a Bible translation.".into()],
            id if bundled::reviewed_parts(id).is_some() => vec![
                format!("Verified local edition: {}", bundled::display_id(id)),
                format!("Pack SHA-256: {}", bundled::reviewed_parts(id).unwrap().1),
                "See Editions for source and attribution.".into(),
            ],
            id => {let mut details=vec![
                format!("User-assigned edition ID: {id}"),
                format!("Local source: {}", self.source),
                format!("Loaded file SHA-256: {}", self.catalog.imported_sha256().unwrap_or("Unavailable")),
                "Exact loaded file identity only; source edition and license have not been independently verified.".into(),
                "Private local import. Original rights remain with the source. Not approved for redistribution.".into(),
            ];details.extend(self.library.attached_provenance(id,&self.catalog));details},
        }
    }
    fn import_library_translation(&mut self){
        let result=file_picker::local_tsv_path(&self.library.import_path)
            .and_then(|path|Self::load_with(self.journal.clone(),path,false))
            .and_then(|reader|self.select(reader));
        if let Err(err)=result{self.library.import_notice=Some(format!("Could not import. {err}"));}
    }
    #[cfg(feature = "publisher-reading")]
    fn open_publisher(&mut self, selected: &Passage) -> io::Result<()> {
        if self.nav_locked() || self.library.original.is_some() || self.catalog.imported_sha256().is_some()
            || self.catalog.lookup(&self.current).is_none() || !bundled::available(&self.current.edition) {
            return Err(io::Error::other("Resolve edits and open the matching historical edition first."));
        }
        let folder=publisher_review::folder()?;
        let session=publisher_review::reading::open(&folder,&self.journal,&self.current,selected)?;
        let mut reader=Self::from_catalog(session.journal,String::new(),session.catalog,false)?;
        reader.workspace.reveal();
        self.library.close();
        let previous=std::mem::replace(self,reader);
        self.library.original=Some((Box::new(previous),session.guard));
        Ok(())
    }

    pub(super) fn separate_publisher_active(&self) -> bool {
        #[cfg(feature = "publisher-reading")]
        { self.library.original.is_some() }
        #[cfg(not(feature = "publisher-reading"))]
        { false }
    }

    pub(super) fn return_to_original_library(&mut self) -> bool {
        if self.nav_locked() { return false; }
        #[cfg(feature = "publisher-reading")]
        if let Some((previous, _guard)) = self.library.original.take() {
            *self = *previous;
            return true;
        }
        false
    }

    #[cfg(feature = "publisher-reading")]
    fn publisher_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Separate publisher library");
        ui.label("This edition keeps its own local study files. Back up this folder separately. Reopen it from the matching historical edition.");
        if ui.button("Back to this reading").clicked() {
            self.library.close();
            return;
        }
        if ui.add_enabled(!self.nav_locked(),egui::Button::new("Return to original library")).clicked() {
            self.return_to_original_library();
            return;
        }
        if let Some(ed)=bibledesk_native_reader::publisher::registered(&self.current.edition) {
            ui.label(ed.title);
            ui.label(ed.id);
            ui.label(format!("Verified local SHA-256 {}",ed.sha256));
            ui.label(bibledesk_native_reader::publisher::CREDIT);
            ui.label("Private review only. No distribution approval.");
            ui.collapsing("Local edition receipt", |ui| {
                ui.label(self.journal.with_file_name("edition.json").display().to_string());
                ui.label(ed.source);
            });
        }
    }

    pub(super) fn library_panel(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.library.visible {
            return false;
        }
        #[cfg(feature = "publisher-reading")]
        if self.library.original.is_some() {
            self.publisher_panel(ui);
            return true;
        }
        ui.spacing_mut().item_spacing.x=8.;
        if self.resource_browser(ui) {
            return true;
        }
        if ui.button("Return to reader").clicked() {
            self.library.close();
        }
        ui.add_space(8.);
        ui.label(egui::RichText::new("Library").size(27.).strong());
        ui.label(egui::RichText::new("Manage the translations and study resources kept on this device.").size(15.));
        ui.add_space(10.);
        if let Some(msg) = self.library.blocked.as_ref().or(self.error.as_ref()) {
            ui.colored_label(ui.visuals().error_fg_color, msg);
        }
        let previous_tab=self.library.tab;
        let gold = if ui.visuals().dark_mode {
            egui::Color32::from_rgb(225, 190, 126)
        } else {
            egui::Color32::from_rgb(125, 83, 40)
        };
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.library.tab, 0, "Translations");
            ui.selectable_value(&mut self.library.tab, 3, "Local imports");
            ui.selectable_value(&mut self.library.tab, 1, "Study resources");
            ui.selectable_value(&mut self.library.tab, 2, "References");
        });
        ui.separator();
        if previous_tab != self.library.tab {
            self.library.import_notice = None;
            #[cfg(feature = "publisher-review")]
            self.library.publisher_preview.clear();
        }
        let mut action = None;
        let mut import = false;
        let mut attach=false;
        let mut detach=false;
        egui::ScrollArea::vertical().id_salt(("library",self.library.tab)).auto_shrink([false, false]).show(ui, |ui| {
            if self.library.tab == 0 {
            ui.label(egui::RichText::new("BIBLE TRANSLATIONS").size(13.).color(gold).strong());
            ui.label(egui::RichText::new("Installed editions").size(21.).strong());
            ui.add_space(5.);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Translation source and rights").clicked() {
                    self.library.show_provenance = !self.library.show_provenance;
                }
                ui.weak(format!("Current translation: {}", self.current.edition));
                ui.small("Private publisher editions and optional reviewed packs have separate source identities; they are not the historical bundled snapshots.");
            });
            if self.library.show_provenance {
                surface_card(ui).show(ui, |ui| {
                    ui.set_min_width((ui.available_width()-32.).max(0.));
                    for line in self.translation_details() { ui.label(line); }
                });
            }
            let entries = if cfg!(feature="clean-distribution"){vec![(bundled::STARTER_WEB,"World English Bible Classic (66-book selection)","Exact publisher VPL 2026-12-25 · distinct dated edition")]}else{vec![
                ("ASV", "American Standard Version (historical local snapshot)", "1901 converter source · official edition fidelity review held"),
                ("WEB", "World English Bible (historical local snapshot)", "Historical converter source · exact official edition and release rights unverified"),
            ]};
            let mut card=|ui:&mut egui::Ui,(id,title,detail):(&str,&str,&str)|{
                let available = bundled::available(id);
                surface_card(ui).show(ui, |ui| {
                    ui.set_min_width((ui.available_width()-32.).max(0.));
                    ui.label(egui::RichText::new(bundled::display_id(id)).size(18.).color(gold).strong());
                    ui.label(egui::RichText::new(title).size(16.).strong());
                    ui.label(egui::RichText::new(if !available { "UNAVAILABLE" } else if self.current.edition == id { "READING" } else { "INSTALLED" }).size(11.).color(gold).strong());
                    ui.add_space(4.);
                    ui.label(detail);
                    match bundled::provenance(id) {
                        Ok(_) if !available => { ui.weak("Reviewed edition not installed in this build. No substitute is provided."); }
                        Ok(p) => {ui.weak(format!("{} readable verses • {}",p.verses,if id==bundled::STARTER_WEB{"Exact dated publisher starter"}else{"Historical private local review"}));}
                        Err(_) => { ui.colored_label(ui.visuals().error_fg_color, "Source metadata unavailable"); }
                    }
                    if ui.add_enabled(available && self.current.edition != id, egui::Button::new(format!("Read {}",bundled::display_id(id)))).clicked() {
                        action = Some((id.to_owned(), id.to_owned(), false, false));
                    }
                });
            };
            if entries.len()==2&&ui.available_width().min(ui.clip_rect().width())>=850. {ui.columns(2,|cols| {card(&mut cols[0],entries[0]);card(&mut cols[1],entries[1]);});}
            else {for entry in entries {card(ui,entry);ui.add_space(4.);}}
            #[cfg(feature = "publisher-review")]
            if !cfg!(feature="clean-distribution"){self.library.publisher_preview.show(ui,&self.catalog,&self.current);}
            }
            if self.library.tab == 3 {
            ui.add_space(6.);
            ui.label(egui::RichText::new("YOUR TRANSLATIONS").size(13.).color(gold).strong());
            ui.label(egui::RichText::new("Local imports").size(21.).strong());
            ui.label("Add a licensed TSV that you already own. This does not establish redistribution rights.");
            if self.library.saved.editions.is_empty() {
                ui.weak("No local translations registered.");
            }
            for (id, path) in &self.library.saved.editions {
                surface_card(ui).show(ui, |ui| {
                    ui.set_min_width((ui.available_width()-32.).max(0.));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(id).size(16.).strong());
                        ui.weak(if id == &self.current.edition { "READING" } else { "LOCAL FILE" });
                    });
                    ui.weak("Private local import. Source edition and rights not independently verified.");
                    if !Path::new(path).is_file() {
                        ui.colored_label(ui.visuals().error_fg_color, "Unavailable. Restore this file or reimport it.");
                    }
                    egui::CollapsingHeader::new("File location").id_salt(("edition-path",id)).show(ui, |ui| { ui.label(path); });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(format!("Open {id}")).clicked() {
                            action = Some((id.clone(), path.clone(), false, false));
                        }
                        if ui.button(format!("Forget edition {id}")).clicked() {
                            action = Some((id.clone(), path.clone(), false, true));
                        }
                    });
                });
            }
            surface_card(ui).show(ui, |ui| {
                    ui.set_min_width((ui.available_width()-32.).max(0.));
                ui.label(egui::RichText::new("Import a local translation").strong());
                ui.label("Choose a TSV on a local drive, or enter its full file path. Then select Import.");
                ui.small("Format: UTF-8 .tsv (max 16 MiB, max 100,000 rows), 5 tab-separated columns with exact header:");
                ui.monospace("edition\tbook\tchapter\tverse\ttext");
                ui.small("Example: MYTR\tJohn\t3\t16\tFor God so loved the world... (Edition ID must not be ASV, WEB, or demo.)");
                if ui.add(egui::TextEdit::singleline(&mut self.library.import_path)
                    .hint_text("Full local translation .tsv path").desired_width(ui.available_width()).char_limit(32767)).changed(){self.library.import_notice=None;}
                ui.horizontal_wrapped(|ui|{
                    #[cfg(windows)]
                    if ui.button("Browse…").clicked(){self.library.apply_browse(file_picker::browse());}
                    import=ui.button("Import local translation").clicked();
                });
                if let Some(message)=&self.library.import_notice{ui.colored_label(ui.visuals().error_fg_color,message);}
            });
            if self.catalog.imported_sha256().is_some() && self.library.saved.editions.contains_key(&self.current.edition) {
                surface_card(ui).show(ui, |ui| {
                    ui.set_min_width((ui.available_width()-32.).max(0.));
                    ui.label(egui::RichText::new("Local source declaration").strong());
                    ui.weak(format!("Attach to current edition only: {}",self.current.edition));
                    ui.label("Paste exact JSON and its expected SHA-256. This checks loaded file identity, not publisher authenticity or legal permission. Citations remain plain text.");
                    ui.add(egui::TextEdit::singleline(&mut self.library.provenance_pin).hint_text("Expected manifest SHA-256").char_limit(64).desired_width(ui.available_width()));
                    ui.add(egui::TextEdit::multiline(&mut self.library.provenance_draft).hint_text("Exact manifest JSON (schema 1)").char_limit(provenance::MAX_MANIFEST_BYTES).desired_rows(5).desired_width(ui.available_width()));
                    ui.horizontal_wrapped(|ui| {
                        attach = ui.button("Attach local provenance").clicked();
                        if self.library.saved.edition_provenance.as_ref().and_then(|v|v.as_object()).is_some_and(|m|m.contains_key(&self.current.edition)) {detach = ui.button("Remove local provenance").clicked();}
                    });
                    ui.weak("Removing the declaration never removes the edition, notes or its fingerprint.");
                });
            }

            ui.add_space(8.);
            }
            if self.library.tab == 1 {
            ui.add_space(6.);
            ui.label(egui::RichText::new("STUDY TOOLS").size(13.).color(gold).strong());
            ui.label(egui::RichText::new("Commentaries and glossary").size(21.).strong());
            ui.label("Commentary is edition-specific; glossaries can be shared across editions.");
            surface_card(ui).show(ui, |ui| {
                    ui.set_min_width((ui.available_width()-32.).max(0.));
                self.resource_actions(ui);
                self.modules.library(ui, &self.catalog, &self.current.edition);
            });
            }
            if self.library.tab == 2 {
            ui.add_space(6.);
            ui.label(egui::RichText::new("Reference collections").size(21.).strong());
            ui.label("Manage local cross-reference collections for each translation.");
            if self.library.saved.collections.is_empty() { ui.weak("No local reference collections registered."); }
            for (id, path) in &self.library.saved.collections {
                surface_card(ui).show(ui, |ui| {
                    ui.set_min_width((ui.available_width()-32.).max(0.));
                    ui.label(egui::RichText::new(id).size(16.).strong());
                    if !Path::new(path).is_file() {
                        ui.colored_label(ui.visuals().error_fg_color, "Unavailable. Restore this file or reimport it.");
                    }
                    egui::CollapsingHeader::new("File location").id_salt(("collection-path",id)).show(ui, |ui| { ui.label(path); });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(format!("Reload links {id}")).clicked() {
                            action = Some((id.clone(), path.clone(), true, false));
                        }
                        if ui.button(format!("Forget links {id}")).clicked() {
                            action = Some((id.clone(), path.clone(), true, true));
                        }
                    });
                });
            }
            }
            ui.add_space(14.);
            ui.weak("Forget removes only the file registration. Its edition identity, notes and bookmarks are retained. A changed edition needs a distinct ID.");
            controller::scroll_page(ui);
        });
        #[cfg(feature = "publisher-reading")]
        if let Some(selected) = self.library.publisher_preview.requested.take() {
            if let Err(err) = self.open_publisher(&selected) {
                self.library.publisher_preview.clear();
                self.error = Some(format!("Separate edition unavailable. {err}"));
            }
            return true;
        }
        if attach {
            let raw=self.library.provenance_draft.clone();let pin=self.library.provenance_pin.clone();
            match self.library.attach_provenance(&self.journal,&self.catalog,&raw,&pin) {
                Ok(())=>{self.library.provenance_draft.clear();self.library.provenance_pin.clear();self.library.show_provenance=true;self.library.tab=0;self.error=None;}
                Err(e)=>{self.error=Some(format!("Declaration not attached. {e}"));}
            }
        }
        if detach {
            match self.library.detach_provenance(&self.journal,&self.catalog) {
                Ok(())=>{self.library.show_provenance=true;self.library.tab=0;self.error=None;}
                Err(e)=>{self.error=Some(format!("Declaration not removed. {e}"));}
            }
        }

        if import { self.import_library_translation(); }
        if let Some((id, path, links, remove)) = action {
            self.error = None;
            let result = if remove {
                self.forget(&id, links)
            } else if links {
                if id != self.current.edition {
                    Err(io::Error::other("Open the matching edition first"))
                } else {
                    self.restore_links();
                    if self.error.is_none() {
                        self.library.close();
                    }
                    Ok(())
                }
            } else {
                Self::registered(&self.journal, &id, &path).and_then(|r| self.select(r))
            };
            if let Err(e) = result {
                self.error = Some(format!("{id} unavailable. {e}"));
            }
        }
        true
    }
}

#[test]
fn missing_and_changed_sources() {
    let dir = env::temp_dir().join(format!(
        "library-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let journal = dir.join("test.state");
    let input = dir.join("local.tsv");
    let links = dir.join("refs.tsv");
    let fixture = include_str!("../../tests/workshop.tsv");
    fs::write(&input, fixture).unwrap();
    fs::write(&links, include_str!("../../tests/links.tsv")).unwrap();
    let mut r = Reader::open(journal.clone()).unwrap();
    r.select(Reader::load_with(journal.clone(), input.to_str().unwrap().into(),false).unwrap())
        .unwrap();
    r.library
        .links(&journal, "Workshop", links.to_str().unwrap())
        .unwrap();
    let expected = Passage::new("Notebook", 1, 3, "Workshop").unwrap();
    r.navigate(expected.clone());
    let before = fs::read(file(&journal)).unwrap();
    fs::remove_file(&input).unwrap();
    let fallback = Reader::startup(journal.clone()).unwrap();
    assert_eq!(fallback.current.edition, "ASV");
    assert!(fallback.error.unwrap().contains("unavailable"));
    fs::write(&input, fixture.replace("Workshop", "Other")).unwrap();
    assert!(
        Reader::startup(journal.clone())
            .unwrap()
            .error
            .unwrap()
            .contains("ID changed")
    );
    fs::write(&input, fixture).unwrap();
    fs::write(&links, "bad header").unwrap();
    let restored = Reader::startup(journal.clone()).unwrap();
    assert_eq!(restored.current, expected);
    assert!(restored.error.unwrap().contains("Links unavailable"));
    fs::write(&links, include_str!("../../tests/links.tsv")).unwrap();
    assert_eq!(
        Reader::startup(journal.clone()).unwrap().refs.links.len(),
        2
    );
    assert_eq!(before, fs::read(file(&journal)).unwrap());
    for p in [file(&journal), journal, input, links] {
        fs::remove_file(p).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
#[ignore = "explicit trusted local Darby review fixture required"]
fn local_third_translation_import_compare_restart() {
    let source = env::var("BD_DARBY_LOCAL").expect("Set trusted local fixture");
    let root = env::temp_dir().join(format!(
        "bd-darby-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let journal = root.join("fixture.state");
    let click = test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    let mut r = Reader::startup(journal.clone()).unwrap();
    click(&mut r, "Add translation");
    r.source = source.clone();
    click(&mut r, "Import");
    assert_eq!(r.current.edition, "Darby", "{:?}", r.error);
    assert_eq!(r.catalog.readings().len(), 31099);
    let book_count = r
        .catalog
        .readings()
        .iter()
        .map(|x| &x.address.book)
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    assert_eq!(book_count, 66);
    r.query = "light".into();
    click(&mut r, "Search");
    let hits = r.results.as_ref().unwrap();
    assert!(!hits.is_empty() && hits.iter().all(|p| p.edition == "Darby"));
    click(&mut r, "Clear");
    r.query = "Acts 8:37".into();
    click(&mut r, "Go to verse");
    assert!(r.error.is_some());
    r.query = "Romans 16:27".into();
    click(&mut r, "Go to verse");
    let p = Passage::new("Romans", 16, 27, "Darby").unwrap();
    assert_eq!(r.current, p);
    click(&mut r, "WEB");
    let compare = r.workspace.comparison.as_ref().expect("Compare WEB");
    assert_eq!(compare.first().unwrap().address.edition, "WEB");
    assert!(
        compare
            .lookup(&Passage::new("Romans", 16, 27, "WEB").unwrap())
            .is_none()
    );
    let chapter = bibledesk_native_reader::reference::chapter_alignment(
        &r.catalog, compare, &p.book, p.chapter,
    );
    assert!(
        chapter
            .iter()
            .any(|row| row.number == 27 && row.primary.is_some() && row.secondary.is_none())
    );
    drop(r);
    let mut r = Reader::startup(journal.clone()).unwrap();
    assert_eq!(r.current, p);
    assert_eq!(
        r.workspace
            .comparison
            .as_ref()
            .unwrap()
            .first()
            .unwrap()
            .address
            .edition,
        "WEB"
    );
    click(&mut r, "Read ASV");
    assert_eq!(r.current.edition, "ASV");
    click(&mut r, "Imports");
    click(&mut r, "Open Darby");
    assert_eq!(r.current, p);
    eprintln!(
        "Private local Darby third-edition import: 66 books, 31,099 verses; search, exact missing Acts8:37, Darby-only Rom16:27 versus WEB, restart, library switch/return confirmed."
    );
}

#[test]
fn imported_translation_provenance_is_exact_and_private() {
    use sha2::{Digest, Sha256};
    let dir = env::temp_dir().join(format!("bd-provenance-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let journal = dir.join("profile.state");
    let source = dir.join("workshop.tsv");
    let bytes = include_str!("../../tests/workshop.tsv");
    fs::write(&source, bytes).unwrap();
    let mut r = Reader::startup(journal.clone()).unwrap();
    assert!(r.translation_details().join(" ").contains("Verified historical converter revision"));
    r.select(Reader::load_with(journal.clone(), source.to_str().unwrap().to_owned(),false).unwrap()).unwrap();
    let expected = format!("{:X}", Sha256::digest(bytes.as_bytes()));
    assert_eq!(r.catalog.imported_sha256(), Some(expected.as_str()));
    assert!(r.translation_details().join(" ").contains(&expected));
    assert!(r.translation_details().join(" ").contains("Not approved for redistribution"));
    r.library.visible = true;
    let ctx = egui::Context::default();
    let frame = |r: &mut Reader| ctx.run_ui(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200., 800.))), ..Default::default() }, |ui| r.render(ui));
    let click = test_clicks(ctx.clone(), std::cell::Cell::new(true));
    click(&mut r, "Translation source and rights");
    assert!(r.library.show_provenance);
    let output = frame(&mut r);
    let visible = output.shapes.iter().filter_map(|s| match &s.shape { egui::Shape::Text(t) => Some(t.galley.text().to_owned()), _ => None }).collect::<Vec<_>>().join(" ");
    assert!(visible.contains(&expected), "Loaded file identity should be visibly rendered after expanding the source details");
    output.drop_without_applying_deltas();
    let anchor=r.current.clone();let mut notes=bibledesk_native_reader::study::StudyRepository::open(&journal).unwrap();
    notes.save(&anchor,bibledesk_native_reader::study::Entry{marked:true,note:"Original source note".into()}).unwrap();drop(notes);
    let before=fs::read(file(&journal)).unwrap();let reading=fs::read(&journal).unwrap();let note_file=bibledesk_native_reader::study::study_path(&journal);let note_bytes=fs::read(&note_file).unwrap();
    fs::write(&source, bytes.replace("Blue", "Red")).unwrap();
    assert!(Reader::load(journal.clone(),source.to_str().unwrap().into()).is_err());
    assert!(Reader::load_with(journal.clone(),source.to_str().unwrap().into(),false).is_err());
    let reopened = Reader::startup(journal.clone()).unwrap();assert_eq!(reopened.current.edition,"ASV");assert!(reopened.error.as_ref().unwrap().contains("file bytes changed"));
    assert_eq!(fs::read(file(&journal)).unwrap(),before);assert_eq!(fs::read(&journal).unwrap(),reading);assert_eq!(fs::read(&note_file).unwrap(),note_bytes);
    let relocated=dir.join("relocated.tsv");fs::write(&relocated,bytes).unwrap();let mut reopened=reopened;
    reopened.select(Reader::load_with(journal.clone(),relocated.to_str().unwrap().into(),false).unwrap()).unwrap();assert_eq!(reopened.current.edition,"Workshop");
    assert_eq!(reopened.catalog.imported_sha256(),Some(expected.as_str()));assert_eq!(reopened.study.margin(&anchor),"Original source note");
    reopened.forget("Workshop",false).unwrap();assert_eq!(reopened.library.saved.edition_fingerprints.get("Workshop"),Some(&Some(expected)));
    assert!(Reader::load_with(journal.clone(),source.to_str().unwrap().into(),false).is_err());assert_eq!(fs::read(note_file).unwrap(),note_bytes);
}

#[test]
fn edition_switch_preserves_canonical_reference() {
    let root = env::temp_dir().join(format!("bd-switch-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    let journal = root.join("reading.state");
    let mut reader = Reader::load(journal.clone(), "ASV".into()).unwrap();
    reader.navigate(Passage::new("Genesis", 1, 2, "ASV").unwrap());
    reader.select(Reader::load(journal.clone(), "WEB".into()).unwrap()).unwrap();
    assert_eq!(reader.current, Passage::new("Genesis", 1, 2, "WEB").unwrap());
    let reopened = Reader::load(journal, "WEB".into()).unwrap();
    assert_eq!(reopened.current, reader.current);
}


#[test]
fn old_backup_import_identity_stays_unverified_without_mutating_notes(){
    let root=env::temp_dir().join(format!("bd-old-import-backup-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));fs::create_dir(&root).unwrap();
    let old=root.join("original");fs::create_dir(&old).unwrap();let journal=old.join("profile.state");
    let source=root.join("workshop.tsv");let fixture=include_str!("../../tests/workshop.tsv");fs::write(&source,fixture).unwrap();
    let session=Session::open(Some(journal.clone()),Some("ASV".into())).unwrap();
    // Exact pre-fingerprint library format; backup itself is created through the real helper.
    write_settings(file(&journal),&serde_json::json!({"active":"Workshop","editions":{"Workshop":source.to_str().unwrap()},"collections":{}})).unwrap();
    let note=b"study1\tWorkshop\tNotebook\t1\t3\t1\tOld unverified source note\n";
    fs::write(bibledesk_native_reader::study::study_path(&journal),note).unwrap();
    let backup=session.backup().unwrap();drop(session);
    let target=root.join("restored").join("profile.state");backup::recover(&backup,&target).unwrap();
    let original=fs::read(file(&target)).unwrap();let reading=fs::read(&target).unwrap();
    assert!(Library::read(&target).unwrap().edition_fingerprints.is_empty());
    assert!(Reader::load(target.clone(),source.to_str().unwrap().into()).is_err());
    let mut safe=Reader::startup(target.clone()).unwrap();assert_eq!(safe.current.edition,"ASV");assert!(safe.error.as_ref().unwrap().contains("no verified original file fingerprint"));
    assert_eq!(fs::read(file(&target)).unwrap(),original);assert_eq!(fs::read(&target).unwrap(),reading);assert_eq!(fs::read(bibledesk_native_reader::study::study_path(&target)).unwrap(),note);
    safe.forget("Workshop",false).unwrap();assert_eq!(safe.library.saved.edition_fingerprints.get("Workshop"),Some(&None));
    assert!(Reader::load_with(target.clone(),source.to_str().unwrap().into(),false).is_err());
    let distinct=root.join("new-id.tsv");fs::write(&distinct,fixture.replace("Workshop","WorkshopNew")).unwrap();
    safe.select(Reader::load_with(target.clone(),distinct.to_str().unwrap().into(),false).unwrap()).unwrap();assert_eq!(safe.current.edition,"WorkshopNew");assert!(safe.saved_note().is_empty());
    assert_eq!(fs::read(bibledesk_native_reader::study::study_path(&target)).unwrap(),note);
}

#[test]
fn forgotten_legacy_anchor_or_malformed_store_blocks_new_import_before_writes(){
    let root=env::temp_dir().join(format!("bd-unbound-anchor-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));fs::create_dir(&root).unwrap();
    let source=root.join("workshop.tsv");fs::write(&source,include_str!("../../tests/workshop.tsv")).unwrap();
    for (index,(suffix,content)) in [
      (".study","study1\tWorkshop\tNotebook\t1\t3\t0\tLegacy note\n"),
      (".highlights.json",r#"[["Workshop","Notebook",1,3]]"#),
      (".annotations.json",r#"{"version":1,"items":[[["Workshop","Notebook",1,3],{"color":null,"tags":["old"]}]]}"#),
      (".draft.json",r#"{"edition":"Workshop","book":"Notebook","chapter":1,"verse":3,"text":"Draft"}"#),
      (".draft.json","malformed draft")
    ].into_iter().enumerate(){
        let dir=root.join(index.to_string());fs::create_dir(&dir).unwrap();let journal=dir.join("fixture.state");let anchor=dir.join(format!("fixture.state{suffix}"));fs::write(&anchor,content).unwrap();
        assert!(Reader::load(journal.clone(),source.to_str().unwrap().into()).is_err());
        assert!(Reader::load_with(journal.clone(),source.to_str().unwrap().into(),false).is_err());
        assert!(!journal.exists());assert!(!file(&journal).exists());assert_eq!(fs::read_to_string(anchor).unwrap(),content);
    }
}

#[test]
fn legacy_registration_without_anchors_still_requires_explicit_adoption(){
    let root=env::temp_dir().join(format!("bd-unbound-registration-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));fs::create_dir(&root).unwrap();
    let journal=root.join("fixture.state");let source=root.join("workshop.tsv");fs::write(&source,include_str!("../../tests/workshop.tsv")).unwrap();
    write_settings(file(&journal),&serde_json::json!({"active":"Workshop","editions":{"Workshop":source.to_str().unwrap()},"collections":{}})).unwrap();
    let before=fs::read(file(&journal)).unwrap();assert!(Reader::load(journal.clone(),source.to_str().unwrap().into()).is_err());assert!(!journal.exists());assert_eq!(fs::read(file(&journal)).unwrap(),before);
    let mut safe=Reader::startup(journal.clone()).unwrap();assert_eq!(safe.current.edition,"ASV");assert!(!journal.exists());safe.forget("Workshop",false).unwrap();assert!(Reader::load(journal.clone(),source.to_str().unwrap().into()).is_err());
}

impl Reader {
    pub(super) fn controller_library_tab(&mut self,forward:bool){
        if !self.nav_locked() && self.destination()=="Library" {
            self.library.tab=controller::cycle_tab(&[0,3,1,2],self.library.tab,forward);
            self.library.import_notice=None;
        }
    }
}

// Public-source-only synthetic coverage. The fixture is made-up workshop text, not Scripture.
#[cfg(test)]
mod local_provenance_tests {
    use super::*;
    use sha2::{Digest,Sha256};
    fn pin(raw:&str)->String{format!("{:X}",Sha256::digest(raw.as_bytes()))}
    fn value(id:&str,sha:&str)->serde_json::Value{serde_json::json!({
        "schema":1,"edition_id":id,"catalog_sha256":sha,"publisher":"Fictional Publisher",
        "edition_title":"Fictional workshop edition","version":"1.0","snapshot_date":"2024-02-29",
        "source_url":"https://example.org/archive.tsv","citation_url":"https://example.org/notice?id=1",
        "declared_license":"Fictional source declaration","license_scope":"Private test fixture only"
    })}
    fn attached(r:&mut Reader,raw:&str,pin:&str)->io::Result<()>{
        r.library.attach_provenance(&r.journal,&r.catalog,raw,pin)
    }
    #[test]
    fn strict_manifest_bound_to_registered_catalog_optional_on_reopen(){
        let root=env::temp_dir().join(format!("bd-prov-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let journal=root.join("fixture.state");
        let _guard=bibledesk_native_reader::profile_lock::ProfileLock::acquire(&journal).unwrap();
        let source=root.join("workshop.tsv");fs::write(&source,include_str!("../../tests/workshop.tsv")).unwrap();
        let mut r=Reader::open(journal.clone()).unwrap();
        r.select(Reader::load_with(journal.clone(),source.to_str().unwrap().into(),false).unwrap()).unwrap();
        let id=r.current.edition.clone();let sha=r.catalog.imported_sha256().unwrap().to_string();
        let reading=fs::read(&journal).unwrap();let original=fs::read(file(&journal)).unwrap();
        assert!(!String::from_utf8_lossy(&original).contains("edition_provenance"));
        let mut notes=bibledesk_native_reader::study::StudyRepository::open(&journal).unwrap();
        notes.save(&r.current,bibledesk_native_reader::study::Entry{marked:true,note:"Fictional fixture note".into()}).unwrap();drop(notes);
        let note_path=bibledesk_native_reader::study::study_path(&journal);let note_bytes=fs::read(&note_path).unwrap();
        let raw=value(&id,&sha).to_string();let goodpin=pin(&raw);
        assert!(attached(&mut r,&raw,&"0".repeat(64)).is_err());
        for (key,bad) in [
            ("edition_id",serde_json::json!("wrong")),
            ("catalog_sha256",serde_json::json!("0".repeat(64))),
            ("schema",serde_json::json!(2)),
            ("redistribution_approved",serde_json::json!(true)),
            ("publisher",serde_json::json!("fake\nname")),
            ("publisher",serde_json::json!("name\u{202e}")),
            ("license_scope",serde_json::json!("x".repeat(1025))),
            ("snapshot_date",serde_json::json!("2026-02-29")),
            ("source_url",serde_json::json!("file:///private")),
            ("source_url",serde_json::json!("https://trusted.org@evil.org/a")),
            ("source_url",serde_json::json!("https://127.0.0.1/a")),
            ("source_url",serde_json::json!("https://example.org/%0A")),
            ("source_url",serde_json::json!("https://example.org\\evil")),
            ("source_url",serde_json::json!("https://example.org:443/a")),
            ("source_url",serde_json::json!("https://example.org/a\n")),
            ("citation_url",serde_json::json!("http://example.org")),
            ("source_archive_sha256",serde_json::json!("A".repeat(64))),
        ]{let mut m=value(&id,&sha);m[key]=bad;let invalid=m.to_string();assert!(attached(&mut r,&invalid,&pin(&invalid)).is_err(),"invalid field {key} accepted");}
        let duplicate=raw.replacen("{","{\"publisher\":\"second\",",1);
        assert!(attached(&mut r,&duplicate,&pin(&duplicate)).is_err());
        let oversized=format!("{}{}",raw," ".repeat(provenance::MAX_MANIFEST_BYTES));
        assert!(attached(&mut r,&oversized,&pin(&oversized)).is_err());
        assert_eq!(fs::read(file(&journal)).unwrap(),original);
        assert_eq!(fs::read(&journal).unwrap(),reading);assert_eq!(fs::read(&note_path).unwrap(),note_bytes);
        attached(&mut r,&raw,&goodpin).unwrap();
        let shown=r.translation_details().join("\n");
        assert!(shown.contains("Declared publisher: Fictional Publisher")&&shown.contains("exact loaded TSV bytes matched")&&shown.contains("not independently authenticated")&&shown.contains("Redistribution not authorized")&&shown.contains(&goodpin));
        assert_eq!(fs::read(&journal).unwrap(),reading);assert_eq!(fs::read(&note_path).unwrap(),note_bytes);
        drop(r);
        let reopened=Reader::startup(journal.clone()).unwrap();
        assert_eq!(reopened.current.edition,id);
        assert!(reopened.translation_details().join("\n").contains("Declared publisher: Fictional Publisher"));
        let valid_settings=Library::read(&journal).unwrap();
        let mut malformed=valid_settings.clone();
        malformed.edition_provenance=Some(serde_json::json!("malformed optional envelope"));
        write_settings(file(&journal),&malformed).unwrap();drop(reopened);
        let mut safe_shape=Reader::startup(journal.clone()).unwrap();
        assert_eq!(safe_shape.current.edition,id);
        assert!(safe_shape.translation_details().join("\n").contains("invalid shape"));
        assert!(attached(&mut safe_shape,&raw,&goodpin).is_err());
        assert!(String::from_utf8_lossy(&fs::read(file(&journal)).unwrap()).contains("malformed optional envelope"));
        drop(safe_shape);
        let mut corrupted=valid_settings;
        corrupted.edition_provenance.as_mut().unwrap().as_object_mut().unwrap().get_mut(&id).unwrap()["manifest_json"]=serde_json::json!("{}");
        write_settings(file(&journal),&corrupted).unwrap();
        let mut safe=Reader::startup(journal.clone()).unwrap();
        assert_eq!(safe.current.edition,id);
        assert!(safe.translation_details().join("\n").contains("Attached declaration ignored"));
        assert!(!safe.translation_details().join("\n").contains("Declared publisher:"));
        safe.library.detach_provenance(&journal,&safe.catalog).unwrap();
        assert_eq!(fs::read(file(&journal)).unwrap(),original);
        assert_eq!(fs::read(&journal).unwrap(),reading);assert_eq!(fs::read(&note_path).unwrap(),note_bytes);
        assert!(!safe.translation_details().join("\n").contains("Attached declaration"));
    }
}


#[test]
fn library_import_feedback_and_compact_layout_regression() {
    let root=env::temp_dir().join(format!("bd-library-layout-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&root).unwrap();
    let journal=root.join("fixture.state");
    let mut r=if bundled::available("ASV"){Reader::startup(journal.clone())}else{Reader::open(journal.clone())}.unwrap();
    let ctx=egui::Context::default();
    let render=|r:&mut Reader| {
        let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,800.))),..Default::default()},|ui|r.render(ui));
        fn walk(s:&egui::Shape,labels:&mut Vec<(String,egui::Pos2)>){match s{egui::Shape::Text(t)=>labels.push((t.galley.text().to_owned(),t.pos)),egui::Shape::Vec(v)=>for t in v{walk(t,labels);},_=>{}}}
        let mut labels=Vec::new();for s in &out.shapes{walk(&s.shape,&mut labels);}out.textures_delta.clear();labels
    };
    let click=test_clicks(ctx.clone(),std::cell::Cell::new(true));
    r.change_destination("Library");
    r.library.tab=3;r.library.import_path="a".into();r.error=Some("Existing reader warning".into());
    let before=r.current.clone();click(&mut r,"Import local translation");
    let labels=render(&mut r);
    assert!(labels.iter().any(|(x,_)|x.contains("Could not import")||x.contains("Choose a local")));
    assert_eq!(r.error.as_deref(),Some("Existing reader warning"),"Library import must not overwrite unrelated reader warning");
    assert_eq!(r.current,before);
    r.change_destination("Settings");
    let labels=render(&mut r);assert!(!labels.iter().any(|(x,_)|x.contains("Could not import")));
    let pos=|s:&str|labels.iter().find(|(x,_)|x==s).unwrap_or_else(||panic!("Missing {s}")).1;
    assert!(pos("Apply settings").y>pos("Reading settings").y+12.);
    assert!(pos("Original word size").y>pos("Note size").y+12.);
    assert!(pos("Script preview").y>pos("Editor preview").y+12.);
    r.change_destination("Library");r.library.tab=0;
    let labels=render(&mut r);let pos=|s:&str|labels.iter().find(|(x,_)|x==s).unwrap_or_else(||panic!("Missing {s}")).1;
    assert!(pos("American Standard Version").y>pos("ASV").y+5.);
    // Reopen Library; the failed prior import must not be resurrected.
    r.library.tab=3;let labels=render(&mut r);assert!(!labels.iter().any(|(x,_)|x.contains("Could not import")));
}


#[test]
#[cfg(windows)]
fn native_picker_selection_is_not_import_and_cancel_is_noop(){
    let root=env::temp_dir().join(format!("bd-picker-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&root).unwrap();let journal=root.join("fixture.state");
    let source=root.join("workshop.tsv");fs::write(&source,include_str!("../../tests/workshop.tsv")).unwrap();
    let mut r=if bundled::available("ASV"){Reader::startup(journal.clone())}else{Reader::open(journal.clone())}.unwrap();let before=r.current.clone();
    let state=fs::read(&journal).ok();let registration=fs::read(file(&journal)).ok();
    r.library.import_path="existing path".into();r.library.import_notice=Some("existing feedback".into());
    r.library.apply_browse(Ok(None));assert_eq!(r.library.import_path,"existing path");assert_eq!(r.library.import_notice.as_deref(),Some("existing feedback"));
    r.library.apply_browse(Ok(Some(r"\\server\share\unsafe.tsv".into())));assert_eq!(r.library.import_path,"existing path");assert!(r.library.import_notice.is_some());
    for bad in ["relative.tsv",r"C:\unsafe.tsv:stream",r"\\?\C:\unsafe.tsv",r"C:\CON.tsv","C:\\dir\\file.txt"]{assert!(file_picker::local_tsv_path(bad).is_err());}
    r.library.apply_browse(Ok(Some(source.to_str().unwrap().into())));
    assert_eq!(r.library.import_path,source.to_str().unwrap());assert!(r.library.import_notice.is_none());assert_eq!(r.current,before);
    assert_eq!(fs::read(&journal).ok(),state);assert_eq!(fs::read(file(&journal)).ok(),registration);
    r.import_library_translation();assert_eq!(r.current.edition,"Workshop");assert!(r.library.import_notice.is_none());
    assert_eq!(Reader::startup(journal.clone()).unwrap().current.edition,"Workshop");
}

#[cfg(all(test,feature="clean-distribution"))]
#[test]
fn clean_legacy_startup_is_quiet_and_keeps_each_original_id() {
    let temp = std::env::temp_dir().join(format!("bd-quiet-start-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&temp).unwrap();
    for id in ["ASV", "WEB"] {
        let journal = temp.join(format!("{id}.state"));
        let legacy = Passage::new("John", 3, 16, id).unwrap();
        remember(&journal, &legacy).unwrap();
        write_settings(file(&journal), &Settings { active: id.into(), ..Default::default() }).unwrap();
        let original = fs::read(&journal).unwrap();
        let settings = fs::read(file(&journal)).unwrap();
        for _ in 0..2 {
            let reader = Reader::startup(journal.clone()).unwrap();
            assert!(reader.error.is_none(), "Successful {id} startup must stay quiet");
            assert_eq!(reader.current.edition, bundled::STARTER_WEB);
            assert!(fs::read(&journal).unwrap().starts_with(&original));
            assert_eq!(fs::read(file(&journal)).unwrap(), settings);
            assert_eq!(bibledesk_native_reader::resume(&journal, |p| p.edition == id).unwrap(), Some(legacy.clone()));
        }
    }
}

#[cfg(all(test,feature="clean-distribution"))]
#[test]
fn clean_starter_startup_preserves_legacy_identity_and_refuses_unbound_dated(){
    let temp=std::env::temp_dir().join(format!("bd-clean-starter-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&temp).unwrap();let journal=temp.join("fresh.state");
    let legacy=Passage::new("John",3,16,"WEB").unwrap();remember(&journal,&legacy).unwrap();
    let before=fs::read(&journal).unwrap();let r=Reader::startup(journal.clone()).unwrap();
    assert_eq!(r.current.edition,bundled::STARTER_WEB);assert!(fs::read(&journal).unwrap().starts_with(&before));
    assert_eq!(bibledesk_native_reader::resume(&journal,|p|p.edition=="WEB").unwrap(),Some(legacy));
    drop(r);assert_eq!(Reader::startup(journal.clone()).unwrap().current.edition,bundled::STARTER_WEB);
    let other=temp.join("unbound.state");remember(&other,&Passage::new("John",3,16,bundled::STARTER_WEB).unwrap()).unwrap();
    let old=fs::read(&other).unwrap();assert!(Reader::startup(other.clone()).is_err());assert_eq!(fs::read(&other).unwrap(),old);
    let receipt=journal.with_extension("state.web-classic-20261225.identity");fs::write(&receipt,b"changed").unwrap();assert!(Reader::startup(journal.clone()).is_err());
}

#[cfg(all(test, feature = "clean-distribution"))]
#[test]
fn missing_registered_edition_still_requests_repair() {
    let dir = std::env::temp_dir().join(format!("bd-missing-import-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let journal = dir.join("test.state");
    let mut settings = Settings { active: "Workshop".into(), ..Settings::default() };
    settings.editions.insert("Workshop".into(), dir.join("missing.tsv").to_str().unwrap().into());
    write_settings(file(&journal), &settings).unwrap();
    let reader = Reader::startup(journal.clone()).unwrap();
    let problem = reader.error.expect("missing edition needs a repair action");
    assert!(problem.contains("Workshop unavailable") && problem.contains("Open Imports"));
    assert!(!journal.exists(), "unavailable import wrote a fallback position");
}
