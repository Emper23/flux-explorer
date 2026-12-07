use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

#[cfg(target_os = "windows")]
use std::os::windows::ffi::OsStrExt;

#[cfg(target_os = "windows")]
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{
            CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
            BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
        },
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES,
        },
        System::Com::{
            CoInitializeEx, CoUninitialize, IBindCtx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        },
        UI::{
            Controls::{IImageList, ILD_TRANSPARENT},
            Shell::{
                IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW,
                SHGetImageList, SHFILEINFOW, SHGFI_FLAGS, SHGFI_SYSICONINDEX, SHGFI_TYPENAME,
                SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE, SHIL_JUMBO, SHIL_LARGE,
                SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY,
            },
            WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO},
        },
    },
};

#[cfg(windows)]
struct ComApartmentGuard(bool);

#[cfg(windows)]
impl ComApartmentGuard {
    fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
    }
}

#[cfg(windows)]
impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.0 { unsafe { CoUninitialize() }; }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IconBatchItem {
    pub key: String,
    pub path: String,
    pub is_dir: bool,
    pub extension: String,
}

type ThumbnailKey = (String, i32, std::time::SystemTime, u64);
#[derive(Default)]
struct ThumbnailCache {
    entries: HashMap<ThumbnailKey, (String, u64)>,
    bytes: usize,
    clock: u64,
}
impl ThumbnailCache {
    fn get(&mut self, key: &ThumbnailKey) -> Option<String> {
        let (value, last) = self.entries.get_mut(key)?;
        self.clock = self.clock.wrapping_add(1);
        *last = self.clock;
        Some(value.clone())
    }
    fn insert(&mut self, key: ThumbnailKey, value: String) {
        const MAX_BYTES: usize = 16 * 1024 * 1024;
        if value.len() > 256 * 1024 { return; }
        if let Some((old, _)) = self.entries.remove(&key) { self.bytes -= old.len(); }
        while self.entries.len() >= 192 || self.bytes + value.len() > MAX_BYTES {
            let Some(oldest) = self.entries.iter().min_by_key(|(_, (_, last))| *last).map(|(k, _)| k.clone()) else { break; };
            if let Some((old, _)) = self.entries.remove(&oldest) { self.bytes -= old.len(); }
        }
        self.clock = self.clock.wrapping_add(1);
        self.bytes += value.len();
        self.entries.insert(key, (value, self.clock));
    }
}

#[derive(Default)]
pub struct IconCache {
    /// แคช key -> ดัชนีไอคอนของระบบ Windows (iIcon)
    key_to_index: Mutex<HashMap<String, i32>>,
    /// แคช (iIcon, is_jumbo) -> data:image/png;base64,...
    index_to_png: Mutex<HashMap<(i32, bool), String>>,
    /// แคช path -> ภาพย่อ Thumbnail (data:image/png;base64,...)
    thumb_cache: Mutex<ThumbnailCache>,
}

/// กำหนดกุญแจแคชไอคอน:
/// - ไฟล์ที่มีไอคอนเฉพาะตัว (.exe, .lnk, .ico, .url ฯลฯ) หรือโฟลเดอร์พิเศษ/ไดรฟ์ ใช้ path จริง
/// - ไฟล์ทั่วไปใช้นามสกุล (เช่น ext:.pdf, ext:.mp4) เพื่อดึงไอคอนแอปเริ่มต้นได้เร็วระดับไมโครวินาที
pub fn compute_icon_key(path: &str, is_dir: bool, extension: &str, has_custom_folder_attr: bool) -> String {
    if is_dir {
        let trimmed = path.trim_end_matches('\\');
        // ไดรฟ์หลัก เช่น C: หรือโฟลเดอร์พิเศษของระบบ (Downloads, Pictures, Desktop ฯลฯ)
        if trimmed.len() <= 3 || has_custom_folder_attr || is_well_known_shell_folder(path) {
            return format!("path:{path}");
        }
        return "folder:standard".to_string();
    }

    let ext = extension.to_ascii_lowercase();
    let per_file_exts = [
        "exe", "lnk", "ico", "cur", "ani", "url", "scr", "cpl", "msi", "msc", "appref-ms",
    ];
    if per_file_exts.contains(&ext.as_str()) {
        return format!("path:{path}");
    }

    if ext.is_empty() {
        "file:generic".to_string()
    } else {
        format!("ext:.{ext}")
    }
}

fn is_well_known_shell_folder(path: &str) -> bool {
    let p_low = path.to_lowercase();
    let candidates = [
        dirs::desktop_dir(),
        dirs::download_dir(),
        dirs::document_dir(),
        dirs::picture_dir(),
        dirs::audio_dir(),
        dirs::video_dir(),
        dirs::home_dir(),
    ];
    candidates.into_iter().flatten().any(|d| {
        let s = d.to_string_lossy().to_lowercase();
        s == p_low
    })
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(target_os = "windows")]
struct IconGdiGuard {
    hicon: HICON,
    hdc: HDC,
    hbm_color: HGDIOBJ,
    hbm_mask: HGDIOBJ,
}

#[cfg(target_os = "windows")]
impl Drop for IconGdiGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.hbm_color.is_invalid() && !self.hbm_color.0.is_null() {
                let _ = DeleteObject(self.hbm_color);
            }
            if !self.hbm_mask.is_invalid() && !self.hbm_mask.0.is_null() {
                let _ = DeleteObject(self.hbm_mask);
            }
            if !self.hdc.is_invalid() && !self.hdc.0.is_null() {
                let _ = DeleteDC(self.hdc);
            }
            if !self.hicon.is_invalid() && !self.hicon.0.is_null() {
                let _ = DestroyIcon(self.hicon);
            }
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn hicon_to_png_data_url(hicon: HICON) -> Option<String> {
    if hicon.is_invalid() || hicon.0.is_null() {
        return None;
    }

    let mut icon_info = ICONINFO::default();
    if GetIconInfo(hicon, &mut icon_info).is_err() {
        let _ = DestroyIcon(hicon);
        return None;
    }

    let hdc = CreateCompatibleDC(None);
    let _guard = IconGdiGuard {
        hicon,
        hdc,
        hbm_color: HGDIOBJ(icon_info.hbmColor.0),
        hbm_mask: HGDIOBJ(icon_info.hbmMask.0),
    };

    if hdc.is_invalid() || hdc.0.is_null() || icon_info.hbmColor.is_invalid() || icon_info.hbmColor.0.is_null() {
        return None;
    }

    let mut bmp = BITMAP::default();
    let got_obj = GetObjectW(
        HGDIOBJ(icon_info.hbmColor.0),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bmp as *mut _ as *mut _),
    );
    if got_obj == 0 {
        return None;
    }

    let w = bmp.bmWidth;
    let h = bmp.bmHeight;
    if w <= 0 || h <= 0 || w > 512 || h > 512 {
        return None;
    }

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // Top-down bitmap
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let byte_len = (w as usize) * (h as usize) * 4;
    let mut bgra = vec![0u8; byte_len];

    let lines = GetDIBits(
        hdc,
        icon_info.hbmColor,
        0,
        h as u32,
        Some(bgra.as_mut_ptr() as *mut _),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    if lines == 0 {
        return None;
    }

    // ตรวจสอบว่าไอคอนมีช่อง Alpha แท้หรือไม่ หากเป็นไอคอนรุ่นเก่าให้ดึงความโปร่งใสจาก hbmMask
    let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
    if !has_alpha && !icon_info.hbmMask.is_invalid() && !icon_info.hbmMask.0.is_null() {
        let mut mask_buf = vec![0u8; byte_len];
        let mask_lines = GetDIBits(
            hdc,
            icon_info.hbmMask,
            0,
            h as u32,
            Some(mask_buf.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if mask_lines != 0 {
            for (px, mpx) in bgra.chunks_exact_mut(4).zip(mask_buf.chunks_exact(4)) {
                px[3] = if mpx[0] == 0 { 255 } else { 0 };
            }
        } else {
            for px in bgra.chunks_exact_mut(4) {
                px[3] = 255;
            }
        }
    }

    // แปลงลำดับสี BGRA -> RGBA สำหรับ PNG
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }

    let mut png_data = Vec::with_capacity(2048);
    {
        let mut encoder = png::Encoder::new(&mut png_data, w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&bgra).ok()?;
    }

    let encoded = base64::engine::general_purpose::STANDARD.encode(&png_data);
    Some(format!("data:image/png;base64,{encoded}"))
}

#[cfg(target_os = "windows")]
fn query_shell_icon_index(item: &IconBatchItem) -> Option<i32> {
    unsafe {
        let _com = ComApartmentGuard::new();

        let mut shfi = SHFILEINFOW::default();
        let (target_str, attrs, flags): (String, FILE_FLAGS_AND_ATTRIBUTES, SHGFI_FLAGS) =
            if item.key.starts_with("path:") {
                // ดึงจากไฟล์/โฟลเดอร์/ชอร์ตคัท/ไดรฟ์จริงบนดิสก์
                (
                    item.path.clone(),
                    FILE_FLAGS_AND_ATTRIBUTES(0),
                    SHGFI_SYSICONINDEX,
                )
            } else if item.key == "folder:standard" {
                (
                    "Folder".to_string(),
                    FILE_ATTRIBUTE_DIRECTORY,
                    SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
                )
            } else if let Some(ext_dot) = item.key.strip_prefix("ext:") {
                (
                    format!("sample{ext_dot}"),
                    FILE_ATTRIBUTE_NORMAL,
                    SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
                )
            } else {
                (
                    "file".to_string(),
                    FILE_ATTRIBUTE_NORMAL,
                    SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
                )
            };

        let wide = to_wide_null(&target_str);
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            attrs,
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        );

        // หากอ่านจาก path จริงไม่สำเร็จ (เช่น ไฟล์ถูกล็อกชั่วคราว) ให้ถอยกลับมาใช้โหมดนามสกุลแทน
        if res == 0 && item.key.starts_with("path:") {
            let fallback_name = if item.is_dir {
                "Folder".to_string()
            } else if item.extension.is_empty() {
                "file".to_string()
            } else {
                format!("sample.{}", item.extension)
            };
            let fallback_attr = if item.is_dir {
                FILE_ATTRIBUTE_DIRECTORY
            } else {
                FILE_ATTRIBUTE_NORMAL
            };
            let wide_fb = to_wide_null(&fallback_name);
            let res_fb = SHGetFileInfoW(
                PCWSTR(wide_fb.as_ptr()),
                fallback_attr,
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
            );
            if res_fb == 0 {
                return None;
            }
        } else if res == 0 {
            return None;
        }

        Some(shfi.iIcon)
    }
}

/// ดึงชื่อชนิดไฟล์ที่ลงทะเบียนไว้ใน Windows จริง เช่น "Microsoft Edge PDF Document", "Shortcut"
#[cfg(target_os = "windows")]
pub fn query_windows_type_name(path: &str, is_dir: bool, extension: &str) -> Option<String> {
    unsafe {
        let mut shfi = SHFILEINFOW::default();
        let ext_low = extension.to_ascii_lowercase();
        let (target, attr, flags) = if !is_dir && (ext_low == "lnk" || ext_low == "exe" || ext_low == "url") {
            (path.to_string(), FILE_FLAGS_AND_ATTRIBUTES(0), SHGFI_TYPENAME)
        } else if is_dir {
            (
                "Folder".to_string(),
                FILE_ATTRIBUTE_DIRECTORY,
                SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
            )
        } else if extension.is_empty() {
            (
                "file".to_string(),
                FILE_ATTRIBUTE_NORMAL,
                SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
            )
        } else {
            (
                format!("sample.{extension}"),
                FILE_ATTRIBUTE_NORMAL,
                SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
            )
        };

        let wide = to_wide_null(&target);
        let ok = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            attr,
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        );
        if ok == 0 {
            return None;
        }
        let end = shfi
            .szTypeName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(shfi.szTypeName.len());
        let name = String::from_utf16_lossy(&shfi.szTypeName[..end])
            .trim()
            .to_string();
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }
}

#[cfg(target_os = "windows")]
fn extract_png_by_sys_index(sys_index: i32, jumbo: bool) -> Option<String> {
    unsafe {
        let _com = ComApartmentGuard::new();

        let list_id = if jumbo {
            SHIL_JUMBO as i32
        } else {
            SHIL_EXTRALARGE as i32
        };

        let img_list: IImageList = match SHGetImageList(list_id) {
            Ok(list) => list,
            Err(_) => SHGetImageList(SHIL_LARGE as i32).ok()?,
        };

        let hicon = img_list.GetIcon(sys_index, ILD_TRANSPARENT.0).ok()?;
        hicon_to_png_data_url(hicon)
    }
}

impl IconCache {
    pub fn resolve_single(&self, item: &IconBatchItem, jumbo: bool) -> Option<String> {
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (item, jumbo);
            return None;
        }

        #[cfg(target_os = "windows")]
        {
            let sys_idx = {
                let guard = self.key_to_index.lock().ok()?;
                guard.get(&item.key).copied()
            };

            let idx = match sys_idx {
                Some(i) => i,
                None => {
                    let queried = query_shell_icon_index(item)?;
                    if let Ok(mut guard) = self.key_to_index.lock() {
                        if guard.len() >= 4096 { guard.clear(); }
                        guard.insert(item.key.clone(), queried);
                    }
                    queried
                }
            };

            if let Ok(guard) = self.index_to_png.lock() {
                if let Some(cached_png) = guard.get(&(idx, jumbo)) {
                    return Some(cached_png.clone());
                }
            }

            let png_url = extract_png_by_sys_index(idx, jumbo)?;
            if let Ok(mut guard) = self.index_to_png.lock() {
                if guard.len() >= 512 { guard.clear(); }
                guard.insert((idx, jumbo), png_url.clone());
            }
            Some(png_url)
        }
    }

    pub fn resolve_batch(&self, items: &[IconBatchItem], jumbo: bool) -> HashMap<String, String> {
        let mut out = HashMap::with_capacity(items.len());
        for item in items {
            if out.contains_key(&item.key) {
                continue;
            }
            if let Some(data_url) = self.resolve_single(item, jumbo) {
                out.insert(item.key.clone(), data_url);
            }
        }
        out
    }

    pub fn resolve_thumbnails(&self, paths: &[String], size_px: i32) -> HashMap<String, String> {
        let mut out = HashMap::new();
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (paths, size_px);
            return out;
        }

        #[cfg(target_os = "windows")]
        {
            for p in paths {
                if out.contains_key(p) {
                    continue;
                }
                let Ok(meta) = std::fs::metadata(p) else { continue; };
                let Ok(modified) = meta.modified() else { continue; };
                let key = (p.clone(), size_px.clamp(64, 256), modified, meta.len());
                if let Ok(mut guard) = self.thumb_cache.lock() {
                    if let Some(cached) = guard.get(&key) {
                        out.insert(p.clone(), cached);
                        continue;
                    }
                }
                if let Some(url) = extract_shell_thumbnail(p, size_px)
                    .filter(|url| url.len() <= 256 * 1024)
                    .or_else(|| raw_image_fallback(p))
                {
                    // Do not associate a thumbnail with an outdated metadata snapshot.
                    if !std::fs::metadata(p).is_ok_and(|m| m.len() == key.3 && m.modified().ok() == Some(key.2)) { continue; }
                    if let Ok(mut guard) = self.thumb_cache.lock() {
                        guard.insert(key, url.clone());
                    }
                    out.insert(p.clone(), url);
                }
            }
            out
        }
    }
}

#[cfg(target_os = "windows")]
struct HbitmapGuard {
    hbm: HBITMAP,
    hdc: HDC,
}

#[cfg(target_os = "windows")]
impl Drop for HbitmapGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.hbm.is_invalid() && !self.hbm.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(self.hbm.0));
            }
            if !self.hdc.is_invalid() && !self.hdc.0.is_null() {
                let _ = DeleteDC(self.hdc);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn raw_image_fallback(path: &str) -> Option<String> {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())?
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        _ => return None,
    };
    let meta = std::fs::metadata(path).ok()?;
    const MAX_RAW: u64 = 192 * 1024 - 128;
    if meta.len() == 0 || meta.len() > MAX_RAW { return None; }
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_RAW + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_RAW { return None; }
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}

#[cfg(target_os = "windows")]
fn extract_shell_thumbnail(path: &str, size_px: i32) -> Option<String> {
    match try_extract_shell_thumbnail(path, size_px) {
        Ok(url) => Some(url),
        Err(stage) => {
            #[cfg(test)]
            eprintln!("[thumbnail] {path}: {stage}");
            let _ = stage;
            None
        }
    }
}

#[cfg(target_os = "windows")]
fn try_extract_shell_thumbnail(path: &str, size_px: i32) -> Result<String, String> {
    unsafe {
        let _com = ComApartmentGuard::new();
        let wide = to_wide_null(path);
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), Option::<&IBindCtx>::None)
                .map_err(|e| format!("SHCreateItemFromParsingName: {e}"))?;

        let clamped = size_px.clamp(64, 256);
        let hbm = factory
            .GetImage(
                SIZE {
                    cx: clamped,
                    cy: clamped,
                },
                SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK,
            )
            .map_err(|e| format!("GetImage: {e}"))?;

        let hdc = CreateCompatibleDC(None);
        let _guard = HbitmapGuard { hbm, hdc };
        if hdc.is_invalid() || hdc.0.is_null() || hbm.is_invalid() || hbm.0.is_null() {
            return Err("invalid HDC/HBITMAP".into());
        }

        let mut bmp = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(hbm.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut _),
        ) == 0
        {
            return Err("GetObjectW failed".into());
        }

        let w = bmp.bmWidth.abs();
        let h = bmp.bmHeight.abs();
        if w <= 0 || h <= 0 || w > 1024 || h > 1024 {
            return Err(format!("unexpected bitmap size {w}x{h}"));
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let byte_len = (w as usize) * (h as usize) * 4;
        let mut bgra = vec![0u8; byte_len];
        if GetDIBits(
            hdc,
            hbm,
            0,
            h as u32,
            Some(bgra.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        ) == 0
        {
            return Err("GetDIBits failed".into());
        }

        let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
            if !has_alpha {
                px[3] = 255;
            }
        }

        let mut png_data = Vec::with_capacity(4096);
        {
            let mut encoder = png::Encoder::new(&mut png_data, w as u32, h as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|e| format!("png header: {e}"))?;
            writer
                .write_image_data(&bgra)
                .map_err(|e| format!("png data: {e}"))?;
        }

        let encoded = base64::engine::general_purpose::STANDARD.encode(&png_data);
        Ok(format!("data:image/png;base64,{encoded}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_cache_respects_budget_and_refresh_key() {
        let mut cache = ThumbnailCache::default();
        let now = std::time::SystemTime::now();
        let key = |i: usize| (format!("file-{i}"), 160, now, 100);
        let value = "x".repeat(256 * 1024);
        for i in 0..64 { cache.insert(key(i), value.clone()); }
        assert!(cache.get(&key(0)).is_some());
        cache.insert(key(64), value.clone());
        assert!(cache.get(&key(0)).is_some());
        assert!(cache.get(&key(1)).is_none());
        assert!(cache.bytes <= 16 * 1024 * 1024);
        assert!(cache.get(&("file-0".into(), 160, now + std::time::Duration::from_secs(1), 100)).is_none());
        assert!(cache.get(&("file-0".into(), 256, now, 100)).is_none());
    }

    #[test]
    fn extracts_real_windows_icons_for_extensions_folders_and_exes() {
        let cache = IconCache::default();
        let batch = vec![
            IconBatchItem {
                key: "folder:standard".into(),
                path: "C:\\Windows".into(),
                is_dir: true,
                extension: "".into(),
            },
            IconBatchItem {
                key: "ext:.txt".into(),
                path: "notes.txt".into(),
                is_dir: false,
                extension: "txt".into(),
            },
            IconBatchItem {
                key: "path:C:\\Windows\\explorer.exe".into(),
                path: "C:\\Windows\\explorer.exe".into(),
                is_dir: false,
                extension: "exe".into(),
            },
            IconBatchItem {
                key: "path:C:\\".into(),
                path: "C:\\".into(),
                is_dir: true,
                extension: "".into(),
            },
        ];

        let map = cache.resolve_batch(&batch, false);
        assert_eq!(map.len(), 4);
        for (k, url) in &map {
            assert!(
                url.starts_with("data:image/png;base64,iVBOR"),
                "Invalid PNG data URL for {k}"
            );
            assert!(url.len() > 200, "Icon PNG unexpectedly tiny for {k}");
        }

        // ทดสอบดึงไอคอนขนาด Jumbo (256x256) สำหรับหน้าต่าง Preview ด้านขวา
        let jumbo = cache
            .resolve_single(&batch[2], true)
            .expect("should extract jumbo icon for explorer.exe");
        assert!(jumbo.starts_with("data:image/png;base64,iVBOR"));

        // ทดสอบสร้าง Thumbnail ภาพจริงผ่าน IShellItemImageFactory
        let icon_128 = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("icons")
            .join("128x128.png");
        let icon_str = icon_128.to_string_lossy().into_owned();
        let thumbs = cache.resolve_thumbnails(&[icon_str.clone()], 128);
        assert!(
            thumbs
                .get(&icon_str)
                .map(|u| u.starts_with("data:image/png;base64,"))
                .unwrap_or(false),
            "Should extract real PNG thumbnail via Windows Shell"
        );
    }
}
