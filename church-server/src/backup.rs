//! B2 local Church snapshot backup/recovery, no HTTP/reader data and no in-place restore.
use super::*;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, IsTerminal, Read, Write},
    path::PathBuf,
};
use zeroize::Zeroizing;

pub(super) const MAX_PLAINTEXT: usize = 64 * 1024 * 1024;
const MAGIC: &[u8; 8] = b"BDCHBK01";
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BackupKind {
    Legacy = 1,
    Normalized = 2,
    CommunityV3 = 3,
}
impl BackupKind {
    pub(super) fn schema(self) -> u8 {
        self as u8
    }
}
const HEADER_LEN: usize = 61;
const TAG_LEN: usize = 16;
const MAX_CIPHERTEXT: usize = MAX_PLAINTEXT + TAG_LEN;
const MAX_FILE: u64 = (HEADER_LEN + MAX_CIPHERTEXT) as u64;
fn failure() -> Error {
    Error(
        StatusCode::BAD_REQUEST,
        "Backup or recovery failed. Check the source, destination, format and passphrase.",
    )
}
fn parse_passphrase(mut bytes: Zeroizing<Vec<u8>>) -> R<Zeroizing<Vec<u8>>> {
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    }
    if !(16..=256).contains(&bytes.len()) {
        return Err(failure());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| failure())?;
    if text
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(failure());
    }
    Ok(bytes)
}
fn read_passphrase() -> R<Zeroizing<Vec<u8>>> {
    let input = io::stdin();
    if input.is_terminal() {
        return Err(failure());
    }
    // Exactly one UTF-8 line or EOF after data. Read at most 259 bytes, reject anything beyond limit.
    let mut bytes = Zeroizing::new(Vec::with_capacity(259));
    input
        .lock()
        .take(259)
        .read_to_end(&mut bytes)
        .map_err(|_| failure())?;
    parse_passphrase(bytes)
}
fn header(kind: BackupKind, salt: &[u8; 32], nonce: &[u8; 12], len: usize) -> R<[u8; HEADER_LEN]> {
    if !(TAG_LEN..=MAX_CIPHERTEXT).contains(&len) {
        return Err(failure());
    }
    let mut h = [0; HEADER_LEN];
    h[..8].copy_from_slice(MAGIC);
    h[8] = kind.schema();
    h[9..41].copy_from_slice(salt);
    h[41..53].copy_from_slice(nonce);
    h[53..61].copy_from_slice(&(len as u64).to_be_bytes());
    Ok(h)
}
fn parse_header(
    kind: BackupKind,
    h: &[u8; HEADER_LEN],
    file_len: u64,
) -> R<([u8; 32], [u8; 12], usize)> {
    if &h[..8] != MAGIC || h[8] != kind.schema() || file_len > MAX_FILE {
        return Err(failure());
    }
    let len = u64::from_be_bytes(h[53..61].try_into().map_err(|_| failure())?);
    if len < (TAG_LEN as u64)
        || len > (MAX_CIPHERTEXT as u64)
        || len.checked_add(HEADER_LEN as u64) != Some(file_len)
    {
        return Err(failure());
    }
    let salt = h[9..41].try_into().map_err(|_| failure())?;
    let nonce = h[41..53].try_into().map_err(|_| failure())?;
    Ok((salt, nonce, len as usize))
}
fn key(pass: &[u8], salt: &[u8; 32]) -> R<LessSafeKey> {
    // Fixed version 1 KDF suite. Metadata cannot request unbounded KDF parameters.
    let params = scrypt::Params::new(17, 8, 1, 32).map_err(|_| failure())?;
    let mut derived = Zeroizing::new([0u8; 32]);
    scrypt::scrypt(pass, salt, &params, &mut derived[..]).map_err(|_| failure())?;
    let unbound = UnboundKey::new(&CHACHA20_POLY1305, &derived[..]).map_err(|_| failure())?;
    Ok(LessSafeKey::new(unbound))
}
fn encrypt(
    kind: BackupKind,
    mut payload: Zeroizing<Vec<u8>>,
    pass: &[u8],
) -> R<([u8; HEADER_LEN], Zeroizing<Vec<u8>>)> {
    if payload.len() > MAX_PLAINTEXT {
        return Err(failure());
    }
    let mut salt = [0; 32];
    let mut nonce = [0; 12];
    OsRng.try_fill_bytes(&mut salt).map_err(|_| failure())?;
    OsRng.try_fill_bytes(&mut nonce).map_err(|_| failure())?;
    let h = header(
        kind,
        &salt,
        &nonce,
        payload.len().checked_add(TAG_LEN).ok_or_else(failure)?,
    )?;
    let k = key(pass, &salt)?;
    k.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(h.as_slice()),
        &mut *payload,
    )
    .map_err(|_| failure())?;
    Ok((h, payload))
}
fn decrypt_reader(
    kind: BackupKind,
    mut input: impl Read,
    file_len: u64,
    pass: &[u8],
) -> R<Zeroizing<Vec<u8>>> {
    if file_len < (HEADER_LEN + TAG_LEN) as u64 || file_len > MAX_FILE {
        return Err(failure());
    }
    let mut h = [0; HEADER_LEN];
    input.read_exact(&mut h).map_err(|_| failure())?;
    let (salt, nonce, len) = parse_header(kind, &h, file_len)?;
    let mut payload = Zeroizing::new(vec![0u8; len]);
    input.read_exact(&mut payload[..]).map_err(|_| failure())?;
    // Refuse truncation and trailing bytes even when the input file changes after metadata read.
    let mut more = [0u8; 1];
    if input.read(&mut more).map_err(|_| failure())? != 0 {
        return Err(failure());
    }
    let k = key(pass, &salt)?;
    let size = k
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(h.as_slice()),
            &mut payload[..],
        )
        .map_err(|_| failure())?
        .len();
    payload.truncate(size);
    Ok(payload)
}
fn decrypt_file(kind: BackupKind, path: &Path, pass: &[u8]) -> R<Zeroizing<Vec<u8>>> {
    // Reject special files before opening; recheck the opened handle as well.
    if !path.is_file() {
        return Err(failure());
    }
    let f = File::open(path).map_err(|_| failure())?;
    let meta = f.metadata().map_err(|_| failure())?;
    if !meta.is_file() {
        return Err(failure());
    }
    decrypt_reader(kind, f, meta.len(), pass)
}
fn require_absent(path: &Path) -> R<()> {
    if path.file_name().is_none() {
        return Err(failure());
    }
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(failure()),
    }
}
struct Stage {
    dir: PathBuf,
    file: PathBuf,
}
impl Stage {
    fn create(dest: &Path) -> R<Self> {
        require_absent(dest)?;
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        if !parent.is_dir() {
            return Err(failure());
        }
        // Same trusted destination parent/volume. Private mode on Unix; Windows inherits parent ACL.
        #[allow(unused_mut)]
        // Unix sets private directory mode; Windows inherits the trusted parent ACL.
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        for _ in 0..8 {
            let mut suffix = [0; 16];
            OsRng.try_fill_bytes(&mut suffix).map_err(|_| failure())?;
            let dir = parent.join(format!(".bibledesk-b2-stage-{}", hex(&suffix)));
            match builder.create(&dir) {
                Ok(()) => {
                    return Ok(Self {
                        file: dir.join("payload"),
                        dir,
                    })
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(failure()),
            }
        }
        Err(failure())
    }
    fn create_file(&self) -> R<File> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        opts.open(&self.file).map_err(|_| failure())
    }
    fn sidecars(&self) -> [PathBuf; 3] {
        [
            self.dir.join("payload-journal"),
            self.dir.join("payload-wal"),
            self.dir.join("payload-shm"),
        ]
    }
    fn publish(&self, dest: &Path) -> R<()> {
        for p in self.sidecars() {
            match fs::symlink_metadata(p) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                _ => return Err(failure()),
            }
        }
        // File is flushed/closed before link. Hard-link publication is atomic, and never replaces a destination.
        // Filesystems without hard-link support fail closed; don't fall back to destructive rename or copying.
        fs::hard_link(&self.file, dest).map_err(|_| failure())?;
        Ok(())
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        // Only exact owned staging files; never recursively remove an operator directory.
        let mut failed = false;
        for p in std::iter::once(&self.file).chain(self.sidecars().iter()) {
            if let Err(e) = fs::remove_file(p) {
                if e.kind() != io::ErrorKind::NotFound {
                    failed = true;
                }
            }
        }
        if fs::remove_dir(&self.dir).is_err() {
            failed = true;
        }
        if failed {
            eprintln!("Temporary recovery staging cleanup incomplete; inspect the trusted destination directory.");
        }
    }
}
fn backup_file(kind: BackupKind, source: &Path, dest: &Path, pass: &[u8]) -> R<()> {
    require_absent(dest)?;
    let snapshot = storage::backup_snapshot(source, kind).map_err(|_| failure())?;
    let (h, body) = encrypt(kind, snapshot, pass)?;
    let stage = Stage::create(dest)?;
    let mut file = stage.create_file()?;
    file.write_all(&h)
        .and_then(|_| file.write_all(&body))
        .and_then(|_| file.sync_all())
        .map_err(|_| failure())?;
    drop(file);
    stage.publish(dest)
}
fn restore_file(kind: BackupKind, source: &Path, dest: &Path, pass: &[u8]) -> R<()> {
    require_absent(dest)?;
    let plaintext = decrypt_file(kind, source, pass)?;
    // Authenticate and validate fully before creating even a staging file.
    let plan = storage::validate_restore_payload(&plaintext, kind).map_err(|_| failure())?;
    drop(plaintext);
    publish_recovered(plan, dest)
}
fn publish_recovered(plan: storage::RestorePlan, dest: &Path) -> R<()> {
    let stage = Stage::create(dest)?;
    drop(stage.create_file()?);
    storage::restore_to_staged_db(&stage.file, plan).map_err(|_| failure())?;
    let file = OpenOptions::new()
        .write(true)
        .open(&stage.file)
        .map_err(|_| failure())?;
    file.sync_all().map_err(|_| failure())?;
    drop(file);
    stage.publish(dest)
}
pub(super) fn run_migrate_copy(args: &[String]) -> R<()> {
    let fail = || {
        Error(
            StatusCode::BAD_REQUEST,
            "Migration copy failed. Use a valid legacy Church database and a fresh destination.",
        )
    };
    if args.len() != 4 {
        return Err(fail());
    }
    let source = Path::new(&args[2]);
    let dest = Path::new(&args[3]);
    require_absent(dest).map_err(|_| fail())?;
    let plan = storage::migration_copy_plan(source).map_err(|_| fail())?;
    publish_recovered(plan, dest).map_err(|_| fail())?;
    println!("Fresh normalized Church migration copy created. Sign in again.");
    Ok(())
}
pub(super) fn run_migrate_community_copy(args: &[String]) -> R<()> {
    let fail = || {
        Error(StatusCode::BAD_REQUEST,"Community migration copy failed. Use a valid v2 Church database and a fresh destination.")
    };
    if args.len() != 4 {
        return Err(fail());
    }
    let source = Path::new(&args[2]);
    let dest = Path::new(&args[3]);
    require_absent(dest).map_err(|_| fail())?;
    let plan = storage::migration_community_copy_plan(source).map_err(|_| fail())?;
    publish_recovered(plan, dest).map_err(|_| fail())?;
    println!("Fresh partitioned Church migration copy created. Sign in again.");
    Ok(())
}
pub(super) fn run(args: &[String]) -> R<()> {
    if args.len() != 5 || args[4] != "--passphrase-stdin" {
        return Err(failure());
    }
    let source = Path::new(&args[2]);
    let dest = Path::new(&args[3]);
    require_absent(dest)?;
    let pass = read_passphrase()?;
    match args[1].as_str() {
        "backup" => {
            backup_file(BackupKind::Normalized, source, dest, &pass)?;
            println!("Encrypted Church backup created.");
        }
        "restore" => {
            restore_file(BackupKind::Normalized, source, dest, &pass)?;
            println!("Fresh Church recovery database created. Sign in again.");
        }
        "backup-legacy" => {
            backup_file(BackupKind::Legacy, source, dest, &pass)?;
            println!("Encrypted legacy Church backup created.");
        }
        "restore-legacy" => {
            restore_file(BackupKind::Legacy, source, dest, &pass)?;
            println!("Fresh legacy Church recovery database created. Sign in again.");
        }
        "backup-v3" => {
            backup_file(BackupKind::CommunityV3, source, dest, &pass)?;
            println!("Encrypted partitioned Church backup created.");
        }
        "restore-v3" => {
            restore_file(BackupKind::CommunityV3, source, dest, &pass)?;
            println!("Fresh partitioned Church recovery database created. Sign in again.");
        }
        _ => return Err(failure()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(bytes: &[u8]) -> R<Zeroizing<Vec<u8>>> {
        parse_passphrase(Zeroizing::new(bytes.to_vec()))
    }
    #[test]
    fn one_line_utf8_passphrase_strict_bounds() {
        assert_eq!(
            parse(b"0123456789abcdef\r\n").unwrap().as_slice(),
            b"0123456789abcdef"
        );
        assert!(parse(b"0123456789abcdef").is_ok());
        assert!(parse(&[b'x'; 256]).is_ok());
        assert!(parse(&[b'x'; 257]).is_err());
        assert!(parse(b"too short\n").is_err());
        assert!(parse(b"0123456789abcdef\nextra\n").is_err());
        assert!(parse(b"0123456789abcdef\0").is_err());
        assert!(parse(&[255; 16]).is_err());
    }
    #[test]
    fn bounded_authenticated_header_shape() {
        let h = header(BackupKind::Normalized, &[1; 32], &[2; 12], TAG_LEN + 10).unwrap();
        assert_eq!(
            parse_header(
                BackupKind::Normalized,
                &h,
                (HEADER_LEN + TAG_LEN + 10) as u64
            )
            .unwrap(),
            ([1; 32], [2; 12], 26)
        );
        assert!(parse_header(
            BackupKind::Normalized,
            &h,
            (HEADER_LEN + TAG_LEN + 11) as u64
        )
        .is_err());
        assert!(parse_header(BackupKind::Normalized, &h, MAX_FILE + 1).is_err());
        let mut invalid = h;
        invalid[8] = 3;
        assert!(parse_header(
            BackupKind::Normalized,
            &invalid,
            (HEADER_LEN + TAG_LEN + 10) as u64
        )
        .is_err());
        invalid = h;
        invalid[53..].copy_from_slice(&u64::MAX.to_be_bytes());
        assert!(parse_header(BackupKind::Normalized, &invalid, MAX_FILE).is_err());
        assert!(header(
            BackupKind::Normalized,
            &[1; 32],
            &[2; 12],
            MAX_CIPHERTEXT + 1
        )
        .is_err());
    }
}

#[cfg(test)]
mod legacy_kind_tests {
    use super::*;
    #[test]
    fn header_kinds_are_explicit_and_cross_kind_refused() {
        let v1 = header(BackupKind::Legacy, &[1; 32], &[2; 12], TAG_LEN + 12).unwrap();
        let v2 = header(BackupKind::Normalized, &[1; 32], &[2; 12], TAG_LEN + 12).unwrap();
        assert_eq!(&v2[..8], b"BDCHBK01");
        assert_eq!(v1[8], 1);
        assert_eq!(v2[8], 2);
        assert_eq!(&v1[9..], &v2[9..]);
        let size = (HEADER_LEN + TAG_LEN + 12) as u64;
        assert!(parse_header(BackupKind::Legacy, &v1, size).is_ok());
        assert!(parse_header(BackupKind::Normalized, &v2, size).is_ok());
        assert!(parse_header(BackupKind::Legacy, &v2, size).is_err());
        assert!(parse_header(BackupKind::Normalized, &v1, size).is_err());
    }
}
