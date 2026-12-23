use super::*;
use std::{fs, process::Command, time::Duration};

#[test]
fn profile_contention() {
    const CHILD: &str = "BD_SYNTHETIC_LOCK_RUN";
    if let Ok(id) = env::var(CHILD) {
        let dir = env::temp_dir().join(format!("bd-lock-{}", id.parse::<u128>().unwrap()));
        let _session = Session::open(Some(dir.join("custom.state")), None).unwrap();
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
        drop(Session::open(Some(path.clone()), None).unwrap());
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
        drop(Session::open(Some(dir.join("other.state")), None).unwrap());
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
        drop(Session::open(Some(path.clone()), None).unwrap());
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
