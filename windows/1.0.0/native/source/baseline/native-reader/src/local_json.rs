//! Internal bounded snapshots and replacement for profile stores.
//! Callers must hold a session-wide ProfileLock. The snapshot check is not
//! protection against external processes which ignore that lock.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
pub(crate) fn read_snapshot(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let f = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !f.metadata()?.is_file() {
        return Err(io::Error::other("Expected a regular local study file."));
    }
    let mut bytes = Vec::new();
    f.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("Local study file exceeds size limit."));
    }
    Ok(Some(bytes))
}
pub(crate) fn replace_snapshot(
    path: &Path,
    limit: u64,
    expected: Option<&[u8]>,
    bytes: &[u8],
) -> io::Result<()> {
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("Local study file exceeds size limit."));
    }
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Local study file requires a directory."))?;
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let temp = dir.join(format!(".local-study-{}-{unique}.tmp", std::process::id()));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if read_snapshot(path, limit)?.as_deref() != expected {
            return Err(io::Error::other(
                "Local study file changed on disk. Keep a copy of edits and reopen BibleDesk.",
            ));
        }
        fs::rename(&temp, path)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    Ok(())
}
