use serde::Serialize;
use std::path::Path;

const MAX_PATHS: usize = 10_000;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const CF_HDROP: u32 = 15;

#[derive(Debug, Serialize)]
pub struct FileClipboard {
    pub paths: Vec<String>,
    pub is_cut: bool,
    pub sequence: u32,
}

fn encode_dropfiles(paths: &[String]) -> Result<Vec<u8>, String> {
    if paths.is_empty() || paths.len() > MAX_PATHS {
        return Err("Select between 1 and 10,000 files".into());
    }
    // DROPFILES: 20-byte header, fWide = TRUE, followed by double-NUL UTF-16.
    let mut data = vec![0u8; 20];
    data[0..4].copy_from_slice(&20u32.to_le_bytes());
    data[16..20].copy_from_slice(&1u32.to_le_bytes());
    for path in paths {
        if path.contains('\0') || !Path::new(path).is_absolute() {
            return Err("Clipboard requires absolute file paths".into());
        }
        for unit in path.encode_utf16().chain(Some(0)) {
            data.extend_from_slice(&unit.to_le_bytes());
            if data.len() > MAX_BYTES - 2 { return Err("Clipboard file list is too large".into()); }
        }
    }
    data.extend_from_slice(&[0, 0]);
    Ok(data)
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::{
        core::w,
        Win32::{
            Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
            System::{
                DataExchange::{OpenClipboard, CloseClipboard, EmptyClipboard, GetClipboardData, SetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, RegisterClipboardFormatW},
                Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
            },
            UI::Shell::{DragQueryFileW, HDROP},
        },
    };

    struct ClipboardGuard;
    impl ClipboardGuard {
        fn open(hwnd: HWND) -> Result<Self, String> {
            unsafe { OpenClipboard(Some(hwnd)) }.map_err(|e| format!("Windows clipboard is busy: {e}"))?;
            Ok(Self)
        }
    }
    impl Drop for ClipboardGuard {
        fn drop(&mut self) { let _ = unsafe { CloseClipboard() }; }
    }

    struct OwnedMemory(Option<HGLOBAL>);
    impl OwnedMemory {
        fn new(bytes: &[u8]) -> Result<Self, String> {
            let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }.map_err(|e| e.to_string())?;
            let mem = Self(Some(handle));
            let ptr = unsafe { GlobalLock(handle) };
            if ptr.is_null() { return Err("Cannot lock clipboard allocation".into()); }
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len()); }
            let _ = unsafe { GlobalUnlock(handle) };
            Ok(mem)
        }
        fn publish(&mut self, format: u32) -> Result<(), String> {
            let handle = self.0.ok_or("Clipboard allocation already transferred")?;
            unsafe { SetClipboardData(format, Some(HANDLE(handle.0))) }.map_err(|e| e.to_string())?;
            self.0 = None; // Windows owns the memory now.
            Ok(())
        }
    }
    impl Drop for OwnedMemory {
        fn drop(&mut self) {
            if let Some(h) = self.0 { let _ = unsafe { GlobalFree(Some(h)) }; }
        }
    }

    fn effect_format() -> Result<u32, String> {
        let f = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
        if f == 0 { Err("Cannot register clipboard drop effect".into()) } else { Ok(f) }
    }

    pub fn read(hwnd: HWND) -> Result<FileClipboard, String> {
        let _guard = ClipboardGuard::open(hwnd)?;
        let sequence = unsafe { GetClipboardSequenceNumber() };
        let mut result = FileClipboard { paths: Vec::new(), is_cut: false, sequence };
        if unsafe { IsClipboardFormatAvailable(CF_HDROP) }.is_err() { return Ok(result); }
        let handle = unsafe { GetClipboardData(CF_HDROP) }.map_err(|e| e.to_string())?;
        let hdrop = HDROP(handle.0);
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) } as usize;
        if count > MAX_PATHS || unsafe { GlobalSize(HGLOBAL(handle.0)) } > MAX_BYTES {
            return Err("Clipboard file list is too large".into());
        }
        for i in 0..count {
            let len = unsafe { DragQueryFileW(hdrop, i as u32, None) } as usize;
            if len == 0 || len > 32767 { return Err("Invalid clipboard path".into()); }
            let mut buf = vec![0u16; len + 1];
            let copied = unsafe { DragQueryFileW(hdrop, i as u32, Some(&mut buf)) } as usize;
            if copied != len { return Err("Cannot read clipboard path".into()); }
            let path = String::from_utf16(&buf[..len]).map_err(|e| e.to_string())?;
            if !Path::new(&path).is_absolute() { return Err("Clipboard contains a relative path".into()); }
            result.paths.push(path);
        }
        let format = effect_format()?;
        if let Ok(h) = unsafe { GetClipboardData(format) } {
            let h = HGLOBAL(h.0);
            if unsafe { GlobalSize(h) } >= 4 {
                let ptr = unsafe { GlobalLock(h) };
                if !ptr.is_null() {
                    let effect = unsafe { std::ptr::read_unaligned(ptr.cast::<u32>()) };
                    let _ = unsafe { GlobalUnlock(h) };
                    result.is_cut = effect == 2; // Only an unambiguous MOVE request.
                }
            }
        }
        Ok(result)
    }

    pub fn write(hwnd: HWND, paths: &[String], is_cut: bool, expected: Option<u32>) -> Result<u32, String> {
        if paths.is_empty() && expected.is_none() { return Err("Cannot clear clipboard without sequence check".into()); }
        let mut list = if paths.is_empty() { None } else { Some(OwnedMemory::new(&encode_dropfiles(paths)?)?) };
        let mut effect = OwnedMemory::new(&(if is_cut { 2u32 } else { 1u32 }).to_le_bytes())?;
        let format = effect_format()?;
        let guard = ClipboardGuard::open(hwnd)?;
        if expected.is_some_and(|seq| unsafe { GetClipboardSequenceNumber() } != seq) {
            return Err("Clipboard changed; newer contents preserved".into());
        }
        unsafe { EmptyClipboard() }.map_err(|e| e.to_string())?;
        if let Some(ref mut list) = list {
            // Publish the effect before paths: a failed cut cannot silently become a copy.
            effect.publish(format)?;
            list.publish(CF_HDROP)?;
        }
        let sequence = unsafe { GetClipboardSequenceNumber() };
        drop(guard);
        Ok(sequence)
    }
}

#[tauri::command]
pub fn read_file_clipboard(window: tauri::WebviewWindow) -> Result<FileClipboard, String> {
    #[cfg(windows)]
    {
        let hwnd = window.hwnd().map_err(|e| e.to_string())?;
        win::read(windows::Win32::Foundation::HWND(hwnd.0))
    }
    #[cfg(not(windows))]
    { let _ = window; Err("Windows file clipboard only".into()) }
}

#[tauri::command]
pub fn write_file_clipboard(window: tauri::WebviewWindow, paths: Vec<String>, is_cut: bool, expected_sequence: Option<u32>) -> Result<u32, String> {
    #[cfg(windows)]
    {
        let hwnd = window.hwnd().map_err(|e| e.to_string())?;
        win::write(windows::Win32::Foundation::HWND(hwnd.0), &paths, is_cut, expected_sequence)
    }
    #[cfg(not(windows))]
    { let _ = (window, paths, is_cut, expected_sequence); Err("Windows file clipboard only".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encodes_unicode_dropfiles() {
        let paths = vec![r"C:\test\ไทย.txt".to_string(), r"D:\a b.txt".to_string()];
        let bytes = encode_dropfiles(&paths).unwrap();
        assert_eq!(u32::from_le_bytes(bytes[0..4].try_into().unwrap()), 20);
        assert_eq!(u32::from_le_bytes(bytes[16..20].try_into().unwrap()), 1);
        let units: Vec<_> = bytes[20..].chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        let expected: Vec<_> = paths.iter().flat_map(|p| p.encode_utf16().chain(Some(0))).chain(Some(0)).collect();
        assert_eq!(units, expected);
    }
    #[test]
    fn rejects_empty_relative_and_embedded_nul() {
        assert!(encode_dropfiles(&[]).is_err());
        assert!(encode_dropfiles(&["relative.txt".into()]).is_err());
        assert!(encode_dropfiles(&["C:\\a\0b".into()]).is_err());
    }
}
