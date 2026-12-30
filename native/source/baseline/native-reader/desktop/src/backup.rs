use super::*;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path},
};

const FILES: &[(&str, &str)] = &[
    ("reader", ""),
    ("notes and bookmarks", ".study"),
    ("note draft", ".draft.json"),
    ("highlights", ".highlights.json"),
    ("colors and tags", ".annotations.json"),
    ("documents", ".documents.json"),
    ("prayer", ".prayers.json"),
    ("preferences", ".preferences.json"),
    ("reading mode", ".view.json"),
    ("John 1-3", ".john-1-3.v1.json"),
    ("library registrations", ".library.json"),
    ("module registrations", ".modules.json"),
];
const MAX: u64 = 32 * 1024 * 1024;

fn plain(p: &Path) -> io::Result<fs::Metadata> {
    let m = fs::symlink_metadata(p)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("Reparse points are unsupported"));
        }
    }
    if m.is_symlink() {
        return Err(io::Error::other("Linked paths are unsupported"));
    }
    Ok(m)
}

#[cfg(windows)]
fn single_link(f: &File) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    // FILE_STANDARD_INFO, FileStandardInfo = 1. Stable std lacks Windows link counts.
    #[repr(C)]
    #[derive(Default)]
    struct Info {
        allocation: i64,
        end: i64,
        links: u32,
        pending: u8,
        directory: u8,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            handle: *mut std::ffi::c_void,
            class: i32,
            data: *mut Info,
            size: u32,
        ) -> i32;
    }
    let mut info = Info::default();
    // SAFETY: the file stays open and Windows receives a writable, correctly sized structure.
    if unsafe {
        GetFileInformationByHandleEx(
            f.as_raw_handle(),
            1,
            &mut info,
            std::mem::size_of::<Info>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(info.links == 1)
}
#[cfg(unix)]
fn single_link(f: &File) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(f.metadata()?.nlink() == 1)
}

fn read(p: &Path) -> io::Result<Option<Vec<u8>>> {
    let m = match plain(p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if !m.is_file() || m.len() > MAX {
        return Err(io::Error::other(
            "Expected a regular profile file up to 32 MiB",
        ));
    }
    let f = File::open(p)?;
    if !single_link(&f)? {
        return Err(io::Error::other("Multiple file links are unsupported"));
    }
    let mut data = Vec::new();
    f.take(MAX + 1).read_to_end(&mut data)?;
    if data.len() as u64 != m.len() {
        return Err(io::Error::other("File changed during backup"));
    }
    Ok(Some(data))
}
fn save(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut out = File::create_new(path)?;
    out.write_all(data)?;
    out.sync_all()?;
    drop(out);
    if read(path)?.as_deref() != Some(data) {
        return Err(io::Error::other("Backup verification failed"));
    }
    Ok(())
}

impl Session {
    pub(super) fn backup(&self) -> io::Result<PathBuf> {
        let journal = &self.reader.journal;
        if journal
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(io::Error::other("Use a direct local profile path"));
        }
        let absolute = std::path::absolute(journal)?;
        #[cfg(windows)]
        if !matches!(absolute.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        {
            return Err(io::Error::other("Use a local drive path"));
        }
        let root = absolute
            .parent()
            .ok_or_else(|| io::Error::other("Missing profile folder"))?;
        for dir in root.ancestors() {
            if !plain(dir)?.is_dir() {
                return Err(io::Error::other("Invalid profile directory"));
            }
        }
        let name = absolute
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.contains(':') && s.ends_with(".state"))
            .ok_or_else(|| io::Error::other("Expected a local Unicode .state filename"))?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let dest = root.join(format!("BibleDesk-backup-{stamp}"));
        self.publish(root, name, &dest)?;
        Ok(dest)
    }
    fn publish(&self, root: &Path, name: &str, dest: &Path) -> io::Result<()> {
        if dest.parent() != Some(root) || fs::symlink_metadata(dest).is_ok() {
            return Err(io::Error::other("Need a new local destination"));
        }
        let profile = identity(&self.reader.journal)?;
        let (manifest, payload) = snapshot(root, name, &profile)?;
        let stage = dest.with_extension("partial");
        fs::create_dir(&stage)?;
        for (file, data) in &payload {
            save(&stage.join(file), data)?;
        }
        save(&stage.join("manifest.json"), &manifest)?;
        save(
            &stage.join("manifest.crc32"),
            checksum(&manifest).as_bytes(),
        )?;
        drop(payload);
        check_set(&stage, name, &profile)?;
        if fs::symlink_metadata(dest).is_ok() {
            return Err(io::Error::other("Destination already exists"));
        }
        fs::rename(stage, dest)
    }
}

#[test]
fn backup_custom() {
    let dir = env::temp_dir().join(format!("bd-backup-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let j = dir.join("test.name.state");
    let s = Session::open(Some(j.clone()), Some(String::new())).unwrap();
    assert_eq!(
        Session::open(Some(j), None).err().unwrap().kind(),
        io::ErrorKind::WouldBlock
    );
    fs::write(dir.join("other.state.study"), "excluded").unwrap();
    for (_, suffix) in &FILES[1..FILES.len() - 1] {
        fs::write(dir.join(format!("test.name.state{suffix}")), b"synthetic").unwrap();
    }
    let d = s.backup().unwrap();
    let m: serde_json::Value =
        serde_json::from_slice(&fs::read(d.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(m["files"][11]["present"], false);
    assert_eq!(m["files"][1]["present"], true);
    assert_eq!(
        fs::read(d.join("test.name.state.study")).unwrap(),
        b"synthetic"
    );
    assert!(!d.join("other.state.study").exists());
    assert!(s.publish(&dir, "test.name.state", &d).is_err());
    let bad = dir.join("test.name.state.modules.json");

    File::create_new(&bad).unwrap().set_len(MAX + 1).unwrap();
    assert!(s.backup().is_err());
    drop(s);
    fs::remove_dir_all(dir).unwrap();
}

fn checksum(bytes: &[u8]) -> String {
    format!("{:08x}", crc32fast::hash(bytes))
}
fn identity(journal: &Path) -> io::Result<String> {
    let p = fs::canonicalize(journal)?;
    Ok(checksum(p.as_os_str().as_encoded_bytes()))
}
type Payload = Vec<(String, Vec<u8>)>;
fn snapshot(root: &Path, name: &str, profile: &str) -> io::Result<(Vec<u8>, Payload)> {
    let mut entries = Vec::new();
    let mut payload = Vec::new();
    let mut total = 0;
    for &(kind, suffix) in FILES {
        let filename = format!("{name}{suffix}");
        let bytes = read(&root.join(&filename))?;
        if suffix.is_empty() && bytes.is_none() {
            return Err(io::Error::other("Missing journal"));
        }
        entries.push(serde_json::json!({"kind":kind,"name":filename,"present":bytes.is_some(),"bytes":bytes.as_ref().map(Vec::len),"crc32":bytes.as_deref().map(checksum)}));
        if let Some(data) = bytes {
            total += data.len();
            if total > 96 * 1024 * 1024 {
                return Err(io::Error::other("Profile exceeds 96 MiB"));
            }
            payload.push((filename, data));
        }
    }
    // Retain byte-identical v2 backups when no guided progress exists. A new
    // v3 backup includes the new private member only when present.
    let guide=format!("{name}.guided-practice.v1.json");
    let mut version=if let Some(data)=read(&root.join(&guide))?{
        if data.len()>4096||total+data.len()>96*1024*1024{return Err(io::Error::other("Guided progress backup exceeds bounds"));}
        entries.push(serde_json::json!({"kind":"guided practice","name":guide,"present":true,"bytes":data.len(),"crc32":checksum(&data)}));
        total+=data.len();payload.push((guide,data));3
    }else{2};
    // Optional exact starter identity. Keep byte-identical older v2/v3 manifests
    // if absent; only a valid dated WEB marker creates v4.
    let marker=format!("{name}.web-classic-20261225.identity");
    if let Some(data)=read(&root.join(&marker))?{
        if data.as_slice()!=library::CLEAN_STARTER_IDENTITY||total+data.len()>96*1024*1024{return Err(io::Error::other("Dated starter identity invalid; backup held."));}
        entries.push(serde_json::json!({"kind":"dated WEB Classic identity","name":marker,"present":true,"bytes":data.len(),"crc32":checksum(&data)}));
        payload.push((marker,data));version=4;
    }
    let manifest = serde_json::to_vec_pretty(
        &serde_json::json!({"version":version,"profile_crc32":profile,"journal":name,"files":entries}),
    )?;

    Ok((manifest, payload))
}

// Never derive filesystem paths from untrusted manifest fields. Recompute the
// exact v2 or v3 representation, including absent legacy entries, using the active name.
fn check_set(dir: &Path, name: &str, profile: &str) -> io::Result<Payload> {
    let mut expected = std::collections::HashSet::from([
        std::ffi::OsString::from("manifest.json"),
        "manifest.crc32".into(),
    ]);
    let (manifest, payload) = snapshot(dir, name, profile)?;
    for (file, _) in &payload {
        expected.insert(file.as_str().into());
    }
    for item in fs::read_dir(dir)? {
        if !expected.remove(&item?.file_name()) {
            return Err(io::Error::other("Unexpected backup file or directory"));
        }
    }
    if !expected.is_empty() {
        return Err(io::Error::other("Missing backup files or checksum"));
    }
    if read(&dir.join("manifest.json"))?.as_ref() != Some(&manifest)
        || read(&dir.join("manifest.crc32"))?.as_deref() != Some(checksum(&manifest).as_bytes())
    {
        return Err(io::Error::other(
            "Backup contents or profile differ from the manifest",
        ));
    }
    Ok(payload)
}
fn source_directory(dir: &Path) -> io::Result<()> {
    if !dir.is_absolute()
        || dir.components().any(|c| matches!(c, Component::ParentDir))
        || !dir
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("BibleDesk-backup-"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(io::Error::other(
            "Choose a complete BibleDesk-backup-<timestamp> folder by absolute path",
        ));
    }
    #[cfg(windows)]
    if !matches!(dir.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
    {
        return Err(io::Error::other("Use a local drive"));
    }
    for parent in dir.ancestors() {
        if !plain(parent)?.is_dir() {
            return Err(io::Error::other("Invalid backup directory"));
        }
    }
    Ok(())
}
pub(super) fn verify(dir: &Path, journal: &Path) -> io::Result<()> {
    source_directory(dir)?;
    let name = journal
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|n| !n.contains(':') && n.ends_with(".state"))
        .ok_or_else(|| io::Error::other("Invalid journal name"))?;
    check_set(dir, name, &identity(journal)?).map(drop)
}
#[test]
fn backup_integrity() {
    let root = env::temp_dir().join(format!("integrity-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let j = root.join("lesson.a.state");
    let session = Session::open(Some(j.clone()), Some(String::new())).unwrap();
    let note = "lesson.a.state.study";
    fs::write(root.join(note), "abc").unwrap();
    let d = session.backup().unwrap();
    drop(session);
    fs::write(root.join(note), "later edits").unwrap();
    verify(&d, &j).unwrap();
    assert_eq!(checksum(b"123456789"), "cbf43926");
    assert!(verify(&d, &root.join("other.state")).is_err());
    let other = root.join("other");
    fs::create_dir(&other).unwrap();
    let same = other.join("lesson.a.state");
    fs::copy(&j, &same).unwrap();
    assert!(verify(&d, &same).is_err());
    let file = d.join(note);
    for b in ["xyz", "abcd"] {
        fs::write(&file, b).unwrap();
        assert!(verify(&d, &j).is_err());
    }
    fs::remove_file(&file).unwrap();
    assert!(verify(&d, &j).is_err());
    fs::write(&file, "abc").unwrap();
    let extra = d.join("extra");
    fs::write(&extra, "").unwrap();
    assert!(verify(&d, &j).is_err());
    fs::remove_file(extra).unwrap();
    let path = d.join("manifest.json");
    let orig = fs::read(&path).unwrap();
    let mut m: serde_json::Value = serde_json::from_slice(&orig).unwrap();
    for (key, value) in [
        ("bytes", serde_json::json!(99)),
        ("name", serde_json::json!("other.state")),
        ("present", serde_json::json!(false)),
    ] {
        let mut bad = m.clone();
        bad["files"][1][key] = value;
        fs::write(&path, serde_json::to_vec_pretty(&bad).unwrap()).unwrap();
        assert!(verify(&d, &j).is_err());
    }
    m["files"][2] = m["files"][1].clone();
    fs::write(&path, serde_json::to_vec_pretty(&m).unwrap()).unwrap();
    assert!(verify(&d, &j).is_err());
    fs::write(&path, orig).unwrap();
    verify(&d, &j).unwrap();
    let partial = d.with_extension("partial");
    fs::rename(&d, &partial).unwrap();
    assert!(verify(&partial, &j).is_err());
    fs::rename(&partial, &d).unwrap();
    fs::write(d.join("manifest.crc32"), "invalid").unwrap();
    assert!(verify(&d, &j).is_err());
}

// Only the profile fingerprint comes from the manifest. All names are derived
// from the explicitly supplied destination and the fixed FILES table.
pub(super) fn recover(source: &Path, journal: &Path) -> io::Result<()> {
    source_directory(source)?;
    let invalid = || io::Error::other("Enter a new local folder and the original .state filename");
    if !journal.is_absolute()
        || journal
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(invalid());
    }
    #[cfg(windows)]
    if !matches!(journal.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
    {
        return Err(invalid());
    }
    let dest = journal.parent().ok_or_else(invalid)?;
    let parent = dest.parent().ok_or_else(invalid)?;
    let name = journal
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(invalid)?;
    let folder = dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(invalid)?;
    if !name.ends_with(".state")
        || name.len() <= 6
        || folder.to_ascii_lowercase().ends_with(".partial")
    {
        return Err(invalid());
    }
    for part in [folder, name] {
        let first = part.split('.').next().unwrap().trim().to_ascii_uppercase();
        if first.is_empty()
            || part.ends_with([' ', '.'])
            || part
                .chars()
                .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
            || matches!(
                first.as_str(),
                "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
            )
            || first.starts_with("COM") && first.chars().count() == 4
            || first.starts_with("LPT") && first.chars().count() == 4
        {
            return Err(invalid());
        }
    }
    for d in parent.ancestors() {
        if !plain(d)?.is_dir() || fs::canonicalize(d)? == fs::canonicalize(source)? {
            return Err(invalid());
        }
    }
    let vacant = || match fs::symlink_metadata(dest) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(io::Error::other(
            "Destination exists or is inaccessible. Choose a new folder.",
        )),
    };
    vacant()?;
    let path = source.join("manifest.json");
    if plain(&path)?.len() > 65536 {
        return Err(io::Error::other("Oversized manifest"));
    }
    let raw = read(&path)?.ok_or_else(|| io::Error::other("Missing manifest"))?;
    let manifest: serde_json::Value = serde_json::from_slice(&raw)?;
    let id = manifest["profile_crc32"]
        .as_str()
        .filter(|v| v.len() == 8 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| io::Error::other("Invalid profile checksum"))?;
    if manifest["journal"].as_str() != Some(name) {
        return Err(io::Error::other(
            "Journal filename must match the backup exactly",
        ));
    }
    let payload = check_set(source, name, id)?;
    let stage = parent.join(format!(
        "BibleDesk-recovery-{}.partial",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos()
    ));
    fs::create_dir(&stage)?;
    for (file, data) in &payload {
        save(&stage.join(file), data)?;
    }
    if fs::read_dir(&stage)?.count() != payload.len() {
        return Err(io::Error::other("Unexpected staging contents"));
    }
    vacant()?;
    fs::rename(stage, dest)
}

#[test]
fn recover_absent_profile() {
    let root = env::temp_dir().join(format!("recover-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let old = root.join("original");
    fs::create_dir(&old).unwrap();
    let j = old.join("class.a.state");
    let mut s = Session::open(Some(j.clone()), Some("ASV".into())).unwrap();
    let verse = Passage::new("John", 2, 1, "ASV").unwrap();
    s.reader.navigate(verse.clone());
    s.reader.preferences.active.night = true;
    library::write_settings(
        j.with_extension("state.preferences.json"),
        &s.reader.preferences.active,
    )
    .unwrap();
    fs::write(
        j.with_extension("state.study"),
        "study1\tASV\tJohn\t2\t1\t1\tFictional lesson\n",
    )
    .unwrap();
    library::write_settings(j.with_extension("state.documents.json"),&serde_json::json!({"version":1,"items":[{"id":1,"kind":0,"title":"Test lesson","sections":["A","B","C"],"scripture":[]}]})).unwrap();
    library::write_settings(j.with_extension("state.prayers.json"),&serde_json::json!({"version":1,"requests":[{"name":"Sample","category":0,"region":"","details":"Fixture","answered":false,"citation":null,"history":[]}]})).unwrap();
    let expected = snapshot(&old, "class.a.state", "").unwrap().1;
    assert_eq!(expected.len(), 5);
    let backup = s.backup().unwrap();
    drop(s);
    let src = root.join(backup.file_name().unwrap());
    fs::rename(backup, &src).unwrap();
    for (file, _) in &expected {
        fs::remove_file(old.join(file)).unwrap();
    }
    assert!(!j.exists());
    let dest = root.join("new");
    let target = dest.join("class.a.state");
    assert!(recover(&src, &dest.join("wrong.state")).is_err());
    let note = src.join("class.a.state.study");
    let data = fs::read(&note).unwrap();
    fs::write(&note, vec![65; data.len()]).unwrap();
    assert!(recover(&src, &target).is_err());
    fs::remove_file(&note).unwrap();
    assert!(recover(&src, &target).is_err());
    fs::write(&note, data).unwrap();
    let extra = src.join("extra");
    fs::write(&extra, "extra").unwrap();
    assert!(recover(&src, &target).is_err());
    fs::remove_file(extra).unwrap();
    assert!(!dest.exists());
    recover(&src, &target).unwrap();
    assert!(recover(&src, &target).is_err());
    assert_eq!(snapshot(&dest, "class.a.state", "").unwrap().1, expected);
    let restored = Session::open(Some(target), Some("ASV".into())).unwrap();
    assert_eq!(restored.reader.current, verse);
    assert_eq!(restored.reader.study.margin(&verse), "Fictional lesson");
    assert!(restored.reader.preferences.active.night);
}

// Requires a filesystem and execution environment that permits creating a
// synthetic hardlink. Keep separate from ordinary backup acceptance so a
// sandbox denial during setup does not mask unrelated backup checks.
#[test]
fn backup_hardlink_fixture() {
    let dir=env::temp_dir().join(format!("bd-hardlink-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let j=dir.join("linked.state");
    let s=Session::open(Some(j),Some(String::new())).unwrap();
    let other=dir.join("fixture.txt");
    fs::write(&other,b"fictional").unwrap();
    let link=dir.join("linked.state.modules.json");
    fs::hard_link(&other,&link).expect("Test environment must permit a synthetic hardlink; no application assertion was reached if this fails");
    assert!(s.backup().is_err());
}


#[test]
fn guided_backup_preserves_v2_and_verifies_new_v3_member() {
    let root=env::temp_dir().join(format!("bd-guided-backup-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&root).unwrap();let j=root.join("fixture.state");
    let session=Session::open(Some(j.clone()),Some("ASV".into())).unwrap();
    let notes=j.with_extension("state.study");let chapters=j.with_extension("state.john-1-3.v1.json");
    fs::write(&notes,b"study1\tASV\tGenesis\t1\t1\t1\tFictional lesson\n").unwrap();fs::write(&chapters,b"[true,false,false]").unwrap();
    let note_bytes=fs::read(&notes).unwrap();let chapter_bytes=fs::read(&chapters).unwrap();
    let old=session.backup().unwrap();let old_manifest:serde_json::Value=serde_json::from_slice(&fs::read(old.join("manifest.json")).unwrap()).unwrap();assert_eq!(old_manifest["version"],2);
    use bibledesk_native_reader::reading_plan::{GuidedProgressRepository,GuidedStep};
    let mut progress=GuidedProgressRepository::open(&j).unwrap();progress.set("ASV","read-and-source",GuidedStep::Reflect,None).unwrap();
    let fresh=session.backup().unwrap();verify(&old,&j).unwrap();verify(&fresh,&j).unwrap();
    let member="fixture.state.guided-practice.v1.json";let manifest:serde_json::Value=serde_json::from_slice(&fs::read(fresh.join("manifest.json")).unwrap()).unwrap();assert_eq!(manifest["version"],3);
    assert_eq!(fs::read(fresh.join(member)).unwrap(),fs::read(root.join(member)).unwrap());
    let old_dest=root.join("old-profile").join("fixture.state");recover(&old,&old_dest).unwrap();
    assert!(!old_dest.with_extension("state.guided-practice.v1.json").exists());
    let dest=root.join("new-profile").join("fixture.state");recover(&fresh,&dest).unwrap();
    for restored in [&old_dest,&dest]{assert_eq!(fs::read(restored.with_extension("state.study")).unwrap(),note_bytes);assert_eq!(fs::read(restored.with_extension("state.john-1-3.v1.json")).unwrap(),chapter_bytes);}
    assert_eq!(fs::read(&notes).unwrap(),note_bytes);assert_eq!(fs::read(&chapters).unwrap(),chapter_bytes);
    assert_eq!(GuidedProgressRepository::open(&dest).unwrap().step("ASV","read-and-source").unwrap(),Some(GuidedStep::Reflect));
    fs::write(fresh.join(member),b"tampered").unwrap();assert!(verify(&fresh,&j).is_err());
}


#[cfg(all(test,feature="clean-distribution"))]
#[test]
fn clean_backup_roundtrip_preserves_exact_dated_identity_and_legacy(){
    let root=env::temp_dir().join(format!("bd-clean-backup-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&root).unwrap();
    let legacy=root.join("legacy.state");remember(&legacy,&Passage::new("John",3,16,"WEB").unwrap()).unwrap();
    let (old_manifest,_)=snapshot(&root,"legacy.state","01234567").unwrap();let old:serde_json::Value=serde_json::from_slice(&old_manifest).unwrap();assert_eq!(old["version"],2);
    let j=root.join("clean.state");let session=Session::open(Some(j.clone()),None).unwrap();
    let marker=j.with_extension("state.web-classic-20261225.identity");assert_eq!(fs::read(&marker).unwrap().as_slice(),library::CLEAN_STARTER_IDENTITY);
    let notes=j.with_extension("state.study");
    let note=format!("study1\t{}\tGenesis\t1\t1\t1\tSynthetic clean backup note\n",bundled::STARTER_WEB);
    fs::write(&notes,note.as_bytes()).unwrap();
    let backup=session.backup().unwrap();verify(&backup,&j).unwrap();
    let manifest:serde_json::Value=serde_json::from_slice(&fs::read(backup.join("manifest.json")).unwrap()).unwrap();assert_eq!(manifest["version"],4);
    let dest=root.join("restored").join("clean.state");recover(&backup,&dest).unwrap();
    assert_eq!(fs::read(dest.with_extension("state.web-classic-20261225.identity")).unwrap().as_slice(),library::CLEAN_STARTER_IDENTITY);
    assert_eq!(fs::read(dest.with_extension("state.study")).unwrap(),note.as_bytes());
    let reopened=Reader::startup(dest).unwrap();assert_eq!(reopened.current.edition,bundled::STARTER_WEB);
    assert_eq!(fs::read(&notes).unwrap(),note.as_bytes());assert_eq!(fs::read(&marker).unwrap().as_slice(),library::CLEAN_STARTER_IDENTITY);
    fs::write(backup.join("clean.state.web-classic-20261225.identity"),b"changed").unwrap();assert!(verify(&backup,&j).is_err());
}
