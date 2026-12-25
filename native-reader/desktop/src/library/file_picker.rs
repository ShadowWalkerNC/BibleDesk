//! Native, explicit single-file picker. Selection never imports or registers data.
use std::{io,path::Path};

pub(super) fn local_tsv_path(value:&str)->io::Result<String>{
    let bad=||io::Error::other("Choose a regular .tsv on a local drive. Network, linked, relative and unsafe paths are not accepted.");
    let text=value.trim().trim_matches('"');
    let path=Path::new(text);
    if text.is_empty()||text.len()>32767||text.chars().any(char::is_control)||!path.is_absolute()||!path.extension().is_some_and(|e|e.eq_ignore_ascii_case("tsv")){return Err(bad());}
    #[cfg(windows)]{
        use std::{os::windows::fs::MetadataExt,path::{Component,Prefix}};
        use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW,FILE_ATTRIBUTE_REPARSE_POINT};
        let mut components=path.components();
        let Some(Component::Prefix(prefix))=components.next() else{return Err(bad());};
        let Prefix::Disk(drive)=prefix.kind() else{return Err(bad());};
        if !matches!(components.next(),Some(Component::RootDir)){return Err(bad());}
        for part in components{
            let Component::Normal(name)=part else{return Err(bad());};
            let name=name.to_str().ok_or_else(&bad)?;
            if name.ends_with(['.', ' '])||name.contains([':', '*','?','<','>','|','"']){return Err(bad());}
            let stem=name.split('.').next().unwrap_or("").to_ascii_uppercase();
            if matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")|| (stem.len()==4&&(stem.as_bytes().starts_with(b"COM")||stem.as_bytes().starts_with(b"LPT"))&&matches!(stem.as_bytes()[3],b'1'..=b'9')){return Err(bad());}
        }
        let root=[drive as u16,b':' as u16,b'\\' as u16,0];
        // Synchronous query of a bounded NUL-terminated DOS drive-root buffer.
        if !matches!(unsafe{GetDriveTypeW(root.as_ptr())},2|3|6){return Err(bad());}
        // Check every ancestor before import. The core importer still enforces
        // regular file, size and exact byte identity. This preflight is not a
        // guarantee against a concurrent filesystem-reparse race.
        for part in path.ancestors(){
            let meta=std::fs::symlink_metadata(part).map_err(|_|bad())?;
            if meta.file_attributes()&FILE_ATTRIBUTE_REPARSE_POINT!=0||meta.file_type().is_symlink()||if part==path{!meta.is_file()}else{!meta.is_dir()}{return Err(bad());}
        }
    }
    #[cfg(not(windows))]{
        for part in path.ancestors(){let m=std::fs::symlink_metadata(part).map_err(|_|bad())?;if m.file_type().is_symlink()||if part==path{!m.is_file()}else{!m.is_dir()}{return Err(bad());}}
    }
    Ok(text.to_owned())
}

#[cfg(windows)]
pub(super) fn browse()->io::Result<Option<String>>{
    use windows_sys::Win32::UI::{Controls::Dialogs::*,Input::KeyboardAndMouse::GetActiveWindow};
    // Called only from an explicit UI button on the native UI thread.
    let owner=unsafe{GetActiveWindow()};
    if owner.is_null(){return Err(io::Error::other("Open Browse from the active BibleDesk window, or enter a full local path."));}
    let filter:Vec<u16>="Translation TSV (*.tsv)\0*.tsv\0\0".encode_utf16().collect();
    let title:Vec<u16>="Choose a local translation TSV\0".encode_utf16().collect();
    let mut name=vec![0u16;32768];
    let mut request=OPENFILENAMEW{
        lStructSize:std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner:owner,lpstrFilter:filter.as_ptr(),nFilterIndex:1,
        lpstrFile:name.as_mut_ptr(),nMaxFile:name.len() as u32,lpstrTitle:title.as_ptr(),
        Flags:OFN_EXPLORER|OFN_FILEMUSTEXIST|OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR|OFN_DONTADDTORECENT|OFN_NODEREFERENCELINKS|OFN_NONETWORKBUTTON|OFN_HIDEREADONLY,
        ..Default::default()
    };
    // Buffers and structure live through the synchronous Win32 dialog; no hook,
    // unbounded allocation, shell execution, file copy or import is possible here.
    if unsafe{GetOpenFileNameW(&mut request)}==0{
        let code=unsafe{CommDlgExtendedError()};
        return if code==0{Ok(None)}else{Err(io::Error::other(format!("Could not open the Windows file picker ({code}). Enter a full local TSV path instead.")))};
    }
    let end=name.iter().position(|&u|u==0).ok_or_else(||io::Error::other("Selected path is too long."))?;
    let selected=String::from_utf16(&name[..end]).map_err(|_|io::Error::other("Use a Unicode file path."))?;
    Ok(Some(selected))
}
