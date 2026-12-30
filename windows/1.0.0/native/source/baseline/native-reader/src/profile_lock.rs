use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io,
    path::{Path, PathBuf},
};

pub struct ProfileLock {
    _file: File,
}

fn lock_path(journal: &Path) -> io::Result<PathBuf> {
    if journal.extension() != Some(std::ffi::OsStr::new("state")) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Profile must have a .state filename",
        ));
    }
    let name = journal
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Profile filename required"))?;
    let parent = journal
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let normalized = fs::canonicalize(parent)?.join(name);
    // Reject direct journal symlinks (sidecars use the exact journal stem).
    match fs::symlink_metadata(&normalized) {
        Ok(m) if !m.file_type().is_file() || m.file_type().is_symlink() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Profile must be a regular local file",
            ))
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    Ok(normalized.with_extension("state.profile.lock"))
}

impl ProfileLock {
    pub fn acquire(journal: &Path) -> io::Result<Self> {
        let path = lock_path(journal)?;
        match fs::symlink_metadata(&path) {
            Ok(m) if !m.file_type().is_file() || m.file_type().is_symlink() => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Profile lock must be a regular local file",
                ))
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Another BibleDesk window is using this profile. Close it first.",
            )),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }
}
