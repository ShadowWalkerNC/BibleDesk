use super::*;
use bibledesk_native_reader::evidence::{Evidence, LocalRegistration};
use std::path::Path;
#[derive(Default)]
pub(super) struct Browser {
    pub(super) path: String,
    pub(super) query: String,
    collection: Option<Evidence>,
    notice: String,
}
#[cfg(test)]
fn load(path: &str) -> Result<Evidence, String> {
    LocalRegistration::inspect(path).map(|(_, data)| data)
}
impl Browser {
    pub(super) fn restore(&mut self, lib: &library::Library) {
        self.collection = None;
        match lib.evidence_registration() {
            Ok(Some(reg)) => {
                self.path = reg.path.clone();
                match reg.reopen() {
                    Ok(data) => {
                        self.collection = Some(data);
                        self.notice = "Registered local evidence: exact file verified.".into();
                    }
                    Err(e) => {
                        self.notice = format!(
                            "Registered evidence unavailable. Restore or reattach the exact file. {e}"
                        )
                    }
                }
            }
            Ok(None) => {}
            Err(e) => self.notice = format!("Evidence unavailable: {e}"),
        }
    }
    pub(super) fn collection(&self) -> Option<&Evidence> {
        self.collection.as_ref()
    }
    pub(super) fn panel(
        &mut self,
        ui: &mut egui::Ui,
        catalog: &Catalog,
        current: &Passage,
        journal: &Path,
        library: &mut library::Library,
    ) -> Option<Passage> {
        ui.heading("Historical and scientific context");
        ui.small("Evidence records provide context, not proof of an event or doctrine. Verify the cited source and its uncertainty.");
        ui.add(
            egui::TextEdit::singleline(&mut self.path)
                .hint_text("Trusted local evidence JSON path")
                .desired_width(ui.available_width()),
        );
        match library.evidence_registration() {
            Ok(None) => {
                ui.small("Explicit import registers this exact file locally. It is not copied into the profile.");
                if ui.button("Load local evidence (register)").clicked() {
                    match LocalRegistration::inspect(&self.path).and_then(|(reg, data)| {
                        library
                            .set_evidence(journal, Some(reg))
                            .map_err(|e| e.to_string())?;
                        Ok(data)
                    }) {
                        Ok(data) => {
                            self.collection = Some(data);
                            self.notice =
                                "Local collection registered and SHA-256 verified.".into();
                        }
                        Err(e) => self.notice = format!("Collection unchanged. {e}"),
                    }
                }
            }
            Ok(Some(reg)) => {
                let reg = reg.clone();
                ui.small(format!(
                    "Registered source: {} | {} bytes | {} records",
                    reg.path, reg.bytes, reg.source_records
                ));
                ui.small(format!("SHA-256: {}", reg.sha256));
                ui.small(&reg.provenance);
                if ui.button("Reattach same collection").clicked() {
                    match reg.reattach(&self.path).and_then(|(reg, data)| {
                        library
                            .set_evidence(journal, Some(reg))
                            .map_err(|e| e.to_string())?;
                        Ok(data)
                    }) {
                        Ok(data) => {
                            self.collection = Some(data);
                            self.notice =
                                "Exact registered collection verified and attached.".into();
                        }
                        Err(e) => {
                            self.notice =
                                format!("Reattach refused. Existing registration retained. {e}")
                        }
                    }
                }
                if ui.button("Forget evidence registration").clicked() {
                    match library.set_evidence(journal, None) {
                        Ok(()) => {
                            self.collection = None;
                            self.query.clear();
                            self.notice =
                                "Registration removed. The original file was not changed.".into();
                        }
                        Err(e) => self.notice = format!("Registration unchanged. {e}"),
                    }
                }
            }
            Err(e) => {
                ui.small(format!("Evidence changes disabled: {e}"));
            }
        }
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        let Some(data) = &self.collection else {
            return None;
        };
        ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("Search evidence; blank = current verse")
                .char_limit(128)
                .desired_width(ui.available_width()),
        );
        let records = if self.query.trim().is_empty() {
            data.by_passage(catalog, current)
        } else {
            data.search(catalog, &self.query)
        };
        if records.is_empty() {
            ui.label("No matching evidence with an available passage in this edition.");
        }
        let mut jump = None;
        for r in records {
            ui.separator();
            ui.strong(format!("{} ({:?})", r.source.title, r.kind));
            ui.small(format!(
                "{} | {} | {:?}",
                r.source.publisher, r.source.date, r.source.role
            ));
            ui.small(format!(
                "Source rights: {} | {:?}",
                r.source.license.as_deref().unwrap_or("Not specified"),
                r.source.redistribution
            ));
            ui.label(&r.source.url);
            ui.strong("Observation");
            ui.label(&r.observation);
            ui.strong("Interpretation");
            ui.label(&r.interpretation);
            ui.strong("Uncertainty");
            ui.label(&r.uncertainty);
            for l in &r.links {
                ui.small(format!("{} | {:?}: {}", l.osis, l.relation, l.basis));
            }
            for p in Evidence::available_anchors(catalog, r) {
                if ui
                    .button(format!("Open {} {}:{}", p.book, p.chapter, p.verse))
                    .clicked()
                {
                    jump = Some(p);
                }
            }
        }
        jump
    }
}
#[test]
#[ignore = "explicit trusted local QA data required"]
fn curated_local_jericho_fixture() {
    // This optional test uses the explicitly supplied private QA asset;
    // no source record ships as part of the application.
    let Some(path) = std::env::var_os("BD_EVIDENCE_LOCAL") else {
        panic!("Set BD_EVIDENCE_LOCAL to the vetted local fixture");
    };
    let pack = load(&path.to_string_lossy()).unwrap();
    for edition in ["ASV", "WEB"] {
        let cat = super::edition(edition).unwrap();
        let p = Passage::new("Joshua", 6, 1, edition).unwrap();
        assert_eq!(pack.by_passage(&cat, &p).len(), 2);
        assert_eq!(pack.search(&cat, "spring").len(), 1);
    }
    let dir = std::env::temp_dir().join(format!(
        "bd-evidence-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let mut r = Reader::load(dir.join("fixture.state"), "ASV".into()).unwrap();
    r.navigate(Passage::new("Joshua", 6, 1, "ASV").unwrap());
    r.workspace.desk = true;
    let click = test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    click(&mut r, "Evidence context");
    r.workspace.evidence.path = path.to_string_lossy().into();
    click(&mut r, "Load local evidence");
    assert!(r.workspace.evidence.collection.is_some());
    assert_eq!(
        r.workspace
            .evidence
            .collection
            .as_ref()
            .unwrap()
            .by_passage(&r.catalog, &r.current)
            .len(),
        2
    );
    eprintln!(
        "Actual local curated records loaded and linked to exact Joshua 6:1 in ASV/WEB; no network or private data."
    );
}

#[test]
#[ignore = "explicit owner-authorized private scholarly context fixture required"]
fn private_context_two_anchor_ui_acceptance() {
    use egui::{Event, PointerButton, RawInput};
    let path = std::env::var("BD_EVIDENCE_CONTEXT").expect("Set exact private context fixture");
    let dir = std::env::temp_dir().join(format!(
        "bd-context-accept-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let journal = dir.join("fixture.state");
    let ctx = egui::Context::default();
    let frame = |r: &mut Reader, events: Vec<Event>| {
        ctx.run_ui(
            RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 2600.),
                )),
                ..Default::default()
            },
            |ui| r.render(ui),
        )
    };
    let no_external = |output: &egui::FullOutput| {
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::OpenUrl(_))),
            "Unexpected URL-open command"
        );
    };
    let click = |r: &mut Reader, label: &str| {
        let initial = frame(r, vec![]);
        no_external(&initial);
        initial.drop_without_applying_deltas();
        let output = frame(r, vec![]);
        no_external(&output);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with(label) => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Visible control unavailable: {label}"));
        output.drop_without_applying_deltas();
        for pressed in [true, false] {
            let output = frame(
                r,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
            no_external(&output);
            output.drop_without_applying_deltas();
        }
    };
    let assert_labels = |r: &mut Reader, labels: &[&str]| {
        let out = frame(r, vec![]);
        no_external(&out);
        out.drop_without_applying_deltas();
        let out = frame(r, vec![]);
        no_external(&out);
        let rendered = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        for label in labels {
            assert!(rendered.contains(label), "Missing rendered marker: {label}");
        }
        out.drop_without_applying_deltas();
    };
    let mut r = Reader::load(journal.clone(), "ASV".into()).unwrap();
    let historical = Passage::new("Joshua", 6, 1, "ASV").unwrap();
    r.navigate(historical.clone());
    r.workspace.desk = true;
    click(&mut r, "Evidence context");
    r.workspace.evidence.path = path;
    click(&mut r, "Load local evidence");
    assert_eq!(
        r.workspace
            .evidence
            .collection()
            .unwrap()
            .by_passage(&r.catalog, &historical)
            .len(),
        2
    );
    assert_labels(
        &mut r,
        &[
            "Evidence records provide context, not proof",
            "Ancient Jericho / Tell es-Sultan",
            "UNESCO World Heritage Committee",
            "https://whc.unesco.org/en/decisions/8417/",
            "CitationOnly",
            "CC-BY-3.0",
            "Uncertainty",
        ],
    );
    r.workspace.evidence.query = "radiocarbon".into();
    assert_labels(
        &mut r,
        &[
            "Dating ancient manuscripts using radiocarbon",
            "ScientificMeasurement",
            "CC-BY-4.0",
            "AttributionRequired",
            "Uncertainty",
            "https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0323185",
        ],
    );
    click(&mut r, "Open Daniel 8:1");
    let measurement = Passage::new("Daniel", 8, 1, "ASV").unwrap();
    assert_eq!(r.current, measurement);
    r.workspace.evidence.query.clear();
    assert_labels(
        &mut r,
        &[
            "Dating ancient manuscripts using radiocarbon",
            "ScientificMeasurement",
            "Uncertainty",
        ],
    );
    click(&mut r, "Back one passage");
    assert_eq!(r.current, historical);
    assert_labels(&mut r, &["Ancient Jericho / Tell es-Sultan", "Uncertainty"]);
    assert!(!journal.with_extension("state.documents.json").exists());
    assert!(!journal.with_extension("state.prayers.json").exists());
    eprintln!(
        "Private evidence UI acceptance: historical Joshua 6:1 and scientific Daniel 8:1 rendered from the exact imported fixture; cited URLs, rights, uncertainty and no-proof notice observed; anchor search navigation/back worked; no OpenUrl command and no document/prayer store created."
    );
}

impl Reader {
    pub(crate) fn restore_evidence(&mut self) {
        self.workspace.evidence.restore(&self.library);
    }
}

#[test]
#[ignore = "explicit owner-authorized private scholarly context fixture required"]
fn persisted_private_context_registration_and_backup() {
    use std::fs;
    let original = std::env::var("BD_EVIDENCE_CONTEXT").expect("Set exact private context fixture");
    let root = std::env::temp_dir().join(format!(
        "bd-evidence-reg-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let profile = root.join("profile");
    fs::create_dir(&profile).unwrap();
    let source = root.join("fixture.json");
    let moved = root.join("reattached.json");
    fs::copy(&original, &source).unwrap();
    fs::copy(&original, &moved).unwrap();
    let file_bytes = fs::read(&source).unwrap();
    let journal = profile.join("fixture.state");
    let registry = profile.join("fixture.state.library.json");
    fs::write(
        &registry,
        br#"{"active":"ASV","editions":{},"collections":{}}"#,
    )
    .unwrap();
    let click = test_clicks(egui::Context::default(), std::cell::Cell::new(true));
    let mut session = Session::open(Some(journal.clone()), Some("ASV".into())).unwrap();
    assert!(
        session
            .reader
            .library
            .evidence_registration()
            .unwrap()
            .is_none()
    );
    session
        .reader
        .navigate(Passage::new("Joshua", 6, 1, "ASV").unwrap());
    session.reader.workspace.desk = true;
    click(&mut session.reader, "Evidence context");
    session.reader.workspace.evidence.path = source.to_string_lossy().into();
    click(&mut session.reader, "Load local evidence");
    let reg = session
        .reader
        .library
        .evidence_registration()
        .unwrap()
        .unwrap()
        .clone();
    assert_eq!(
        reg.sha256,
        "402D5627CA2F849E187CE7C84EC8FEAA5989613F78DB3BAFD38B99371F4FFF64"
    );
    assert_eq!(reg.bytes, file_bytes.len() as u64);
    assert_eq!(reg.source_records, 9);
    assert_eq!(reg.path, source.to_string_lossy());
    assert_eq!(
        session
            .reader
            .workspace
            .evidence
            .collection()
            .unwrap()
            .by_passage(&session.reader.catalog, &session.reader.current)
            .len(),
        2
    );
    let saved = fs::read(&registry).unwrap();
    assert!(std::str::from_utf8(&saved).unwrap().contains(&reg.sha256));
    assert!(
        !std::str::from_utf8(&saved)
            .unwrap()
            .contains("Ancient Jericho / Tell es-Sultan")
    );
    assert_eq!(fs::read(&source).unwrap(), file_bytes);
    drop(session);

    let session = Session::open(Some(journal.clone()), Some("ASV".into())).unwrap();
    assert!(session.reader.workspace.evidence.collection().is_some());
    assert_eq!(
        session
            .reader
            .library
            .evidence_registration()
            .unwrap()
            .unwrap(),
        &reg
    );
    assert_eq!(fs::read(&registry).unwrap(), saved);
    drop(session);
    // Modify only the disposable copy, preserving parse validity and length.
    let changed = String::from_utf8(file_bytes.clone())
        .unwrap()
        .replace("Jericho", "jericho")
        .into_bytes();
    assert_ne!(changed, file_bytes);
    assert_eq!(changed.len(), file_bytes.len());
    fs::write(&source, &changed).unwrap();
    let mut session = Session::open(Some(journal.clone()), Some("ASV".into())).unwrap();
    assert!(session.reader.workspace.evidence.collection().is_none());
    assert!(session.reader.workspace.evidence.notice.contains("changed"));
    session.reader.workspace.desk = true;
    click(&mut session.reader, "Evidence context");
    click(&mut session.reader, "Reattach same collection");
    assert!(session.reader.workspace.evidence.notice.contains("refused"));
    assert_eq!(fs::read(&registry).unwrap(), saved);
    drop(session);
    // Move just the disposable changed file away, creating the missing-file case.
    fs::rename(&source, root.join("changed.fixture.json")).unwrap();
    let mut session = Session::open(Some(journal.clone()), Some("ASV".into())).unwrap();
    assert!(session.reader.workspace.evidence.collection().is_none());
    assert!(
        session
            .reader
            .workspace
            .evidence
            .notice
            .contains("unavailable")
    );
    assert_eq!(fs::read(&registry).unwrap(), saved);
    session.reader.workspace.desk = true;
    click(&mut session.reader, "Evidence context");
    session.reader.workspace.evidence.path = moved.to_string_lossy().into();
    click(&mut session.reader, "Reattach same collection");
    let reattached = session
        .reader
        .library
        .evidence_registration()
        .unwrap()
        .unwrap()
        .clone();
    assert_eq!(reattached.sha256, reg.sha256);
    assert_eq!(reattached.path, moved.to_string_lossy());
    assert!(session.reader.workspace.evidence.collection().is_some());
    let saved2 = fs::read(&registry).unwrap();
    let backup = session.backup().unwrap();
    backup::verify(&backup, &journal).unwrap();
    assert_eq!(
        fs::read(backup.join("fixture.state.library.json")).unwrap(),
        saved2
    );
    assert!(!backup.join("reattached.json").exists() && !backup.join("fixture.json").exists());
    assert_eq!(fs::read(&moved).unwrap(), file_bytes);
    drop(session);
    let restored = root.join("recovered").join("fixture.state");
    backup::recover(&backup, &restored).unwrap();
    let mut recovered = Session::open(Some(restored.clone()), Some("ASV".into())).unwrap();
    assert_eq!(
        recovered
            .reader
            .library
            .evidence_registration()
            .unwrap()
            .unwrap(),
        &reattached
    );
    assert!(recovered.reader.workspace.evidence.collection().is_some());
    recovered.reader.workspace.desk = true;
    click(&mut recovered.reader, "Evidence context");
    click(&mut recovered.reader, "Forget evidence registration");
    assert!(
        recovered
            .reader
            .library
            .evidence_registration()
            .unwrap()
            .is_none()
    );
    assert!(recovered.reader.workspace.evidence.collection().is_none());
    assert_eq!(fs::read(&moved).unwrap(), file_bytes);
    drop(recovered);

    // Invalid stored metadata blocks library changes without rewriting it.
    let bad = String::from_utf8(saved2)
        .unwrap()
        .replace(&reg.sha256, "not-a-sha256")
        .into_bytes();
    fs::write(&registry, &bad).unwrap();
    let mut session = Session::open(Some(journal.clone()), Some("ASV".into())).unwrap();
    assert!(session.reader.library.evidence_registration().is_err());
    assert!(session.reader.workspace.evidence.collection().is_none());
    assert!(session.reader.library.set_evidence(&journal, None).is_err());
    assert_eq!(fs::read(&registry).unwrap(), bad);
    eprintln!(
        "Actual private evidence registration: old schema accepted, exact SHA/size/9 records saved as metadata only, identical reopen, changed same-length and missing refused, exact moved file reattached, known-member backup/recovery and forget without source deletion, malformed metadata unchanged."
    );
}
