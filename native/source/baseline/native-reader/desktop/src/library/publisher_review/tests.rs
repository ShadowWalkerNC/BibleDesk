use super::*;
use bibledesk_native_reader::{
    profile_lock::ProfileLock,
    remember, resume,
    study::{study_path, Entry, StudyRepository},
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::PathBuf};

fn folder() -> PathBuf {
    PathBuf::from(
        std::env::var_os("BIBLEDESK_TEST_PACK_DIR").expect("explicit publisher test inputs"),
    )
}
fn old(key: &str) -> String {
    let root =
        std::env::var_os("BIBLEDESK_HISTORICAL_DIR").expect("explicit historical test inputs");
    fs::read_to_string(PathBuf::from(root).join(format!("{key}.json"))).unwrap()
}
fn case(key: &str) -> &'static publisher::Edition {
    publisher::registered(&format!("ebible-eng-{key}-66-20261225-v1")).unwrap()
}
fn test_journal() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "Edition QA {} {}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    root.join("reading.state")
}

#[test]
#[ignore = "explicit publisher and historical packs only"]
fn every_comparison_slot_matches_the_independent_signed_vpl_digest() {
    for (key, expected, differences) in [
        (
            "asv",
            "33c1bf4651541a7ef73371b1865fba57e73aa106706d6150cafd9ac391ae0060",
            3702,
        ),
        (
            "web",
            "a2c306cfbf0327dd02181c9965b6b5e2c8a809c292c06c2eb0aa0fff6967ec8b",
            13124,
        ),
    ] {
        let ed = case(key);
        let historical = old(key);
        let catalog = bundled::verified_catalog(ed.historical_id, &historical).unwrap();
        let meta = bundled::provenance(ed.historical_id).unwrap();
        let pack = Pack::read_verified(
            ed.id,
            fs::File::open(folder().join(format!("{key}.json"))).unwrap(),
        )
        .unwrap();
        let data: serde_json::Value = serde_json::from_str(&historical).unwrap();
        let mut rows = BTreeMap::new();
        let (mut chapters, mut blanks, mut changes) = (0, 0, 0);
        for book in data["books"].as_array().unwrap() {
            let name = book["book_name"].as_str().unwrap();
            let code = book["book_id"].as_str().unwrap();
            for chapter in book["chapters"].as_array().unwrap() {
                chapters += 1;
                let ch = chapter["chapter"].as_u64().unwrap() as u16;
                let mut at = Passage::new(name, ch, 1, ed.historical_id).unwrap();
                let result = pack.compare_chapter(&at, &meta.sha256).unwrap();
                assert_eq!(result.len(), chapter["verses"].as_array().unwrap().len());
                for (i, slot) in result.into_iter().enumerate() {
                    at.verse = (i + 1) as u16;
                    let prior = catalog.lookup(&at).map(|r| r.text.as_str());
                    if prior != slot {
                        changes += 1;
                    }
                    if slot.is_none() {
                        blanks += 1;
                    }
                    assert!(rows
                        .insert((code, ch, at.verse), slot.unwrap_or(""))
                        .is_none());
                }
            }
        }
        assert_eq!(
            (chapters, rows.len(), blanks, changes),
            (1189, ed.slots, ed.blanks, differences)
        );
        let mut hash = Sha256::new();
        for ((code, c, v), text) in rows {
            hash.update(format!("{code}\t{c}\t{v}\t{text}\n"));
        }
        assert_eq!(format!("{:x}", hash.finalize()), expected);
    }
}

#[test]
#[ignore = "explicit publisher pack only"]
fn exact_ids_and_content_reject_aliases_swaps_and_drift() {
    let ed = case("asv");
    let raw = fs::read(folder().join("asv.json")).unwrap();
    let at = Passage::new("John", 3, 16, "ASV").unwrap();
    for name in [
        "ASV",
        "asv",
        "eng-asv",
        "WEB",
        "WEB Classic",
        "",
        ed.title,
        "ebible-eng-asv-66-20261225-v1 ",
        "EBIBLE-ENG-ASV-66-20261225-V1",
        "ebible-eng-asv-66-20261225-v2",
        "../asv.json",
        "ebible-eng-asv-66-20261225-v１",
    ] {
        assert!(load(&folder(), name, &at).is_err());
    }
    assert!(load(&folder(), case("web").id, &at).is_err());
    assert!(Pack::read_verified(case("web").id, &raw[..]).is_err());
    let pack = Pack::read_verified(ed.id, &raw[..]).unwrap();
    assert!(pack.compare_chapter(&at, ed.sha256).is_err());
    for (name, c, v, id) in [
        ("john", 3, 16, "ASV"),
        ("John", 99, 99, "ASV"),
        ("John", 3, 999, "ASV"),
        ("John", 3, 16, "asv"),
        ("John", 3, 16, "WEB"),
        ("John", 3, 16, ed.id),
    ] {
        assert!(pack
            .compare_chapter(&Passage::new(name, c, v, id).unwrap(), ed.historical_sha256)
            .is_err());
    }
    let mut bytes = raw;
    let end = bytes.len();
    assert!(Pack::read_verified(ed.id, &bytes[..end - 1]).is_err());
    bytes.push(0);
    assert!(Pack::read_verified(ed.id, &bytes[..]).is_err());
    bytes.pop();
    bytes[end / 2] ^= 1;
    assert!(Pack::read_verified(ed.id, &bytes[..]).is_err());
}

#[test]
#[ignore = "explicit publisher and historical packs only"]
fn reading_and_annotation_files_survive_preview_removal_and_restore() {
    let journal = test_journal();
    let _lock = ProfileLock::acquire(&journal).unwrap();
    let mut repo = StudyRepository::open(&journal).unwrap();
    for key in ["asv", "web"] {
        let ed = case(key);
        let at = Passage::new("John", 3, 16, ed.historical_id).unwrap();
        let dated = Passage::new("John", 3, 16, ed.id).unwrap();
        let note = Entry {
            note: format!("Fictional {key} historical"),
            marked: true,
        };
        let independent = Entry {
            note: format!("Fictional {key} dated"),
            marked: false,
        };
        repo.save(&at, note.clone()).unwrap();
        remember(&journal, &at).unwrap();
        let original = fs::read(study_path(&journal)).unwrap();
        let old_pos = fs::read(&journal).unwrap();
        let snapshot = load(&folder(), ed.id, &at).unwrap();
        assert!(snapshot.slots[15].is_some());
        assert!(repo.entry(&dated) == Entry::default());
        assert!(fs::read(study_path(&journal)).unwrap() == original);
        assert!(fs::read(&journal).unwrap() == old_pos);

        // Only the test seeds a future independent dated entry. The panel cannot save.
        repo.save(&dated, independent.clone()).unwrap();
        let new_pos = Passage::new("John", 3, 17, ed.id).unwrap();
        remember(&journal, &new_pos).unwrap();
        let pair = (
            fs::read(&journal).unwrap(),
            fs::read(study_path(&journal)).unwrap(),
        );
        assert!(pair.0.starts_with(&old_pos) && pair.1.starts_with(&original));
        let missing = journal.parent().unwrap().join("missing");
        assert!(load(&missing, ed.id, &at).is_err());
        let old_catalog = bundled::verified_catalog(ed.historical_id, &old(key)).unwrap();
        assert_eq!(old_catalog.resume(&journal).unwrap().unwrap().address, at);
        assert_eq!(resume(&journal, |_| true).unwrap(), Some(new_pos.clone()));
        let restored = Pack::read_verified(
            ed.id,
            fs::File::open(folder().join(format!("{key}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(
            restored
                .catalog()
                .resume(&journal)
                .unwrap()
                .unwrap()
                .address,
            new_pos
        );
        let selected = load(&folder(), ed.id, &at).unwrap();
        assert!(selected.slots == snapshot.slots);
        let reopened = StudyRepository::open(&journal).unwrap();
        assert!(reopened.entry(&at) == note && reopened.entry(&dated) == independent);
        assert!(
            pair == (
                fs::read(&journal).unwrap(),
                fs::read(study_path(&journal)).unwrap()
            )
        );
    }
    assert_eq!(StudyRepository::open(&journal).unwrap().entries().len(), 4);
}

#[test]
#[ignore = "explicit publisher and historical packs only"]
fn egui_compare_blank_reject_stale_and_do_not_open_on_draw() {
    exercise_preview(false);
}

#[cfg(feature = "publisher-reading")]
#[test]
#[ignore = "explicit publisher and historical packs only"]
fn publisher_reading_egui_explicit_click_and_blank_guard() {
    exercise_preview(true);
}

fn exercise_preview(_reading: bool) {
    use egui::{Event, PointerButton};
    use std::cell::{Cell, RefCell};
    let current = Passage::new("Romans", 16, 24, "WEB").unwrap();
    let catalog = bundled::verified_catalog("WEB", &old("web")).unwrap();
    let state = RefCell::new(Preview::default());
    let opens = Cell::new(0);
    let missing = Cell::new(false);
    let ctx = egui::Context::default();
    let frame = |at: &Passage, events| {
        let output = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1024., 750.),
                )),
                ..Default::default()
            },
            |ui| {
                state.borrow_mut().panel(ui, &catalog, at, |id| {
                    opens.set(opens.get() + 1);
                    let root = if missing.get() {
                        folder().join("unavailable")
                    } else {
                        folder()
                    };
                    load(&root, id, at)
                });
            },
        );
        let texts = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        output.drop_without_applying_deltas();
        texts
    };
    let click = |label: &str| {
        let pos = frame(&current, vec![])
            .into_iter()
            .find(|(s, _)| s.starts_with(label))
            .expect("control")
            .1;
        for pressed in [true, false] {
            frame(
                &current,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    };
    frame(&current, vec![]);
    assert_eq!(opens.get(), 0);
    click("Compare Romans");
    assert_eq!(opens.get(), 1);
    assert_eq!(state.borrow().comparison.as_ref().unwrap().selected, 23);
    #[cfg(feature = "publisher-reading")]
    if _reading {
        assert!(state.borrow().requested.is_none());
        click("Next slot");
        click("Read separately");
        assert!(state.borrow().requested.is_none());
        click("Previous slot");
        click("Read separately");
        let target = state.borrow_mut().requested.take().unwrap();
        assert_eq!(
            target,
            Passage::new("Romans", 16, 24, case("web").id).unwrap()
        );
        return;
    }
    click("Next slot");
    assert!(frame(&current, vec![])
        .iter()
        .any(|(s, _)| s == "Blank slot in this publisher edition."));
    click("Next slot");
    assert_eq!(state.borrow().comparison.as_ref().unwrap().selected, 24);
    click("Previous slot");
    let other = Passage::new("Romans", 16, 23, "WEB").unwrap();
    frame(&other, vec![]);
    assert!(state.borrow().comparison.is_none());
    click("Compare Romans");
    assert!(state.borrow().comparison.is_some());
    missing.set(true);
    click("Compare Romans");
    assert!(state.borrow().comparison.is_none() && state.borrow().error.is_some());
    assert_eq!(opens.get(), 3);
    frame(&other, vec![]);
    assert!(state.borrow().error.is_none());
}

#[cfg(feature = "publisher-reading")]
#[test]
#[ignore = "use explicit verified pack and synthetic journal only"]
fn publisher_reading_separates_notes_bookmarks_positions_and_locks() {
    let parent = test_journal();
    let _owner = ProfileLock::acquire(&parent).unwrap();
    let historical = Passage::new("John", 3, 16, "WEB").unwrap();
    let prior = Entry {
        marked: true,
        note: "Fictional historical note".into(),
    };
    remember(&parent, &historical).unwrap();
    StudyRepository::open(&parent)
        .unwrap()
        .save(&historical, prior.clone())
        .unwrap();
    let before = (
        fs::read(&parent).unwrap(),
        fs::read(study_path(&parent)).unwrap(),
    );
    let mut journals = Vec::new();
    for (key, verse) in [("asv", 17), ("web", 18)] {
        let ed = case(key);
        let at = Passage::new("John", 3, 16, ed.historical_id).unwrap();
        let selected = Passage::new("John", 3, 16, ed.id).unwrap();
        let later = Passage::new("John", 3, verse, ed.id).unwrap();
        let note = Entry {
            marked: true,
            note: format!("Fictional {key} note"),
        };
        let session = reading::open(&folder(), &parent, &at, &selected).unwrap();
        assert!(reading::reserved(&session.journal) && !reading::reserved(&parent));
        let receipt = session.journal.with_file_name("edition.json");
        let proof: serde_json::Value = serde_json::from_slice(&fs::read(receipt).unwrap()).unwrap();
        assert_eq!(proof["edition"], ed.id);
        assert_eq!(proof["sha256"], ed.sha256);
        assert!(!session.catalog.lookup(&selected).unwrap().text.is_empty());
        assert!(session.catalog.lookup(&at).is_none());
        assert_eq!(
            session
                .catalog
                .resume(&session.journal)
                .unwrap()
                .unwrap()
                .address,
            selected
        );
        let mut repo = StudyRepository::open(&session.journal).unwrap();
        assert!(repo.entries().is_empty());
        repo.save(&selected, note.clone()).unwrap();
        remember(&session.journal, &later).unwrap();
        assert_eq!(
            reading::open(&folder(), &parent, &at, &selected)
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        journals.push(session.journal.clone());
        drop(session);
        let reopened = reading::open(&folder(), &parent, &at, &selected).unwrap();
        assert_eq!(
            reopened
                .catalog
                .resume(&reopened.journal)
                .unwrap()
                .unwrap()
                .address,
            later
        );
        let mut saved = StudyRepository::open(&reopened.journal).unwrap();
        assert!(saved.entry(&selected) == note && saved.entries().len() == 1);
        if key == "web" {
            saved
                .save(
                    &selected,
                    Entry {
                        marked: false,
                        note: note.note.clone(),
                    },
                )
                .unwrap();
            let again = StudyRepository::open(&reopened.journal)
                .unwrap()
                .entry(&selected);
            assert!(!again.marked && again.note == note.note);
        }
    }
    assert_ne!(journals[0], journals[1]);
    let asv = Passage::new("John", 3, 16, case("asv").id).unwrap();
    assert!(
        StudyRepository::open(&journals[0])
            .unwrap()
            .entry(&asv)
            .marked
    );
    assert_eq!(
        (
            fs::read(&parent).unwrap(),
            fs::read(study_path(&parent)).unwrap()
        ),
        before
    );
    assert!(StudyRepository::open(&parent).unwrap().entry(&historical) == prior);
}

#[cfg(feature = "publisher-reading")]
#[test]
#[ignore = "use explicit verified pack and synthetic journal only"]
fn publisher_reading_rechecks_sidecar_and_refuses_blank_or_forged_target() {
    let parent = test_journal();
    let root = parent.parent().unwrap();
    let at = Passage::new("Acts", 8, 36, "WEB").unwrap();
    let selected = Passage::new("Acts", 8, 36, case("web").id).unwrap();
    assert!(load(&folder(), case("web").id, &at).is_ok());
    for target in [
        Passage::new("Acts", 8, 37, case("web").id).unwrap(),
        Passage::new("Acts", 8, 36, case("asv").id).unwrap(),
        Passage::new("Acts", 8, 36, "WEB").unwrap(),
        Passage::new("Acts", 9, 1, case("web").id).unwrap(),
    ] {
        assert!(reading::open(&folder(), &parent, &at, &target).is_err());
    }
    assert!(reading::open(root, &parent, &at, &selected).is_err());
    let changed = root.join("web.json");
    fs::write(&changed, b"fictional changed pack").unwrap();
    assert!(reading::open(root, &parent, &at, &selected).is_err());
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[cfg(feature = "publisher-reading")]
#[test]
#[ignore = "use explicit verified pack and synthetic journal only"]
fn publisher_reading_refuses_damaged_receipt_and_mixed_state() {
    let at = Passage::new("John", 3, 16, "ASV").unwrap();
    let selected = Passage::new("John", 3, 16, case("asv").id).unwrap();
    for fault in ["receipt", "position", "note"] {
        let parent = test_journal();
        let journal = reading::open(&folder(), &parent, &at, &selected)
            .unwrap()
            .journal;
        let receipt = journal.with_file_name("edition.json");
        match fault {
            "receipt" => fs::write(&receipt, b"{}").unwrap(),
            "position" => remember(&journal, &at).unwrap(),
            _ => StudyRepository::open(&journal)
                .unwrap()
                .save(
                    &at,
                    Entry {
                        marked: true,
                        note: "Other namespace".into(),
                    },
                )
                .unwrap(),
        }
        let snapshot = || {
            (
                fs::read(&receipt).unwrap(),
                fs::read(&journal).unwrap(),
                fs::read(study_path(&journal)).ok(),
            )
        };
        let before = snapshot();
        assert!(reading::open(&folder(), &parent, &at, &selected).is_err());
        assert_eq!(snapshot(), before);
        assert!(!parent.exists());
    }
}
