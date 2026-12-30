use super::*;
use std::{fs, process::Command, time::Duration};

#[test]
fn profile_contention() {
    const CHILD: &str = "BD_SYNTHETIC_LOCK_RUN";
    if let Ok(id) = env::var(CHILD) {
        let dir = env::temp_dir().join(format!("bd-lock-{}", id.parse::<u128>().unwrap()));
        let _session = Session::open(Some(dir.join("custom.state")), Some(String::new())).unwrap();
        fs::write(dir.join("ready"), b"ready").unwrap();
        for _ in 0..600 {
            if dir.join("stop").exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("parent timed out");
    }
    for forced in [false, true] {
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("bd-lock-{id}"));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("nested")).unwrap();
        let path = dir.join("custom.state");
        let side = dir.join("custom.state.study");
        drop(Session::open(Some(path.clone()), Some(String::new())).unwrap());
        fs::write(&side, b"").unwrap();
        let before = fs::read(&path).unwrap();
        let mut child = Command::new(env::current_exe().unwrap())
            .args(["--exact", "session_test::profile_contention"])
            .env(CHILD, id.to_string())
            .spawn()
            .unwrap();
        for _ in 0..300 {
            if dir.join("ready").exists() {
                break;
            }
            assert!(child.try_wait().unwrap().is_none());
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(dir.join("ready").exists());
        let alias = dir.join("nested/../custom.state");
        let err = Session::open(Some(alias.clone()), None).err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::WouldBlock);
        assert!(err.to_string().contains("Close it first"));
        assert!(Session::open(Some(dir.join("custom.txt")), None).is_err());
        drop(Session::open(Some(dir.join("other.state")), Some(String::new())).unwrap());
        let cli = env::var_os("BD_TEST_CLI");
        if let Some(exe) = &cli {
            for op in ["open", "next", "previous", "resume"] {
                let mut cmd = Command::new(exe);
                cmd.arg(op).arg("nested/../custom.state").current_dir(&dir);
                if op == "open" {
                    cmd.args(["Sample Book", "3", "7", "demo"]);
                }
                let out = cmd.output().unwrap();
                assert!(
                    !out.status.success()
                        && String::from_utf8_lossy(&out.stderr).contains("Close it first")
                );
            }
        }
        assert_eq!(before, fs::read(&path).unwrap());
        assert_eq!(fs::read(&side).unwrap(), b"");
        if forced {
            child.kill().unwrap();
        } else {
            fs::write(dir.join("stop"), b"stop").unwrap();
        }
        assert_eq!(child.wait().unwrap().success(), !forced);
        drop(Session::open(Some(path.clone()), Some(String::new())).unwrap());
        assert_eq!(before, fs::read(&path).unwrap());
        if let Some(exe) = &cli {
            assert!(Command::new(exe)
                .arg("next")
                .arg(&path)
                .output()
                .unwrap()
                .status
                .success());
        }
        println!(
            "forced={forced} CLI={} contention and recovery passed",
            cli.is_some()
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
// Issue 53. These tests must run with the exact beta.27 ASV and WEB inputs.
// Never open the machine's default journal in the test process.
mod launch_paths {
    use super::*;
    use bibledesk_native_reader::study::{study_path, Entry, StudyRepository};
    use std::path::Path;

    fn with_profile(name: &str, test: impl FnOnce(&Path)) {
        let dir = env::temp_dir().join(format!(
            "BibleDesk QA \u{03a9} {name} {} {}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        test(&dir.join("reading.state"));
        fs::remove_dir_all(dir).unwrap();
    }

    fn open(path: &Path, source: Option<&str>) -> Session {
        Session::open(Some(path.to_owned()), source.map(str::to_owned)).unwrap()
    }

    #[test]
    #[ignore = "requires the pinned beta.27 ASV and WEB inputs"]
    fn journal_only_opens_scripture_and_resumes_the_same_verse() {
        with_profile("fresh", |path| {
            let mut first = open(path, None);
            assert_eq!(first.reader.current.edition, "ASV");
            assert!(!first
                .reader
                .catalog
                .lookup(&first.reader.current)
                .unwrap()
                .text
                .is_empty());
            let target = Passage::new("John", 3, 16, "ASV").unwrap();
            first.reader.navigate(target.clone());
            assert_eq!(first.reader.current, target);
            drop(first);
            let before = fs::read(path).unwrap();
            for mode in [None, Some("--resume-profile")] {
                assert_eq!(open(path, mode).reader.current, target);
                assert_eq!(fs::read(path).unwrap(), before);
            }
        });
    }

    #[test]
    #[ignore = "requires the pinned beta.27 ASV and WEB inputs"]
    fn explicit_demo_and_previous_notes_remain_recoverable() {
        with_profile("demo", |path| {
            let demo = open(path, Some(""));
            let old = demo.reader.current.clone();
            assert_eq!(old.edition, "demo");
            let entry = Entry {
                marked: true,
                note: "QA bookmark only".into(),
            };
            StudyRepository::open(path)
                .unwrap()
                .save(&old, entry.clone())
                .unwrap();
            let journal = fs::read(path).unwrap();
            let notes = fs::read(study_path(path)).unwrap();
            drop(demo);
            let normal = open(path, None);
            assert_eq!(normal.reader.current.edition, "ASV");
            assert!(fs::read(path).unwrap().starts_with(&journal));
            assert_eq!(fs::read(study_path(path)).unwrap(), notes);
            assert_eq!(StudyRepository::open(path).unwrap().entry(&old), entry);
            drop(normal);
            assert_eq!(open(path, Some("")).reader.current, old);
        });
    }

    #[test]
    #[ignore = "requires the pinned beta.27 ASV and WEB inputs"]
    fn preference_and_explicit_edition_keep_their_precedence() {
        with_profile("preference", |path| {
            let mut web = open(path, Some("WEB"));
            let target = Passage::new("John", 3, 16, "WEB").unwrap();
            web.reader.navigate(target.clone());
            web.reader.preferences.active.edition = "WEB".into();
            web.reader.preferences.persist_active(path).unwrap();
            drop(web);
            assert_eq!(open(path, Some("ASV")).reader.current.edition, "ASV");
            for mode in [None, Some("--resume-profile")] {
                assert_eq!(open(path, mode).reader.current, target);
            }
        });
    }

    #[test]
    #[ignore = "requires the pinned beta.27 ASV and WEB inputs"]
    fn registered_import_reopens_and_missing_source_preserves_state() {
        with_profile("import", |path| {
            let input = path.with_extension("tsv");
            let fixture = include_str!("../../tests/workshop.tsv");
            fs::write(&input, fixture).unwrap();
            let mut s = open(path, None);
            let imported =
                Reader::load_with(path.to_owned(), input.to_str().unwrap().into(), false).unwrap();
            s.reader.select(imported).unwrap();
            let target = Passage::new("Notebook", 1, 3, "Workshop").unwrap();
            s.reader.navigate(target.clone());
            drop(s);
            assert_eq!(open(path, None).reader.current, target);
            let before = fs::read(path).unwrap();
            let reg = path.with_extension("state.library.json");
            let registered = fs::read(&reg).unwrap();
            fs::remove_file(&input).unwrap();
            for mode in [None, Some("--resume-profile")] {
                let unavailable = open(path, mode);
                assert!(unavailable
                    .reader
                    .error
                    .as_deref()
                    .unwrap()
                    .contains("unavailable"));
                assert_eq!(fs::read(path).unwrap(), before);
                assert_eq!(fs::read(&reg).unwrap(), registered);
            }
            fs::write(&input, fixture).unwrap();
            assert_eq!(open(path, Some("--resume-profile")).reader.current, target);
        });
    }
}
