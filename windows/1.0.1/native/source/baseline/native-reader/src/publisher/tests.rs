use super::*;
use std::{fs, path::PathBuf};

fn bytes(index: usize) -> Vec<u8> {
    let dir = PathBuf::from(
        std::env::var_os("BIBLEDESK_TEST_PACK_DIR")
            .expect("supply the private review pack directory"),
    );
    fs::read(dir.join(["asv.json", "web.json"][index])).unwrap()
}

#[test]
#[ignore = "requires the two private publisher review inputs"]
fn wrong_or_corrupt_pack_cannot_select_another_revision() {
    let mut raw = bytes(0);
    for id in ["ASV", "WEB", "asv", "", EDITIONS[1].id] {
        assert!(Pack::open(id, &raw).is_err());
    }
    let end = raw.len() - 1;
    raw[end] ^= 1;
    assert!(Pack::open(EDITIONS[0].id, &raw).is_err());
    assert!(Pack::open(EDITIONS[0].id, &raw[..end]).is_err());
}

#[test]
fn aliases_and_demo_keep_their_own_identity() {
    for id in ["ASV", "WEB", "demo"] {
        assert!(registered(id).is_none());
        assert_eq!(Passage::new("John", 3, 16, id).unwrap().edition, id);
    }
    for e in &EDITIONS {
        let tsv = format!(
            "edition\tbook\tchapter\tverse\ttext\n{}\tJohn\t3\t16\tfixture\n",
            e.id
        );
        assert!(Catalog::parse(&tsv).is_err());
    }
    assert!(
        Catalog::parse("edition\tbook\tchapter\tverse\ttext\nLOCAL\tJohn\t3\t16\tfixture\n")
            .is_ok()
    );
}

#[test]
#[ignore = "requires the two private publisher review inputs"]
fn exact_editions_keep_every_slot_and_distinguish_unknown_ranges() {
    for (i, e) in EDITIONS.iter().enumerate() {
        let pack = Pack::open(e.id, &bytes(i)).unwrap();
        let read = |book, ch, first, last| pack.resolve(e.id, e.sha256, book, ch, first, last);
        assert_eq!(pack.edition().title, e.title);
        assert_eq!(pack.books.len(), 66);
        assert_eq!(
            pack.books.values().map(|(_, c)| c.len()).sum::<usize>(),
            1189
        );
        assert_eq!(pack.catalog().readings().len(), e.slots - e.blanks);
        let mut blanks = Vec::new();
        let mut total = 0;
        for (book, (_, counts)) in &pack.books {
            for (c, n) in counts.iter().enumerate() {
                let ch = (c + 1) as u16;
                for (v, slot) in read(book, ch, 1, *n).unwrap().into_iter().enumerate() {
                    total += 1;
                    match slot {
                        Some(row) => assert_eq!(row.address.edition, e.id),
                        None => blanks.push((book.as_str(), ch, (v + 1) as u16)),
                    }
                }
            }
        }
        blanks.sort_unstable();
        assert_eq!(total, e.slots);
        assert_eq!(blanks, EXPECTED[i]);
        let blank = [24, 25][i];
        let last = [27, 25][i];
        assert!(read("ROM", 16, blank, blank).unwrap()[0].is_none());
        let tail = read("ROM", 16, blank, last).unwrap();
        assert_eq!(tail.len(), (last - blank + 1) as usize);
        assert!(tail.iter().skip(1).all(Option::is_some));
        assert!(read("ROM", 16, last + 1, last + 1).is_err());
        for (book, ch, start, end) in [
            ("John", 3, 16, 16),
            ("JHN", 0, 1, 1),
            ("JHN", 3, 0, 1),
            ("JHN", 3, 5, 4),
            ("JHN", 22, 1, 1),
        ] {
            assert!(read(book, ch, start, end).is_err());
        }
    }
}

#[test]
#[ignore = "requires the two private publisher review inputs"]
fn reference_search_and_reopening_preserve_revision() {
    let a = Pack::open(EDITIONS[0].id, &bytes(0)).unwrap();
    let b = Pack::open(EDITIONS[1].id, &bytes(1)).unwrap();
    let e = a.edition();
    let john = |p: &Pack| {
        p.resolve(p.edition().id, p.edition().sha256, "JHN", 3, 16, 16)
            .unwrap()[0]
            .unwrap()
            .address
            .clone()
    };
    let saved = john(&a);
    assert_ne!(saved, john(&b));
    assert!(a.catalog().search("John 3:16").contains(&saved));
    assert!(b.catalog().lookup(&saved).is_none());
    assert!(a
        .catalog()
        .lookup(&Passage::new("John", 3, 16, "ASV").unwrap())
        .is_none());
    assert!(a
        .resolve(e.id, b.edition().sha256, "JHN", 3, 16, 16)
        .is_err());
    assert!(b.resolve(e.id, e.sha256, "JHN", 3, 16, 16).is_err());
    drop(a);
    let restored = Pack::open(e.id, &bytes(0)).unwrap();
    assert_eq!(saved, john(&restored));
}

const EXPECTED: [&[(&str, u16, u16)]; 2] = [
    &[
        ("ACT", 8, 37),
        ("ACT", 15, 34),
        ("ACT", 24, 7),
        ("ACT", 28, 29),
        ("JHN", 5, 4),
        ("LUK", 17, 36),
        ("LUK", 23, 17),
        ("MAT", 17, 21),
        ("MAT", 18, 11),
        ("MAT", 23, 14),
        ("MRK", 7, 16),
        ("MRK", 9, 44),
        ("MRK", 9, 46),
        ("MRK", 11, 26),
        ("MRK", 15, 28),
        ("ROM", 16, 24),
    ],
    &[
        ("ACT", 8, 37),
        ("ACT", 15, 34),
        ("ACT", 24, 7),
        ("LUK", 17, 36),
        ("ROM", 16, 25),
    ],
];

#[test]
#[ignore = "requires the two private publisher review inputs"]
fn journal_preserves_old_and_unavailable_editions() {
    use crate::{
        profile_lock::ProfileLock,
        remember, resume,
        study::{Entry, StudyRepository},
    };
    let dir = std::env::temp_dir().join(format!(
        "b1-study-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("reading.state");
    let old = Passage::new("John", 3, 16, "ASV").unwrap();
    let e = &EDITIONS[0];
    let new = Passage::new("John", 3, 16, e.id).unwrap();
    let legacy = Entry {
        marked: true,
        note: "QA original".into(),
    };
    let modern = Entry {
        marked: true,
        note: "QA separate".into(),
    };
    {
        let _lock = ProfileLock::acquire(&path).unwrap();
        let mut store = StudyRepository::open(&path).unwrap();
        store.save(&old, legacy.clone()).unwrap();
        remember(&path, &old).unwrap();
        assert_eq!(store.entry(&new), Entry::default());
        store.save(&new, modern.clone()).unwrap();
        remember(&path, &new).unwrap();
    }
    let before = fs::read(crate::study::study_path(&path)).unwrap();
    {
        let _lock = ProfileLock::acquire(&path).unwrap();
        let store = StudyRepository::open(&path).unwrap();
        assert_eq!(store.entries().len(), 2);
        assert_eq!(store.entry(&old), legacy);
        assert_eq!(store.entry(&new), modern);
        assert_eq!(resume(&path, |_| false).unwrap(), None);
        let restored = Pack::open(e.id, &bytes(0)).unwrap();
        assert_eq!(
            resume(&path, |p| restored.catalog().lookup(p).is_some()).unwrap(),
            Some(new)
        );
    }
    assert_eq!(fs::read(crate::study::study_path(&path)).unwrap(), before);
    // Retain synthetic journal for inspection in the isolated test temp directory.
}

#[test]
#[ignore = "requires the two private publisher review inputs"]
fn portable_anchor_round_trips_without_retargeting() {
    let web = Pack::open(EDITIONS[1].id, &bytes(1)).unwrap();
    let passage = Passage::new("Romans", 16, 24, web.edition().id).unwrap();
    let anchor = web.anchor(&passage, 25).unwrap();
    assert_eq!(anchor.book_id, "ROM");
    let raw = serde_json::to_vec(&anchor).unwrap();
    let saved: Anchor = serde_json::from_slice(&raw).unwrap();
    assert_eq!(saved, anchor);
    let slots = web.restore(&saved).unwrap();
    assert_eq!(slots[0].unwrap().address, passage);
    assert!(slots[1].is_none());
    let mut legacy = passage.clone();
    legacy.edition = "WEB".into();
    assert!(web.anchor(&legacy, 25).is_err());
    for field in ["edition_id", "versification", "canon", "book_id", "sha256"] {
        let mut value = serde_json::to_value(&saved).unwrap();
        value[field] = "other".into();
        let changed = serde_json::from_value(value).unwrap();
        assert!(web.restore(&changed).is_err());
    }
    assert!(web.anchor(&passage, 26).is_err());
}
