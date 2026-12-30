//! Strict subset for a quiescent disposable directory. Never follow links or replace a file.
use super::{check, core, hash, invalid};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Component, Path},
};

const MAX_ITEMS: usize = 512;
const MAX_TREE: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Blob {
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    pub path: String,
    // Explicit directories preserve empty folders. Missing file metadata is never a wildcard.
    pub file: Option<Blob>,
}

pub(super) type Tree = Vec<Item>;

fn validate_name(name: &str) -> io::Result<()> {
    check(
        !name.is_empty()
            && name.len() <= 120
            && name != "."
            && name != ".."
            && !name.ends_with([' ', '.'])
            && !name.starts_with(' ')
            && name.chars().all(|c| {
                if c.is_control() {
                    false
                } else if c.is_ascii() {
                    c.is_ascii_alphanumeric() || " ._()-',".contains(c)
                } else {
                    true
                }
            }),
    )?;
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    check(
        !matches!(stem.as_str(), "CON" | "NUL" | "PRN" | "AUX")
            && !(stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit()),
    )
}

pub(super) fn validate(tree: &Tree) -> io::Result<()> {
    check(tree.len() <= MAX_ITEMS)?;
    let mut seen = BTreeSet::new();
    let mut dirs = BTreeSet::new();
    let mut total: u64 = 0;
    let mut previous = "";
    for item in tree {
        let path = item.path.as_str();
        check(
            previous < path
                && seen.insert(path.to_ascii_lowercase())
                && path.len() <= 240
                && path.split('/').count() <= 12,
        )?;
        for part in path.split('/') {
            validate_name(part)?;
        }
        if let Some((parent, _)) = path.rsplit_once('/') {
            check(dirs.contains(parent))?;
        }
        previous = path;
        if let Some(blob) = &item.file {
            check(blob.bytes <= core::MAX_ARTIFACT)?;
            total = total.checked_add(blob.bytes).ok_or_else(invalid)?;
            check(total <= MAX_TREE)?;
            core::hex(&blob.sha256, 32)?;
        } else {
            dirs.insert(path);
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn attributes(bits: u32) -> io::Result<()> {
    // FILE_ATTRIBUTE_REPARSE_POINT. Includes junctions and cloud placeholders.
    check(bits & 0x400 == 0)
}

fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let m = fs::symlink_metadata(path)?;
    check(!m.file_type().is_symlink())?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        attributes(m.file_attributes())?;
    }
    Ok(m)
}

pub(super) fn directory(path: &Path) -> io::Result<()> {
    check(path.is_absolute())?;
    #[cfg(windows)]
    {
        use std::path::Prefix;
        check(
            matches!(path.components().next(),Some(Component::Prefix(x)) if matches!(x.kind(),Prefix::Disk(_))),
        )?;
    }
    let mut prefix = std::path::PathBuf::new();
    for c in path.components() {
        match c {
            Component::Prefix(_) => {
                prefix.push(c);
                continue;
            }
            Component::RootDir => prefix.push(c),
            Component::Normal(name) => {
                validate_name(name.to_str().ok_or_else(invalid)?)?;
                prefix.push(name);
            }
            _ => return Err(invalid()),
        }
        check(metadata(&prefix)?.is_dir())?;
    }
    // Reject ambiguous spellings including dot components and repeated separators.
    check(prefix.as_os_str() == path.as_os_str())
}

// The protocol describes ordinary file bytes. Refuse NTFS named streams
// rather than silently making an incomplete snapshot of a file or directory.
#[cfg(windows)]
fn unnamed_only(path: &Path, directory: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::{ERROR_HANDLE_EOF, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard,
            WIN32_FIND_STREAM_DATA,
        },
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut data = WIN32_FIND_STREAM_DATA::default();
    let eof = || io::Error::last_os_error().raw_os_error() == Some(ERROR_HANDLE_EOF as i32);
    // SAFETY: wide is NUL terminated. The result buffer lives for both calls.
    // A valid search handle is closed exactly once, including on refusal.
    unsafe {
        let handle = FindFirstStreamW(
            wide.as_ptr(),
            FindStreamInfoStandard,
            (&mut data as *mut WIN32_FIND_STREAM_DATA).cast(),
            0,
        );
        if handle == INVALID_HANDLE_VALUE {
            return check(directory && eof());
        }
        let first = data
            .cStreamName
            .iter()
            .copied()
            .take_while(|u| *u != 0)
            .eq("::$DATA".encode_utf16());
        let only = FindNextStreamW(handle, (&mut data as *mut WIN32_FIND_STREAM_DATA).cast()) == 0
            && eof();
        let closed = FindClose(handle) != 0;
        check(!directory && first && only && closed)
    }
}

pub(super) fn open(path: &Path, writable: bool) -> io::Result<File> {
    directory(path.parent().ok_or_else(invalid)?)?;
    validate_name(
        path.file_name()
            .and_then(|p| p.to_str())
            .ok_or_else(invalid)?,
    )?;
    check(metadata(path)?.is_file())?;
    #[cfg(windows)]
    unnamed_only(path, false)?;
    let mut options = OpenOptions::new();
    options.read(true).append(writable);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options
            .custom_flags(0x00200000)
            .share_mode(if writable { 0 } else { 1 });
    }
    let file = options.open(path)?;
    #[cfg(windows)]
    {
        use std::{mem::MaybeUninit, os::windows::io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut data = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // SAFETY: file owns the live handle. Only read the output after Windows reports success.
        let info = unsafe {
            if GetFileInformationByHandle(file.as_raw_handle(), data.as_mut_ptr()) == 0 {
                return Err(io::Error::last_os_error());
            }
            data.assume_init()
        };
        attributes(info.dwFileAttributes)?;
        check(info.nNumberOfLinks == 1)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        check(file.metadata()?.nlink() == 1)?;
    }
    Ok(file)
}

pub(super) fn inspect(path: &Path) -> io::Result<Blob> {
    let f = open(path, false)?;
    let size = f.metadata()?.len();
    check(size <= core::MAX_ARTIFACT)?;
    let mut digest = Sha256::new();
    let n = io::copy(&mut f.take(size + 1), &mut digest)?;
    check(n == size)?;
    Ok(Blob {
        bytes: n,
        sha256: format!("{:x}", digest.finalize()),
    })
}

pub(super) fn scan(root: &Path) -> io::Result<Tree> {
    fn walk(root: &Path, relative: &str, tree: &mut Tree, budget: &mut u64) -> io::Result<()> {
        let folder = local(root, relative);
        directory(&folder)?;
        #[cfg(windows)]
        unnamed_only(&folder, true)?;
        for row in fs::read_dir(folder)? {
            let entry = row?;
            let name = entry.file_name().into_string().map_err(|_| invalid())?;
            validate_name(&name)?;
            let path = if relative.is_empty() {
                name
            } else {
                format!("{relative}/{name}")
            };
            check(path.len() <= 240 && path.split('/').count() <= 12 && tree.len() < MAX_ITEMS)?;
            let m = metadata(&entry.path())?;
            if m.is_dir() {
                tree.push(Item {
                    path: path.clone(),
                    file: None,
                });
                walk(root, &path, tree, budget)?;
            } else {
                check(m.is_file() && m.len() <= *budget)?;
                let blob = inspect(&entry.path())?;
                *budget = budget.checked_sub(blob.bytes).ok_or_else(invalid)?;
                tree.push(Item {
                    path,
                    file: Some(blob),
                });
            }
        }
        Ok(())
    }
    let mut result = vec![];
    let mut remaining = MAX_TREE;
    walk(root, "", &mut result, &mut remaining)?;
    result.sort_by(|a, b| a.path.cmp(&b.path));
    validate(&result)?;
    Ok(result)
}

fn local(root: &Path, path: &str) -> std::path::PathBuf {
    if path.is_empty() {
        return root.to_owned();
    }
    path.split('/')
        .fold(root.to_owned(), |dir, name| dir.join(name))
}

pub(super) fn tree_id(tree: &Tree) -> io::Result<String> {
    Ok(hash(&serde_json::to_vec(tree)?))
}

// A resumed copy may reuse only entries already matching the authenticated inventory.
// A torn file is evidence to preserve. Never truncate it or silently start another copy.
pub(super) fn preserve(source: &Path, dest: &Path, expected: &Tree) -> io::Result<()> {
    validate(expected)?;
    check(&scan(source)? == expected)?;
    directory(dest.parent().ok_or_else(invalid)?)?;
    match fs::create_dir(dest) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => directory(dest)?,
        Err(e) => return Err(e),
    }
    let wanted: BTreeMap<_, _> = expected.iter().map(|i| (&i.path, i)).collect();
    let existing = scan(dest)?;
    for item in &existing {
        check(wanted.get(&item.path) == Some(&item))?;
    }
    for item in expected {
        if existing
            .binary_search_by(|x| x.path.cmp(&item.path))
            .is_ok()
        {
            continue;
        }
        let target = local(dest, &item.path);
        directory(target.parent().ok_or_else(invalid)?)?;
        if let Some(blob) = &item.file {
            let mut input = open(&local(source, &item.path), false)?.take(blob.bytes + 1);
            let mut out = File::create_new(&target)?;
            check(io::copy(&mut input, &mut out)? == blob.bytes)?;
            out.sync_all()?;
            drop(out);
            check(inspect(&target)? == *blob)?;
        } else {
            fs::create_dir(&target)?;
        }
    }
    check(&scan(dest)? == expected && &scan(source)? == expected)
}
