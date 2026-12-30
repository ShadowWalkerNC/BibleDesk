//! Explicit, local-only opening of a dated publisher catalog. The parent's
//! profile is never used for book positions, drafts, notes or bookmarks here.
use super::{open_pack, plain, publisher, Catalog, Passage};
use bibledesk_native_reader::{
    profile_lock::ProfileLock, remember, resume, study::StudyRepository,
};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(crate) struct Reading {
    pub catalog: Catalog,
    pub journal: PathBuf,
    pub guard: ProfileLock,
}

// A dated child is reachable only via a verified sidecar and explicit selection.
// Never treat its journal as a new historical profile on direct app startup.
pub(crate) fn reserved(path: &Path) -> bool {
    path.parent().and_then(Path::file_name).is_some_and(|p| {
        p.to_string_lossy()
            .to_ascii_lowercase()
            .contains(".state.publisher-ebible-")
    })
}

fn directory(parent: &Path, edition: &publisher::Edition) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(parent)?;
    let parent_dir = absolute
        .parent()
        .ok_or_else(|| io::Error::other("Missing library directory"))?;
    let root = fs::canonicalize(parent_dir)?;
    #[cfg(windows)]
    if !matches!(root.components().next(), Some(std::path::Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(io::Error::other("Choose a local library"));
    }
    if reserved(&absolute) || absolute.extension() != Some("state".as_ref()) {
        return Err(io::Error::other("Open from the original library"));
    }
    let mut name = absolute.file_name().unwrap().to_owned();
    name.push(format!(".publisher-{}", edition.id));
    Ok(root.join(name))
}

pub(crate) fn open(
    folder: &Path,
    parent: &Path,
    at: &Passage,
    selected: &Passage,
) -> io::Result<Reading> {
    // Re-open and hash on every activation. A comparison may already be stale.
    let pack = open_pack(folder, &selected.edition, at)?;
    let edition = pack.edition();
    if selected.book != at.book
        || selected.chapter != at.chapter
        || pack.catalog().lookup(selected).is_none()
    {
        return Err(io::Error::other(
            "Select a readable slot in the displayed chapter",
        ));
    }
    let dir = directory(parent, edition)?;
    let receipt = serde_json::to_vec_pretty(&serde_json::json!({
        "format": 1, "edition": edition.id, "revision": publisher::REVISION,
        "canon": publisher::CANON, "sha256": edition.sha256,
        "archive_sha256": edition.archive_sha256, "vpl_sha256": edition.vpl_sha256,
        "source": edition.source
    }))?;
    let first = match fs::create_dir(&dir) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
        Err(e) => return Err(e),
    };
    plain(&dir, true)?;
    let journal = dir.join("reading.state");
    let manifest = dir.join("edition.json");
    if !first {
        // Never adopt an unowned, incomplete, linked or relabeled directory.
        plain(&manifest, false)?;
        if fs::metadata(&manifest)?.len() != receipt.len() as u64 || fs::read(&manifest)? != receipt
        {
            return Err(io::Error::other("Edition receipt changed. Files retained."));
        }
        plain(&journal, false)?;
        for item in fs::read_dir(&dir)? {
            let item = item?;
            plain(&item.path(), item.file_type()?.is_dir())?;
        }
    }
    let guard = ProfileLock::acquire(&journal)?;
    if first {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&manifest)?;
        file.write_all(&receipt)?;
        file.sync_all()?;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&journal)?;
        remember(&journal, selected)?;
    } else {
        let last = resume(&journal, |_| true)?;
        if last
            .as_ref()
            .and_then(|p| pack.catalog().lookup(p))
            .is_none()
        {
            return Err(io::Error::other(
                "No valid position for this edition. Files retained.",
            ));
        }
        if StudyRepository::open(&journal)?
            .entries()
            .iter()
            .any(|(p, _)| pack.catalog().lookup(p).is_none())
        {
            return Err(io::Error::other(
                "Study addresses do not match this edition. Files retained.",
            ));
        }
    }
    Ok(Reading {
        catalog: pack.into_catalog(),
        journal,
        guard,
    })
}
