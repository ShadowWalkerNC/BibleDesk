use bibledesk_native_reader::{remember, Passage};
use std::{fs, process::Command};

#[test]
fn catalog_across_processes() {
    let path = std::env::temp_dir().join(format!(
        "bibledesk-cli-{}-{}.state",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let run = |cmd: &str, args: &[&str], success: bool| {
        let output = Command::new(env!("CARGO_BIN_EXE_bibledesk-native-reader"))
            .arg(cmd)
            .arg(&path)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(if success { 0 } else { 1 }),
            "{output:?}"
        );
        let message = String::from_utf8(if success {
            output.stdout
        } else {
            output.stderr
        })
        .unwrap();
        println!("{cmd} {args:?} -> {message}");
        message
    };
    run("next", &[], false);
    run("open", &["Sample Book", "3", "7", "other"], false);
    assert!(!path.exists());
    let start = run("open", &["Sample Book", "3", "7", "demo"], true);
    assert_eq!(
        start,
        "Sample Book 3:7 (demo)\nA blue pencil rolled across the table.\n"
    );
    assert_eq!(run("resume", &[], true), start);
    assert!(run("previous", &[], true).contains("2:4"));
    run("previous", &[], false);
    assert_eq!(run("next", &[], true), start);
    assert!(run("next", &[], true).contains("3:8"));
    let last = run("next", &[], true);
    assert!(last.contains("4:1"));
    let before = fs::read(&path).unwrap();
    run("next", &[], false);
    assert!(run("open", &["Sample Book", "3", "9", "demo"], false).contains("unavailable"));
    assert_eq!(run("resume", &[], true), last);
    assert_eq!(before, fs::read(&path).unwrap());
    remember(&path, &Passage::new("Removed", 3, 7, "demo").unwrap()).unwrap();
    assert_eq!(run("resume", &[], true), last);
    fs::remove_file(path).unwrap();
}
