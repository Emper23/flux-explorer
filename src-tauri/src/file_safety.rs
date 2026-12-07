use std::{fs, io, path::Path};

pub(crate) fn validate_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    if name.is_empty() || name == "." || name == ".." || name.ends_with('.') ||
        name.chars().any(|c| c.is_control() || invalid.contains(&c)) {
        return Err("Invalid Windows file or folder name".into());
    }
    let base = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|n| matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
        });
    if reserved { return Err("Reserved Windows device name".into()); }
    Ok(name.to_owned())
}

pub(crate) fn is_link_or_reparse_dir(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() { return true; }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.is_dir() && meta.file_attributes() & 0x400 != 0 { return true; }
    }
    false
}

// Windows: do not replace an existing destination even if another process creates it
// between the existence check and the move. No copy/delete fallback.
pub(crate) fn rename_no_replace(src: &Path, dst: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::{core::PCWSTR, Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS}};
        let a: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
        let b: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), MOVE_FILE_FLAGS(0)) }
            .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
    }
    #[cfg(not(windows))]
    {
        if fs::symlink_metadata(dst).is_ok() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "Destination exists"));
        }
        fs::rename(src, dst)
    }
}

// Create the destination exclusively; an error must never truncate a pre-existing file.
pub(crate) fn copy_new(src: &Path, dst: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::{core::PCWSTR, Win32::Storage::FileSystem::CopyFileW};
        let a: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
        let b: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe { CopyFileW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), true) }
            .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
    }
    #[cfg(not(windows))]
    {
        let mut input = fs::File::open(src)?;
        let mut output = fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
        io::copy(&mut input, &mut output).and_then(|_| output.sync_all())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_windows_names() {
        for name in ["..", "../outside", "C:\\outside", "NUL.txt", "COM1", "LPT².txt", "x.", "a\0b", "a:b"] {
            assert!(validate_name(name).is_err(), "{name:?}");
        }
        assert_eq!(validate_name("report.pdf").unwrap(), "report.pdf");
    }

    #[test]
    fn never_overwrites_existing_copy_destination() {
        let root = std::env::temp_dir().join(format!("flux_copy_test_{}", crate::time_utils::now_nanos()));
        fs::create_dir(&root).unwrap();
        let src = root.join("source");
        let dst = root.join("destination");
        fs::write(&src, b"source").unwrap();
        fs::write(&dst, b"keep").unwrap();
        assert!(copy_new(&src, &dst).is_err());
        assert!(rename_no_replace(&src, &dst).is_err());
        assert_eq!(fs::read(&src).unwrap(), b"source");
        assert_eq!(fs::read(&dst).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }
}
